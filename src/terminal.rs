//! Tek bir terminal: ConPTY üzerinden kabuk, `alacritty_terminal` ile ekran durumu,
//! GPUI ile çizim ve girdi.
//!
//! Kaynak kuralı: hiçbir şey belli aralıklarla çalışmaz. Ekran yalnızca PTY'den
//! çıktı geldiğinde ya da kullanıcı bir şey yaptığında yeniden çizilir.

use std::{borrow::Cow, collections::HashMap, ops::Range, path::PathBuf, sync::Arc};

use alacritty_terminal::{
    event::{Event, EventListener, WindowSize},
    event_loop::{EventLoop, EventLoopSender, Msg},
    grid::{Dimensions, Scroll},
    index::{Boundary, Column, Direction, Line, Point as GridPoint, Side},
    selection::{Selection, SelectionType},
    sync::FairMutex,
    term::{
        Config, Term, TermMode,
        cell::Flags,
        search::{Match, RegexIter, RegexSearch},
    },
    tty,
    vte::ansi::{CursorShape, Rgb},
};
use futures::{StreamExt, channel::mpsc};
use gpui::{
    App, Bounds, ClipboardItem, EventEmitter, Context, CursorStyle, ElementInputHandler, EntityInputHandler,
    FocusHandle, Focusable, Font, FontStyle, FontWeight, Hsla, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, ScrollWheelEvent,
    ShapedLine, SharedString, StrikethroughStyle, Subscription, Task, TextRun, UTF16Selection,
    UnderlineStyle, Window, canvas, div, fill, outline, point, prelude::*, px, size,
};

use crate::{
    input::{InputEvent, TextInput},
    keys,
    settings::Settings,
    shell::{self, ShellEvent, TapPty},
};

const PADDING: f32 = 14.0;

/// PTY iş parçacığından gelen olayları arayüze taşır.
#[derive(Clone)]
pub struct Listener(mpsc::UnboundedSender<Event>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let _ = self.0.unbounded_send(event);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct TermSize {
    cols: usize,
    lines: usize,
}

impl Dimensions for TermSize {
    fn total_lines(&self) -> usize {
        self.lines
    }
    fn screen_lines(&self) -> usize {
        self.lines
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

#[derive(Clone, Copy)]
struct Layout {
    origin: Point<Pixels>,
    cell_w: Pixels,
    line_h: Pixels,
    font_size: Pixels,
}

/// Çalışma alanının (sekmeler) dinlediği olaylar.
pub enum TerminalEvent {
    TitleChanged,
    /// Kabuk yeni bir komut satırı yazdı; o anki klasörüyle birlikte. Her komuttan
    /// sonra bir kez gelir (git dalı gibi bilgiler bununla tazelenir; zamanlayıcı yok).
    Prompt(PathBuf),
    /// Bir komut bitti (çıkış kodu, süre, komut satırı).
    CommandFinished { exit: i32, ms: u64, command: String },
    /// Ctrl+tık ile bir dosya yoluna tıklandı (varsa satır numarasıyla).
    OpenFile(PathBuf, Option<usize>),
    /// Kabuk kapandı (`exit` yazıldı); sekme kapatılmalı.
    Exited,
}

impl EventEmitter<TerminalEvent> for TerminalView {}

pub struct TerminalView {
    term: Arc<FairMutex<Term<Listener>>>,
    pty: EventLoopSender,
    focus: FocusHandle,
    pub title: SharedString,
    /// Kabuğun bildirdiği son klasör (OSC 9;9).
    pub cwd: Option<PathBuf>,
    size: TermSize,
    layout: Option<Layout>,
    scroll_acc: f32,
    selecting: bool,
    find: Option<TermFind>,
    /// Uygulanmış imleç ayarı (değişince terminale bildirilir).
    cursor_style: Option<crate::settings::CursorKind>,
    /// Yanıp sönen imleç: şu an görünür mü, zamanlayıcı çalışıyor mu.
    blink_on: bool,
    blink_running: bool,
    /// Ekranda görünen arama eşleşmeleri (yalnızca arama açıkken, çizimden önce bulunur).
    hits: Vec<Match>,
    _tasks: Vec<Task<()>>,
    _subs: Vec<Subscription>,
}

/// Terminal içinde arama (Ctrl+Shift+F). Geçmişin tamamında, alacritty'nin regex
/// motoruyla; büyük harf yazılmadıkça büyük/küçük harf ayrımı yapılmaz.
struct TermFind {
    input: gpui::Entity<TextInput>,
    regex: Option<RegexSearch>,
    current: Option<Match>,
    missing: bool,
    _sub: Subscription,
}

/// Aranan metni düz metin olarak ararız: regex özel karakterleri kaçırılır.
fn regex_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for c in text.chars() {
        if r"\.+*?()|[]{}^$#&-~".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// PowerShell 7 (pwsh) kuruluysa onu, yoksa Windows PowerShell'i kullanır.
/// `command` verilirse kabuk açılınca o komutu çalıştırır ve açık kalır.
pub fn default_shell(command: Option<&str>, settings: &Settings) -> (String, Vec<String>) {
    let program = settings.shell_program.clone().unwrap_or_else(|| {
        let pwsh = std::env::var_os("PATH").and_then(|paths| {
            std::env::split_paths(&paths).map(|p| p.join("pwsh.exe")).find(|p| p.is_file())
        });
        match pwsh {
            Some(p) => p.to_string_lossy().into_owned(),
            None => "powershell.exe".into(),
        }
    });
    // Kullanıcı argüman verdiyse dokunmayız; PowerShell'e klasör bildirimi eklenir.
    let args = match &settings.shell_args {
        Some(args) => args.clone(),
        None if shell::is_powershell(&program) => shell::powershell_args(command),
        None => Vec::new(),
    };
    (program, args)
}

/// Sekmede gösterilecek kısa başlık. ConPTY ilk başta kabuğun tam yolunu
/// başlık yapar (C:\WINDOWS\...\powershell.exe); onu "PowerShell"e çeviririz.
fn pretty_title(raw: &str) -> SharedString {
    let raw = raw.trim().trim_start_matches("Administrator: ").trim_start_matches("Yönetici: ");
    let file = raw.rsplit(['\\', '/']).next().unwrap_or(raw);
    let stem = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE"));
    match stem.map(str::to_ascii_lowercase).as_deref() {
        Some("powershell" | "pwsh") => "PowerShell".into(),
        Some("cmd") => crate::i18n::t("Komut İstemi", "Command Prompt", "Eingabeaufforderung").into(),
        Some(_) => stem.unwrap().to_string().into(),
        None if raw.is_empty() => "PowerShell".into(),
        None => raw.to_string().into(),
    }
}

/// Başlatılmış ama henüz arayüze bağlanmamış terminal: kabuk + ekran durumu.
pub struct Backend {
    term: Arc<FairMutex<Term<Listener>>>,
    pty: EventLoopSender,
    events: mpsc::UnboundedReceiver<Event>,
    shell_events: mpsc::UnboundedReceiver<ShellEvent>,
    size: TermSize,
}

impl Backend {
    pub fn spawn(working_dir: Option<PathBuf>, command: Option<&str>, settings: &Settings) -> anyhow::Result<Self> {
        let size = TermSize { cols: 100, lines: 30 };
        let (tx, events) = mpsc::unbounded();
        let listener = Listener(tx);

        let config = Config { scrolling_history: 10_000, ..Default::default() };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, listener.clone())));

        let mut env = HashMap::new();
        env.insert("TERM".into(), "xterm-256color".into());
        env.insert("COLORTERM".into(), "truecolor".into());
        env.insert("TERM_PROGRAM".into(), "Reyminal".into());
        env.insert("TERM_PROGRAM_VERSION".into(), env!("CARGO_PKG_VERSION").into());

        let (program, args) = default_shell(command, settings);
        let options = tty::Options {
            shell: Some(tty::Shell::new(program, args)),
            working_directory: working_dir,
            env,
            ..Default::default()
        };
        let window_size =
            WindowSize { num_lines: size.lines as u16, num_cols: size.cols as u16, cell_width: 8, cell_height: 18 };
        let (shell_tx, shell_events) = mpsc::unbounded();
        let pty = TapPty::new(tty::new(&options, window_size, 0)?, shell_tx);
        let event_loop = EventLoop::new(term.clone(), listener, pty, false, false)?;
        let pty = event_loop.channel();
        let _io_thread = event_loop.spawn();
        Ok(Self { term, pty, events, shell_events, size })
    }
}

impl TerminalView {
    pub fn new(backend: Backend, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let Backend { term, pty: sender, events: mut rx, shell_events: mut shell_rx, size } = backend;

        let shell_pump = cx.spawn(async move |this, cx| {
            while let Some(ev) = shell_rx.next().await {
                let alive = this
                    .update(cx, |view, cx| match ev {
                        ShellEvent::Cwd(dir) => {
                            view.cwd = Some(dir.clone());
                            cx.emit(TerminalEvent::Prompt(dir));
                        }
                        ShellEvent::Command { exit, ms, command } => {
                            cx.emit(TerminalEvent::CommandFinished { exit, ms, command });
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        });

        // PTY olaylarını topluca işle: bir kare içinde gelen tüm çıktı tek çizime dönüşür.
        let pump = cx.spawn(async move |this, cx| {
            while let Some(first) = rx.next().await {
                let mut batch = vec![first];
                while let Ok(ev) = rx.try_recv() {
                    batch.push(ev);
                }
                let alive = this
                    .update(cx, |view, cx| {
                        for ev in batch {
                            view.handle_event(ev, cx);
                        }
                    })
                    .is_ok();
                if !alive {
                    break;
                }
            }
        });

        let focus = cx.focus_handle();
        let subs = vec![
            cx.on_focus_in(&focus, window, |this, _, cx| this.report_focus(true, cx)),
            cx.on_focus_out(&focus, window, |this, _, _, cx| this.report_focus(false, cx)),
        ];

        Self {
            term,
            pty: sender,
            focus,
            title: "PowerShell".into(),
            size,
            layout: None,
            scroll_acc: 0.,
            selecting: false,
            find: None,
            cursor_style: None,
            blink_on: true,
            blink_running: false,
            hits: Vec::new(),
            cwd: None,
            _tasks: vec![pump, shell_pump],
            _subs: subs,
        }
    }

    fn handle_event(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Wakeup => cx.notify(),
            Event::Title(title) => {
                self.title = pretty_title(&title);
                cx.emit(TerminalEvent::TitleChanged);
                cx.notify();
            }
            Event::ResetTitle => {
                self.title = "PowerShell".into();
                cx.emit(TerminalEvent::TitleChanged);
                cx.notify();
            }
            Event::PtyWrite(text) => self.write(text.into_bytes()),
            Event::ClipboardStore(_, text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            Event::ClipboardLoad(_, format) => {
                let text = cx.read_from_clipboard().and_then(|c| c.text()).unwrap_or_default();
                self.write(format(&text).into_bytes());
            }
            Event::ColorRequest(index, format) => {
                let theme = cx.global::<Settings>().theme.clone();
                let color = theme.color_for_index(index, self.term.lock().colors());
                self.write(format(color).into_bytes());
            }
            Event::TextAreaSizeRequest(format) => {
                let size = self.window_size();
                self.write(format(size).into_bytes());
            }
            Event::ChildExit(_) | Event::Exit => cx.emit(TerminalEvent::Exited),
            _ => {}
        }
    }

    /// Bir komutu kullanıcı yazmış gibi çalıştırır (hızlı işlemler için).
    pub fn run_command(&mut self, command: &str, cx: &mut Context<Self>) {
        let mut bytes = command.as_bytes().to_vec();
        bytes.push(0x0d);
        self.input(bytes, cx);
    }

    /// Geçmiş dahil tüm çıktı, düz metin olarak.
    pub fn all_text(&self) -> String {
        let term = self.term.lock();
        let grid = term.grid();
        let cols = grid.columns();
        let mut out = String::new();
        let mut line = grid.topmost_line();
        while line <= grid.bottommost_line() {
            let row = &grid[line];
            let mut text = String::new();
            for col in 0..cols {
                let cell = &row[Column(col)];
                if !cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    text.push(cell.c);
                }
            }
            out.push_str(text.trim_end());
            if !row[Column(cols - 1)].flags.contains(Flags::WRAPLINE) {
                out.push('\n');
            }
            line += 1;
        }
        out.trim_end().to_string()
    }

    fn write(&self, bytes: Vec<u8>) {
        let _ = self.pty.send(Msg::Input(Cow::Owned(bytes)));
    }

    /// Kullanıcı girdisi: geçmişe kaydırılmışsa en alta döner, seçimi temizler.
    fn input(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        self.blink_on = true;
        {
            let mut term = self.term.lock();
            if term.grid().display_offset() != 0 {
                term.scroll_display(Scroll::Bottom);
            }
            term.selection = None;
        }
        self.write(bytes);
        cx.notify();
    }

    fn report_focus(&mut self, focused: bool, _cx: &mut Context<Self>) {
        if self.term.lock().mode().contains(TermMode::FOCUS_IN_OUT) {
            self.write(if focused { b"\x1b[I".to_vec() } else { b"\x1b[O".to_vec() });
        }
    }

    fn window_size(&self) -> WindowSize {
        let (cw, lh) = self
            .layout
            .map(|l| (f32::from(l.cell_w), f32::from(l.line_h)))
            .unwrap_or((8., 18.));
        WindowSize {
            num_lines: self.size.lines as u16,
            num_cols: self.size.cols as u16,
            cell_width: cw as u16,
            cell_height: lh as u16,
        }
    }

    /// Hücre ölçülerini hesaplar; pencere boyutu değiştiyse terminali ve PTY'yi yeniden boyutlandırır.
    fn update_layout(&mut self, bounds: Bounds<Pixels>, settings: &Settings, window: &mut Window) -> Layout {
        let ts = window.text_system();
        let font_size = px(settings.effective_font_size());
        let font_id = ts.resolve_font(&settings.mono_font());
        let cell_w = ts.advance(font_id, font_size, 'm').map(|s| s.width).unwrap_or(px(8.));
        let line_h = (font_size * settings.line_height).round();
        // Tam ekran uygulamalarda (vim, htop) istenirse farklı kenar boşluğu.
        let alt = self.term.lock().mode().contains(TermMode::ALT_SCREEN);
        let pad = px(match settings.alt_padding {
            Some(p) if alt => p,
            _ => PADDING,
        });

        // İmleç tipi değiştiyse terminale bildir (program kendisi bir tip istemediyse bu kullanılır).
        if self.cursor_style != Some(settings.cursor_shape) {
            self.cursor_style = Some(settings.cursor_shape);
            let shape = match settings.cursor_shape {
                crate::settings::CursorKind::Block => CursorShape::Block,
                crate::settings::CursorKind::Bar => CursorShape::Beam,
                crate::settings::CursorKind::Underline => CursorShape::Underline,
            };
            self.term.lock().set_options(Config {
                scrolling_history: 10_000,
                default_cursor_style: alacritty_terminal::vte::ansi::CursorStyle { shape, blinking: false },
                ..Default::default()
            });
        }

        let cols = (((bounds.size.width - pad * 2.) / cell_w).floor() as usize).max(2);
        let lines = (((bounds.size.height - pad * 2.) / line_h).floor() as usize).max(1);
        let layout = Layout { origin: bounds.origin + point(pad, pad), cell_w, line_h, font_size };
        self.layout = Some(layout);

        let new_size = TermSize { cols, lines };
        if new_size != self.size {
            self.size = new_size;
            self.term.lock().resize(new_size);
            let _ = self.pty.send(Msg::Resize(self.window_size()));
        }
        layout
    }

    fn grid_point(&self, pos: Point<Pixels>) -> Option<(GridPoint, Side)> {
        let l = self.layout?;
        let x = (pos.x - l.origin.x) / l.cell_w;
        let y = (pos.y - l.origin.y) / l.line_h;
        let col = (x.max(0.) as usize).min(self.size.cols - 1);
        let row = (y.max(0.) as usize).min(self.size.lines - 1);
        let side = if x.fract() < 0.5 { Side::Left } else { Side::Right };
        let offset = self.term.lock().grid().display_offset() as i32;
        Some((GridPoint::new(Line(row as i32 - offset), Column(col)), side))
    }

    fn copy(&self, cx: &mut Context<Self>) -> bool {
        let text = self.term.lock().selection_to_string();
        match text {
            Some(t) if !t.is_empty() => {
                cx.write_to_clipboard(ClipboardItem::new_string(t));
                true
            }
            _ => false,
        }
    }

    /// Ctrl+V: yazı varsa yazıyı; görsel varsa geçici PNG'ye kaydedip yolunu (Claude Code
    /// bunu görsel eki olarak alır); gezginden kopyalanmış dosyalar varsa yollarını yapıştırır.
    fn paste(&mut self, cx: &mut Context<Self>) {
        let text = if let Some(files) = crate::clipimage::copied_files() {
            files.iter().map(|f| crate::clipimage::shell_path(f)).collect::<Vec<_>>().join(" ")
        } else {
            let item = cx.read_from_clipboard();
            match item.as_ref().and_then(|c| c.text()).filter(|t| !t.is_empty()) {
                Some(text) => text,
                None => {
                    let image = item
                        .as_ref()
                        .and_then(|c| {
                            c.entries().iter().find_map(|e| match e {
                                gpui::ClipboardEntry::Image(img) => {
                                    let ext = match img.format {
                                        gpui::ImageFormat::Jpeg => "jpg",
                                        gpui::ImageFormat::Gif => "gif",
                                        gpui::ImageFormat::Webp => "webp",
                                        gpui::ImageFormat::Bmp => "bmp",
                                        gpui::ImageFormat::Svg => "svg",
                                        _ => "png",
                                    };
                                    Some((img.bytes.clone(), ext))
                                }
                                _ => None,
                            })
                        })
                        .or_else(|| crate::clipimage::dib_as_png().map(|b| (b, "png")));
                    let Some((bytes, ext)) = image else { return };
                    let Some(path) = crate::clipimage::save(&bytes, ext) else { return };
                    crate::clipimage::shell_path(&path.to_string_lossy())
                }
            }
        };
        let mode = *self.term.lock().mode();
        self.input(keys::paste_bytes(&text, mode), cx);
    }

    fn has_selection(&self) -> bool {
        self.term.lock().selection.as_ref().is_some_and(|s| !s.is_empty())
    }

    fn clear_selection(&mut self, cx: &mut Context<Self>) {
        self.term.lock().selection = None;
        cx.notify();
    }

    // --- Yanıp sönen imleç -------------------------------------------------------

    /// Ayar açıksa ve terminal odaktaysa imleci 530 ms'de bir yakıp söndürür; odak gidince
    /// zamanlayıcı kendiliğinden durur (boştaki pencerede iş yapılmaz).
    fn ensure_blink(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = cx.global::<Settings>().cursor_blink && self.focus.is_focused(window) && window.is_window_active();
        if !wanted || self.blink_running {
            if !wanted {
                self.blink_on = true;
            }
            return;
        }
        self.blink_running = true;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(530)).await;
                let keep = this
                    .update_in(cx, |v, window, cx| {
                        let on = cx.global::<Settings>().cursor_blink && v.focus.is_focused(window) && window.is_window_active();
                        if on {
                            v.blink_on = !v.blink_on;
                        } else {
                            v.blink_on = true;
                            v.blink_running = false;
                        }
                        cx.notify();
                        on
                    })
                    .unwrap_or(false);
                if !keep {
                    break;
                }
            }
        })
        .detach();
    }

    // --- Arama ----------------------------------------------------------------

    pub fn open_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Tek satırlık seçim varsa onunla başla.
        let initial = self
            .term
            .lock()
            .selection_to_string()
            .filter(|t| !t.contains('\n') && t.len() < 200)
            .unwrap_or_default();
        if let Some(find) = &self.find {
            let input = find.input.clone();
            if !initial.is_empty() {
                input.update(cx, |i, cx| i.set_text(&initial, cx));
            }
            window.focus(&input.focus_handle(cx));
            return;
        }
        let input = cx.new(|cx| TextInput::new(&initial, crate::i18n::t("Terminalde ara…", "Find in terminal…", "Im Terminal suchen…"), cx));
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Changed => this.find_update(cx),
            InputEvent::Submit | InputEvent::Move(-1) => this.find_step(Direction::Left, cx),
            InputEvent::Move(_) => this.find_step(Direction::Right, cx),
            InputEvent::Cancel => this.close_find(window, cx),
        });
        window.focus(&input.focus_handle(cx));
        self.find = Some(TermFind { input, regex: None, current: None, missing: false, _sub: sub });
        self.term.lock().selection = None;
        self.find_update(cx);
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find = None;
        self.hits.clear();
        window.focus(&self.focus);
        cx.notify();
    }

    /// Arama metni değişti: en alttan başlayıp yukarı doğru ilk eşleşmeye git.
    fn find_update(&mut self, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut() else { return };
        let text = find.input.read(cx).text().to_string();
        find.current = None;
        find.missing = false;
        find.regex = if text.is_empty() { None } else { RegexSearch::new(&regex_escape(&text)).ok() };
        self.find_step(Direction::Left, cx);
    }

    /// Sonraki eşleşme: `Left` daha eski (yukarı), `Right` daha yeni (aşağı).
    fn find_step(&mut self, dir: Direction, cx: &mut Context<Self>) {
        let Some(find) = self.find.as_mut() else { return };
        let Some(regex) = find.regex.as_mut() else {
            cx.notify();
            return;
        };
        let mut term = self.term.lock();
        let origin = match (find.current.as_ref(), dir) {
            (Some(m), Direction::Left) => m.start().sub(&*term, Boundary::None, 1),
            (Some(m), Direction::Right) => m.end().add(&*term, Boundary::None, 1),
            (None, _) => GridPoint::new(Line(term.screen_lines() as i32 - 1), Column(term.columns() - 1)),
        };
        let side = if dir == Direction::Left { Side::Right } else { Side::Left };
        match term.search_next(regex, origin, dir, side, None) {
            Some(m) => {
                term.scroll_to_point(*m.start());
                find.current = Some(m);
                find.missing = false;
            }
            None => {
                find.current = None;
                find.missing = true;
            }
        }
        drop(term);
        cx.notify();
    }

    /// Ekranda görünen eşleşmeler (çizimden hemen önce).
    fn collect_hits(&mut self) {
        self.hits.clear();
        let Some(regex) = self.find.as_mut().and_then(|f| f.regex.as_mut()) else { return };
        let term = self.term.lock();
        let offset = term.grid().display_offset() as i32;
        let start = GridPoint::new(Line(-offset), Column(0));
        let end = GridPoint::new(Line(term.screen_lines() as i32 - 1 - offset), Column(term.columns() - 1));
        self.hits.extend(RegexIter::new(start, end, Direction::Right, &term, regex).take(500));
    }

    // --- Olaylar ---------------------------------------------------------------

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let m = &ks.modifiers;
        let key = ks.key.to_ascii_lowercase();
        let ctrl_only = m.control && !m.alt && !m.shift;
        let ctrl_shift = m.control && m.shift && !m.alt;

        let handled = match key.as_str() {
            // Ctrl+Shift+C her zaman kopyalar; Ctrl+C yalnızca seçim varsa kopyalar,
            // yoksa programa kesme sinyali (^C) gider.
            "c" if ctrl_shift => {
                self.copy(cx);
                true
            }
            "c" if ctrl_only && self.has_selection() => {
                self.copy(cx);
                self.clear_selection(cx);
                true
            }
            "v" if ctrl_only || ctrl_shift => {
                self.paste(cx);
                true
            }
            "f" if ctrl_shift => {
                self.open_find(window, cx);
                true
            }
            "escape" if self.find.is_some() && !m.control && !m.alt && !m.shift => {
                self.close_find(window, cx);
                true
            }
            "pageup" | "pagedown" if m.shift && !m.control && !m.alt => {
                let scroll = if key == "pageup" { Scroll::PageUp } else { Scroll::PageDown };
                self.term.lock().scroll_display(scroll);
                cx.notify();
                true
            }
            _ => {
                let mode = *self.term.lock().mode();
                match keys::to_esc(ks, mode) {
                    Some(bytes) => {
                        self.input(bytes, cx);
                        true
                    }
                    None => false,
                }
            }
        };
        if handled {
            cx.stop_propagation();
        }
    }

    fn mouse_report(&self, button: u8, pos: Point<Pixels>, pressed: bool) -> bool {
        let mode = *self.term.lock().mode();
        if !mode.intersects(TermMode::MOUSE_MODE) || !mode.contains(TermMode::SGR_MOUSE) {
            return false;
        }
        let Some(l) = self.layout else { return false };
        let col = ((pos.x - l.origin.x) / l.cell_w).max(0.) as usize + 1;
        let row = ((pos.y - l.origin.y) / l.line_h).max(0.) as usize + 1;
        let suffix = if pressed { 'M' } else { 'm' };
        self.write(format!("\x1b[<{button};{col};{row}{suffix}").into_bytes());
        true
    }

    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        let Some((point, side)) = self.grid_point(ev.position) else { return };

        if ev.modifiers.control {
            if let Some(url) = self.link_at(point) {
                cx.open_url(&url);
            } else if let Some((path, line)) = self.path_at(point) {
                cx.emit(TerminalEvent::OpenFile(path, line));
            }
            return;
        }
        if !ev.modifiers.shift && self.mouse_report(0, ev.position, true) {
            return;
        }

        let ty = match ev.click_count {
            2 => SelectionType::Semantic,
            3.. => SelectionType::Lines,
            _ => SelectionType::Simple,
        };
        self.term.lock().selection = Some(Selection::new(ty, point, side));
        self.selecting = true;
        cx.notify();
    }

    fn on_mouse_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selecting || ev.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let Some((point, side)) = self.grid_point(ev.position) else { return };
        if let Some(sel) = self.term.lock().selection.as_mut() {
            sel.update(point, side);
        }
        cx.notify();
    }

    fn on_mouse_up(&mut self, ev: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selecting {
            self.mouse_report(0, ev.position, false);
            return;
        }
        self.selecting = false;
        if !self.has_selection() {
            self.clear_selection(cx);
        }
    }

    /// Sağ tık: seçim varsa kopyalar, yoksa yapıştırır (Windows Terminal gibi).
    fn on_right_click(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        if self.copy(cx) {
            self.clear_selection(cx);
        } else {
            self.paste(cx);
        }
    }

    fn on_scroll(&mut self, ev: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(l) = self.layout else { return };
        if ev.modifiers.control {
            return; // Ctrl+tekerlek: bütün arayüz yakınlaşır (çalışma alanı yakalar).
        }
        self.scroll_acc += ev.delta.pixel_delta(l.line_h).y / l.line_h;
        let lines = self.scroll_acc.trunc() as i32;
        if lines == 0 {
            return;
        }
        self.scroll_acc -= lines as f32;

        let mode = *self.term.lock().mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !ev.modifiers.shift {
            let button = if lines > 0 { 64 } else { 65 };
            for _ in 0..lines.unsigned_abs() {
                self.mouse_report(button, ev.position, true);
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            // Tam ekran programlarda (less, man) tekerlek ok tuşu gönderir.
            let seq: &[u8] = match (lines > 0, mode.contains(TermMode::APP_CURSOR)) {
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1b[A",
                (false, true) => b"\x1bOB",
                (false, false) => b"\x1b[B",
            };
            self.write(seq.repeat(lines.unsigned_abs() as usize));
        } else {
            self.term.lock().scroll_display(Scroll::Delta(lines));
            cx.notify();
        }
    }

    /// Tıklanan yerdeki bağlantı: önce OSC 8, yoksa satırlara bölünmüş olsa bile düz metin URL.
    fn link_at(&self, at: GridPoint) -> Option<String> {
        if let Some(link) = self.term.lock().grid()[at].hyperlink() {
            return Some(link.uri().to_owned());
        }
        let token = self.token_at(at)?;
        let scheme = token.find("https://").or_else(|| token.find("http://"))?;
        let url = token[scheme..].trim_end_matches(['.', ',', ';', ':', ')', ']', '!', '?']);
        (url.len() > "https://".len()).then(|| url.to_owned())
    }

    /// Tıklanan yerdeki dosya yolu: `src/main.rs`, `src\main.rs:12:5`, `main.rs(12,5)` gibi.
    /// Göreli yollar kabuğun bulunduğu klasöre göre çözülür; yalnızca var olan dosyalar.
    fn path_at(&self, at: GridPoint) -> Option<(PathBuf, Option<usize>)> {
        let token = self.token_at(at)?;
        let token = token.trim_start_matches(|c: char| "([{'\"`".contains(c));
        let token = token.trim_end_matches(|c: char| "]},;.:'\"`".contains(c));
        // Kapanış parantezi yalnızca açılışı yoksa atılır (`main.rs(12,5)` korunur).
        let token = if token.contains('(') { token } else { token.trim_end_matches(')') };
        // Sondaki satır/sütun bilgisini ayır.
        let (mut path, mut line) = (token, None);
        if let Some(open) = token.rfind('(')
            && token.ends_with(')')
        {
            line = token[open + 1..token.len() - 1].split(',').next().and_then(|n| n.trim().parse().ok());
            path = &token[..open];
        } else {
            let mut rest = token;
            let mut nums = Vec::new();
            while let Some(i) = rest.rfind(':') {
                let tail = &rest[i + 1..];
                if tail.is_empty() || !tail.bytes().all(|b| b.is_ascii_digit()) {
                    break;
                }
                nums.push(tail.parse::<usize>().ok()?);
                rest = &rest[..i];
            }
            if !nums.is_empty() {
                line = nums.last().copied();
                path = rest;
            }
        }
        if path.is_empty() || path.contains("://") {
            return None;
        }
        let p = PathBuf::from(path.replace('/', "\\"));
        let full = if p.is_absolute() { p } else { self.cwd.as_ref()?.join(p) };
        full.is_file().then_some((full, line))
    }

    /// Tıklanan yerdeki "kelime" (boşlukla ayrılmış), satır kaydırmaları birleştirilerek.
    fn token_at(&self, at: GridPoint) -> Option<String> {
        let term = self.term.lock();
        let grid = term.grid();

        let cols = grid.columns();
        let wraps = |line: Line| grid[line][Column(cols - 1)].flags.contains(Flags::WRAPLINE);
        let (top, bottom) = (grid.topmost_line(), grid.bottommost_line());
        let mut start = at.line;
        while start > top && wraps(start - 1) {
            start -= 1;
        }
        let mut end = at.line;
        while end < bottom && wraps(end) {
            end += 1;
        }

        let mut text = String::new();
        let mut click_idx = 0;
        let mut line = start;
        while line <= end {
            for col in 0..cols {
                let cell = &grid[line][Column(col)];
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    continue;
                }
                if line == at.line && col == at.column.0 {
                    click_idx = text.len();
                }
                text.push(cell.c);
            }
            line += 1;
        }

        let is_sep = |c: char| c.is_whitespace() || "\"'<>`|{}".contains(c);
        let token_start = text[..click_idx].rfind(is_sep).map(|i| i + 1).unwrap_or(0);
        let token_end = text[click_idx..].find(is_sep).map(|i| click_idx + i).unwrap_or(text.len());
        let token = &text[token_start..token_end];
        (!token.is_empty()).then(|| token.to_owned())
    }
}

impl Drop for TerminalView {
    fn drop(&mut self) {
        let _ = self.pty.send(Msg::Shutdown);
    }
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

// --- Çizim ----------------------------------------------------------------------

struct Frame {
    layout: Layout,
    background: Hsla,
    rects: Vec<(Bounds<Pixels>, Hsla)>,
    lines: Vec<(Point<Pixels>, ShapedLine)>,
    boxes: Vec<(Bounds<Pixels>, char, Hsla)>,
    cursor: Option<CursorPaint>,
}

struct CursorPaint {
    bounds: Bounds<Pixels>,
    shape: CursorShape,
    color: Hsla,
    /// Blok imlecin altında kalan karakter, zemin rengiyle yeniden çizilir.
    glyph: Option<ShapedLine>,
}

#[derive(Clone, PartialEq)]
struct RunStyle {
    fg: Rgb,
    bold: bool,
    italic: bool,
    underline: bool,
    undercurl: bool,
    strike: bool,
}

/// Aynı satırda, arka arkaya gelen dar karakterlerden oluşan ve tek seferde
/// şekillendirilecek metin parçası.
struct Segment {
    row: usize,
    start_col: usize,
    next_col: usize,
    text: String,
    runs: Vec<(usize, RunStyle)>,
    isolated: bool,
}

fn to_hsla(c: Rgb) -> Hsla {
    crate::theme::hsla(c)
}

impl TerminalView {
    fn build_frame(&self, layout: Layout, settings: &Settings, window: &mut Window) -> Frame {
        let theme = &settings.theme;
        let font = settings.mono_font();
        let term = self.term.lock();
        let content = term.renderable_content();
        let colors = content.colors;
        let offset = content.display_offset as i32;
        let selection = content.selection;
        let default_bg = theme.resolve(alacritty_terminal::vte::ansi::Color::Named(
            alacritty_terminal::vte::ansi::NamedColor::Background,
        ), colors);

        let cell_rect = |row: usize, col: usize, width: usize| {
            Bounds::new(
                point(layout.origin.x + layout.cell_w * col as f32, layout.origin.y + layout.line_h * row as f32),
                size(layout.cell_w * width as f32, layout.line_h),
            )
        };

        let mut rects: Vec<(Bounds<Pixels>, Hsla)> = Vec::new();
        let mut rect_run: Option<(usize, usize, usize, Hsla)> = None; // row, start, end, color
        let mut segments: Vec<Segment> = Vec::new();
        let mut seg: Option<Segment> = None;
        let mut boxes = Vec::new();

        let flush_rect = |run: &mut Option<(usize, usize, usize, Hsla)>, rects: &mut Vec<_>| {
            if let Some((row, start, end, color)) = run.take() {
                rects.push((cell_rect(row, start, end - start), color));
            }
        };

        for indexed in content.display_iter {
            let cell = &indexed.cell;
            let p = indexed.point;
            let row = (p.line.0 + offset) as usize;
            let col = p.column.0;
            if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let wide = cell.flags.contains(Flags::WIDE_CHAR);
            let width = if wide { 2 } else { 1 };

            let mut fg = theme.resolve(cell.fg, colors);
            let mut bg = theme.resolve(cell.bg, colors);
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
            }
            if cell.flags.contains(Flags::DIM) {
                fg = Rgb { r: (fg.r as u16 * 2 / 3) as u8, g: (fg.g as u16 * 2 / 3) as u8, b: (fg.b as u16 * 2 / 3) as u8 };
            }
            if cell.flags.contains(Flags::HIDDEN) {
                fg = bg;
            }

            // Arka plan dikdörtgenleri: aynı renkteki komşu hücreler tek dikdörtgen olur.
            let selected = selection.is_some_and(|s| s.contains(p));
            let hit = if self.hits.is_empty() { None } else { self.hits.iter().find(|m| m.contains(&p)) };
            let bg_color = if selected {
                Some(theme.selection)
            } else if let Some(m) = hit {
                let current = self.find.as_ref().and_then(|f| f.current.as_ref()) == Some(m);
                let mut c = crate::theme::hsla(theme.ansi[3]);
                c.a = if current { 0.6 } else { 0.25 };
                Some(c)
            } else if bg != default_bg {
                Some(to_hsla(bg))
            } else {
                None
            };
            match (bg_color, rect_run.as_mut()) {
                (Some(c), Some((r, _, end, rc))) if *r == row && *end == col && *rc == c => *end += width,
                (Some(c), _) => {
                    flush_rect(&mut rect_run, &mut rects);
                    rect_run = Some((row, col, col + width, c));
                }
                (None, _) => flush_rect(&mut rect_run, &mut rects),
            }

            // Metin
            let zerowidth = cell.zerowidth();
            // Kutu ve blok karakterlerini kendimiz çizeriz; metinde yerine boşluk kalır.
            let builtin = zerowidth.is_none() && crate::boxdraw::is_builtin(cell.c);
            if builtin {
                boxes.push((cell_rect(row, col, width), cell.c, to_hsla(fg)));
            }
            let isolated = (wide || zerowidth.is_some()) && !builtin;
            let style = RunStyle {
                fg,
                bold: cell.flags.contains(Flags::BOLD),
                italic: cell.flags.contains(Flags::ITALIC),
                underline: cell.flags.intersects(Flags::ALL_UNDERLINES & !Flags::UNDERCURL),
                undercurl: cell.flags.contains(Flags::UNDERCURL),
                strike: cell.flags.contains(Flags::STRIKEOUT),
            };
            let continues = seg
                .as_ref()
                .is_some_and(|s| !s.isolated && !isolated && s.row == row && s.next_col == col);
            if !continues {
                if let Some(s) = seg.take() {
                    segments.push(s);
                }
                seg = Some(Segment { row, start_col: col, next_col: col, text: String::new(), runs: Vec::new(), isolated });
            }
            let s = seg.as_mut().unwrap();
            let before = s.text.len();
            s.text.push(if builtin { ' ' } else { cell.c });
            if let Some(extra) = zerowidth {
                s.text.extend(extra.iter());
            }
            let added = s.text.len() - before;
            match s.runs.last_mut() {
                Some((len, st)) if *st == style => *len += added,
                _ => s.runs.push((added, style)),
            }
            s.next_col = col + width;
        }
        flush_rect(&mut rect_run, &mut rects);
        if let Some(s) = seg.take() {
            segments.push(s);
        }

        // Şekillendirme. GPUI şekillendirilmiş satırları kareler arasında önbelleğe alır;
        // değişmeyen satırlar tekrar hesaplanmaz.
        let ts = window.text_system().clone();
        let mut lines = Vec::with_capacity(segments.len());
        for mut s in segments {
            // Sondaki boşlukları at (altı çizili değilse).
            while s.text.ends_with(' ') {
                let Some((len, st)) = s.runs.last_mut() else { break };
                if st.underline || st.undercurl || st.strike {
                    break;
                }
                s.text.pop();
                *len -= 1;
                if *len == 0 {
                    s.runs.pop();
                }
            }
            if s.text.trim().is_empty() {
                continue;
            }
            let runs: Vec<TextRun> = s.runs.iter().map(|(len, st)| text_run(&font, *len, st)).collect();
            let force = if s.isolated { None } else { Some(layout.cell_w) };
            let shaped = ts.shape_line(s.text.into(), layout.font_size, &runs, force);
            lines.push((cell_rect(s.row, s.start_col, 1).origin, shaped));
        }

        // İmleç
        let cursor = {
            let c = content.cursor;
            let row = c.point.line.0 + offset;
            let blinked_out = settings.cursor_blink && !self.blink_on && self.focus.is_focused(window);
            let visible = c.shape != CursorShape::Hidden && !blinked_out && row >= 0 && (row as usize) < self.size.lines;
            visible.then(|| {
                let cell = &term.grid()[c.point];
                let width = if cell.flags.contains(Flags::WIDE_CHAR) { 2 } else { 1 };
                let bounds = cell_rect(row as usize, c.point.column.0, width);
                let focused = self.focus.is_focused(window);
                let shape = if focused { c.shape } else { CursorShape::HollowBlock };
                let color = to_hsla(theme.resolve(
                    alacritty_terminal::vte::ansi::Color::Named(alacritty_terminal::vte::ansi::NamedColor::Cursor),
                    colors,
                ));
                let glyph = (shape == CursorShape::Block && cell.c != ' ').then(|| {
                    let style = RunStyle {
                        fg: default_bg,
                        bold: cell.flags.contains(Flags::BOLD),
                        italic: cell.flags.contains(Flags::ITALIC),
                        underline: false,
                        undercurl: false,
                        strike: false,
                    };
                    let text = cell.c.to_string();
                    let run = text_run(&font, text.len(), &style);
                    ts.shape_line(text.into(), layout.font_size, &[run], None)
                });
                CursorPaint { bounds, shape, color, glyph }
            })
        };

        let mut background = to_hsla(default_bg);
        background.a = theme.bg_alpha;
        Frame { layout, background, rects, lines, boxes, cursor }
    }

}

fn text_run(base: &Font, len: usize, st: &RunStyle) -> TextRun {
        let color = to_hsla(st.fg);
        let mut font = base.clone();
        if st.bold {
            font.weight = FontWeight::BOLD;
        }
        if st.italic {
            font.style = FontStyle::Italic;
        }
        TextRun {
            len,
            font,
            color,
            background_color: None,
            underline: (st.underline || st.undercurl).then(|| UnderlineStyle {
                color: Some(color),
                thickness: px(1.),
                wavy: st.undercurl,
            }),
            strikethrough: st.strike.then(|| StrikethroughStyle { color: Some(color), thickness: px(1.) }),
        }
}

impl TerminalView {

    fn cursor_bounds(&self) -> Option<Bounds<Pixels>> {
        let l = self.layout?;
        let term = self.term.lock();
        let p = term.grid().cursor.point;
        let row = p.line.0 + term.grid().display_offset() as i32;
        Some(Bounds::new(
            point(l.origin.x + l.cell_w * p.column.0 as f32, l.origin.y + l.line_h * row as f32),
            size(l.cell_w, l.line_h),
        ))
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let paint_view = view.clone();
        let focus = self.focus.clone();
        self.ensure_blink(window, cx);

        let find_bar = self.find.as_ref().map(|f| {
            let t = &cx.global::<Settings>().theme;
            let status = if f.missing { crate::i18n::t("yok", "none", "keine") } else if f.current.is_some() { "Enter ↑ · ↓" } else { "" };
            div()
                .absolute()
                .top(px(6.))
                .right(px(16.))
                .w(px(320.))
                .h(px(32.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(8.))
                .bg(t.ui_titlebar)
                .border_1()
                .border_color(t.ui_border)
                .shadow_md()
                .text_size(px(12.5))
                .cursor(CursorStyle::Arrow)
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(div().flex_1().min_w_0().child(f.input.clone()))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(if f.missing { t.ui_danger } else { t.ui_muted })
                        .child(status),
                )
                .child(
                    div()
                        .id("find-close")
                        .flex_none()
                        .px(px(4.))
                        .rounded(px(4.))
                        .text_color(t.ui_muted)
                        .cursor_pointer()
                        .hover(|s| s.bg(t.ui_hover).text_color(t.ui_text))
                        .on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx)))
                        .child("✕"),
                )
        });

        div()
            .id("terminal")
            .relative()
            .size_full()
            .track_focus(&self.focus)
            .key_context("Terminal")
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_click))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_scroll_wheel(cx.listener(Self::on_scroll))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        let settings = cx.global::<Settings>().clone();
                        let layout = view.update(cx, |v, _| {
                            let layout = v.update_layout(bounds, &settings, window);
                            if v.find.is_some() {
                                v.collect_hits();
                            }
                            layout
                        });
                        view.read(cx).build_frame(layout, &settings, window)
                    },
                    move |bounds, frame, window, cx| {
                        // Saydam pencerede arka planı pencere çizer (üst üste binmesin).
                        if frame.background.a >= 1. {
                            window.paint_quad(fill(bounds, frame.background));
                        }
                        for (b, c) in frame.rects {
                            window.paint_quad(fill(b, c));
                        }
                        for (origin, line) in &frame.lines {
                            let _ = line.paint(*origin, frame.layout.line_h, window, cx);
                        }
                        for (cell, c, color) in frame.boxes {
                            crate::boxdraw::paint(c, cell, color, window);
                        }
                        if let Some(c) = frame.cursor {
                            let b = c.bounds;
                            match c.shape {
                                CursorShape::Block => {
                                    window.paint_quad(fill(b, c.color));
                                    if let Some(g) = &c.glyph {
                                        let _ = g.paint(b.origin, frame.layout.line_h, window, cx);
                                    }
                                }
                                CursorShape::Beam => {
                                    window.paint_quad(fill(Bounds::new(b.origin, size(px(2.), b.size.height)), c.color));
                                }
                                CursorShape::Underline => {
                                    let y = b.origin.y + b.size.height - px(2.);
                                    window.paint_quad(fill(
                                        Bounds::new(point(b.origin.x, y), size(b.size.width, px(2.))),
                                        c.color,
                                    ));
                                }
                                _ => window.paint_quad(outline(b, c.color, gpui::BorderStyle::Solid)),
                            }
                        }
                        window.handle_input(&focus, ElementInputHandler::new(bounds, paint_view.clone()), cx);
                    },
                )
                .size_full(),
            )
            .children(find_bar)
    }
}

// IME ve WM_CHAR üzerinden gelen metin buraya düşer.
impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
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
        if !text.is_empty() {
            self.input(text.as_bytes().to_vec(), cx);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        _: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        self.cursor_bounds()
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}
