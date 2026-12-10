//! Çalışma alanı: solda **gruplar**, üstte seçili grubun **sekmeleri**, sağda **AI asistan
//! paneli**. Her sekme bir **bölme ağacıdır** (sağa/aşağı bölünebilir); bölmede bir terminal
//! ya da bir dosya durur.
//!
//! Grup, bir arada çalıştığın sekmelerin kümesidir (ör. "reyminal" grubunda farklı
//! klasörlerde sekmeler). Terminaller `cd` ile serbestçe gezer; sekme adı ve git dalı
//! odaktaki bölmenin klasörünü takip eder.
//!
//! Kaynak kuralı: uygulama yeniden açılınca her şey son hâliyle geri gelir ama kabuklar
//! uykudadır, dosyalar okunmamıştır; yalnızca açılan sekme uyanır.

mod pane;
mod keys_view;
mod settings_view;
mod view;

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Path, PathBuf},
    time::Duration,
};

use gpui::{
    px, App, ClipboardItem, Context, Entity, EntityId, FocusHandle, Focusable, Hsla, KeyDownEvent, PathPromptOptions,
    Pixels, Point, PromptLevel, SharedString, Subscription, Task, Window, prelude::*,
};
use serde::{Deserialize, Serialize};

use crate::{
    ai::{self, Insight},
    editor::{FileEvent, FileView},
    git,
    i18n::{self, pick},
    input::{InputEvent, TextInput},
    settings::Settings,
    settings::step_zoom,
    terminal::{Backend, TerminalEvent, TerminalView},
};
pub use pane::{Axis, Content, LastCommand, Node, Pane, SavedNode};

/// Bu süreden uzun süren komut arka planda bitince haber verilir.
const LONG_COMMAND_MS: u64 = 10_000;

/// Pencere arkadaysa görev çubuğundaki simgeyi, pencere öne gelene kadar yanıp söndürür
/// (Windows'un kendi zamanlayıcısıyla; bizim tarafta iş yok).
#[cfg(windows)]
fn flash_taskbar(window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    #[repr(C)]
    struct FlashInfo {
        size: u32,
        hwnd: isize,
        flags: u32,
        count: u32,
        timeout: u32,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn FlashWindowEx(info: *const FlashInfo) -> i32;
    }
    let Ok(handle) = HasWindowHandle::window_handle(window) else { return };
    if let RawWindowHandle::Win32(h) = handle.as_raw() {
        // FLASHW_TRAY | FLASHW_TIMERNOFG
        let info = FlashInfo { size: std::mem::size_of::<FlashInfo>() as u32, hwnd: h.hwnd.get(), flags: 0x2 | 0xC, count: 0, timeout: 0 };
        unsafe {
            FlashWindowEx(&info);
        }
    }
}

/// Linux/macOS: görev çubuğu bildirimi yok (sekmedeki işaret yeterli).
#[cfg(not(windows))]
fn flash_taskbar(_window: &Window) {}

/// Grup ve sekmelere atanabilen renkler.
/// Grup/sekme renkleri: canlı ve net (parıltı efekti yok, düz renk).
pub const PALETTE: [u32; 8] = [0xf59e0b, 0x3b82f6, 0x22c55e, 0xef4444, 0x8b5cf6, 0x14b8a6, 0xf97316, 0xec4899];

/// Kısa süre kullanılan soluk paletten seçilmiş renkleri canlı karşılığına çevirir.
fn vivid(c: u32) -> u32 {
    const MUTED: [u32; 8] = [0xc9a46e, 0x7f9bb3, 0x8fae8a, 0xb88a84, 0x9d8fb0, 0x7fa8a3, 0xb59a7a, 0x9aa0a8];
    MUTED.iter().position(|m| *m == c).map_or(c, |i| PALETTE[i])
}

/// Seçilebilen simgeler (Segoe Fluent Icons).
pub const ICONS: [u32; 12] =
    [0xE943, 0xE774, 0xE753, 0xE8EA, 0xE99A, 0xE713, 0xE8B7, 0xE734, 0xE7FC, 0xE945, 0xEB51, 0xE719];

pub fn hex(h: u32) -> Hsla {
    crate::theme::hsla(alacritty_terminal::vte::ansi::Rgb { r: (h >> 16) as u8, g: (h >> 8) as u8, b: h as u8 })
}

fn auto_color(dir: &Path) -> u32 {
    let mut h = DefaultHasher::new();
    dir.to_string_lossy().to_lowercase().hash(&mut h);
    PALETTE[(h.finish() % PALETTE.len() as u64) as usize]
}

fn home_dir() -> PathBuf {
    Settings::home_dir().unwrap_or_else(|| PathBuf::from(if cfg!(windows) { "C:\\" } else { "/" }))
}

fn is_home(dir: &Path) -> bool {
    let h = home_dir();
    dir.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(h.to_string_lossy().trim_end_matches('\\'))
}

fn folder_name(dir: &Path) -> SharedString {
    if is_home(dir) {
        return "~".into();
    }
    dir.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| dir.to_string_lossy().into_owned())
        .into()
}

/// Dosya aramasında atlanan (büyük, üretilmiş) klasörler.
const SKIP_DIRS: &[&str] = &[
    ".git", "target", "node_modules", ".venv", "venv", "__pycache__", "dist", "build", ".next", "out", "bin", "obj",
    ".idea", ".vs", ".cache", ".gradle",
];
const MAX_FILES: usize = 30_000;

/// Klasördeki dosyalar (göreli yol). Yalnızca arama açılınca, arka planda bir kez çalışır.
fn list_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            let path = e.path();
            if ft.is_dir() {
                let name = e.file_name();
                if !SKIP_DIRS.iter().any(|s| name.eq_ignore_ascii_case(s)) {
                    stack.push(path);
                }
            } else if ft.is_file() {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push(rel.to_path_buf());
                }
                if out.len() >= MAX_FILES {
                    return out;
                }
            }
        }
    }
    out.sort();
    out
}

// --- Kalıcı durum -----------------------------------------------------------------

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct SavedState {
    active_group: usize,
    sidebar_open: Option<bool>,
    panel_open: Option<bool>,
    groups: Vec<SavedGroup>,
}

/// Bir grup; "yapılandırma olarak kaydet" de bu biçimi kullanır.
#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
pub struct SavedGroup {
    name: Option<String>,
    color: Option<u32>,
    icon: Option<u32>,
    active_tab: usize,
    tabs: Vec<SavedTab>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
#[serde(default)]
struct SavedTab {
    /// Eski sürümlerle uyum: bölme düzeni yoksa bu klasörde bir terminal açılır.
    dir: PathBuf,
    name: Option<String>,
    color: Option<u32>,
    icon: Option<u32>,
    pinned: bool,
    /// Odaktaki bölmenin sırası.
    focused: usize,
    layout: Option<SavedNode>,
}

fn state_path() -> Option<PathBuf> {
    Settings::config_dir().map(|d| d.join("workspace.toml"))
}

pub fn launch_dir() -> Option<PathBuf> {
    Settings::config_dir().map(|d| d.join("launch"))
}

// --- Kayıtlı komutlar (Warp'taki "workflows" gibi) ----------------------------------

const SNIPPETS_HEADER: &str = "# Reyminal — kayıtlı komutlar. Arama çubuğunda (Ctrl+Shift+P) adıyla bulup çalıştırırsın.\n\
# Elle de ekleyebilirsin:\n\
#\n\
# [[snippet]]\n\
# name = \"Testleri çalıştır\"\n\
# command = \"cargo test\"\n\n";

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct SnippetFile {
    snippet: Vec<Snippet>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Snippet {
    pub name: String,
    pub command: String,
}

fn snippets_path() -> Option<PathBuf> {
    Settings::config_dir().map(|d| d.join("snippets.toml"))
}

pub fn load_snippets() -> Vec<Snippet> {
    snippets_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|t| toml::from_str::<SnippetFile>(&t).ok())
        .map(|f| f.snippet)
        .unwrap_or_default()
}

/// Komutu listeye ekler (zaten varsa eklemez). Dosyanın yorum başlığı korunur.
fn save_snippet(command: &str) -> Result<bool, String> {
    let path = snippets_path().ok_or(i18n::t("Ayar klasörü bulunamadı", "Settings folder not found", "Einstellungsordner nicht gefunden"))?;
    let mut list = load_snippets();
    if list.iter().any(|s| s.command == command) {
        return Ok(false);
    }
    let name: String = command.chars().take(48).collect();
    list.push(Snippet { name, command: command.to_string() });
    let body = toml::to_string(&SnippetFile { snippet: list }).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    std::fs::write(&path, format!("{SNIPPETS_HEADER}{body}")).map_err(|e| e.to_string())?;
    Ok(true)
}

// --- Sekme ve grup ------------------------------------------------------------------

/// Sekmenin AI paneli durumu (kaydedilmez).
#[derive(Default)]
pub enum AiState {
    #[default]
    Idle,
    Loading,
    Done { insight: Insight, done: Vec<bool> },
    Failed(SharedString),
}

pub struct Tab {
    root: Node,
    focused: u64,
    /// Odaktaki bölme tam ekran mı (Ctrl+Shift+Enter).
    zoomed: bool,
    name: Option<SharedString>,
    color: Option<u32>,
    icon: Option<u32>,
    pinned: bool,
    ai: AiState,
}

impl Tab {
    fn new(pane: Pane) -> Self {
        Self {
            focused: pane.id,
            root: Node::Leaf(pane),
            zoomed: false,
            name: None,
            color: None,
            icon: None,
            pinned: false,
            ai: AiState::Idle,
        }
    }

    fn from_saved(s: SavedTab, next_id: &mut u64) -> Option<Self> {
        let layout = s.layout.unwrap_or(SavedNode::Terminal { dir: s.dir, name: None, history: None });
        let root = Node::restore(layout, next_id)?;
        let leaves = root.leaves();
        let focused = leaves.get(s.focused).or(leaves.first()).map(|p| p.id)?;
        Some(Self {
            root,
            focused,
            zoomed: false,
            name: s.name.map(Into::into),
            color: s.color.map(vivid),
            icon: s.icon,
            pinned: s.pinned,
            ai: AiState::Idle,
        })
    }

    fn saved(&self) -> SavedTab {
        SavedTab {
            dir: self.dir().to_path_buf(),
            name: self.name.as_ref().map(|n| n.to_string()),
            color: self.color,
            icon: self.icon,
            pinned: self.pinned,
            focused: self.root.leaves().iter().position(|p| p.id == self.focused).unwrap_or(0),
            layout: Some(self.root.saved()),
        }
    }

    pub fn focused_pane(&self) -> &Pane {
        self.root.find(self.focused).unwrap_or_else(|| self.root.leaves()[0])
    }

    pub fn panes(&self) -> Vec<&Pane> {
        self.root.leaves()
    }

    pub fn dir(&self) -> &Path {
        &self.focused_pane().dir
    }

    /// Sekmenin "ana" klasörü: ilk terminalinin klasörü (dosya bölmesine odaklanınca grup
    /// adı ve renk değişmesin diye).
    pub fn home(&self) -> &Path {
        self.panes().into_iter().find(|p| p.is_terminal()).map_or_else(|| self.dir(), |p| p.dir.as_path())
    }

    pub fn branch(&self) -> Option<SharedString> {
        self.focused_pane().branch.clone()
    }

    /// Özetlenecek terminal: odaktaki bölme terminalse o, değilse sekmedeki ilk uyanık terminal.
    fn ai_terminal(&self) -> Option<&Entity<TerminalView>> {
        self.focused_pane().term().or_else(|| self.panes().into_iter().find_map(Pane::term))
    }

    fn dirty_files(&self, cx: &App) -> Vec<Entity<FileView>> {
        self.panes().into_iter().filter(|p| p.is_dirty(cx)).filter_map(|p| p.file_view().cloned()).collect()
    }

    /// Sekme adı: kullanıcı verdiyse o, yoksa odaktaki bölmenin adı.
    fn label(&self, cx: &App) -> SharedString {
        self.name.clone().unwrap_or_else(|| self.focused_pane().label(cx))
    }

    fn color(&self) -> Hsla {
        hex(self.color.unwrap_or_else(|| auto_color(self.home())))
    }

    fn is_awake(&self) -> bool {
        self.panes().iter().any(|p| p.is_awake())
    }

    fn needs_attention(&self) -> bool {
        self.panes().iter().any(|p| p.attention)
    }
}

pub struct Group {
    name: Option<SharedString>,
    color: Option<u32>,
    icon: Option<u32>,
    tabs: Vec<Tab>,
    active_tab: usize,
}

impl Group {
    fn from_saved(s: SavedGroup, next_id: &mut u64) -> Option<Self> {
        let tabs: Vec<Tab> = s.tabs.into_iter().filter_map(|t| Tab::from_saved(t, next_id)).collect();
        (!tabs.is_empty()).then(|| Self {
            name: s.name.map(Into::into),
            color: s.color.map(vivid),
            icon: s.icon,
            active_tab: s.active_tab.min(tabs.len() - 1),
            tabs,
        })
    }

    fn saved(&self) -> SavedGroup {
        SavedGroup {
            name: self.name.as_ref().map(|n| n.to_string()),
            color: self.color,
            icon: self.icon,
            active_tab: self.active_tab,
            tabs: self.tabs.iter().map(Tab::saved).collect(),
        }
    }

    /// Grup adı: kullanıcı verdiyse o, yoksa ilk sekmenin klasörü.
    /// Grubun adını ve rengini veren sekme: terminali olan ilk sekme (dosya sekmesi öne
    /// alınınca grup adı değişmesin).
    fn home_tab(&self) -> Option<&Tab> {
        self.tabs.iter().find(|t| t.panes().iter().any(|p| p.is_terminal())).or(self.tabs.first())
    }

    fn label(&self) -> SharedString {
        self.name.clone().unwrap_or_else(|| self.home_tab().map(|t| folder_name(t.home())).unwrap_or_default())
    }

    fn color(&self) -> Hsla {
        match (self.color, self.home_tab()) {
            (Some(c), _) => hex(c),
            (None, Some(t)) => t.color(),
            (None, None) => hex(PALETTE[0]),
        }
    }

    fn active(&self) -> Option<&Tab> {
        self.tabs.get(self.active_tab)
    }

    fn is_awake(&self) -> bool {
        self.tabs.iter().any(Tab::is_awake)
    }
}

// --- Etkileşim durumu -------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
pub enum Target {
    Group(usize),
    Tab(usize, usize),
    Pane(usize, usize, u64),
}

/// Bölme ayırıcısı sürükleniyor.
struct Drag {
    g: usize,
    t: usize,
    split: u64,
    index: usize,
    axis: Axis,
    start: Pixels,
    sizes: Vec<f32>,
    extent: Pixels,
}

struct Menu {
    target: Target,
    position: Point<Pixels>,
    generation: u64,
}

struct Rename {
    target: Target,
    input: Entity<TextInput>,
    _sub: Subscription,
}

#[derive(Clone, Copy, PartialEq)]
enum PaletteMode {
    All,
    Files,
}

struct Palette {
    input: Entity<TextInput>,
    selected: usize,
    mode: PaletteMode,
    launch_configs: Vec<(String, PathBuf)>,
    snippets: Vec<Snippet>,
    /// Arama kökü ve altındaki dosyalar (arka planda toplanır).
    root: PathBuf,
    files: Option<Vec<PathBuf>>,
    _sub: Subscription,
    _task: Task<()>,
}

/// Menülerden, paletten ve kısayollardan tetiklenen tüm işler.
#[derive(Clone)]
pub enum Action {
    ActivateGroup(usize),
    ActivateTab(usize, usize),
    NewTab,
    NewGroup,
    CloseTab(usize, usize),
    CloseOtherTabs(usize, usize),
    CloseGroup(usize),
    CloseOtherGroups(usize),
    ClosePane(usize, usize, u64),
    Split(Axis),
    CyclePane(isize),
    ToggleZoom,
    FindInTerminal,
    OpenConfigFile,
    CloseSettings,
    /// (bölüm, anahtar, TOML değeri; None = varsayılana dön)
    SetConfig(&'static str, &'static str, Option<String>),
    OpenFile(PathBuf, Option<usize>),
    OpenFileDialog,
    OpenFilePalette,
    ReopenClosed,
    Rename(Target),
    TogglePin(usize, usize),
    MoveTab(usize, usize, isize),
    /// Sürükle-bırak: (kaynak grup, kaynak sekme, hedef grup, hedef sıra; None = sona).
    DropTab(usize, usize, usize, Option<usize>),
    MoveGroup(usize, isize),
    TabToNewGroup(usize, usize),
    SetColor(Target, Option<u32>),
    SetIcon(Target, Option<u32>),
    CopyDir(usize, usize),
    CopyBranch(usize, usize),
    CopyTitle(usize, usize),
    CopyPaneTitle(usize, usize),
    CopyOutput(usize, usize),
    Summarize(usize, usize),
    ToggleStep(usize, usize, usize),
    SaveConfig(usize),
    Launch(PathBuf),
    RunCommand(String),
    SaveSnippet(String),
    EditSnippets,
    /// Kısayol değiştirme: tuş kaydını başlatır / bitirir.
    RecordKey(Option<crate::keymap::Command>),
    /// Kısayolu varsayılana döndürür.
    ResetKey(crate::keymap::Command),
    /// Tüm kısayolları varsayılana döndürür.
    ResetAllKeys,
    ToggleSidebar,
    TogglePanel,
    OpenSettings,
    /// Ayarları kısayollar sayfasında açar.
    OpenKeys,
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

pub struct Workspace {
    groups: Vec<Group>,
    active: usize,
    sidebar_open: bool,
    panel_open: bool,
    settings_open: bool,
    settings_page: settings_view::SettingsPage,
    all_fonts: bool,
    opacity_drag: bool,
    opacity_track: std::rc::Rc<std::cell::Cell<gpui::Bounds<Pixels>>>,
    backdrop_applied: Option<gpui::WindowBackgroundAppearance>,
    /// Ctrl+tekerlek birikimi (dokunmatik yüzeyde küçük adımlar).
    zoom_acc: f32,
    /// Ayarlarda yeni tuşu beklenen komut.
    recording: Option<crate::keymap::Command>,
    /// Son kısayol değişikliğinin notu (çakışma vb.).
    key_note: Option<(crate::keymap::Command, SharedString)>,
    key_search: Option<Entity<TextInput>>,
    focus: FocusHandle,
    subs: HashMap<EntityId, Subscription>,
    spawn_error: Option<SharedString>,
    last_title: SharedString,
    menu: Option<Menu>,
    menu_generation: u64,
    rename: Option<Rename>,
    palette: Option<Palette>,
    toast: Option<(SharedString, u64)>,
    next_pane: u64,
    /// Kapatılan sekmeler (geri açmak için; en fazla 20).
    closed: Vec<(usize, SavedTab)>,
    drag: Option<Drag>,
    /// Bölme gruplarının son çizildiği alanlar (ayırıcı sürüklerken oran hesabı için).
    split_bounds: std::rc::Rc<std::cell::RefCell<HashMap<u64, gpui::Bounds<Pixels>>>>,
}

impl Workspace {
    pub fn new(initial_dir: Option<PathBuf>, command: Option<String>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let saved: SavedState = state_path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| toml::from_str(&t).ok())
            .unwrap_or_default();
        let mut next_pane = 0;
        // Hiçbir bölmeye ait olmayan eski çıktı kayıtlarını arka planda temizle.
        let mut keep = Vec::new();
        for g in &saved.groups {
            for t in &g.tabs {
                if let Some(l) = &t.layout {
                    l.history_ids(&mut keep);
                }
            }
        }
        std::thread::spawn(move || crate::history::cleanup(&keep.into_iter().collect()));
        let groups: Vec<Group> = saved.groups.into_iter().filter_map(|g| Group::from_saved(g, &mut next_pane)).collect();
        let active = saved.active_group.min(groups.len().saturating_sub(1));

        let mut this = Self {
            groups,
            active,
            sidebar_open: saved.sidebar_open.unwrap_or(true),
            panel_open: saved.panel_open.unwrap_or(true),
            focus: cx.focus_handle(),
            subs: HashMap::new(),
            spawn_error: None,
            last_title: SharedString::default(),
            menu: None,
            menu_generation: 0,
            rename: None,
            palette: None,
            toast: None,
            next_pane,
            closed: Vec::new(),
            drag: None,
            settings_open: false,
            settings_page: Default::default(),
            all_fonts: false,
            opacity_drag: false,
            opacity_track: Default::default(),
            backdrop_applied: None,
            zoom_acc: 0.,
            recording: None,
            key_note: None,
            key_search: None,
            split_bounds: Default::default(),
        };

        // Arayüz yakınlaştırması: ayar değişince pencereye uygulanır.
        let zoom = cx.global::<Settings>().ui_zoom;
        window.set_ui_zoom(zoom, cx);
        cx.observe_global_in::<Settings>(window, |_, window, cx| {
            let zoom = cx.global::<Settings>().ui_zoom;
            if (window.ui_zoom() - zoom).abs() > f32::EPSILON {
                window.set_ui_zoom(zoom, cx);
            }
        })
        .detach();

        // Windows açık/koyu tema: "system" modunda izlenir (olay ile; yoklama yok).
        let dark = |w: &Window| matches!(w.appearance(), gpui::WindowAppearance::Dark | gpui::WindowAppearance::VibrantDark);
        crate::settings::SYSTEM_DARK.store(dark(window), std::sync::atomic::Ordering::Relaxed);
        if cx.global::<Settings>().theme_mode == crate::settings::ThemeMode::System {
            Settings::reload(cx);
        }
        cx.observe_window_appearance(window, move |_, window, cx| {
            crate::settings::SYSTEM_DARK.store(dark(window), std::sync::atomic::Ordering::Relaxed);
            if cx.global::<Settings>().theme_mode == crate::settings::ThemeMode::System {
                Settings::reload(cx);
            }
        })
        .detach();

        // Kapat düğmesi / Alt+F4: pencere kapanmadan önce terminal çıktıları kaydedilir.
        let ws = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = ws.update(cx, |this, cx| this.save_all_history(cx));
            true
        });

        if initial_dir.is_some() || command.is_some() || this.groups.is_empty() {
            this.new_group(initial_dir, command.as_deref(), window, cx);
        } else {
            this.activate_tab(this.active, this.groups[this.active].active_tab, window, cx);
        }
        this
    }

    fn save(&self) {
        let Some(path) = state_path() else { return };
        let state = SavedState {
            active_group: self.active,
            sidebar_open: Some(self.sidebar_open),
            panel_open: Some(self.panel_open),
            groups: self.groups.iter().map(Group::saved).collect(),
        };
        if let Ok(text) = toml::to_string(&state) {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path, text);
        }
    }

    /// Bir terminal bölmesinin çıktısını kaydeder (dosyaya yazma arka planda).
    fn save_history(&mut self, g: usize, t: usize, id: u64, cx: &mut Context<Self>) {
        let Some(pane) = self.tab_mut(g, t).and_then(|tab| tab.root.find_mut(id)) else { return };
        let Some(term) = pane.term().cloned() else { return };
        let Some(text) = term.read(cx).dump_ansi() else { return };
        let new = pane.history.is_none();
        let hid = pane.history.get_or_insert_with(crate::history::new_id).clone();
        if new {
            self.save();
        }
        cx.background_spawn(async move { crate::history::store(&hid, &text) }).detach();
    }

    /// Pencere kapanırken: açık bütün terminallerin çıktısını hemen kaydeder.
    pub fn save_all_history(&mut self, cx: &mut Context<Self>) {
        let mut jobs = Vec::new();
        for group in &mut self.groups {
            for tab in &mut group.tabs {
                let ids: Vec<u64> = tab.panes().iter().filter(|p| p.term().is_some()).map(|p| p.id).collect();
                for id in ids {
                    let Some(pane) = tab.root.find_mut(id) else { continue };
                    let Some(text) = pane.term().and_then(|term| term.read(cx).dump_ansi()) else { continue };
                    let hid = pane.history.get_or_insert_with(crate::history::new_id).clone();
                    jobs.push((hid, text));
                }
            }
        }
        for (hid, text) in jobs {
            crate::history::store(&hid, &text);
        }
        self.save();
    }

    fn alloc_id(&mut self) -> u64 {
        self.next_pane += 1;
        self.next_pane
    }

    fn active_tab(&self) -> Option<&Tab> {
        self.groups.get(self.active).and_then(Group::active)
    }

    fn tab(&self, g: usize, t: usize) -> Option<&Tab> {
        self.groups.get(g).and_then(|gr| gr.tabs.get(t))
    }

    fn tab_mut(&mut self, g: usize, t: usize) -> Option<&mut Tab> {
        self.groups.get_mut(g).and_then(|gr| gr.tabs.get_mut(t))
    }

    fn focus_active(&self, window: &mut Window, cx: &mut Context<Self>) {
        let pane = self.active_tab().map(Tab::focused_pane);
        match (pane.and_then(Pane::term), pane.and_then(Pane::file_view)) {
            (Some(term), _) => window.focus(&term.focus_handle(cx)),
            (_, Some(file)) => window.focus(&file.read(cx).focus_handle()),
            _ => window.focus(&self.focus),
        }
    }

    fn show_toast(&mut self, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let generation = self.menu_generation.wrapping_add(1);
        self.menu_generation = generation;
        self.toast = Some((text.into(), generation));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(2200)).await;
            let _ = this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|(_, g)| *g == generation) {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    // --- Uyandırma ve olaylar -----------------------------------------------------

    /// Sekmedeki tüm bölmeleri uyandırır (kabukları başlatır, dosyaları okur).
    fn wake_tab(&mut self, g: usize, t: usize, command: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tab(g, t) else { return };
        let ids: Vec<u64> = tab.panes().iter().filter(|p| !p.is_awake()).map(|p| p.id).collect();
        for id in ids {
            self.wake_pane(g, t, id, command, window, cx);
        }
    }

    fn wake_pane(&mut self, g: usize, t: usize, id: u64, command: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pane) = self.tab(g, t).and_then(|tab| tab.root.find(id)) else { return };
        match &pane.content {
            Content::Terminal(None) => {
                // Önceki oturumun çıktısı (varsa) kabuktan önce ekrana basılır.
                let restore = pane.history.as_deref().and_then(|h| {
                    let mut bytes = crate::history::load(h)?;
                    bytes.extend_from_slice(crate::history::separator(crate::history::modified(h)).as_bytes());
                    Some(bytes)
                });
                let backend = match Backend::spawn(Some(pane.dir.clone()), command, restore.as_deref(), cx.global::<Settings>()) {
                    Ok(b) => b,
                    Err(e) => {
                        self.spawn_error = Some(format!("{}: {e}", i18n::t("Kabuk başlatılamadı", "Could not start shell", "Shell konnte nicht gestartet werden")).into());
                        return;
                    }
                };
                self.spawn_error = None;
                let term = cx.new(|cx| TerminalView::new(backend, window, cx));
                self.subs.insert(term.entity_id(), cx.subscribe_in(&term, window, Self::on_terminal_event));
                if let Some(p) = self.tab_mut(g, t).and_then(|tab| tab.root.find_mut(id)) {
                    p.content = Content::Terminal(Some(term));
                }
            }
            Content::File(path, None) => {
                let path = path.clone();
                let file = cx.new(|cx| FileView::open(path.clone(), None, window, cx));
                self.subs.insert(file.entity_id(), cx.subscribe_in(&file, window, Self::on_file_event));
                if let Some(p) = self.tab_mut(g, t).and_then(|tab| tab.root.find_mut(id)) {
                    p.content = Content::File(path, Some(file));
                }
            }
            _ => {}
        }
    }

    fn find_entity(&self, id: EntityId) -> Option<(usize, usize, u64)> {
        for (g, group) in self.groups.iter().enumerate() {
            for (t, tab) in group.tabs.iter().enumerate() {
                if let Some(p) = tab.panes().into_iter().find(|p| p.entity_id() == Some(id)) {
                    return Some((g, t, p.id));
                }
            }
        }
        None
    }

    fn on_terminal_event(&mut self, term: &Entity<TerminalView>, event: &TerminalEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((g, t, id)) = self.find_entity(term.entity_id()) else { return };
        match event {
            TerminalEvent::TitleChanged => cx.notify(),
            TerminalEvent::Prompt(dir) => {
                let Some(pane) = self.tab_mut(g, t).and_then(|tab| tab.root.find_mut(id)) else { return };
                // Her komut satırında dal yeniden okunur (tek küçük dosya; `git checkout`
                // sonrası hemen güncellenir, zamanlayıcı yok).
                pane.branch = git::branch(dir).map(Into::into);
                if &pane.dir != dir {
                    pane.dir = dir.clone();
                    self.save();
                }
                // Komut bitti: çıktıyı kaydet (Claude Code'dan çıkınca kalan "şununla devam
                // et" satırı gibi şeyler kapanıştan sonra da görünsün).
                self.save_history(g, t, id, cx);
                cx.notify();
            }
            TerminalEvent::OpenFile(path, line) => self.open_file(path.clone(), *line, window, cx),
            TerminalEvent::CommandFinished { exit, ms, command } => {
                let visible = g == self.active && self.groups[g].active_tab == t;
                let window_active = window.is_window_active();
                let Some(pane) = self.tab_mut(g, t).and_then(|tab| tab.root.find_mut(id)) else { return };
                pane.last = Some(LastCommand { command: command.clone(), exit: *exit, ms: *ms });
                if *ms >= LONG_COMMAND_MS {
                    if !visible || !window_active {
                        pane.attention = !visible;
                    }
                    if !window_active {
                        flash_taskbar(window);
                    }
                }
                cx.notify();
            }
            TerminalEvent::Exited => self.close_pane(g, t, id, window, cx),
        }
    }

    fn on_file_event(&mut self, file: &Entity<FileView>, event: &FileEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            FileEvent::Changed => cx.notify(),
            FileEvent::Close => {
                if let Some((g, t, id)) = self.find_entity(file.entity_id()) {
                    self.close_pane(g, t, id, window, cx);
                }
            }
        }
    }

    // --- Gruplar, sekmeler, bölmeler ----------------------------------------------

    fn activate_tab(&mut self, g: usize, t: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.groups.get_mut(g) else { return };
        if t >= group.tabs.len() {
            return;
        }
        self.active = g;
        group.active_tab = t;
        for p in group.tabs[t].root.leaves_mut() {
            p.attention = false;
        }
        self.wake_tab(g, t, None, window, cx);
        self.focus_active(window, cx);
        self.save();
        cx.notify();
    }

    fn activate_group(&mut self, g: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(group) = self.groups.get(g) {
            let t = group.active_tab;
            self.activate_tab(g, t, window, cx);
        }
    }

    /// Etkin gruba yeni sekme; odaktaki bölmenin klasöründe açılır.
    fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.groups.is_empty() {
            self.new_group(None, None, window, cx);
            return;
        }
        let dir = self.active_tab().map(|t| t.dir().to_path_buf()).unwrap_or_else(home_dir);
        let id = self.alloc_id();
        let g = self.active;
        let at = (self.groups[g].active_tab + 1).min(self.groups[g].tabs.len());
        let mut tab = Tab::new(Pane::terminal(id, dir));
        // İstenirse yeni sekme etkin sekmenin rengini alır.
        if cx.global::<Settings>().inherit_color
            && let Some(cur) = self.active_tab()
        {
            tab.color = Some(cur.color.unwrap_or_else(|| auto_color(cur.home())));
        }
        self.groups[g].tabs.insert(at, tab);
        self.activate_tab(g, at, window, cx);
    }

    /// Yeni grup; ev klasöründe (ya da verilen klasörde) bir terminalle başlar.
    fn new_group(&mut self, dir: Option<PathBuf>, command: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.alloc_id();
        let tab = Tab::new(Pane::terminal(id, dir.unwrap_or_else(home_dir)));
        self.groups.push(Group { name: None, color: None, icon: None, tabs: vec![tab], active_tab: 0 });
        let g = self.groups.len() - 1;
        self.wake_tab(g, 0, command, window, cx);
        self.activate_tab(g, 0, window, cx);
    }

    /// Kaydedilmemiş dosya varsa sorar; cevaba göre kaydeder ya da vazgeçer, sonra işi
    /// yeniden dener. Sormaya gerek yoksa `true` döner.
    fn confirm_close(&mut self, files: Vec<Entity<FileView>>, retry: Action, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if files.is_empty() {
            return true;
        }
        let names: Vec<String> =
            files.iter().map(|f| f.read(cx).path.file_name().unwrap_or_default().to_string_lossy().into_owned()).collect();
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("{}: {}", i18n::t("Kaydedilmemiş değişiklikler var", "Unsaved changes", "Nicht gespeicherte Änderungen"), names.join(", ")),
            Some(i18n::t("Kapatmadan önce kaydedilsin mi?", "Save before closing?", "Vor dem Schließen speichern?")),
            &[i18n::t("Kaydet", "Save", "Speichern"), i18n::t("Kaydetme", "Don't save", "Nicht speichern"), i18n::t("Vazgeç", "Cancel", "Abbrechen")],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let Ok(choice) = answer.await else { return };
            if choice == 2 {
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                for f in &files {
                    f.update(cx, |f, cx| {
                        if choice == 0 {
                            f.save(cx);
                        } else {
                            f.discard();
                        }
                    });
                }
                this.perform(retry, window, cx);
            });
        })
        .detach();
        false
    }

    fn forget(&mut self, tab: &Tab) {
        for p in tab.panes() {
            if let Some(id) = p.entity_id() {
                self.subs.remove(&id);
            }
        }
    }

    fn close_tab(&mut self, g: usize, t: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tab(g, t) else { return };
        let dirty = tab.dirty_files(cx);
        if !self.confirm_close(dirty, Action::CloseTab(g, t), window, cx) {
            return;
        }
        let group = &mut self.groups[g];
        let tab = group.tabs.remove(t);
        self.closed.push((g, tab.saved()));
        if self.closed.len() > 20 {
            self.closed.remove(0);
        }
        self.forget(&tab);
        drop(tab); // kabuklar burada kapanır
        let group = &mut self.groups[g];
        if group.tabs.is_empty() {
            self.remove_group(g, window, cx);
            return;
        }
        if group.active_tab > t || group.active_tab >= group.tabs.len() {
            group.active_tab = group.active_tab.saturating_sub(1);
        }
        if g == self.active {
            let at = self.groups[g].active_tab;
            self.activate_tab(g, at, window, cx);
        } else {
            self.save();
            cx.notify();
        }
    }

    /// Grubu ve tüm kabuklarını kapatır (soru sorulduysa cevaptan sonra).
    fn close_group(&mut self, g: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.groups.get(g) else { return };
        let dirty: Vec<_> = group.tabs.iter().flat_map(|t| t.dirty_files(cx)).collect();
        if self.confirm_close(dirty, Action::CloseGroup(g), window, cx) {
            self.remove_group(g, window, cx);
        }
    }

    /// Sürüklenen sekmeyi aynı grupta başka sıraya ya da başka bir gruba taşır.
    fn drop_tab(&mut self, fg: usize, ft: usize, tg: usize, to: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if fg >= self.groups.len() || tg >= self.groups.len() || ft >= self.groups[fg].tabs.len() {
            return;
        }
        if fg == tg {
            let group = &mut self.groups[fg];
            let to = to.unwrap_or(group.tabs.len() - 1).min(group.tabs.len() - 1);
            if to == ft {
                return;
            }
            // Etkin sekmeyi kimliğiyle izle (sıralar kayıyor).
            let active_id = group.tabs.get(group.active_tab).map(|x| x.focused);
            let tab = group.tabs.remove(ft);
            group.tabs.insert(to, tab);
            if let Some(id) = active_id {
                group.active_tab = group.tabs.iter().position(|x| x.focused == id).unwrap_or(0);
            }
            self.save();
            cx.notify();
            return;
        }
        // Başka gruba: sekme oraya geçer ve etkin olur. Kaynak grup boşalırsa kaldırılır.
        let tab = self.groups[fg].tabs.remove(ft);
        let target = &mut self.groups[tg];
        let at = to.unwrap_or(target.tabs.len()).min(target.tabs.len());
        target.tabs.insert(at, tab);
        let mut tg = tg;
        if self.groups[fg].tabs.is_empty() {
            self.groups.remove(fg);
            if tg > fg {
                tg -= 1;
            }
        } else {
            let src = &mut self.groups[fg];
            if src.active_tab > ft || src.active_tab >= src.tabs.len() {
                src.active_tab = src.active_tab.saturating_sub(1);
            }
        }
        self.activate_tab(tg, at, window, cx);
        self.save();
    }

    fn remove_group(&mut self, g: usize, window: &mut Window, cx: &mut Context<Self>) {
        if g >= self.groups.len() {
            return;
        }
        let group = self.groups.remove(g);
        for tab in &group.tabs {
            self.forget(tab);
        }
        drop(group);
        if self.groups.is_empty() {
            // Son grup kapandı: uygulama açık kalır, yerine temiz bir terminal açılır.
            self.active = 0;
            self.new_group(None, None, window, cx);
            return;
        }
        if self.active > g || self.active >= self.groups.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.activate_group(self.active, window, cx);
    }

    /// Bölmeyi kapatır; sekmenin son bölmesiyse sekmeyi kapatır.
    fn close_pane(&mut self, g: usize, t: usize, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tab(g, t) else { return };
        if tab.panes().len() <= 1 {
            self.close_tab(g, t, window, cx);
            return;
        }
        let dirty: Vec<_> = tab.root.find(id).filter(|p| p.is_dirty(cx)).and_then(|p| p.file_view().cloned()).into_iter().collect();
        if !self.confirm_close(dirty, Action::ClosePane(g, t, id), window, cx) {
            return;
        }
        let tab = &mut self.groups[g].tabs[t];
        tab.zoomed = false;
        let order: Vec<u64> = tab.panes().iter().map(|p| p.id).collect();
        let Some(pane) = tab.root.remove(id) else { return };
        if tab.focused == id {
            // Odak bir önceki bölmeye (yoksa sonrakine) geçer.
            let i = order.iter().position(|x| *x == id).unwrap_or(0);
            let next = if i > 0 { order[i - 1] } else { order.get(1).copied().unwrap_or(order[0]) };
            tab.focused = next;
        }
        if let Some(eid) = pane.entity_id() {
            self.subs.remove(&eid);
        }
        drop(pane);
        if g == self.active && self.groups[g].active_tab == t {
            self.focus_active(window, cx);
        }
        self.save();
        cx.notify();
    }

    /// Odaktaki bölmeyi böler; yeni bölmede aynı klasörde bir terminal açılır.
    fn split(&mut self, axis: Axis, window: &mut Window, cx: &mut Context<Self>) {
        let (g, Some(t)) = (self.active, self.groups.get(self.active).map(|gr| gr.active_tab)) else { return };
        let Some(tab) = self.tab(g, t) else { return };
        let (target, dir) = (tab.focused, tab.dir().to_path_buf());
        let id = self.alloc_id();
        self.add_pane(g, t, target, axis, Pane::terminal(id, dir), window, cx);
    }

    #[allow(clippy::too_many_arguments)]
    fn add_pane(&mut self, g: usize, t: usize, target: u64, axis: Axis, pane: Pane, window: &mut Window, cx: &mut Context<Self>) {
        let id = pane.id;
        let split_id = self.alloc_id();
        let Some(tab) = self.tab_mut(g, t) else { return };
        if tab.root.split(target, axis, pane, split_id).is_err() {
            return;
        }
        tab.focused = id;
        tab.zoomed = false;
        self.wake_pane(g, t, id, None, window, cx);
        self.focus_active(window, cx);
        self.save();
        cx.notify();
    }

    #[allow(clippy::too_many_arguments)]
    fn start_drag(&mut self, g: usize, t: usize, split: u64, index: usize, axis: Axis, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(bounds) = self.split_bounds.borrow().get(&split).copied() else { return };
        let Some(sizes) = self.tab_mut(g, t).and_then(|tab| tab.root.sizes_mut(split)).cloned() else { return };
        let (start, extent) = match axis {
            Axis::Row => (pos.x, bounds.size.width),
            Axis::Column => (pos.y, bounds.size.height),
        };
        self.drag = Some(Drag { g, t, split, index, axis, start, sizes, extent });
        cx.stop_propagation();
    }

    fn drag_move(&mut self, pos: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(d) = &self.drag else { return };
        let at = match d.axis {
            Axis::Row => pos.x,
            Axis::Column => pos.y,
        };
        let total: f32 = d.sizes.iter().sum();
        let min = total * 0.08;
        let (a0, b0) = (d.sizes[d.index - 1], d.sizes[d.index]);
        let delta = ((at - d.start) / d.extent.max(px(1.)) * total).clamp(min - a0, b0 - min);
        let (g, t, split, index) = (d.g, d.t, d.split, d.index);
        if let Some(sizes) = self.tab_mut(g, t).and_then(|tab| tab.root.sizes_mut(split)) {
            sizes[index - 1] = a0 + delta;
            sizes[index] = b0 - delta;
            cx.notify();
        }
    }

    fn end_drag(&mut self) {
        if self.drag.take().is_some() {
            self.save();
        }
    }

    fn focus_pane(&mut self, g: usize, t: usize, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab_mut(g, t)
            && tab.root.find(id).is_some()
        {
            tab.focused = id;
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    /// Fareyle bir bölmeye tıklanınca (odak terminale kendiliğinden geçer; burada yalnızca
    /// hangi bölmenin etkin olduğunu not ediyoruz).
    fn note_focus(&mut self, g: usize, t: usize, id: u64, cx: &mut Context<Self>) {
        if let Some(tab) = self.tab_mut(g, t)
            && tab.focused != id
        {
            tab.focused = id;
            cx.notify();
        }
    }

    fn cycle_pane(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let (g, t) = (self.active, self.groups.get(self.active).map_or(0, |gr| gr.active_tab));
        let Some(tab) = self.tab(g, t) else { return };
        let ids: Vec<u64> = tab.panes().iter().map(|p| p.id).collect();
        if ids.len() < 2 {
            return;
        }
        let i = ids.iter().position(|x| *x == tab.focused).unwrap_or(0) as isize;
        let next = ids[(i + delta).rem_euclid(ids.len() as isize) as usize];
        self.focus_pane(g, t, next, window, cx);
    }

    /// Dosyayı açar: zaten açıksa oraya gider. Etkin sekmede tek bir terminal varsa
    /// dosya sağına bölme olarak, yoksa yeni sekmede açılır.
    pub fn open_file(&mut self, path: PathBuf, line: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let path = std::fs::canonicalize(&path)
            .map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\")))
            .unwrap_or(path);
        if !path.is_file() {
            self.show_toast(i18n::t("Dosya bulunamadı", "File not found", "Datei nicht gefunden"), cx);
            return;
        }
        // Zaten açık mı?
        let found = self.groups.iter().enumerate().find_map(|(g, group)| {
            group.tabs.iter().enumerate().find_map(|(t, tab)| {
                tab.panes()
                    .into_iter()
                    .find(|p| p.file_path().is_some_and(|fp| fp.to_string_lossy().eq_ignore_ascii_case(&path.to_string_lossy())))
                    .map(|p| (g, t, p.id))
            })
        });
        if let Some((g, t, id)) = found {
            if let Some(tab) = self.tab_mut(g, t) {
                tab.focused = id;
            }
            self.activate_tab(g, t, window, cx);
            if let (Some(line), Some(file)) = (line, self.tab(g, t).and_then(|tab| tab.root.find(id)).and_then(|p| p.file_view().cloned())) {
                file.update(cx, |f, cx| {
                    f.go_to_line(line);
                    cx.notify();
                });
            }
            return;
        }

        let id = self.alloc_id();
        let mut pane = Pane::file(id, path.clone());
        let file = cx.new(|cx| FileView::open(path.clone(), line, window, cx));
        self.subs.insert(file.entity_id(), cx.subscribe_in(&file, window, Self::on_file_event));
        pane.content = Content::File(path, Some(file));

        if self.groups.is_empty() {
            self.new_group(None, None, window, cx);
        }
        let g = self.active;
        let t = self.groups[g].active_tab;
        let single_terminal = self.tab(g, t).is_some_and(|tab| {
            let panes = tab.panes();
            panes.len() == 1 && panes[0].is_terminal()
        });
        if single_terminal {
            let target = self.groups[g].tabs[t].focused;
            self.add_pane(g, t, target, Axis::Row, pane, window, cx);
        } else {
            let at = (t + 1).min(self.groups[g].tabs.len());
            self.groups[g].tabs.insert(at, Tab::new(pane));
            self.activate_tab(g, at, window, cx);
        }
    }

    fn open_file_dialog(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(i18n::t("Aç", "Open", "Öffnen").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                for p in paths {
                    this.open_file(p, None, window, cx);
                }
            });
        })
        .detach();
    }

    fn reopen_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((g, saved)) = self.closed.pop() else {
            self.show_toast(i18n::t("Geri açılacak sekme yok", "No closed tab to reopen", "Kein geschlossener Tab zum Wiederherstellen"), cx);
            return;
        };
        let mut next = self.next_pane;
        let tab = Tab::from_saved(saved, &mut next);
        self.next_pane = next;
        let Some(tab) = tab else {
            self.show_toast(i18n::t("Sekmenin klasörü artık yok", "The tab's folder no longer exists", "Der Ordner des Tabs existiert nicht mehr"), cx);
            return;
        };
        if self.groups.is_empty() {
            self.groups.push(Group { name: None, color: None, icon: None, tabs: Vec::new(), active_tab: 0 });
        }
        let g = g.min(self.groups.len() - 1);
        self.groups[g].tabs.push(tab);
        let t = self.groups[g].tabs.len() - 1;
        self.activate_tab(g, t, window, cx);
    }

    fn cycle_tab(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(group) = self.groups.get(self.active) else { return };
        let n = group.tabs.len() as isize;
        if n > 1 {
            let next = (group.active_tab as isize + delta).rem_euclid(n) as usize;
            self.activate_tab(self.active, next, window, cx);
        }
    }

    fn cycle_group(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.groups.len() as isize;
        if n > 1 {
            let next = (self.active as isize + delta).rem_euclid(n) as usize;
            self.activate_group(next, window, cx);
        }
    }

    // --- Menü, yeniden adlandırma, palet ------------------------------------------

    fn open_menu(&mut self, target: Target, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu_generation = self.menu_generation.wrapping_add(1);
        self.menu = Some(Menu { target, position, generation: self.menu_generation });
        cx.notify();
    }

    fn close_menu(&mut self, generation: u64, cx: &mut Context<Self>) {
        if self.menu.as_ref().is_some_and(|m| m.generation == generation) {
            self.menu = None;
            cx.notify();
        }
    }

    fn start_rename(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        let current = match target {
            Target::Group(g) => self.groups.get(g).map(Group::label),
            Target::Tab(g, t) => self.tab(g, t).map(|tab| tab.label(cx)),
            Target::Pane(g, t, id) => self.tab(g, t).and_then(|tab| tab.root.find(id)).map(|p| p.label(cx)),
        };
        let Some(current) = current else { return };
        let input = cx.new(|cx| TextInput::new(&current, i18n::t("Ad (boş bırakırsan otomatik)", "Name (leave empty for automatic)", "Name (leer lassen für automatisch)"), cx));
        let sub = cx.subscribe_in(&input, window, move |this, _, ev: &InputEvent, window, cx| match ev {
            InputEvent::Submit => this.finish_rename(true, window, cx),
            InputEvent::Cancel => this.finish_rename(false, window, cx),
            _ => {}
        });
        window.focus(&input.focus_handle(cx));
        self.rename = Some(Rename { target, input, _sub: sub });
        cx.notify();
    }

    fn finish_rename(&mut self, apply: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(rename) = self.rename.take() else { return };
        if apply {
            let text = rename.input.read(cx).text().trim().to_string();
            let name: Option<SharedString> = (!text.is_empty()).then(|| text.into());
            match rename.target {
                Target::Group(g) => {
                    if let Some(group) = self.groups.get_mut(g) {
                        group.name = name;
                    }
                }
                Target::Tab(g, t) => {
                    if let Some(tab) = self.tab_mut(g, t) {
                        tab.name = name;
                    }
                }
                Target::Pane(g, t, id) => {
                    if let Some(p) = self.tab_mut(g, t).and_then(|tab| tab.root.find_mut(id)) {
                        p.name = name;
                    }
                }
            }
            self.save();
        }
        self.focus_active(window, cx);
        cx.notify();
    }

    fn open_palette(&mut self, mode: PaletteMode, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = &mut self.palette {
            p.mode = mode;
            cx.notify();
            return;
        }
        self.menu = None;
        let placeholder = match mode {
            PaletteMode::All => i18n::t("Sekme, komut ya da dosya ara…", "Search tabs, commands or files…", "Tabs, Befehle oder Dateien suchen…"),
            PaletteMode::Files => i18n::t("Dosya ara…", "Search files…", "Dateien suchen…"),
        };
        let input = cx.new(|cx| TextInput::new("", placeholder, cx));
        let sub = cx.subscribe_in(&input, window, |this, _, ev: &InputEvent, window, cx| {
            match ev {
                InputEvent::Changed => {
                    if let Some(p) = &mut this.palette {
                        p.selected = 0;
                    }
                }
                InputEvent::Move(d) => {
                    let count = this.palette_items(cx).len();
                    if let Some(p) = &mut this.palette
                        && count > 0
                    {
                        p.selected = (p.selected as isize + d).rem_euclid(count as isize) as usize;
                    }
                }
                InputEvent::Submit => {
                    let items = this.palette_items(cx);
                    let selected = this.palette.as_ref().map_or(0, |p| p.selected);
                    if let Some(item) = items.into_iter().nth(selected) {
                        this.close_palette(window, cx);
                        this.perform(item.action, window, cx);
                        return;
                    }
                }
                InputEvent::Cancel => {
                    this.close_palette(window, cx);
                    return;
                }
            }
            cx.notify();
        });
        let launch_configs = launch_dir()
            .and_then(|d| std::fs::read_dir(d).ok())
            .map(|entries| {
                entries
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "toml"))
                    .map(|p| (p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), p))
                    .collect()
            })
            .unwrap_or_default();

        // Dosya listesi arka planda toplanır; palet kapanınca iş de bırakılır.
        let root = self.active_tab().map(|t| t.dir().to_path_buf()).unwrap_or_else(home_dir);
        let walk_root = root.clone();
        let job = cx.background_executor().spawn(async move { list_files(&walk_root) });
        let task = cx.spawn(async move |this, cx| {
            let files = job.await;
            let _ = this.update(cx, |this, cx| {
                if let Some(p) = &mut this.palette {
                    p.files = Some(files);
                    cx.notify();
                }
            });
        });

        window.focus(&input.focus_handle(cx));
        self.palette =
            Some(Palette { input, selected: 0, mode, launch_configs, snippets: load_snippets(), root, files: None, _sub: sub, _task: task });
        cx.notify();
    }

    fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.take().is_some() {
            self.focus_active(window, cx);
            cx.notify();
        }
    }

    // --- İşler ------------------------------------------------------------------

    fn copy(&mut self, text: Option<String>, what: &str, cx: &mut Context<Self>) {
        match text {
            Some(text) if !text.is_empty() => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.show_toast(pick(format!("{what} panoya kopyalandı"), format!("{what} copied to clipboard"), format!("{what} in die Zwischenablage kopiert")), cx);
            }
            _ => self.show_toast(pick(format!("{what} yok"), format!("{what} not available"), format!("{what} nicht verfügbar")), cx),
        }
    }

    pub fn perform(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        self.menu = None;
        match action {
            Action::ActivateGroup(g) => self.activate_group(g, window, cx),
            Action::ActivateTab(g, t) => self.activate_tab(g, t, window, cx),
            Action::NewTab => self.new_tab(window, cx),
            Action::NewGroup => self.new_group(None, None, window, cx),
            Action::CloseTab(g, t) => self.close_tab(g, t, window, cx),
            Action::CloseOtherTabs(g, t) => {
                let Some(group) = self.groups.get(g) else { return };
                if t >= group.tabs.len() {
                    return;
                }
                let dirty: Vec<_> = group
                    .tabs
                    .iter()
                    .enumerate()
                    .filter(|(i, tab)| *i != t && !tab.pinned)
                    .flat_map(|(_, tab)| tab.dirty_files(cx))
                    .collect();
                if !self.confirm_close(dirty, Action::CloseOtherTabs(g, t), window, cx) {
                    return;
                }
                let group = &mut self.groups[g];
                let keep_focus = group.tabs[t].focused;
                let tabs = std::mem::take(&mut group.tabs);
                let mut kept = Vec::new();
                let mut dropped = Vec::new();
                for (i, tab) in tabs.into_iter().enumerate() {
                    if i == t || tab.pinned { kept.push(tab) } else { dropped.push(tab) }
                }
                for tab in &dropped {
                    self.forget(tab);
                }
                let group = &mut self.groups[g];
                group.tabs = kept;
                group.active_tab = group.tabs.iter().position(|tab| tab.focused == keep_focus).unwrap_or(0);
                let at = group.active_tab;
                self.activate_tab(g, at, window, cx);
            }
            Action::CloseGroup(g) => self.close_group(g, window, cx),
            Action::CloseOtherGroups(g) => {
                if g >= self.groups.len() {
                    return;
                }
                let dirty: Vec<_> = self
                    .groups
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != g)
                    .flat_map(|(_, gr)| gr.tabs.iter().flat_map(|t| t.dirty_files(cx)))
                    .collect();
                if !self.confirm_close(dirty, Action::CloseOtherGroups(g), window, cx) {
                    return;
                }
                let keep = self.groups.remove(g);
                let others: Vec<Group> = std::mem::take(&mut self.groups);
                for group in &others {
                    for tab in &group.tabs {
                        self.forget(tab);
                    }
                }
                self.groups.push(keep);
                self.activate_group(0, window, cx);
            }
            Action::ClosePane(g, t, id) => self.close_pane(g, t, id, window, cx),
            Action::Split(axis) => self.split(axis, window, cx),
            Action::CyclePane(d) => self.cycle_pane(d, window, cx),
            Action::FindInTerminal => {
                let term = self.active_tab().and_then(|tab| tab.ai_terminal()).cloned();
                match term {
                    Some(term) => term.update(cx, |v, cx| v.open_find(window, cx)),
                    None => self.show_toast(i18n::t("Bu sekmede açık bir terminal yok", "No open terminal in this tab", "In diesem Tab ist kein Terminal geöffnet"), cx),
                }
            }
            Action::ToggleZoom => {
                let (g, t) = (self.active, self.groups.get(self.active).map_or(0, |gr| gr.active_tab));
                if let Some(tab) = self.tab_mut(g, t)
                    && tab.panes().len() > 1
                {
                    tab.zoomed = !tab.zoomed;
                }
                self.focus_active(window, cx);
            }
            Action::OpenFile(path, line) => self.open_file(path, line, window, cx),
            Action::OpenFileDialog => self.open_file_dialog(window, cx),
            Action::OpenFilePalette => self.open_palette(PaletteMode::Files, window, cx),
            Action::ReopenClosed => self.reopen_closed(window, cx),
            Action::Rename(target) => self.start_rename(target, window, cx),
            Action::TogglePin(g, t) => {
                if let Some(group) = self.groups.get_mut(g)
                    && t < group.tabs.len()
                {
                    // Sabitlenen sekmeler hep en solda durur.
                    let mut tab = group.tabs.remove(t);
                    tab.pinned = !tab.pinned;
                    let pinned_count = group.tabs.iter().filter(|x| x.pinned).count();
                    group.tabs.insert(pinned_count, tab);
                    if group.active_tab == t {
                        group.active_tab = pinned_count;
                    }
                }
            }
            Action::MoveTab(g, t, d) => {
                if let Some(group) = self.groups.get_mut(g) {
                    let to = t as isize + d;
                    if to >= 0 && (to as usize) < group.tabs.len() {
                        group.tabs.swap(t, to as usize);
                        if group.active_tab == t {
                            group.active_tab = to as usize;
                        } else if group.active_tab == to as usize {
                            group.active_tab = t;
                        }
                    }
                }
            }
            Action::DropTab(fg, ft, tg, to) => {
                self.drop_tab(fg, ft, tg, to, window, cx);
                return;
            }
            Action::MoveGroup(g, d) => {
                let to = g as isize + d;
                if g < self.groups.len() && to >= 0 && (to as usize) < self.groups.len() {
                    self.groups.swap(g, to as usize);
                    if self.active == g {
                        self.active = to as usize;
                    } else if self.active == to as usize {
                        self.active = g;
                    }
                }
            }
            Action::TabToNewGroup(g, t) => {
                if let Some(group) = self.groups.get_mut(g)
                    && t < group.tabs.len()
                    && group.tabs.len() > 1
                {
                    let tab = group.tabs.remove(t);
                    if group.active_tab >= group.tabs.len() || group.active_tab > t {
                        group.active_tab = group.active_tab.saturating_sub(1);
                    }
                    self.groups.push(Group { name: None, color: None, icon: None, tabs: vec![tab], active_tab: 0 });
                    let ng = self.groups.len() - 1;
                    self.activate_tab(ng, 0, window, cx);
                }
            }
            Action::SetColor(target, color) => match target {
                Target::Group(g) => {
                    if let Some(group) = self.groups.get_mut(g) {
                        group.color = color;
                    }
                }
                Target::Tab(g, t) | Target::Pane(g, t, _) => {
                    if let Some(tab) = self.tab_mut(g, t) {
                        tab.color = color;
                    }
                }
            },
            Action::SetIcon(target, icon) => match target {
                Target::Group(g) => {
                    if let Some(group) = self.groups.get_mut(g) {
                        group.icon = icon;
                    }
                }
                Target::Tab(g, t) | Target::Pane(g, t, _) => {
                    if let Some(tab) = self.tab_mut(g, t) {
                        tab.icon = icon;
                    }
                }
            },
            Action::CopyDir(g, t) => {
                let text = self.tab(g, t).map(|tab| tab.dir().to_string_lossy().into_owned());
                self.copy(text, i18n::t("Klasör yolu", "Folder path", "Ordnerpfad"), cx);
            }
            Action::CopyBranch(g, t) => {
                let text = self.tab(g, t).and_then(|tab| tab.branch().map(|b| b.to_string()));
                self.copy(text, i18n::t("Dal adı", "Branch name", "Branch-Name"), cx);
            }
            Action::CopyTitle(g, t) => {
                let text = self.tab(g, t).map(|tab| tab.label(cx).to_string());
                self.copy(text, i18n::t("Başlık", "Title", "Titel"), cx);
            }
            Action::CopyPaneTitle(g, t) => {
                let text = self.tab(g, t).map(|tab| tab.focused_pane().label(cx).to_string());
                self.copy(text, i18n::t("Bölme başlığı", "Pane title", "Bereichstitel"), cx);
            }
            Action::CopyOutput(g, t) => {
                let text = self.tab(g, t).and_then(Tab::ai_terminal).map(|term| term.read(cx).all_text());
                self.copy(text, i18n::t("Oturum çıktısı", "Session output", "Sitzungsausgabe"), cx);
            }
            Action::Summarize(g, t) => self.summarize(g, t, cx),
            Action::ToggleStep(g, t, i) => {
                if let Some(tab) = self.tab_mut(g, t)
                    && let AiState::Done { done, .. } = &mut tab.ai
                    && let Some(d) = done.get_mut(i)
                {
                    *d = !*d;
                }
            }
            Action::SaveConfig(g) => {
                if let (Some(group), Some(dir)) = (self.groups.get(g), launch_dir()) {
                    let name: String = group
                        .label()
                        .chars()
                        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' || c == ' ' { c } else { '_' })
                        .collect();
                    let _ = std::fs::create_dir_all(&dir);
                    let mut saved = group.saved();
                    for tab in &mut saved.tabs {
                        if let Some(l) = &mut tab.layout {
                            l.strip_history();
                        }
                    }
                    let ok = toml::to_string(&saved)
                        .ok()
                        .and_then(|text| std::fs::write(dir.join(format!("{name}.toml")), text).ok())
                        .is_some();
                    let msg = if ok {
                        pick(
                            format!("\"{name}\" yapılandırması kaydedildi — aramadan açabilirsin"),
                            format!("Configuration \"{name}\" saved — open it from search"),
                            format!("Konfiguration \"{name}\" gespeichert — über die Suche öffnen"),
                        )
                    } else {
                        i18n::t("Yapılandırma kaydedilemedi", "Could not save configuration", "Konfiguration konnte nicht gespeichert werden").into()
                    };
                    self.show_toast(msg, cx);
                }
            }
            Action::Launch(path) => {
                let mut next = self.next_pane;
                let group = std::fs::read_to_string(&path)
                    .ok()
                    .and_then(|t| toml::from_str::<SavedGroup>(&t).ok())
                    .and_then(|s| Group::from_saved(s, &mut next));
                self.next_pane = next;
                match group {
                    Some(group) => {
                        let at = group.active_tab;
                        self.groups.push(group);
                        let g = self.groups.len() - 1;
                        self.activate_tab(g, at, window, cx);
                    }
                    None => self.show_toast(
                        i18n::t(
                            "Yapılandırma açılamadı (klasörler hâlâ var mı?)",
                            "Could not open configuration (do the folders still exist?)",
                            "Konfiguration konnte nicht geöffnet werden (existieren die Ordner noch?)",
                        ),
                        cx,
                    ),
                }
            }
            Action::RunCommand(command) => {
                if let Some(term) = self.active_tab().and_then(Tab::ai_terminal).cloned() {
                    term.update(cx, |term, cx| term.run_command(&command, cx));
                    window.focus(&term.focus_handle(cx));
                }
            }
            Action::SaveSnippet(command) => match save_snippet(&command) {
                Ok(true) => self.show_toast(
                    i18n::t(
                        "Komut kaydedildi — aramadan adıyla çalıştırabilirsin",
                        "Command saved — run it by name from search",
                        "Befehl gespeichert — über die Suche mit Namen ausführen",
                    ),
                    cx,
                ),
                Ok(false) => self.show_toast(i18n::t("Bu komut zaten kayıtlı", "This command is already saved", "Dieser Befehl ist bereits gespeichert"), cx),
                Err(e) => self.show_toast(format!("{}: {e}", i18n::t("Kaydedilemedi", "Could not save", "Speichern fehlgeschlagen")), cx),
            },
            Action::EditSnippets => {
                if let Some(path) = snippets_path() {
                    if !path.exists() {
                        if let Some(dir) = path.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        let _ = std::fs::write(&path, SNIPPETS_HEADER);
                    }
                    self.open_file(path, None, window, cx);
                }
            }
            Action::ToggleSidebar => self.sidebar_open = !self.sidebar_open,
            Action::TogglePanel => self.panel_open = !self.panel_open,
            Action::OpenSettings => {
                self.settings_open = !self.settings_open;
                self.recording = None;
                self.key_note = None;
                if self.settings_open {
                    // Terminal gizliyken yazılanlar ona gitmesin.
                    window.focus(&self.focus);
                } else {
                    self.focus_active(window, cx);
                }
            }
            Action::OpenKeys => {
                self.settings_open = true;
                self.settings_page = settings_view::SettingsPage::Keys;
                self.ensure_key_search(window, cx);
            }
            Action::RecordKey(command) => {
                self.recording = command;
                self.key_note = None;
                // Kayıt sırasında tuşlar terminale gitmesin: odak çalışma alanında.
                window.focus(&self.focus);
            }
            Action::ResetKey(command) => {
                self.key_note = None;
                self.write_keys(crate::keymap::info_of(command).id, None, cx);
            }
            Action::ResetAllKeys => {
                self.key_note = None;
                for info in crate::keymap::COMMANDS {
                    let _ = Settings::set_value("keys", info.id, None);
                }
                Settings::reload(cx);
            }
            Action::CloseSettings => {
                self.settings_open = false;
                self.recording = None;
                self.key_note = None;
                self.focus_active(window, cx);
            }
            Action::OpenConfigFile => {
                self.settings_open = false;
                if let Some(path) = Settings::config_path() {
                    self.open_file(path, None, window, cx);
                }
            }
            Action::SetConfig(section, key, value) => match Settings::set_value(section, key, value.as_deref()) {
                Ok(()) => Settings::reload(cx),
                Err(e) => self.show_toast(format!("{}: {e}", i18n::t("Ayar kaydedilemedi", "Could not save setting", "Einstellung konnte nicht gespeichert werden")), cx),
            },
            Action::ZoomIn => step_zoom(1, cx),
            Action::ZoomOut => step_zoom(-1, cx),
            Action::ZoomReset => step_zoom(0, cx),
        }
        self.save();
        cx.notify();
    }

    /// "Özetle": sekmenin son çıktısını Claude'a (kullanıcının kendi `claude` kurulumu)
    /// gönderir. Yalnızca kullanıcı isteyince çalışır.
    fn summarize(&mut self, g: usize, t: usize, cx: &mut Context<Self>) {
        let model = cx.global::<Settings>().ai_model.clone();
        let Some(tab) = self.tab(g, t) else { return };
        if matches!(tab.ai, AiState::Loading) {
            return;
        }
        let Some(term) = tab.ai_terminal().cloned() else {
            self.show_toast(i18n::t("Bu sekmede çalışan bir terminal yok", "No running terminal in this tab", "In diesem Tab läuft kein Terminal"), cx);
            return;
        };
        let id = term.entity_id();
        let output = ai::tail(&term.read(cx).all_text());
        let dir = term.read(cx).cwd.clone().unwrap_or_else(|| tab.dir().to_path_buf());
        let branch = git::branch(&dir);
        self.groups[g].tabs[t].ai = AiState::Loading;
        cx.notify();

        let job = cx.background_executor().spawn(async move { ai::summarize(&dir, branch.as_deref(), &output, &model) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                // Bu arada sekme kapandıysa ya da taşındıysa yerini terminalin kimliğiyle bul.
                if let Some((g, t, _)) = this.find_entity(id) {
                    this.groups[g].tabs[t].ai = match result {
                        Ok(insight) => {
                            let done = vec![false; insight.next_steps.len()];
                            AiState::Done { insight, done }
                        }
                        Err(e) => AiState::Failed(e.into()),
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    // --- Kısayollar -------------------------------------------------------------

    /// Kabuğa gitmeden önce yakalanan uygulama kısayolları. Ctrl+T, Ctrl+W gibi tek
    /// başına Ctrl kısayollarını bilerek kabuğa bırakıyoruz (kelime silme vb.).
    /// Ctrl+Alt+harf kullanmıyoruz: Türkçe klavyede AltGr = Ctrl+Alt (₺, @, € …).
    fn on_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let key = k.key.to_lowercase();

        // Kısayol kaydı: basılan her tuş (Esc dahil) kayda gider.
        if let Some(command) = self.recording {
            self.record_key(command, ev, cx);
            cx.stop_propagation();
            return;
        }
        if key == "escape" && self.settings_open {
            self.perform(Action::CloseSettings, window, cx);
            cx.stop_propagation();
            return;
        }
        if key == "escape" && self.menu.is_some() {
            self.menu = None;
            cx.notify();
            cx.stop_propagation();
            return;
        }

        let keymap = cx.global::<Settings>().keymap.clone();
        let Some(command) = keymap.lookup(k) else { return };
        self.run_command(command, window, cx);
        cx.stop_propagation();
    }

    /// Kısayola bağlı komutu çalıştırır.
    fn run_command(&mut self, command: crate::keymap::Command, window: &mut Window, cx: &mut Context<Self>) {
        use crate::keymap::Command as C;
        let (g, t) = (self.active, self.groups.get(self.active).map_or(0, |g| g.active_tab));
        let count = self.groups.get(self.active).map_or(0, |g| g.tabs.len());
        let action = match command {
            C::Palette => {
                self.open_palette(PaletteMode::All, window, cx);
                return;
            }
            C::NextTab | C::PrevTab => {
                self.cycle_tab(if command == C::NextTab { 1 } else { -1 }, window, cx);
                return;
            }
            C::NextGroup | C::PrevGroup => {
                self.cycle_group(if command == C::NextGroup { 1 } else { -1 }, window, cx);
                return;
            }
            C::OpenFile => Some(Action::OpenFilePalette),
            C::Find => Some(Action::FindInTerminal),
            C::NewTab => Some(Action::NewTab),
            C::NewGroup => Some(Action::NewGroup),
            C::ClosePane => self.tab(g, t).map(|tab| Action::ClosePane(g, t, tab.focused)),
            C::ReopenClosed => Some(Action::ReopenClosed),
            C::Tab(n) => Some(Action::ActivateTab(self.active, n as usize - 1)),
            C::LastTab => Some(Action::ActivateTab(self.active, count.saturating_sub(1))),
            C::SplitRight => Some(Action::Split(Axis::Row)),
            C::SplitDown => Some(Action::Split(Axis::Column)),
            C::ToggleZoom => Some(Action::ToggleZoom),
            C::NextPane => Some(Action::CyclePane(1)),
            C::PrevPane => Some(Action::CyclePane(-1)),
            C::ToggleSidebar => Some(Action::ToggleSidebar),
            C::ToggleAi => Some(Action::TogglePanel),
            C::Settings => Some(Action::OpenSettings),
            C::ZoomIn => Some(Action::ZoomIn),
            C::ZoomOut => Some(Action::ZoomOut),
            C::ZoomReset => Some(Action::ZoomReset),
        };
        if let Some(action) = action {
            self.perform(action, window, cx);
            cx.stop_propagation();
        }
    }
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
