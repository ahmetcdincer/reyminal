//! Ayarlar: `%APPDATA%\reyminal\config.toml`.
//!
//! Dosya kaydedildiği anda yeniden okunur. İzleme `notify` ile işletim sisteminin
//! dosya değişikliği bildirimine dayanır (ReadDirectoryChangesW); dosya belli
//! aralıklarla kontrol edilmez.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use futures::{StreamExt, channel::mpsc};
use gpui::{App, Font, FontFeatures, FontWeight, Global, SharedString, font};
use notify::{RecursiveMode, Watcher};
use serde::Deserialize;

use crate::theme::Theme;

const DEFAULT_CONFIG: &str = r##"# Reyminal ayarları — kaydettiğin anda uygulanır.
# Çoğunu başlık çubuğundaki ⚙ Ayarlar ekranından da değiştirebilirsin.

[general]
# Arayüz dili: "auto" (Windows diline göre), "tr", "en", "de"
language = "auto"

[appearance]
# "dark", "light" ya da "system" (Windows'un açık/koyu ayarını izler)
theme = "dark"
# Pencere saydamlığı, 30-100
opacity = 100
# Saydamken arkası: "none" ya da "blur"
backdrop = "none"
# Bütün arayüzün büyüklüğü, yüzde (Ctrl+tekerlek, Ctrl+= / Ctrl+-)
zoom = 100

[font]
# Hack programın içinde gelir; kurulu başka bir yazı tipi de yazabilirsin.
family = "Hack"
size = 14
# Satır yüksekliği, yazı boyutunun katı olarak
line_height = 1.4
# "light", "normal", "medium", "bold"
weight = "normal"
# Bitişik harfler (=> != gibi), yazı tipi destekliyorsa
ligatures = false

[cursor]
# "block", "bar", "underline"
shape = "block"
blink = false

[panes]
dim_inactive = false
focus_follows_mouse = false

[tabs]
indicators = true
# "right" ya da "left"
close_button = "right"
inherit_color = false

[terminal]
# Tam ekran uygulamalarda (vim, htop) kenar boşluğu, piksel. Silinirse normal boşluk.
# alt_screen_padding = 0

[shell]
# Boş bırakılırsa: PowerShell 7 (pwsh) kuruluysa o, değilse Windows PowerShell.
# program = "pwsh.exe"
# args = ["-NoLogo"]

[ai]
# AI panelindeki "Özetle" düğmesi senin Claude Code kurulumunu (claude -p) kullanır;
# yalnızca düğmeye bastığında çalışır. Model: "haiku" (hızlı, az kota), "sonnet", "opus".
model = "haiku"

[colors]
# Temanın istediğin rengini değiştir. Kullanılabilir adlar:
# background, foreground, cursor, selection, accent, accent2,
# black, red, green, yellow, blue, magenta, cyan, white,
# bright_black, bright_red, bright_green, bright_yellow,
# bright_blue, bright_magenta, bright_cyan, bright_white
#
# background = "#111214"
# accent = "#d9a35e"

[keys]
# Klavye kısayolları (Ayarlar → Klavye kısayolları'ndan da değiştirilebilir).
# new_tab = "ctrl+t"
# split_right = "ctrl+shift+d, ctrl+alt+d"
# toggle_ai = ""   (boş: kısayol yok)
"##;

const DEFAULT_CONFIG_EN: &str = r##"# Reyminal settings — applied as soon as you save.
# Most of them can also be changed in the ⚙ Settings screen in the title bar.

[general]
# Interface language: "auto" (follows Windows), "tr", "en", "de"
language = "auto"

[appearance]
# "dark", "light" or "system" (follows Windows light/dark mode)
theme = "dark"
# Window opacity, 30-100
opacity = 100
# Background when transparent: "none" or "blur"
backdrop = "none"
# Size of the whole interface, percent (Ctrl+wheel, Ctrl+= / Ctrl+-)
zoom = 100

[font]
# Hack is bundled with the app; you can also use any installed font.
family = "Hack"
size = 14
# Line height, as a multiple of the font size
line_height = 1.4
# "light", "normal", "medium", "bold"
weight = "normal"
# Ligatures (=> != etc.), if the font supports them
ligatures = false

[cursor]
# "block", "bar", "underline"
shape = "block"
blink = false

[panes]
dim_inactive = false
focus_follows_mouse = false

[tabs]
indicators = true
# "right" or "left"
close_button = "right"
inherit_color = false

[terminal]
# Padding for full-screen apps (vim, htop), in pixels. Remove for normal padding.
# alt_screen_padding = 0

[shell]
# If empty: PowerShell 7 (pwsh) when installed, otherwise Windows PowerShell.
# program = "pwsh.exe"
# args = ["-NoLogo"]

[ai]
# The "Summarize" button in the AI panel uses your Claude Code install (claude -p);
# it only runs when you click it. Model: "haiku" (fast, low quota), "sonnet", "opus".
model = "haiku"

[colors]
# Override any theme color. Available names:
# background, foreground, cursor, selection, accent, accent2,
# black, red, green, yellow, blue, magenta, cyan, white,
# bright_black, bright_red, bright_green, bright_yellow,
# bright_blue, bright_magenta, bright_cyan, bright_white
#
# background = "#111214"
# accent = "#d9a35e"

[keys]
# Keyboard shortcuts (can also be changed in Settings → Keyboard shortcuts).
# new_tab = "ctrl+t"
# split_right = "ctrl+shift+d, ctrl+alt+d"
# toggle_ai = ""   (empty: no shortcut)
"##;

const DEFAULT_CONFIG_DE: &str = r##"# Reyminal-Einstellungen — werden beim Speichern sofort übernommen.
# Die meisten lassen sich auch über ⚙ Einstellungen in der Titelleiste ändern.

[general]
# Sprache der Oberfläche: "auto" (wie Windows), "tr", "en", "de"
language = "auto"

[appearance]
# "dark", "light" oder "system" (folgt dem hellen/dunklen Modus von Windows)
theme = "dark"
# Fensterdeckkraft, 30-100
opacity = 100
# Hintergrund bei Transparenz: "none" oder "blur"
backdrop = "none"
# Größe der gesamten Oberfläche in Prozent (Strg+Mausrad, Strg+= / Strg+-)
zoom = 100

[font]
# Hack ist im Programm enthalten; jede installierte Schriftart ist ebenfalls möglich.
family = "Hack"
size = 14
# Zeilenhöhe als Vielfaches der Schriftgröße
line_height = 1.4
# "light", "normal", "medium", "bold"
weight = "normal"
# Ligaturen (=> != usw.), sofern die Schriftart sie unterstützt
ligatures = false

[cursor]
# "block", "bar", "underline"
shape = "block"
blink = false

[panes]
dim_inactive = false
focus_follows_mouse = false

[tabs]
indicators = true
# "right" oder "left"
close_button = "right"
inherit_color = false

[terminal]
# Rand für Vollbild-Apps (vim, htop) in Pixeln. Entfernen für normalen Rand.
# alt_screen_padding = 0

[shell]
# Leer: PowerShell 7 (pwsh), falls installiert, sonst Windows PowerShell.
# program = "pwsh.exe"
# args = ["-NoLogo"]

[ai]
# Die Schaltfläche „Zusammenfassen“ im KI-Panel nutzt deine Claude-Code-Installation
# (claude -p) und läuft nur, wenn du sie anklickst. Modell: "haiku" (schnell, wenig
# Kontingent), "sonnet", "opus".
model = "haiku"

[colors]
# Beliebige Themenfarbe überschreiben. Verfügbare Namen:
# background, foreground, cursor, selection, accent, accent2,
# black, red, green, yellow, blue, magenta, cyan, white,
# bright_black, bright_red, bright_green, bright_yellow,
# bright_blue, bright_magenta, bright_cyan, bright_white
#
# background = "#111214"
# accent = "#d9a35e"

[keys]
# Tastenkürzel (auch unter Einstellungen → Tastenkürzel änderbar).
# new_tab = "ctrl+t"
# split_right = "ctrl+shift+d, ctrl+alt+d"
# toggle_ai = ""   (leer: kein Tastenkürzel)
"##;

/// Açıklamalı varsayılan ayar dosyası, Windows diline göre.
fn default_config() -> &'static str {
    match crate::i18n::system_lang() {
        crate::i18n::Lang::Tr => DEFAULT_CONFIG,
        crate::i18n::Lang::De => DEFAULT_CONFIG_DE,
        crate::i18n::Lang::En => DEFAULT_CONFIG_EN,
    }
}

/// Windows koyu temada mı (tema "system" iken kullanılır; pencereden güncellenir).
pub static SYSTEM_DARK: AtomicBool = AtomicBool::new(true);

/// Arayüz yakınlaştırma seviyeleri (yüzde).
pub const ZOOM_LEVELS: [u32; 11] = [50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200];
static ZOOM_SAVE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Yakınlaştırmayı bir seviye büyütür (1), küçültür (-1) ya da sıfırlar (0).
pub fn step_zoom(dir: i32, cx: &mut App) {
    let cur = (cx.global::<Settings>().ui_zoom * 100.).round() as u32;
    let next = match dir {
        0 => 100,
        d if d > 0 => ZOOM_LEVELS.iter().copied().find(|l| *l > cur).unwrap_or(200),
        _ => ZOOM_LEVELS.iter().rev().copied().find(|l| *l < cur).unwrap_or(50),
    };
    set_zoom(next, cx);
}

/// Yakınlaştırmayı hemen uygular; dosyaya kısa bir bekleyişten sonra (art arda
/// tekerlek hareketlerinde bir kez) yazar.
pub fn set_zoom(percent: u32, cx: &mut App) {
    cx.global_mut::<Settings>().ui_zoom = percent as f32 / 100.;
    let generation = ZOOM_SAVE.fetch_add(1, Ordering::Relaxed) + 1;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_millis(700)).await;
        if ZOOM_SAVE.load(Ordering::Relaxed) == generation {
            let _ = Settings::set_value("appearance", "zoom", Some(&percent.to_string()));
        }
    })
    .detach();
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Backdrop {
    #[default]
    None,
    Blur,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "lowercase")]
pub enum CursorKind {
    #[default]
    Block,
    Bar,
    Underline,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Default, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Weight {
    Light,
    #[default]
    Normal,
    Medium,
    Bold,
}

impl Weight {
    pub fn font_weight(self) -> FontWeight {
        match self {
            Weight::Light => FontWeight::LIGHT,
            Weight::Normal => FontWeight::NORMAL,
            Weight::Medium => FontWeight::MEDIUM,
            Weight::Bold => FontWeight::BOLD,
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ConfigFile {
    general: GeneralConfig,
    appearance: AppearanceConfig,
    font: FontConfig,
    cursor: CursorConfig,
    panes: PanesConfig,
    tabs: TabsConfig,
    terminal: TerminalConfig,
    shell: ShellConfig,
    ai: AiConfig,
    colors: HashMap<String, String>,
    keys: HashMap<String, String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct GeneralConfig {
    language: String,
}

#[derive(Deserialize)]
#[serde(default)]
struct AppearanceConfig {
    theme: ThemeMode,
    opacity: f32,
    backdrop: Backdrop,
    zoom: f32,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self { theme: ThemeMode::Dark, opacity: 100., backdrop: Backdrop::None, zoom: 100. }
    }
}

#[derive(Deserialize)]
#[serde(default)]
struct FontConfig {
    family: String,
    size: f32,
    line_height: f32,
    weight: Weight,
    ligatures: bool,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self { family: "Hack".into(), size: 14., line_height: 1.4, weight: Weight::Normal, ligatures: false }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CursorConfig {
    shape: CursorKind,
    blink: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct PanesConfig {
    dim_inactive: bool,
    focus_follows_mouse: bool,
}

#[derive(Deserialize)]
#[serde(default)]
struct TabsConfig {
    indicators: bool,
    close_button: String,
    inherit_color: bool,
}

impl Default for TabsConfig {
    fn default() -> Self {
        Self { indicators: true, close_button: "right".into(), inherit_color: false }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct TerminalConfig {
    alt_screen_padding: Option<f32>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct ShellConfig {
    program: Option<String>,
    args: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(default)]
struct AiConfig {
    model: String,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self { model: "haiku".into() }
    }
}

#[derive(Clone)]
pub struct Settings {
    /// Arayüz dili tercihi ("auto" ya da sabit dil); geçerli dil `i18n::lang()`.
    pub language: crate::i18n::LangPref,
    pub theme: Arc<Theme>,
    pub keymap: Arc<crate::keymap::Keymap>,
    pub theme_mode: ThemeMode,
    /// 0.3-1.0
    pub opacity: f32,
    pub backdrop: Backdrop,
    /// Bütün arayüzün yakınlaştırması (1.0 = normal).
    pub ui_zoom: f32,
    pub font_family: SharedString,
    pub font_size: f32,
    pub line_height: f32,
    pub font_weight: Weight,
    pub ligatures: bool,
    pub cursor_shape: CursorKind,
    pub cursor_blink: bool,
    pub dim_inactive: bool,
    pub focus_follows_mouse: bool,
    pub tab_indicators: bool,
    pub close_on_left: bool,
    pub inherit_color: bool,
    /// Tam ekran uygulamalarda (alternatif ekran) kenar boşluğu; None = normal boşluk.
    pub alt_padding: Option<f32>,
    pub shell_program: Option<String>,
    pub shell_args: Option<Vec<String>>,
    /// AI panelinde kullanılacak Claude modeli.
    pub ai_model: String,
    /// config.toml okunamadıysa kullanıcıya gösterilecek hata.
    pub error: Option<SharedString>,
}

impl Global for Settings {}

impl Default for Settings {
    fn default() -> Self {
        Self::from_file(ConfigFile::default(), None)
    }
}

impl Settings {
    pub fn effective_font_size(&self) -> f32 {
        self.font_size.clamp(7., 48.)
    }

    /// Terminal ve dosyalarda kullanılan eş aralıklı yazı tipi (kalınlık, bitişik harfler).
    pub fn mono_font(&self) -> Font {
        let mut f = font(self.font_family.clone());
        f.weight = self.font_weight.font_weight();
        if !self.ligatures {
            f.features = FontFeatures(Arc::new(vec![("calt".into(), 0), ("liga".into(), 0)]));
        }
        f
    }

    /// Açık tema mı kullanılıyor (logo ve önizlemeler için).
    pub fn is_light(&self) -> bool {
        self.theme.ui_bg.l > 0.5
    }

    /// Saydamlığı değiştirir (kaydırıcı sürüklenirken, dosyaya yazmadan).
    pub fn set_opacity(&mut self, opacity: f32) {
        self.opacity = opacity.clamp(0.3, 1.);
        let mut theme = (*self.theme).clone();
        theme.set_opacity(self.opacity);
        self.theme = Arc::new(theme);
    }

    fn from_file(file: ConfigFile, error: Option<SharedString>) -> Self {
        let mut errors: Vec<String> = error.into_iter().map(|e| e.to_string()).collect();
        let light = match file.appearance.theme {
            ThemeMode::Dark => false,
            ThemeMode::Light => true,
            ThemeMode::System => !SYSTEM_DARK.load(Ordering::Relaxed),
        };
        let mut theme = if light { Theme::light() } else { Theme::default() };
        for (name, value) in &file.colors {
            if let Err(e) = theme.set_color(name, value) {
                errors.push(e);
            }
        }
        let opacity = (file.appearance.opacity / 100.).clamp(0.3, 1.);
        theme.set_opacity(opacity);
        let language = crate::i18n::LangPref::parse(&file.general.language).unwrap_or_else(|| {
            errors.push(format!("language = \"{}\": auto / tr / en / de", file.general.language));
            crate::i18n::LangPref::Auto
        });
        crate::i18n::set_lang(language.resolve());
        let keymap = Arc::new(crate::keymap::Keymap::new(&file.keys, &mut errors));
        Self {
            language,
            keymap,
            theme: Arc::new(theme),
            theme_mode: file.appearance.theme,
            opacity,
            backdrop: file.appearance.backdrop,
            ui_zoom: (file.appearance.zoom / 100.).clamp(0.5, 2.),
            font_family: file.font.family.into(),
            font_size: file.font.size.clamp(7., 48.),
            line_height: file.font.line_height.clamp(1.0, 2.5),
            font_weight: file.font.weight,
            ligatures: file.font.ligatures,
            cursor_shape: file.cursor.shape,
            cursor_blink: file.cursor.blink,
            dim_inactive: file.panes.dim_inactive,
            focus_follows_mouse: file.panes.focus_follows_mouse,
            tab_indicators: file.tabs.indicators,
            close_on_left: file.tabs.close_button.eq_ignore_ascii_case("left"),
            inherit_color: file.tabs.inherit_color,
            alt_padding: file.terminal.alt_screen_padding.map(|p| p.clamp(0., 60.)),
            shell_program: file.shell.program,
            shell_args: file.shell.args,
            ai_model: file.ai.model,
            error: (!errors.is_empty()).then(|| errors.join(" · ").into()),
        }
    }

    /// Windows: `%APPDATA%/reyminal`; macOS: `~/Library/Application Support/reyminal`;
    /// Linux: `$XDG_CONFIG_HOME/reyminal` (yoksa `~/.config/reyminal`).
    pub fn config_dir() -> Option<PathBuf> {
        #[cfg(windows)]
        {
            std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("reyminal"))
        }
        #[cfg(target_os = "macos")]
        {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/reyminal"))
        }
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            std::env::var_os("XDG_CONFIG_HOME")
                .filter(|p| !p.is_empty())
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
                .map(|d| d.join("reyminal"))
        }
    }

    /// Kullanıcının ev klasörü.
    pub fn home_dir() -> Option<PathBuf> {
        let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
        std::env::var_os(var).filter(|p| !p.is_empty()).map(PathBuf::from)
    }

    pub fn config_path() -> Option<PathBuf> {
        Self::config_dir().map(|d| d.join("config.toml"))
    }

    /// Ayar dosyasını yeniden okuyup hemen uygular.
    pub fn reload(cx: &mut App) {
        cx.set_global(Settings::load());
        cx.refresh_windows();
    }

    /// config.toml'da tek bir değeri değiştirir; yorumlar ve düzen korunur.
    /// `value` TOML biçiminde verilir (`"\"pwsh.exe\""`, `"14"`); `None` satırı kaldırır.
    pub fn set_value(section: &str, key: &str, value: Option<&str>) -> Result<(), String> {
        let path = Self::config_path()
            .ok_or(crate::i18n::t("Ayar klasörü bulunamadı", "Settings folder not found", "Einstellungsordner nicht gefunden"))?;
        let text = std::fs::read_to_string(&path).unwrap_or_else(|_| default_config().to_string());
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        std::fs::write(&path, edit_toml(&text, section, key, value)).map_err(|e| e.to_string())
    }

    /// Dosyayı okur; yoksa açıklamalı varsayılan dosyayı oluşturur.
    pub fn load() -> Self {
        let Some(path) = Self::config_path() else { return Self::default() };
        if !path.exists() {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&path, default_config());
        }
        match std::fs::read_to_string(&path) {
            Ok(text) => match toml::from_str::<ConfigFile>(&text) {
                Ok(file) => Self::from_file(file, None),
                Err(e) => Self::from_file(ConfigFile::default(), Some(format!("config.toml: {}", e.message()).into())),
            },
            Err(_) => Self::default(),
        }
    }

    /// Ayar dosyasını izlemeye başlar; değişince yeniden okuyup tüm pencereleri tazeler.
    pub fn watch(cx: &mut App) {
        let Some(dir) = Self::config_dir() else { return };
        let (tx, mut rx) = mpsc::unbounded::<()>();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(event) = res
                && event.paths.iter().any(|p| p.file_name().is_some_and(|n| n == "config.toml"))
            {
                let _ = tx.unbounded_send(());
            }
        });
        let Ok(mut watcher) = watcher else { return };
        if watcher.watch(&dir, RecursiveMode::NonRecursive).is_err() {
            return;
        }

        cx.spawn(async move |cx| {
            let _watcher = watcher; // görev yaşadıkça izleyici de yaşar
            while rx.next().await.is_some() {
                // Editörler dosyayı birkaç adımda yazar; kısa bekleyip birikenleri boşalt.
                cx.background_executor().timer(Duration::from_millis(120)).await;
                while rx.try_recv().is_ok() {}
                let ok = cx.update(Settings::reload);
                if ok.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}

/// TOML metninde `[section]` altındaki `key` satırını değiştirir/ekler/siler.
fn edit_toml(text: &str, section: &str, key: &str, value: Option<&str>) -> String {
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let header = format!("[{section}]");
    let Some(start) = lines.iter().position(|l| l.trim() == header) else {
        if let Some(v) = value {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(header);
            lines.push(format!("{key} = {v}"));
        }
        return lines.join("\n") + "\n";
    };
    let end = lines[start + 1..].iter().position(|l| l.trim_start().starts_with('[')).map_or(lines.len(), |i| start + 1 + i);
    let is_key = |l: &str| l.trim_start().strip_prefix(key).is_some_and(|r| r.trim_start().starts_with('='));
    match (lines[start + 1..end].iter().position(|l| is_key(l)).map(|i| start + 1 + i), value) {
        (Some(i), Some(v)) => lines[i] = format!("{key} = {v}"),
        (Some(i), None) => {
            lines.remove(i);
        }
        (None, Some(v)) => {
            let mut at = end;
            while at > start + 1 && lines[at - 1].trim().is_empty() {
                at -= 1;
            }
            lines.insert(at, format!("{key} = {v}"));
        }
        (None, None) => {}
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod default_config_tests {
    use super::{ConfigFile, DEFAULT_CONFIG, DEFAULT_CONFIG_DE, DEFAULT_CONFIG_EN};

    /// Tablo yapısı (bölümler ve anahtarlar, değerler dahil) — yorumlar hariç.
    fn shape(text: &str) -> toml::Value {
        toml::from_str(text).expect("default config parses as TOML")
    }

    #[test]
    fn translations_match() {
        for text in [DEFAULT_CONFIG, DEFAULT_CONFIG_EN, DEFAULT_CONFIG_DE] {
            toml::from_str::<ConfigFile>(text).expect("default config parses into ConfigFile");
        }
        let tr = shape(DEFAULT_CONFIG);
        assert_eq!(tr, shape(DEFAULT_CONFIG_EN));
        assert_eq!(tr, shape(DEFAULT_CONFIG_DE));
        // Yorumlu örnek satırlar da aynı olmalı.
        let commented = |s: &str| -> Vec<String> {
            s.lines().filter(|l| l.starts_with("# ") && l.contains(" = ")).map(|l| l.split("   ").next().unwrap_or(l).to_string()).collect()
        };
        assert_eq!(commented(DEFAULT_CONFIG), commented(DEFAULT_CONFIG_EN));
        assert_eq!(commented(DEFAULT_CONFIG), commented(DEFAULT_CONFIG_DE));
    }
}

#[cfg(test)]
mod edit_tests {
    use super::edit_toml;

    #[test]
    fn edits_keep_comments() {
        let text = "[font]\n# boyut\nsize = 14\nsize_x = 1\n\n[shell]\n# program = \"x\"\n";
        let a = edit_toml(text, "font", "size", Some("16"));
        assert!(a.contains("size = 16\nsize_x = 1") && a.contains("# boyut"));
        let b = edit_toml(&a, "shell", "program", Some("\"cmd.exe\""));
        assert!(b.contains("# program = \"x\"\nprogram = \"cmd.exe\""));
        let c = edit_toml(&b, "shell", "program", None);
        assert!(!c.contains("program = \"cmd.exe\""));
        let d = edit_toml(&c, "colors", "accent", Some("\"#ffffff\""));
        assert!(d.ends_with("[colors]\naccent = \"#ffffff\"\n"));
    }
}
