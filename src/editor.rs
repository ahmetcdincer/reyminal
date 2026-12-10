//! Dosya bölmesi: hafif bir metin düzenleyici.
//!
//! Terminal gibi tek bir tuvale çizilir ve yalnızca ekranda görünen satırlar
//! şekillendirilir; dosya ne kadar büyük olursa olsun bir kare aynı işi yapar.
//! Arka planda hiçbir şey çalışmaz: diskteki değişiklik, bölmeye odaklanınca
//! (tek bir dosya bilgisi okuması ile) fark edilir.

use std::{
    borrow::Cow,
    ops::Range,
    path::PathBuf,
    time::{Instant, SystemTime},
};

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, FontWeight, Hsla, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Render, ScrollWheelEvent, ShapedLine, SharedString, Subscription, TextRun,
    UTF16Selection, Window, canvas, div, fill, point, prelude::*, px, size,
};

use crate::{
    input::{InputEvent, TextInput},
    settings::Settings,
    syntax::{self, Kind, Lang},
};

const MAX_FILE: u64 = 20 * 1024 * 1024;
const TAB_WIDTH: usize = 4;
const UNDO_LIMIT: usize = 300;
const PAD_TOP: f32 = 6.;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Debug)]
struct Pos {
    line: usize,
    /// Satır içinde bayt konumu (her zaman karakter sınırında).
    col: usize,
}

pub enum FileEvent {
    /// Başlık değişti (kaydedilmemiş işareti, yeniden yükleme).
    Changed,
    /// Başlıktaki kapat düğmesine basıldı.
    Close,
}

#[derive(Clone, Copy, PartialEq)]
enum EditKind {
    Insert,
    Delete,
    Other,
}

struct Snapshot {
    lines: Vec<String>,
    cursor: Pos,
    anchor: Pos,
    version: u64,
}

#[derive(Clone, Copy)]
struct Layout {
    origin: Point<Pixels>,
    size: gpui::Size<Pixels>,
    line_h: Pixels,
    cell_w: Pixels,
    gutter_w: Pixels,
}

pub struct FileView {
    pub path: PathBuf,
    lines: Vec<String>,
    crlf: bool,
    cursor: Pos,
    anchor: Pos,
    /// Dikey hareketlerde korunmaya çalışılan sütun (karakter sayısı, sekmeler açılmış).
    goal: Option<usize>,
    scroll_top: f32,
    scroll_left: Pixels,
    reveal: bool,
    focus: FocusHandle,
    layout: Option<Layout>,
    /// Son karede çizilen satırlar: fareyle konum bulmak için.
    visible: Vec<(usize, ShapedLine)>,
    pub dirty: bool,
    /// Her düzenlemede artan sürüm; geri alınca kaydedilmiş sürüme dönülürse "kaydedilmedi"
    /// işareti kalkar.
    version: u64,
    next_version: u64,
    saved_version: u64,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last_edit: Option<(EditKind, Instant)>,
    /// Açılamayan dosya (ikili, çok büyük, okunamadı).
    pub problem: Option<SharedString>,
    read_only: bool,
    selecting: bool,
    lang: Option<Lang>,
    /// Satır başında çok satırlı yorumun içinde miyiz; `block_valid` satıra kadar geçerli.
    block_state: Vec<bool>,
    block_valid: usize,
    disk_mtime: Option<SystemTime>,
    find: Option<Find>,
    _subs: Vec<Subscription>,
}

/// Ctrl+F arama çubuğu.
struct Find {
    input: gpui::Entity<TextInput>,
    /// (satır, bayt aralığı), sıralı.
    matches: Vec<(usize, Range<usize>)>,
    current: Option<usize>,
    _sub: Subscription,
}

impl EventEmitter<FileEvent> for FileView {}

// --- Sekme açma: görüntü sütunları ---------------------------------------------------

/// Sekmeleri boşluğa çevirir (her sekme bir sonraki 4'lük sütuna kadar).
fn expand(line: &str) -> Cow<'_, str> {
    if !line.contains('\t') {
        return Cow::Borrowed(line);
    }
    let mut out = String::with_capacity(line.len() + 8);
    let mut col = 0;
    for c in line.chars() {
        if c == '\t' {
            let n = TAB_WIDTH - col % TAB_WIDTH;
            out.extend(std::iter::repeat_n(' ', n));
            col += n;
        } else {
            out.push(c);
            col += 1;
        }
    }
    Cow::Owned(out)
}

/// Kaynak bayt konumu → açılmış metindeki bayt konumu.
fn to_disp(line: &str, src: usize) -> usize {
    if !line.contains('\t') {
        return src;
    }
    let mut disp = 0;
    let mut col = 0;
    for (i, c) in line.char_indices() {
        if i >= src {
            break;
        }
        if c == '\t' {
            let n = TAB_WIDTH - col % TAB_WIDTH;
            disp += n;
            col += n;
        } else {
            disp += c.len_utf8();
            col += 1;
        }
    }
    disp
}

/// Açılmış metindeki bayt konumu → kaynak bayt konumu (sekmenin ortası en yakın kenara).
fn to_src(line: &str, disp: usize) -> usize {
    if !line.contains('\t') {
        return floor_char(line, disp.min(line.len()));
    }
    let mut d = 0;
    let mut col = 0;
    for (i, c) in line.char_indices() {
        let w = if c == '\t' { TAB_WIDTH - col % TAB_WIDTH } else { 1 };
        let bytes = if c == '\t' { w } else { c.len_utf8() };
        if disp < d + bytes {
            return if c == '\t' && disp - d > w / 2 { i + 1 } else { i };
        }
        d += bytes;
        col += w;
    }
    line.len()
}

fn floor_char(s: &str, mut i: usize) -> usize {
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn char_col(display: &str, byte: usize) -> usize {
    display[..byte.min(display.len())].chars().count()
}

fn byte_at_char_col(display: &str, col: usize) -> usize {
    display.char_indices().nth(col).map_or(display.len(), |(i, _)| i)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

impl FileView {
    pub fn open(path: PathBuf, line: Option<usize>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let subs = vec![cx.on_focus_in(&focus, window, |this: &mut Self, _, cx| this.check_disk(cx))];
        let mut this = Self {
            lang: syntax::lang_for(&path),
            path,
            lines: vec![String::new()],
            crlf: false,
            cursor: Pos::default(),
            anchor: Pos::default(),
            goal: None,
            scroll_top: 0.,
            scroll_left: px(0.),
            reveal: true,
            focus,
            layout: None,
            visible: Vec::new(),
            dirty: false,
            version: 0,
            next_version: 0,
            saved_version: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            last_edit: None,
            problem: None,
            read_only: false,
            selecting: false,
            block_state: Vec::new(),
            block_valid: 0,
            disk_mtime: None,
            find: None,
            _subs: subs,
        };
        this.load();
        if let Some(l) = line {
            this.go_to_line(l);
        }
        this
    }

    fn load(&mut self) {
        let meta = match std::fs::metadata(&self.path) {
            Ok(m) => m,
            Err(e) => {
                self.problem = Some(format!("{}: {e}", crate::i18n::t("Dosya açılamadı", "Couldn't open file", "Datei konnte nicht geöffnet werden")).into());
                return;
            }
        };
        if meta.len() > MAX_FILE {
            self.problem = Some(match crate::i18n::lang() {
                crate::i18n::Lang::Tr => format!("Dosya çok büyük ({} MB); en fazla 20 MB açılır.", meta.len() / 1024 / 1024),
                crate::i18n::Lang::En => format!("File is too large ({} MB); the limit is 20 MB.", meta.len() / 1024 / 1024),
                crate::i18n::Lang::De => format!("Datei ist zu groß ({} MB); maximal 20 MB.", meta.len() / 1024 / 1024),
            }.into());
            return;
        }
        let bytes = match std::fs::read(&self.path) {
            Ok(b) => b,
            Err(e) => {
                self.problem = Some(format!("{}: {e}", crate::i18n::t("Dosya okunamadı", "Couldn't read file", "Datei konnte nicht gelesen werden")).into());
                return;
            }
        };
        if bytes[..bytes.len().min(8000)].contains(&0) {
            self.problem = Some(crate::i18n::t(
                "Bu bir ikili (binary) dosya; metin olarak gösterilemez.",
                "This is a binary file; it can't be shown as text.",
                "Dies ist eine Binärdatei; sie kann nicht als Text angezeigt werden.",
            )
            .into());
            return;
        }
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        let (text, ok) = match std::str::from_utf8(bytes) {
            Ok(t) => (Cow::Borrowed(t), true),
            Err(_) => (String::from_utf8_lossy(bytes), false),
        };
        self.read_only = !ok;
        self.crlf = text.contains("\r\n");
        self.lines = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect();
        self.problem = None;
        self.disk_mtime = meta.modified().ok();
        self.block_valid = 0;
        self.clamp_cursor();
    }

    /// Bölmeye odaklanınca: dosya diskte değiştiyse (ör. Claude Code düzenlediyse) ve
    /// bizde kaydedilmemiş değişiklik yoksa yeniden yükler.
    pub fn check_disk(&mut self, cx: &mut Context<Self>) {
        let Ok(meta) = std::fs::metadata(&self.path) else { return };
        let mtime = meta.modified().ok();
        if mtime != self.disk_mtime && !self.dirty {
            let (cursor, top) = (self.cursor, self.scroll_top);
            self.load();
            self.cursor = cursor;
            self.anchor = cursor;
            self.scroll_top = top;
            self.clamp_cursor();
            // Eski geri alma adımları artık bu içerikle uyuşmaz.
            self.undo.clear();
            self.redo.clear();
            cx.emit(FileEvent::Changed);
            cx.notify();
        }
    }

    pub fn title(&self) -> SharedString {
        let name = self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if self.dirty { format!("● {name}").into() } else { name.into() }
    }

    pub fn go_to_line(&mut self, line: usize) {
        let l = line.saturating_sub(1).min(self.lines.len() - 1);
        self.cursor = Pos { line: l, col: 0 };
        self.anchor = self.cursor;
        // Satırı ekranın üçte birine getir.
        self.scroll_top = (l as f32 - 8.).max(0.);
        self.reveal = true;
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus.clone()
    }

    fn clamp_cursor(&mut self) {
        let fix = |p: &mut Pos, lines: &Vec<String>| {
            p.line = p.line.min(lines.len() - 1);
            p.col = floor_char(&lines[p.line], p.col.min(lines[p.line].len()));
        };
        fix(&mut self.cursor, &self.lines);
        fix(&mut self.anchor, &self.lines);
    }

    // --- Seçim ve metin ------------------------------------------------------------

    fn selection(&self) -> Option<(Pos, Pos)> {
        (self.cursor != self.anchor).then(|| (self.cursor.min(self.anchor), self.cursor.max(self.anchor)))
    }

    fn text_range(&self, a: Pos, b: Pos) -> String {
        if a.line == b.line {
            return self.lines[a.line][a.col..b.col].to_string();
        }
        let nl = if self.crlf { "\r\n" } else { "\n" };
        let mut s = self.lines[a.line][a.col..].to_string();
        for line in &self.lines[a.line + 1..b.line] {
            s.push_str(nl);
            s.push_str(line);
        }
        s.push_str(nl);
        s.push_str(&self.lines[b.line][..b.col]);
        s
    }

    fn delete_range(&mut self, a: Pos, b: Pos) {
        if a.line == b.line {
            self.lines[a.line].replace_range(a.col..b.col, "");
        } else {
            let tail = self.lines[b.line][b.col..].to_string();
            self.lines[a.line].truncate(a.col);
            self.lines[a.line].push_str(&tail);
            self.lines.drain(a.line + 1..=b.line);
        }
        self.cursor = a;
        self.anchor = a;
    }

    fn insert_at(&mut self, p: Pos, text: &str) -> Pos {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut parts = text.split('\n');
        let first = parts.next().unwrap_or_default();
        let rest: Vec<&str> = parts.collect();
        if rest.is_empty() {
            self.lines[p.line].insert_str(p.col, first);
            return Pos { line: p.line, col: p.col + first.len() };
        }
        let tail = self.lines[p.line].split_off(p.col);
        self.lines[p.line].push_str(first);
        let mut line = p.line;
        for (i, part) in rest.iter().enumerate() {
            line += 1;
            let mut s = part.to_string();
            if i == rest.len() - 1 {
                let col = s.len();
                s.push_str(&tail);
                self.lines.insert(line, s);
                return Pos { line, col };
            }
            self.lines.insert(line, s);
        }
        unreachable!()
    }

    // --- Düzenleme ----------------------------------------------------------------

    /// Her düzenlemeden önce: geri alma noktası (art arda yazma tek adım sayılır).
    fn begin_edit(&mut self, kind: EditKind) -> bool {
        if self.read_only || self.problem.is_some() {
            return false;
        }
        let now = Instant::now();
        let merge = matches!(self.last_edit, Some((k, t)) if k == kind && kind != EditKind::Other && now.duration_since(t).as_millis() < 1200);
        if !merge {
            self.undo.push(Snapshot { lines: self.lines.clone(), cursor: self.cursor, anchor: self.anchor, version: self.version });
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        self.last_edit = Some((kind, now));
        self.redo.clear();
        self.block_valid = self.block_valid.min(self.cursor.line.min(self.anchor.line));
        true
    }

    fn end_edit(&mut self, cx: &mut Context<Self>) {
        self.next_version += 1;
        self.version = self.next_version;
        self.after_change(cx);
    }

    fn after_change(&mut self, cx: &mut Context<Self>) {
        self.goal = None;
        self.reveal = true;
        let dirty = self.version != self.saved_version;
        if dirty != self.dirty {
            self.dirty = dirty;
            cx.emit(FileEvent::Changed);
        }
        cx.notify();
    }

    /// Değişiklikleri bırak (kapatırken "Kaydetme" denince).
    pub fn discard(&mut self) {
        self.dirty = false;
        self.saved_version = self.version;
    }

    fn insert_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let clean: String = text.chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\t').collect();
        if clean.is_empty() || !self.begin_edit(if clean.contains('\n') { EditKind::Other } else { EditKind::Insert }) {
            return;
        }
        if let Some((a, b)) = self.selection() {
            self.delete_range(a, b);
        }
        let end = self.insert_at(self.cursor, &clean);
        self.cursor = end;
        self.anchor = end;
        self.end_edit(cx);
    }

    fn newline(&mut self, cx: &mut Context<Self>) {
        let line = &self.lines[self.cursor.line];
        let indent: String = line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
        let opens = line[..self.cursor.col].trim_end().ends_with(['{', '[', '(', ':']);
        let unit = if indent.contains('\t') { "\t".to_string() } else { " ".repeat(TAB_WIDTH) };
        let extra = if opens { unit } else { String::new() };
        self.insert_text(&format!("\n{indent}{extra}"), cx);
    }

    fn backspace(&mut self, word: bool, cx: &mut Context<Self>) {
        if !self.begin_edit(EditKind::Delete) {
            return;
        }
        if let Some((a, b)) = self.selection() {
            self.delete_range(a, b);
        } else if self.cursor.col > 0 {
            let line = &self.lines[self.cursor.line];
            let start = if word {
                self.word_left(self.cursor).col
            } else {
                // Girinti içindeysek bir girinti birimi sil.
                let before = &line[..self.cursor.col];
                if !before.is_empty() && before.chars().all(|c| c == ' ') && before.len().is_multiple_of(TAB_WIDTH) {
                    self.cursor.col - TAB_WIDTH
                } else {
                    floor_char(line, self.cursor.col - 1)
                }
            };
            let to = self.cursor;
            self.delete_range(Pos { line: to.line, col: start }, to);
        } else if self.cursor.line > 0 {
            let prev = self.cursor.line - 1;
            let p = Pos { line: prev, col: self.lines[prev].len() };
            self.delete_range(p, self.cursor);
        }
        self.end_edit(cx);
    }

    fn delete_forward(&mut self, word: bool, cx: &mut Context<Self>) {
        if !self.begin_edit(EditKind::Delete) {
            return;
        }
        if let Some((a, b)) = self.selection() {
            self.delete_range(a, b);
        } else {
            let end = if word { self.word_right(self.cursor) } else { self.next_pos(self.cursor) };
            self.delete_range(self.cursor, end);
        }
        self.end_edit(cx);
    }

    /// Tab: seçim birden fazla satırdaysa girintiler, değilse girinti ekler. Shift+Tab geri alır.
    fn indent(&mut self, outdent: bool, cx: &mut Context<Self>) {
        let multi = self.selection().is_some_and(|(a, b)| a.line != b.line);
        if !outdent && !multi {
            let use_tabs = self.lines.iter().take(200).filter(|l| l.starts_with('\t')).count()
                > self.lines.iter().take(200).filter(|l| l.starts_with("  ")).count();
            if use_tabs {
                self.insert_text("\t", cx);
            } else {
                let col = char_col(&expand(&self.lines[self.cursor.line]), to_disp(&self.lines[self.cursor.line], self.cursor.col));
                self.insert_text(&" ".repeat(TAB_WIDTH - col % TAB_WIDTH), cx);
            }
            return;
        }
        if !self.begin_edit(EditKind::Other) {
            return;
        }
        let (a, b) = self.selection().unwrap_or((self.cursor, self.cursor));
        let last = if b.col == 0 && b.line > a.line { b.line - 1 } else { b.line };
        for l in a.line..=last {
            let line = &mut self.lines[l];
            if outdent {
                let n = if line.starts_with('\t') { 1 } else { line.chars().take(TAB_WIDTH).take_while(|c| *c == ' ').count() };
                line.replace_range(..n, "");
                for p in [&mut self.cursor, &mut self.anchor] {
                    if p.line == l {
                        p.col = p.col.saturating_sub(n);
                    }
                }
            } else if !line.is_empty() {
                line.insert_str(0, "    ");
                for p in [&mut self.cursor, &mut self.anchor] {
                    if p.line == l {
                        p.col += TAB_WIDTH;
                    }
                }
            }
        }
        self.end_edit(cx);
    }

    /// Ctrl+/: satır yorumu ekler/kaldırır.
    fn toggle_comment(&mut self, cx: &mut Context<Self>) {
        let Some(token) = self.lang.as_ref().and_then(|l| l.line_comment.first().copied()) else { return };
        if !self.begin_edit(EditKind::Other) {
            return;
        }
        let (a, b) = self.selection().unwrap_or((self.cursor, self.cursor));
        let last = if b.col == 0 && b.line > a.line { b.line - 1 } else { b.line };
        let all_commented =
            (a.line..=last).filter(|l| !self.lines[*l].trim().is_empty()).all(|l| self.lines[l].trim_start().starts_with(token));
        let indent = (a.line..=last)
            .filter(|l| !self.lines[*l].trim().is_empty())
            .map(|l| self.lines[l].len() - self.lines[l].trim_start().len())
            .min()
            .unwrap_or(0);
        for l in a.line..=last {
            let line = &mut self.lines[l];
            if line.trim().is_empty() {
                continue;
            }
            let (at, delta): (usize, isize) = if all_commented {
                let at = line.len() - line.trim_start().len();
                let n = if line[at + token.len()..].starts_with(' ') { token.len() + 1 } else { token.len() };
                line.replace_range(at..at + n, "");
                (at, -(n as isize))
            } else {
                line.insert_str(indent, &format!("{token} "));
                (indent, token.len() as isize + 1)
            };
            for p in [&mut self.cursor, &mut self.anchor] {
                if p.line == l && p.col >= at {
                    p.col = (p.col as isize + delta).max(at as isize) as usize;
                }
            }
        }
        self.end_edit(cx);
    }

    /// Alt+↑/↓: satırı (ya da seçili satırları) taşır.
    fn move_lines(&mut self, down: bool, cx: &mut Context<Self>) {
        let (a, b) = self.selection().unwrap_or((self.cursor, self.cursor));
        let last = if b.col == 0 && b.line > a.line { b.line - 1 } else { b.line };
        if (down && last + 1 >= self.lines.len()) || (!down && a.line == 0) || !self.begin_edit(EditKind::Other) {
            return;
        }
        if down {
            let l = self.lines.remove(last + 1);
            self.lines.insert(a.line, l);
        } else {
            let l = self.lines.remove(a.line - 1);
            self.lines.insert(last, l);
        }
        self.block_valid = self.block_valid.min(a.line.saturating_sub(1));
        for p in [&mut self.cursor, &mut self.anchor] {
            p.line = if down { p.line + 1 } else { p.line - 1 };
        }
        self.end_edit(cx);
    }

    fn undo_redo(&mut self, redo: bool, cx: &mut Context<Self>) {
        let (from, to) = if redo { (&mut self.redo, &mut self.undo) } else { (&mut self.undo, &mut self.redo) };
        let Some(snap) = from.pop() else { return };
        to.push(Snapshot {
            lines: std::mem::replace(&mut self.lines, snap.lines),
            cursor: self.cursor,
            anchor: self.anchor,
            version: self.version,
        });
        self.cursor = snap.cursor;
        self.anchor = snap.anchor;
        self.version = snap.version;
        self.last_edit = None;
        self.block_valid = 0;
        self.clamp_cursor();
        self.after_change(cx);
    }

    pub fn save(&mut self, cx: &mut Context<Self>) -> bool {
        if self.read_only || self.problem.is_some() {
            return false;
        }
        let text = self.lines.join(if self.crlf { "\r\n" } else { "\n" });
        match std::fs::write(&self.path, text) {
            Ok(()) => {
                self.dirty = false;
                self.saved_version = self.version;
                self.last_edit = None;
                self.disk_mtime = std::fs::metadata(&self.path).ok().and_then(|m| m.modified().ok());
                cx.emit(FileEvent::Changed);
                cx.notify();
                true
            }
            Err(e) => {
                self.problem = Some(format!("{}: {e}", crate::i18n::t("Kaydedilemedi", "Couldn't save", "Speichern fehlgeschlagen")).into());
                cx.notify();
                false
            }
        }
    }

    fn copy(&mut self, cut: bool, cx: &mut Context<Self>) {
        // Seçim yoksa bütün satır (VS Code gibi).
        let (a, b, whole_line) = match self.selection() {
            Some((a, b)) => (a, b, false),
            None => {
                let l = self.cursor.line;
                let b = if l + 1 < self.lines.len() { Pos { line: l + 1, col: 0 } } else { Pos { line: l, col: self.lines[l].len() } };
                (Pos { line: l, col: 0 }, b, true)
            }
        };
        let mut text = self.text_range(a, b);
        if whole_line && !text.ends_with('\n') {
            text.push('\n');
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        if cut && self.begin_edit(EditKind::Other) {
            self.delete_range(a, b);
            self.end_edit(cx);
        }
    }

    // --- Hareket ----------------------------------------------------------------------

    fn next_pos(&self, p: Pos) -> Pos {
        let line = &self.lines[p.line];
        match line[p.col..].chars().next() {
            Some(c) => Pos { line: p.line, col: p.col + c.len_utf8() },
            None if p.line + 1 < self.lines.len() => Pos { line: p.line + 1, col: 0 },
            None => p,
        }
    }

    fn prev_pos(&self, p: Pos) -> Pos {
        if p.col > 0 {
            Pos { line: p.line, col: floor_char(&self.lines[p.line], p.col - 1) }
        } else if p.line > 0 {
            Pos { line: p.line - 1, col: self.lines[p.line - 1].len() }
        } else {
            p
        }
    }

    fn word_right(&self, p: Pos) -> Pos {
        let line = &self.lines[p.line];
        if p.col >= line.len() {
            return self.next_pos(p);
        }
        let rest = &line[p.col..];
        let mut it = rest.char_indices().peekable();
        // Boşlukları geç, sonra aynı türden karakterleri geç.
        while let Some((_, c)) = it.peek() {
            if !c.is_whitespace() {
                break;
            }
            it.next();
        }
        let word = it.peek().is_some_and(|(_, c)| is_word(*c));
        while let Some((_, c)) = it.peek() {
            if c.is_whitespace() || is_word(*c) != word {
                break;
            }
            it.next();
        }
        Pos { line: p.line, col: p.col + it.peek().map_or(rest.len(), |(i, _)| *i) }
    }

    fn word_left(&self, p: Pos) -> Pos {
        if p.col == 0 {
            return self.prev_pos(p);
        }
        let before = &self.lines[p.line][..p.col];
        let mut it = before.char_indices().rev().peekable();
        while let Some((_, c)) = it.peek() {
            if !c.is_whitespace() {
                break;
            }
            it.next();
        }
        let word = it.peek().is_some_and(|(_, c)| is_word(*c));
        let mut col = it.peek().map_or(0, |(i, _)| *i);
        while let Some((i, c)) = it.peek() {
            if c.is_whitespace() || is_word(*c) != word {
                break;
            }
            col = *i;
            it.next();
        }
        Pos { line: p.line, col }
    }

    fn word_at(&self, p: Pos) -> (Pos, Pos) {
        let line = &self.lines[p.line];
        let start = line[..p.col].char_indices().rev().take_while(|(_, c)| is_word(*c)).last().map_or(p.col, |(i, _)| i);
        let end = line[p.col..].char_indices().find(|(_, c)| !is_word(*c)).map_or(line.len(), |(i, _)| p.col + i);
        (Pos { line: p.line, col: start }, Pos { line: p.line, col: end })
    }

    fn vertical(&mut self, delta: isize) -> Pos {
        let line = &self.lines[self.cursor.line];
        let display = expand(line);
        let goal = *self.goal.get_or_insert_with(|| char_col(&display, to_disp(line, self.cursor.col)));
        let target = (self.cursor.line as isize + delta).clamp(0, self.lines.len() as isize - 1) as usize;
        if target == self.cursor.line {
            return if delta < 0 { Pos { line: 0, col: 0 } } else { Pos { line: target, col: self.lines[target].len() } };
        }
        let tl = &self.lines[target];
        let td = expand(tl);
        Pos { line: target, col: to_src(tl, byte_at_char_col(&td, goal)) }
    }

    fn page_lines(&self) -> isize {
        self.layout.map_or(20, |l| ((l.size.height / l.line_h) as isize - 2).max(1))
    }

    fn move_to(&mut self, p: Pos, extend: bool, keep_goal: bool, cx: &mut Context<Self>) {
        self.cursor = p;
        if !extend {
            self.anchor = p;
        }
        if !keep_goal {
            self.goal = None;
        }
        self.reveal = true;
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = &k.modifiers;
        let key = k.key.to_lowercase();
        let ctrl = m.control && !m.alt;
        let shift = m.shift;
        let sel = self.selection();

        let handled = match key.as_str() {
            "left" if m.alt => false,
            "left" => {
                let p = match (sel, shift, ctrl) {
                    (Some((a, _)), false, false) => a,
                    (_, _, true) => self.word_left(self.cursor),
                    _ => self.prev_pos(self.cursor),
                };
                self.move_to(p, shift, false, cx);
                true
            }
            "right" if m.alt => false,
            "right" => {
                let p = match (sel, shift, ctrl) {
                    (Some((_, b)), false, false) => b,
                    (_, _, true) => self.word_right(self.cursor),
                    _ => self.next_pos(self.cursor),
                };
                self.move_to(p, shift, false, cx);
                true
            }
            "up" | "down" if m.alt && !m.control => {
                self.move_lines(key == "down", cx);
                true
            }
            "up" | "down" if ctrl => {
                self.scroll_top = (self.scroll_top + if key == "up" { -1. } else { 1. }).max(0.);
                cx.notify();
                true
            }
            "up" | "down" => {
                let p = self.vertical(if key == "up" { -1 } else { 1 });
                self.move_to(p, shift, true, cx);
                true
            }
            "pageup" | "pagedown" => {
                let n = self.page_lines();
                let p = self.vertical(if key == "pageup" { -n } else { n });
                self.scroll_top = (self.scroll_top + if key == "pageup" { -n as f32 } else { n as f32 }).max(0.);
                self.move_to(p, shift, true, cx);
                true
            }
            "home" if ctrl => {
                self.move_to(Pos::default(), shift, false, cx);
                true
            }
            "end" if ctrl => {
                let l = self.lines.len() - 1;
                self.move_to(Pos { line: l, col: self.lines[l].len() }, shift, false, cx);
                true
            }
            "home" => {
                // Önce ilk yazılı karaktere, tekrar basınca satır başına.
                let line = &self.lines[self.cursor.line];
                let first = line.len() - line.trim_start().len();
                let col = if self.cursor.col == first { 0 } else { first };
                self.move_to(Pos { line: self.cursor.line, col }, shift, false, cx);
                true
            }
            "end" => {
                let col = self.lines[self.cursor.line].len();
                self.move_to(Pos { line: self.cursor.line, col }, shift, false, cx);
                true
            }
            "escape" if sel.is_some() => {
                self.anchor = self.cursor;
                cx.notify();
                true
            }
            "enter" if !m.control && !m.alt => {
                self.newline(cx);
                true
            }
            "backspace" => {
                self.backspace(m.control, cx);
                true
            }
            "delete" => {
                self.delete_forward(m.control, cx);
                true
            }
            "tab" if !m.control && !m.alt => {
                self.indent(shift, cx);
                true
            }
            "a" if ctrl && !shift => {
                let l = self.lines.len() - 1;
                self.anchor = Pos::default();
                self.cursor = Pos { line: l, col: self.lines[l].len() };
                cx.notify();
                true
            }
            "c" if ctrl && !shift => {
                self.copy(false, cx);
                true
            }
            "x" if ctrl && !shift => {
                self.copy(true, cx);
                true
            }
            "v" if ctrl => {
                if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.last_edit = None;
                    self.insert_text(&t, cx);
                    self.last_edit = None;
                }
                true
            }
            "z" if ctrl => {
                self.undo_redo(shift, cx);
                true
            }
            "y" if ctrl && !shift => {
                self.undo_redo(true, cx);
                true
            }
            "s" if ctrl && !shift => {
                self.save(cx);
                true
            }
            "f" if ctrl && !shift => {
                self.open_find(window, cx);
                true
            }
            "f3" => {
                if self.find.is_some() {
                    self.jump_match(if shift { -1 } else { 1 }, false, cx);
                }
                true
            }
            "/" if ctrl => {
                self.toggle_comment(cx);
                true
            }
            "d" if ctrl && !shift => {
                // Ctrl+D: satırı çoğalt.
                if self.begin_edit(EditKind::Other) {
                    let l = self.cursor.line;
                    let copy = self.lines[l].clone();
                    self.lines.insert(l + 1, copy);
                    self.cursor.line += 1;
                    self.anchor.line += 1;
                    self.end_edit(cx);
                }
                true
            }
            _ => false,
        };
        if handled {
            cx.stop_propagation();
        }
    }

    // --- Arama ------------------------------------------------------------------------

    fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Tek satırlık seçim varsa onunla başla.
        let initial = self.selection().filter(|(a, b)| a.line == b.line).map(|(a, b)| self.text_range(a, b)).unwrap_or_default();
        if let Some(find) = &self.find {
            let input = find.input.clone();
            if !initial.is_empty() {
                input.update(cx, |i, cx| i.set_text(&initial, cx));
            }
            window.focus(&input.focus_handle(cx));
            return;
        }
        let input = cx.new(|cx| TextInput::new(&initial, crate::i18n::t("Dosyada ara…", "Find in file…", "In Datei suchen…"), cx));
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Changed => {
                this.search(cx);
                this.jump_match(0, true, cx);
            }
            InputEvent::Submit | InputEvent::Move(1) => this.jump_match(1, false, cx),
            InputEvent::Move(_) => this.jump_match(-1, false, cx),
            InputEvent::Cancel => {
                this.find = None;
                window.focus(&this.focus);
                cx.notify();
            }
        });
        window.focus(&input.focus_handle(cx));
        self.find = Some(Find { input, matches: Vec::new(), current: None, _sub: sub });
        self.search(cx);
        cx.notify();
    }

    /// Eşleşmeleri baştan hesaplar. Küçük harfle yazılırsa büyük/küçük harf ayırmaz.
    fn search(&mut self, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        let query = find.input.read(cx).text().to_string();
        find.matches.clear();
        find.current = None;
        if query.is_empty() {
            cx.notify();
            return;
        }
        let fold = !query.chars().any(char::is_uppercase);
        for (l, line) in self.lines.iter().enumerate() {
            let lower;
            let hay: &str = if fold {
                lower = line.to_lowercase();
                // Küçültme uzunluğu değiştirdiyse (ör. İ) bayt konumları kayar; o satırda tam eşleşme ara.
                if lower.len() == line.len() { &lower } else { line }
            } else {
                line
            };
            let mut from = 0;
            while let Some(i) = hay[from..].find(&query) {
                let start = from + i;
                find.matches.push((l, start..start + query.len()));
                from = start + query.len().max(1);
                if find.matches.len() >= 100_000 {
                    return;
                }
            }
        }
        cx.notify();
    }

    /// `delta` 0 ise imlecin olduğu yerden sonraki ilk eşleşmeye gider.
    fn jump_match(&mut self, delta: isize, from_cursor: bool, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else { return };
        if find.matches.is_empty() {
            return;
        }
        let n = find.matches.len() as isize;
        let next = match (find.current, from_cursor) {
            (Some(c), false) => (c as isize + delta).rem_euclid(n) as usize,
            _ => {
                let at = self.anchor.min(self.cursor);
                find.matches.iter().position(|(l, r)| (*l, r.start) >= (at.line, at.col)).unwrap_or(0)
            }
        };
        find.current = Some(next);
        let (l, r) = find.matches[next].clone();
        self.anchor = Pos { line: l, col: r.start };
        self.cursor = Pos { line: l, col: r.end };
        self.goal = None;
        self.reveal = true;
        cx.notify();
    }

    // --- Fare ----------------------------------------------------------------------

    fn hit(&self, pos: Point<Pixels>) -> Pos {
        let Some(l) = self.layout else { return self.cursor };
        let y = (pos.y - l.origin.y - px(PAD_TOP)) / l.line_h + self.scroll_top.fract();
        let line = (self.scroll_top.floor() as isize + y.floor() as isize).clamp(0, self.lines.len() as isize - 1) as usize;
        let x = pos.x - l.origin.x - l.gutter_w + self.scroll_left;
        let text = &self.lines[line];
        let disp = match self.visible.iter().find(|(n, _)| *n == line) {
            Some((_, shaped)) => shaped.closest_index_for_x(x.max(px(0.))),
            None => byte_at_char_col(&expand(text), (x / l.cell_w).max(0.).round() as usize),
        };
        Pos { line, col: to_src(text, disp) }
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        let p = self.hit(ev.position);
        match ev.click_count {
            2 => {
                let (a, b) = self.word_at(p);
                self.anchor = a;
                self.cursor = b;
            }
            3.. => {
                self.anchor = Pos { line: p.line, col: 0 };
                self.cursor = if p.line + 1 < self.lines.len() {
                    Pos { line: p.line + 1, col: 0 }
                } else {
                    Pos { line: p.line, col: self.lines[p.line].len() }
                };
            }
            _ => {
                self.cursor = p;
                if !ev.modifiers.shift {
                    self.anchor = p;
                }
                self.selecting = true;
            }
        }
        self.goal = None;
        cx.notify();
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting && ev.pressed_button == Some(MouseButton::Left) {
            self.cursor = self.hit(ev.position);
            self.reveal = true;
            cx.notify();
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn on_scroll(&mut self, ev: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(l) = self.layout else { return };
        let delta = ev.delta.pixel_delta(l.line_h);
        if ev.modifiers.control {
            return; // Ctrl+tekerlek: bütün arayüz yakınlaşır (çalışma alanı yakalar).
        }
        let (dx, dy) = if ev.modifiers.shift { (delta.y, px(0.)) } else { (delta.x, delta.y) };
        let max_top = (self.lines.len() as f32 - 3.).max(0.);
        self.scroll_top = (self.scroll_top - dy / l.line_h).clamp(0., max_top);
        self.scroll_left = (self.scroll_left - dx).max(px(0.));
        cx.notify();
    }

    // --- Çizim ------------------------------------------------------------------------

    fn ensure_blocks(&mut self, upto: usize) {
        let Some(lang) = &self.lang else { return };
        if lang.block.is_none() {
            return;
        }
        self.block_state.resize(self.lines.len() + 1, false);
        let upto = upto.min(self.lines.len());
        if self.block_valid >= upto {
            return;
        }
        let mut state = if self.block_valid == 0 { false } else { self.block_state[self.block_valid] };
        for l in self.block_valid..upto {
            self.block_state[l] = state;
            state = syntax::highlight(&self.lines[l], lang, state).1;
        }
        self.block_state[upto] = state;
        self.block_valid = upto;
    }

    fn prepaint(&mut self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> Frame {
        let settings = cx.global::<Settings>().clone();
        let theme = &settings.theme;
        let ts = window.text_system().clone();
        let font_size = px(settings.effective_font_size());
        let base = settings.mono_font();
        let font_id = ts.resolve_font(&base);
        let cell_w = ts.advance(font_id, font_size, 'm').map(|s| s.width).unwrap_or(px(8.));
        let line_h = (font_size * settings.line_height.max(1.3)).round();
        let digits = self.lines.len().max(99).to_string().len();
        let gutter_w = cell_w * (digits as f32 + 3.);
        let layout = Layout { origin: bounds.origin, size: bounds.size, line_h, cell_w, gutter_w };
        self.layout = Some(layout);

        let rows = ((bounds.size.height - px(PAD_TOP)) / line_h).ceil() as usize + 1;
        // İmleci görünür kıl (dikey).
        if self.reveal {
            let c = self.cursor.line as f32;
            let fit = ((bounds.size.height - px(PAD_TOP)) / line_h).floor().max(1.) - 1.;
            if c < self.scroll_top {
                self.scroll_top = c;
            } else if c > self.scroll_top + fit {
                self.scroll_top = c - fit;
            }
        }
        self.scroll_top = self.scroll_top.clamp(0., (self.lines.len() as f32 - 1.).max(0.));
        let first = self.scroll_top.floor() as usize;
        let last = (first + rows).min(self.lines.len());
        self.ensure_blocks(last);

        let color = |k: Kind| -> Hsla {
            match k {
                Kind::Comment => theme.ui_muted,
                Kind::String => crate::theme::hsla(theme.ansi[2]),
                Kind::Number => crate::theme::hsla(theme.ansi[3]),
                Kind::Keyword => crate::theme::hsla(theme.ansi[5]),
                Kind::Type => crate::theme::hsla(theme.ansi[6]),
                Kind::Function => crate::theme::hsla(theme.ansi[12]),
                Kind::Heading => theme.ui_accent,
            }
        };
        let fg = crate::theme::hsla(theme.foreground);
        let run = |len: usize, c: Hsla, bold: bool| {
            let mut f = base.clone();
            if bold {
                f.weight = FontWeight::BOLD;
            }
            TextRun { len, font: f, color: c, background_color: None, underline: None, strikethrough: None }
        };

        // Yatay kaydırma: imleci görünür kıl (satırlar çizilmeden önce, hepsi aynı kaysın).
        if self.reveal {
            let src = &self.lines[self.cursor.line];
            let display = expand(src);
            let r = run(display.len(), fg, false);
            let shaped = ts.shape_line(SharedString::from(display.to_string()), font_size, &[r], None);
            let x = shaped.x_for_index(to_disp(src, self.cursor.col));
            let view_w = bounds.size.width - gutter_w - cell_w * 2.;
            if x < self.scroll_left {
                self.scroll_left = (x - cell_w * 4.).max(px(0.));
            } else if x > self.scroll_left + view_w {
                self.scroll_left = x - view_w + cell_w * 4.;
            }
        }
        let y0 = bounds.origin.y + px(PAD_TOP) - line_h * self.scroll_top.fract();
        let text_x = bounds.origin.x + gutter_w;
        let sel = self.selection();
        let mut lines = Vec::new();
        let mut numbers = Vec::new();
        let mut rects = Vec::new();
        let mut cursor = None;
        self.visible.clear();

        for (row, l) in (first..last).enumerate() {
            let y = y0 + line_h * row as f32;
            let src = &self.lines[l];
            let display = expand(src);
            let mut runs = Vec::new();
            match &self.lang {
                Some(lang) => {
                    let state = lang.block.is_some() && self.block_state.get(l).copied().unwrap_or(false);
                    let (spans, _) = syntax::highlight(&display, lang, state);
                    let mut at = 0;
                    for (r, k) in spans {
                        let r: Range<usize> = r.start.max(at)..r.end;
                        if r.start > at {
                            runs.push(run(r.start - at, fg, false));
                        }
                        if r.end > r.start {
                            runs.push(run(r.end - r.start, color(k), k == Kind::Heading));
                            at = r.end;
                        }
                    }
                    if at < display.len() {
                        runs.push(run(display.len() - at, fg, false));
                    }
                }
                None => runs.push(run(display.len(), fg, false)),
            }
            let shaped = ts.shape_line(SharedString::from(display.to_string()), font_size, &runs, None);

            // Seçim
            if let Some((a, b)) = sel
                && l >= a.line
                && l <= b.line
            {
                let start = if l == a.line { shaped.x_for_index(to_disp(src, a.col)) } else { px(0.) };
                let mut end = if l == b.line { shaped.x_for_index(to_disp(src, b.col)) } else { shaped.width };
                if l != b.line {
                    end += cell_w * 0.6;
                }
                if end > start {
                    rects.push((
                        Bounds::new(point(text_x + start - self.scroll_left, y), size(end - start, line_h)),
                        theme.selection,
                    ));
                }
            }
            // Arama eşleşmeleri
            if let Some(find) = &self.find {
                let first = find.matches.partition_point(|(ml, _)| *ml < l);
                for (k, (ml, r)) in find.matches.iter().enumerate().skip(first) {
                    if *ml != l {
                        break;
                    }
                    let x0 = shaped.x_for_index(to_disp(src, r.start));
                    let x1 = shaped.x_for_index(to_disp(src, r.end));
                    let strong = find.current == Some(k);
                    let c = crate::theme::hsla(theme.ansi[3]).opacity(if strong { 0.55 } else { 0.22 });
                    rects.push((Bounds::new(point(text_x + x0 - self.scroll_left, y), size((x1 - x0).max(px(2.)), line_h)), c));
                }
            }
            // İmleç ve etkin satır
            let is_cursor_line = l == self.cursor.line;
            if is_cursor_line {
                if sel.is_none() {
                    rects.insert(0, (Bounds::new(point(bounds.origin.x, y), size(bounds.size.width, line_h)), gpui::white().opacity(0.035)));
                }
                let x = shaped.x_for_index(to_disp(src, self.cursor.col));
                cursor = Some(Bounds::new(point(text_x + x - self.scroll_left, y + px(2.)), size(px(2.), line_h - px(4.))));
            }
            let num = (l + 1).to_string();
            let num_color = if is_cursor_line { theme.ui_text } else { theme.ui_muted.opacity(0.6) };
            let num_shaped = ts.shape_line(num.clone().into(), font_size * 0.9, &[run(num.len(), num_color, false)], None);
            let nx = bounds.origin.x + gutter_w - cell_w * 1.5 - num_shaped.width;
            numbers.push((point(nx, y), num_shaped));
            lines.push((point(text_x - self.scroll_left, y), shaped.clone()));
            self.visible.push((l, shaped));
        }
        self.reveal = false;

        Frame {
            background: theme.ui_bg,
            gutter: Bounds::new(bounds.origin, size(gutter_w - cell_w * 0.5, bounds.size.height)),
            text_area: Bounds::new(point(text_x, bounds.origin.y), size(bounds.size.width - gutter_w, bounds.size.height)),
            rects,
            lines,
            numbers,
            cursor: if self.focus.is_focused(window) { cursor } else { None },
            cursor_color: crate::theme::hsla(theme.cursor),
            line_h,
            border: theme.ui_border,
        }
    }

    fn status(&self) -> String {
        let line = &self.lines[self.cursor.line];
        let col = char_col(&expand(line), to_disp(line, self.cursor.col)) + 1;
        let sel = self.selection().map(|(a, b)| format!(" ({} {})", self.text_range(a, b).chars().count(), crate::i18n::t("seçili", "selected", "ausgewählt"))).unwrap_or_default();
        format!("{} {}, {} {col}{sel}", crate::i18n::t("Satır", "Ln", "Zeile"), self.cursor.line + 1, crate::i18n::t("Sütun", "Col", "Spalte"))
    }
}

pub struct Frame {
    background: Hsla,
    gutter: Bounds<Pixels>,
    text_area: Bounds<Pixels>,
    rects: Vec<(Bounds<Pixels>, Hsla)>,
    lines: Vec<(Point<Pixels>, ShapedLine)>,
    numbers: Vec<(Point<Pixels>, ShapedLine)>,
    cursor: Option<Bounds<Pixels>>,
    cursor_color: Hsla,
    line_h: Pixels,
    border: Hsla,
}

impl Focusable for FileView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for FileView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<Settings>().clone();
        let t = settings.theme.clone();
        let view = cx.entity();
        let paint_view = view.clone();
        let focus = self.focus.clone();

        let header = div()
            .flex_none()
            .h(px(30.))
            .px(px(14.))
            .flex()
            .items_center()
            .gap(px(10.))
            .bg(t.ui_titlebar)
            .border_b_1()
            .border_color(t.ui_border)
            .text_size(px(12.))
            .text_color(t.ui_muted)
            .child(crate::icons::element(0xE8A5, 11.).text_color(t.ui_accent))
            .child(div().flex_1().min_w_0().truncate().child(self.path.to_string_lossy().into_owned()))
            .when(self.read_only, |d| d.child(div().flex_none().text_color(gpui::rgb(0xf59e0b)).child(crate::i18n::t("salt okunur", "read-only", "schreibgeschützt"))))
            .when(self.dirty, |d| d.child(div().flex_none().text_color(t.ui_accent).child(crate::i18n::t("kaydedilmedi · Ctrl+S", "unsaved · Ctrl+S", "nicht gespeichert · Strg+S"))))
            .child(div().flex_none().child(self.status()))
            .child(div().flex_none().child(if self.crlf { "CRLF" } else { "LF" }))
            .child(
                div()
                    .id("file-close")
                    .flex_none()
                    .size(px(20.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.ui_hover).text_color(t.ui_text))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(FileEvent::Close)))
                    .child(crate::icons::element(0xE711, 10.)),
            );

        let body = if let Some(problem) = &self.problem {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .text_color(t.ui_muted)
                .child(problem.clone())
                .into_any_element()
        } else {
            div()
                .id("file-body")
                .flex_1()
                .min_h_0()
                .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
                .on_mouse_move(cx.listener(Self::on_mouse_move))
                .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
                .on_scroll_wheel(cx.listener(Self::on_scroll))
                .child(
                    canvas(
                        move |bounds, window, cx| view.update(cx, |v, cx| v.prepaint(bounds, window, cx)),
                        move |bounds, frame, window, cx| {
                            if frame.background.a >= 1. {
                                window.paint_quad(fill(bounds, frame.background));
                            }
                            window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                                for (b, c) in &frame.rects {
                                    window.paint_quad(fill(*b, *c));
                                }
                                window.with_content_mask(Some(gpui::ContentMask { bounds: frame.text_area }), |window| {
                                    for (origin, line) in &frame.lines {
                                        let _ = line.paint(*origin, frame.line_h, window, cx);
                                    }
                                    if let Some(c) = frame.cursor {
                                        window.paint_quad(fill(c, frame.cursor_color));
                                    }
                                });
                                if frame.background.a >= 1. {
                                    window.paint_quad(fill(frame.gutter, frame.background));
                                }
                                window.paint_quad(fill(
                                    Bounds::new(point(frame.gutter.right(), frame.gutter.top()), size(px(1.), frame.gutter.size.height)),
                                    frame.border,
                                ));
                                for (origin, line) in &frame.numbers {
                                    let _ = line.paint(*origin, frame.line_h, window, cx);
                                }
                            });
                            window.handle_input(&focus, ElementInputHandler::new(bounds, paint_view.clone()), cx);
                        },
                    )
                    .size_full(),
                )
                .into_any_element()
        };

        div()
            .id("file-view")
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .font_family(settings.font_family.clone())
            .on_key_down(cx.listener(Self::on_key_down))
            .child(header.font_family(crate::icons::UI_FONT))
            .children(self.find.as_ref().map(|find| {
                let count = match (find.current, find.matches.len()) {
                    (_, 0) if find.input.read(cx).text().is_empty() => String::new(),
                    (_, 0) => crate::i18n::t("sonuç yok", "no results", "keine Treffer").to_string(),
                    (Some(c), n) => format!("{}/{n}", c + 1),
                    (None, n) => format!("{n} {}", crate::i18n::t("sonuç", "results", "Treffer")),
                };
                div()
                    .flex_none()
                    .h(px(34.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .bg(t.ui_titlebar)
                    .border_b_1()
                    .border_color(t.ui_border)
                    .font_family(crate::icons::UI_FONT)
                    .text_size(px(12.5))
                    .child(crate::icons::element(0xE721, 11.).text_color(t.ui_accent))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(24.))
                            .px(px(8.))
                            .rounded(px(5.))
                            .flex()
                            .items_center()
                            .bg(t.ui_bg)
                            .border_1()
                            .border_color(t.ui_accent.opacity(0.5))
                            .text_color(t.ui_text)
                            .child(find.input.clone()),
                    )
                    .child(div().flex_none().text_color(t.ui_muted).child(count))
                    .child(div().flex_none().text_size(px(11.)).text_color(t.ui_muted).child(crate::i18n::t("Enter/F3 sonraki · ↑↓ · Esc", "Enter/F3 next · ↑↓ · Esc", "Enter/F3 weiter · ↑↓ · Esc")))
            }))
            .child(body)
    }
}

impl EntityInputHandler for FileView {
    fn text_for_range(&mut self, _: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        None
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: 0..0, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        // Enter ve Tab tuş olarak işlenir; metin yolundan gelen kontrol karakterlerini at.
        let clean: String = text.chars().filter(|c| !c.is_control()).collect();
        if !clean.is_empty() {
            self.insert_text(&clean, cx);
        }
    }

    fn replace_and_mark_text_in_range(&mut self, _: Option<Range<usize>>, _: &str, _: Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) {}

    fn bounds_for_range(&mut self, _: Range<usize>, b: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        Some(b)
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_map_both_ways() {
        let line = "a\tb";
        assert_eq!(expand(line), "a   b");
        assert_eq!(to_disp(line, 2), 4);
        assert_eq!(to_src(line, 4), 2);
        assert_eq!(to_src(line, 1), 1);
    }
}
