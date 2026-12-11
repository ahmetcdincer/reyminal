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
    complete::{Completion, Entry},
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
    /// Terminal öğesinin tamamı (açılır liste konumu için).
    area: Bounds<Pixels>,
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
    /// Yol tamamlama (bkz. `complete.rs`).
    comp: CompState,
    _tasks: Vec<Task<()>>,
    _subs: Vec<Subscription>,
}

/// Komut satırında yol tamamlama durumu.
#[derive(Default)]
struct CompState {
    /// Komut satırının başı: komut satırı çizildikten sonra o satırda imleçten önceki
    /// metin. Kabuk yeni komut satırı bildirince `pending` olur; kullanıcı ilk tuşa
    /// bastığında (komut satırı o ana kadar çizilmiş olur) okunur.
    prompt: Option<(String, usize)>,
    pending: bool,
    /// Kabuk komut satırında mı (Enter'dan sonra bir sonraki komut satırına kadar değil).
    at_prompt: bool,
    current: Option<Completion>,
    selected: usize,
    /// Kullanıcı ok tuşlarıyla seçim yaptı mı (o zaman Enter de kabul eder).
    navigated: bool,
    /// Esc ile kapatıldığı andaki satır; satır değişene kadar liste açılmaz.
    dismissed: Option<String>,
    /// Son okunan klasör (bir komut satırı boyunca geçerli).
    cache: Option<(PathBuf, Vec<Entry>)>,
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
#[cfg(windows)]
pub fn default_shell(command: Option<&str>, settings: &Settings) -> (String, Vec<String>, Vec<(String, String)>) {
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
    (program, args, Vec::new())
}

/// Linux/macOS: ayardaki kabuk ya da `$SHELL`; bash/zsh/fish'e klasör ve komut bildirimi eklenir.
#[cfg(not(windows))]
pub fn default_shell(command: Option<&str>, settings: &Settings) -> (String, Vec<String>, Vec<(String, String)>) {
    let program = settings.shell_program.clone().unwrap_or_else(shell::unix::default_program);
    match &settings.shell_args {
        Some(args) => (program, args.clone(), Vec::new()),
        None => {
            let (args, env) = shell::unix::integration(&program, Settings::config_dir().as_deref(), command);
            (program, args, env)
        }
    }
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
    /// `restore`: önceki oturumdan kalan çıktı (ANSI); kabuk başlamadan önce ekrana basılır.
    pub fn spawn(working_dir: Option<PathBuf>, command: Option<&str>, restore: Option<&[u8]>, settings: &Settings) -> anyhow::Result<Self> {
        let size = if restore.is_some() { TermSize { cols: 400, lines: 200 } } else { TermSize { cols: 100, lines: 30 } };
        let (tx, events) = mpsc::unbounded();
        let listener = Listener(tx);

        let config = Config { scrolling_history: 10_000, ..Default::default() };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, listener.clone())));
        if let Some(bytes) = restore {
            let mut parser: alacritty_terminal::vte::ansi::Processor = Default::default();
            let mut t = term.lock();
            parser.advance(&mut *t, bytes);
        }

        let mut env = HashMap::new();
        env.insert("TERM".into(), "xterm-256color".into());
        env.insert("COLORTERM".into(), "truecolor".into());
        // macOS'ta Finder/Dock'tan açılınca LANG boş gelir; UTF-8 olmadan Türkçe karakterler bozulur.
        if !cfg!(windows) && std::env::var_os("LANG").is_none_or(|l| l.is_empty()) {
            env.insert("LANG".into(), "en_US.UTF-8".into());
        }
        env.insert("TERM_PROGRAM".into(), "Reyminal".into());
        env.insert("TERM_PROGRAM_VERSION".into(), env!("CARGO_PKG_VERSION").into());

        let (program, args, extra_env) = default_shell(command, settings);
        env.extend(extra_env);
        let options = tty::Options {
            shell: Some(tty::Shell::new(program, args)),
            working_directory: working_dir,
            env,
            // Önceki çıktı basıldıysa kabuk ekranı temizlemeden onun altından başlasın.
            #[cfg(windows)]
            inherit_cursor: restore.is_some(),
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
                            view.comp.pending = true;
                            view.comp.at_prompt = true;
                            view.comp.cache = None;
                            view.cwd = Some(dir.clone());
                            cx.emit(TerminalEvent::Prompt(dir));
                        }
                        ShellEvent::Command { exit, ms, command } => {
                            cx.emit(TerminalEvent::CommandFinished { exit, ms, command });
                        }
                        ShellEvent::Started => {}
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
            comp: CompState::default(),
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
        self.comp.at_prompt = false;
        self.comp.current = None;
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
        if self.comp.pending {
            self.record_prompt();
        }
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
        let layout = Layout { area: bounds, origin: bounds.origin + point(pad, pad), cell_w, line_h, font_size };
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
                // Linux dosya yöneticileri dosyaları `file:///…` satırları olarak kopyalar.
                Some(text) => match crate::clipimage::uri_list_paths(&text) {
                    Some(paths) => paths.iter().map(|f| crate::clipimage::shell_path(f)).collect::<Vec<_>>().join(" "),
                    None => text,
                },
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

    // --- Çıktı kaydı -------------------------------------------------------------

    /// Ekrandaki ve geçmişteki çıktı, renkleriyle (ANSI), son `history::MAX_LINES`
    /// satır. Komut satırındayken imlecin olduğu (boş komut) satır dahil edilmez; açılışta
    /// kabuk yeni bir komut satırı yazar. Tam ekran uygulama açıksa `None`.
    pub fn dump_ansi(&self) -> Option<String> {
        use alacritty_terminal::vte::ansi::{Color, NamedColor};
        let term = self.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        let grid = term.grid();
        let cols = grid.columns();
        let cursor = grid.cursor.point.line;
        let last = if self.comp.at_prompt { cursor - 1 } else { cursor };
        let top = grid.topmost_line();
        if last < top {
            return Some(String::new());
        }
        let mut first = Line((last.0 - crate::history::MAX_LINES as i32 + 1).max(top.0));
        // Baştaki boş satırları atla.
        let empty = |l: Line| (0..cols).all(|c| grid[l][Column(c)].c == ' ');
        while first < last && empty(first) {
            first += 1;
        }

        fn sgr_color(out: &mut String, c: Color, fg: bool) {
            use std::fmt::Write as _;
            let base = if fg { 30 } else { 40 };
            match c {
                Color::Named(n) => {
                    let i = n as usize;
                    if i < 8 {
                        let _ = write!(out, ";{}", base + i);
                    } else if i < 16 {
                        let _ = write!(out, ";{}", base + 60 + i - 8);
                    } else if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&i) {
                        let _ = write!(out, ";{}", base + i - NamedColor::DimBlack as usize);
                    }
                    // Foreground/Background/Cursor…: varsayılan renk, yazmaya gerek yok.
                }
                Color::Indexed(i) => {
                    let _ = write!(out, ";{};5;{i}", base + 8);
                }
                Color::Spec(rgb) => {
                    let _ = write!(out, ";{};2;{};{};{}", base + 8, rgb.r, rgb.g, rgb.b);
                }
            }
        }

        let mut out = String::new();
        let mut style: Option<(Color, Color, Flags)> = None;
        let mask = Flags::BOLD | Flags::ITALIC | Flags::DIM | Flags::INVERSE | Flags::STRIKEOUT | Flags::HIDDEN | Flags::ALL_UNDERLINES;
        let mut l = first;
        while l <= last {
            let row = &grid[l];
            let wraps = row[Column(cols - 1)].flags.contains(Flags::WRAPLINE);
            // Satır sonundaki boşluklar (arka planı olmayan) yazılmaz.
            let mut end = cols;
            if !wraps {
                while end > 0 {
                    let c = &row[Column(end - 1)];
                    if (c.c == ' ' || c.c == '\0') && c.bg == Color::Named(NamedColor::Background) && !c.flags.contains(Flags::INVERSE) {
                        end -= 1;
                    } else {
                        break;
                    }
                }
            }
            for col in 0..end {
                let cell = &row[Column(col)];
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                    continue;
                }
                let st = (cell.fg, cell.bg, cell.flags & mask);
                if style != Some(st) {
                    out.push_str("\x1b[0");
                    let f = st.2;
                    for (flag, code) in [
                        (Flags::BOLD, ";1"),
                        (Flags::DIM, ";2"),
                        (Flags::ITALIC, ";3"),
                        (Flags::INVERSE, ";7"),
                        (Flags::HIDDEN, ";8"),
                        (Flags::STRIKEOUT, ";9"),
                    ] {
                        if f.contains(flag) {
                            out.push_str(code);
                        }
                    }
                    if f.intersects(Flags::ALL_UNDERLINES) {
                        out.push_str(";4");
                    }
                    sgr_color(&mut out, st.0, true);
                    sgr_color(&mut out, st.1, false);
                    out.push('m');
                    style = Some(st);
                }
                out.push(if cell.c == '\0' { ' ' } else { cell.c });
                if let Some(extra) = cell.zerowidth() {
                    out.extend(extra.iter());
                }
            }
            if !wraps {
                if style.is_some_and(|s| s.1 != Color::Named(NamedColor::Background) || !s.2.is_empty()) {
                    out.push_str("\x1b[0m");
                    style = None;
                }
                out.push_str("\r\n");
            }
            l += 1;
        }
        out.push_str("\x1b[0m");
        Some(out)
    }

    // --- Yol tamamlama ----------------------------------------------------------

    /// Bir satırın `from..to` sütunlarındaki metin (geniş karakter boşlukları atlanır).
    fn row_text(term: &Term<Listener>, line: Line, from: usize, to: usize) -> String {
        let row = &term.grid()[line];
        (from..to.min(term.columns()))
            .map(|c| &row[Column(c)])
            .filter(|cell| !cell.flags.contains(Flags::WIDE_CHAR_SPACER))
            .map(|cell| cell.c)
            .collect()
    }

    /// Komut satırının başını kaydeder: imlecin bulunduğu satırda imleçten önceki metin.
    fn record_prompt(&mut self) {
        let term = self.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        let p = term.grid().cursor.point;
        let text = Self::row_text(&term, p.line, 0, p.column.0);
        drop(term);
        self.comp.pending = false;
        self.comp.prompt = (!text.trim().is_empty()).then_some((text, p.column.0));
    }

    /// Komut satırında yazılmış, imleçten önceki metin (komut satırı bulunamazsa `None`).
    fn command_line(&self) -> Option<String> {
        if !self.comp.at_prompt || self.comp.pending {
            return None;
        }
        let (prompt, col) = self.comp.prompt.as_ref()?;
        let term = self.term.lock();
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        let cursor = term.grid().cursor.point;
        let top = term.grid().topmost_line();
        // Uzun komutlar alt satırlara taşar: komut satırının başını yukarı doğru ara.
        let mut line = cursor.line;
        let start = loop {
            if Self::row_text(&term, line, 0, *col) == *prompt {
                break line;
            }
            if line <= top || cursor.line.0 - line.0 >= 20 {
                return None;
            }
            line -= 1;
        };
        let mut out = String::new();
        let mut l = start;
        while l <= cursor.line {
            let from = if l == start { *col } else { 0 };
            let to = if l == cursor.line { cursor.column.0 } else { term.columns() };
            out.push_str(&Self::row_text(&term, l, from, to));
            l += 1;
        }
        Some(out)
    }

    /// Önerileri yeniler (çizimden önce; yalnızca komut satırındayken iş yapar).
    fn refresh_completion(&mut self, window: &Window) {
        let line = if self.focus.is_focused(window) && self.find.is_none() { self.command_line() } else { None };
        let Some(line) = line else {
            self.comp.current = None;
            return;
        };
        if self.comp.dismissed.as_deref() == Some(line.as_str()) {
            self.comp.current = None;
            return;
        }
        self.comp.dismissed = None;
        let Some(cwd) = self.cwd.clone() else { return };
        let home = Settings::home_dir();
        let cache = &mut self.comp.cache;
        let next = crate::complete::complete(&line, &cwd, home.as_deref(), &mut |dir| {
            if let Some((d, entries)) = cache.as_ref()
                && d == dir
            {
                return Some(entries.clone());
            }
            let entries = crate::complete::read_dir(dir)?;
            *cache = Some((dir.to_path_buf(), entries.clone()));
            Some(entries)
        });
        let same = matches!((&self.comp.current, &next), (Some(a), Some(b)) if a.dir == b.dir && a.prefix == b.prefix);
        if !same {
            self.comp.selected = 0;
            self.comp.navigated = false;
        }
        self.comp.current = next;
    }

    /// Liste açıkken tuşlar: Tab kabul eder, ↑/↓ seçer, Esc kapatır; ok tuşlarıyla
    /// seçim yapıldıysa Enter de kabul eder. İşlenmeyen tuşlar kabuğa gider.
    fn comp_key(&mut self, key: &str, shift: bool, other_mods: bool, cx: &mut Context<Self>) -> bool {
        let Some(c) = &self.comp.current else { return false };
        if other_mods {
            return false;
        }
        let n = c.entries.len();
        match key {
            "tab" if !shift => self.accept_completion(self.comp.selected, cx),
            "tab" | "up" => {
                self.comp.selected = (self.comp.selected + n - 1) % n;
                self.comp.navigated = true;
                cx.notify();
            }
            "down" => {
                self.comp.selected = (self.comp.selected + 1) % n;
                self.comp.navigated = true;
                cx.notify();
            }
            "enter" if !shift && self.comp.navigated => self.accept_completion(self.comp.selected, cx),
            "escape" => {
                self.comp.dismissed = self.command_line();
                self.comp.current = None;
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    /// Seçilen öğeyi yazar: imleçteki kelimeyi silip yerine tam yolu koyar.
    fn accept_completion(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(c) = self.comp.current.take() else { return };
        let Some(entry) = c.entries.get(index) else { return };
        let mut bytes = vec![0x7f; c.token.chars().count()];
        bytes.extend_from_slice(c.replacement(entry).as_bytes());
        self.comp.selected = 0;
        self.comp.navigated = false;
        self.input(bytes, cx);
    }

    fn completion_popup(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let c = self.comp.current.as_ref()?;
        let l = self.layout?;
        let cursor = self.cursor_bounds()?;
        let t = cx.global::<Settings>().theme.clone();
        const ROW_H: f32 = 26.;
        const VISIBLE: usize = 8;
        const WIDTH: f32 = 340.;
        let n = c.entries.len();
        let shown = n.min(VISIBLE);
        let first = self.comp.selected.saturating_sub(VISIBLE - 1).min(n - shown);
        let height = shown as f32 * ROW_H + 30.;
        let area = l.area;
        let rel_x = (cursor.origin.x - area.origin.x - px(c.prefix.chars().count() as f32 * f32::from(l.cell_w)))
            .min(area.size.width - px(WIDTH + 8.))
            .max(px(4.));
        let below = cursor.origin.y - area.origin.y + l.line_h + px(2.);
        let rel_y = if below + px(height) > area.size.height {
            (cursor.origin.y - area.origin.y - px(height + 2.)).max(px(0.))
        } else {
            below
        };
        let hint = crate::i18n::t("Tab: tamamla · ↑↓ seç · Esc", "Tab: complete · ↑↓ select · Esc", "Tab: vervollständigen · ↑↓ · Esc");
        let rows = c.entries[first..first + shown].iter().enumerate().map(|(i, e)| {
            let index = first + i;
            let active = index == self.comp.selected;
            let cut = e.name.char_indices().nth(c.prefix.chars().count()).map_or(e.name.len(), |(b, _)| b);
            let (matched, rest) = e.name.split_at(cut);
            div()
                .id(("comp", index))
                .h(px(ROW_H))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(5.))
                .cursor_pointer()
                .when(active, |d| d.bg(t.ui_accent.opacity(0.14)))
                .when(!active, |d| d.hover(|s| s.bg(t.ui_hover)))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| this.accept_completion(index, cx)))
                .child(
                    crate::icons::element(if e.is_dir { 0xE8B7 } else { 0xE8A5 }, 13.)
                        .text_color(if e.is_dir { t.ui_accent } else { t.ui_muted }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .flex()
                        .child(div().text_color(t.ui_text).font_weight(FontWeight::SEMIBOLD).child(matched.to_string()))
                        .child(div().text_color(t.ui_text).child(if e.is_dir { format!("{rest}{}", c.sep) } else { rest.to_string() })),
                )
        });
        Some(
            div()
                .absolute()
                .left(rel_x)
                .top(rel_y)
                .w(px(WIDTH))
                .p(px(4.))
                .flex()
                .flex_col()
                .rounded(px(8.))
                .bg(t.ui_menu)
                .border_1()
                .border_color(t.ui_border)
                .shadow_lg()
                .text_size(px(12.5))
                .font_family(crate::icons::UI_FONT)
                .cursor(CursorStyle::Arrow)
                .children(rows)
                .child(
                    div()
                        .h(px(22.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(10.5))
                        .text_color(t.ui_muted)
                        .child(hint)
                        .child(format!("{}/{}", self.comp.selected + 1, n)),
                )
                .into_any_element(),
        )
    }

    // --- Olaylar ---------------------------------------------------------------

    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &ev.keystroke;
        let m = &ks.modifiers;
        let key = ks.key.to_ascii_lowercase();
        let ctrl_only = m.control && !m.alt && !m.shift;
        let ctrl_shift = m.control && m.shift && !m.alt;

        if self.comp_key(&key, m.shift, m.control || m.alt || m.platform, cx) {
            cx.stop_propagation();
            return;
        }
        if (key == "enter" && !m.shift && !m.alt) || (key == "c" && ctrl_only) {
            self.comp.at_prompt = false;
            self.comp.current = None;
        }

        // macOS: Cmd+C / Cmd+V (Ctrl+C kesme sinyali olarak kalır).
        let cmd_only = m.platform && !m.control && !m.alt && !m.shift;
        if cfg!(target_os = "macos") && cmd_only && (key == "c" || key == "v") {
            if key == "c" {
                self.copy(cx);
            } else {
                self.paste(cx);
            }
            cx.stop_propagation();
            return;
        }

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
        self.refresh_completion(window);
        let popup = self.completion_popup(cx);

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
            .children(popup)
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
