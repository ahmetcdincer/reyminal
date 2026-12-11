//! Klavye kısayolları: komutlar, varsayılan tuşlar ve `[keys]` ayarından gelen değişiklikler.
//!
//! `config.toml` içinde:
//! ```toml
//! [keys]
//! new_tab = "ctrl+t"            # tek tuş
//! split_right = "ctrl+shift+d, ctrl+alt+d"   # birden fazla
//! toggle_ai = ""                # kısayolu kaldır
//! ```

use std::collections::HashMap;

use gpui::Keystroke;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Command {
    Palette,
    OpenFile,
    Find,
    NewTab,
    NewGroup,
    ClosePane,
    ReopenClosed,
    NextTab,
    PrevTab,
    NextGroup,
    PrevGroup,
    Tab(u8),
    LastTab,
    SplitRight,
    SplitDown,
    ToggleZoom,
    NextPane,
    PrevPane,
    ToggleSidebar,
    ToggleAi,
    Settings,
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

pub struct Info {
    pub command: Command,
    pub id: &'static str,
    /// Türkçe, İngilizce, Almanca.
    pub labels: [&'static str; 3],
    pub categories: [&'static str; 3],
    pub defaults: &'static [&'static str],
}

impl Info {
    /// Seçili dildeki komut adı.
    pub fn label(&self) -> &'static str {
        let [tr, en, de] = self.labels;
        crate::i18n::t(tr, en, de)
    }

    /// Seçili dildeki bölüm adı.
    pub fn category(&self) -> &'static str {
        let [tr, en, de] = self.categories;
        crate::i18n::t(tr, en, de)
    }
}

const GENERAL: [&str; 3] = ["Genel", "General", "Allgemein"];
const TABS: [&str; 3] = ["Sekmeler ve gruplar", "Tabs and groups", "Tabs und Gruppen"];
const PANES: [&str; 3] = ["Bölmeler", "Panes", "Bereiche"];
const VIEW: [&str; 3] = ["Görünüm", "View", "Ansicht"];

const fn info(
    command: Command,
    id: &'static str,
    labels: [&'static str; 3],
    categories: [&'static str; 3],
    defaults: &'static [&'static str],
) -> Info {
    Info { command, id, labels, categories, defaults }
}

pub const COMMANDS: &[Info] = &[
    info(Command::Palette, "palette", ["Komut paletini aç", "Open command palette", "Befehlspalette öffnen"], GENERAL, &["ctrl+shift+p"]),
    info(Command::OpenFile, "open_file", ["Dosya aç (bu klasörde ara)", "Open file (search this folder)", "Datei öffnen (in diesem Ordner suchen)"], GENERAL, &["ctrl+shift+o"]),
    info(Command::Find, "find", ["Terminalde ara", "Find in terminal", "Im Terminal suchen"], GENERAL, &["ctrl+shift+f"]),
    info(Command::Settings, "settings", ["Ayarları aç", "Open settings", "Einstellungen öffnen"], GENERAL, &["ctrl+,"]),
    info(Command::NewTab, "new_tab", ["Yeni sekme", "New tab", "Neuer Tab"], TABS, &["ctrl+shift+t"]),
    info(Command::NewGroup, "new_group", ["Yeni grup", "New group", "Neue Gruppe"], TABS, &["ctrl+shift+n"]),
    info(Command::ClosePane, "close", ["Bölmeyi / sekmeyi kapat", "Close pane / tab", "Bereich / Tab schließen"], TABS, &["ctrl+shift+w"]),
    info(Command::ReopenClosed, "reopen_closed", ["Kapatılan sekmeyi geri aç", "Reopen closed tab", "Geschlossenen Tab wiederherstellen"], TABS, &[]),
    info(Command::NextTab, "next_tab", ["Sonraki sekme", "Next tab", "Nächster Tab"], TABS, &["ctrl+tab"]),
    info(Command::PrevTab, "prev_tab", ["Önceki sekme", "Previous tab", "Vorheriger Tab"], TABS, &["ctrl+shift+tab"]),
    info(Command::NextGroup, "next_group", ["Sonraki grup", "Next group", "Nächste Gruppe"], TABS, &["ctrl+shift+down"]),
    info(Command::PrevGroup, "prev_group", ["Önceki grup", "Previous group", "Vorherige Gruppe"], TABS, &["ctrl+shift+up"]),
    info(Command::Tab(1), "tab_1", ["1. sekmeye geç", "Go to tab 1", "Zu Tab 1"], TABS, &["ctrl+1"]),
    info(Command::Tab(2), "tab_2", ["2. sekmeye geç", "Go to tab 2", "Zu Tab 2"], TABS, &["ctrl+2"]),
    info(Command::Tab(3), "tab_3", ["3. sekmeye geç", "Go to tab 3", "Zu Tab 3"], TABS, &["ctrl+3"]),
    info(Command::Tab(4), "tab_4", ["4. sekmeye geç", "Go to tab 4", "Zu Tab 4"], TABS, &["ctrl+4"]),
    info(Command::Tab(5), "tab_5", ["5. sekmeye geç", "Go to tab 5", "Zu Tab 5"], TABS, &["ctrl+5"]),
    info(Command::Tab(6), "tab_6", ["6. sekmeye geç", "Go to tab 6", "Zu Tab 6"], TABS, &["ctrl+6"]),
    info(Command::Tab(7), "tab_7", ["7. sekmeye geç", "Go to tab 7", "Zu Tab 7"], TABS, &["ctrl+7"]),
    info(Command::Tab(8), "tab_8", ["8. sekmeye geç", "Go to tab 8", "Zu Tab 8"], TABS, &["ctrl+8"]),
    info(Command::LastTab, "last_tab", ["Son sekmeye geç", "Go to last tab", "Zum letzten Tab"], TABS, &["ctrl+9"]),
    info(Command::SplitRight, "split_right", ["Sağa böl", "Split right", "Rechts teilen"], PANES, &["ctrl+shift+d"]),
    info(Command::SplitDown, "split_down", ["Aşağı böl", "Split down", "Unten teilen"], PANES, &["ctrl+shift+e"]),
    info(Command::ToggleZoom, "toggle_zoom", ["Bölmeyi tam ekran yap / geri al", "Toggle maximized pane", "Bereich maximieren / wiederherstellen"], PANES, &["ctrl+shift+enter"]),
    info(Command::NextPane, "next_pane", ["Sonraki bölme", "Next pane", "Nächster Bereich"], PANES, &["ctrl+alt+right", "ctrl+alt+down"]),
    info(Command::PrevPane, "prev_pane", ["Önceki bölme", "Previous pane", "Vorheriger Bereich"], PANES, &["ctrl+alt+left", "ctrl+alt+up"]),
    info(Command::ToggleSidebar, "toggle_sidebar", ["Kenar çubuğunu aç/kapat", "Toggle sidebar", "Seitenleiste ein/aus"], VIEW, &["ctrl+shift+b"]),
    info(Command::ToggleAi, "toggle_ai", ["AI panelini aç/kapat", "Toggle AI panel", "KI-Panel ein/aus"], VIEW, &["ctrl+shift+a"]),
    info(Command::ZoomIn, "zoom_in", ["Arayüzü büyüt", "Zoom in", "Oberfläche vergrößern"], VIEW, &["ctrl+="]),
    info(Command::ZoomOut, "zoom_out", ["Arayüzü küçült", "Zoom out", "Oberfläche verkleinern"], VIEW, &["ctrl+-"]),
    info(Command::ZoomReset, "zoom_reset", ["Arayüz boyutunu sıfırla", "Reset UI size", "Oberflächengröße zurücksetzen"], VIEW, &["ctrl+0"]),
];

pub fn info_of(command: Command) -> &'static Info {
    COMMANDS.iter().find(|i| i.command == command).expect("komut listede yok")
}

/// Tek bir tuş birleşimi.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Binding {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: String,
}

impl Binding {
    /// "ctrl+shift+t" biçimini çözer.
    pub fn parse(s: &str) -> Option<Self> {
        let s = s.trim().to_lowercase();
        if s.is_empty() {
            return None;
        }
        // "ctrl++" gibi: son parça "+" tuşunun kendisi olabilir.
        let (mods, key) = if let Some(rest) = s.strip_suffix("++") {
            (rest, "+".to_string())
        } else if s == "+" {
            ("", "+".to_string())
        } else {
            match s.rsplit_once('+') {
                Some((m, k)) => (m, k.to_string()),
                None => ("", s.clone()),
            }
        };
        let mut b = Binding { ctrl: false, alt: false, shift: false, win: false, key: normalize_key(&key) };
        for m in mods.split('+').filter(|m| !m.is_empty()) {
            match m {
                "ctrl" | "control" => b.ctrl = true,
                "alt" => b.alt = true,
                "shift" => b.shift = true,
                "win" | "super" | "cmd" => b.win = true,
                _ => return None,
            }
        }
        (!b.key.is_empty()).then_some(b)
    }

    /// Basılan tuştan bağlama (yalnız değiştirici tuşa basıldıysa `None`).
    pub fn from_keystroke(k: &Keystroke) -> Option<Self> {
        let key = normalize_key(&k.key.to_lowercase());
        if matches!(key.as_str(), "" | "control" | "ctrl" | "shift" | "alt" | "platform" | "win" | "function" | "capslock") {
            return None;
        }
        let m = &k.modifiers;
        Some(Binding { ctrl: m.control, alt: m.alt, shift: m.shift, win: m.platform, key })
    }

    /// Ayar dosyasına yazılan biçim.
    pub fn to_config(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        if self.ctrl {
            parts.push("ctrl");
        }
        if self.alt {
            parts.push("alt");
        }
        if self.shift {
            parts.push("shift");
        }
        if self.win {
            parts.push("win");
        }
        let mut s = parts.join("+");
        if !s.is_empty() {
            s.push('+');
        }
        s.push_str(&self.key);
        s
    }

    /// Ekranda gösterilen parçalar: ["Ctrl", "Shift", "T"].
    pub fn display_parts(&self) -> Vec<String> {
        let mut parts = Vec::new();
        if self.ctrl {
            parts.push(crate::i18n::t("Ctrl", "Ctrl", "Strg").to_string());
        }
        let mac = cfg!(target_os = "macos");
        if self.alt {
            parts.push(if mac { "Option" } else { "Alt" }.to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.win {
            parts.push(if mac { "Cmd" } else if cfg!(windows) { "Win" } else { "Super" }.to_string());
        }
        parts.push(display_key(&self.key));
        parts
    }

    pub fn display(&self) -> String {
        self.display_parts().join("+")
    }

    /// Basılan tuş bu bağlamaya uyuyor mu? Simge tuşlarında Shift önemsenmez
    /// (klavye düzenine göre "+" ya da "=" Shift ile gelir).
    pub fn matches(&self, k: &Keystroke) -> bool {
        let Some(b) = Binding::from_keystroke(k) else { return false };
        let symbol = self.key.chars().count() == 1 && !self.key.chars().all(char::is_alphanumeric);
        b.key == self.key
            && b.ctrl == self.ctrl
            && b.alt == self.alt
            && b.win == self.win
            && (b.shift == self.shift || symbol)
    }
}

fn normalize_key(k: &str) -> String {
    match k {
        "esc" => "escape".into(),
        "return" => "enter".into(),
        "arrowup" => "up".into(),
        "arrowdown" => "down".into(),
        "arrowleft" => "left".into(),
        "arrowright" => "right".into(),
        "del" => "delete".into(),
        "pgup" => "pageup".into(),
        "pgdn" => "pagedown".into(),
        other => other.into(),
    }
}

fn display_key(k: &str) -> String {
    match k {
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "enter" => "Enter".into(),
        "tab" => "Tab".into(),
        "space" => crate::i18n::t("Boşluk", "Space", "Leertaste").into(),
        "escape" => "Esc".into(),
        "backspace" => "Backspace".into(),
        "delete" => "Delete".into(),
        "pageup" => "PgUp".into(),
        "pagedown" => "PgDn".into(),
        "home" => "Home".into(),
        "end" => "End".into(),
        "insert" => "Insert".into(),
        k if k.starts_with('f') && k.len() > 1 && k[1..].chars().all(|c| c.is_ascii_digit()) => k.to_uppercase(),
        k => {
            let mut c = k.chars();
            match c.next() {
                Some(first) => first.to_uppercase().chain(c).collect(),
                None => String::new(),
            }
        }
    }
}

/// Geçerli kısayol tablosu (varsayılanlar + kullanıcı değişiklikleri).
#[derive(Clone, Default, Debug)]
pub struct Keymap {
    bindings: Vec<(Command, Vec<Binding>)>,
    /// Kullanıcının değiştirdiği komutlar (sıfırla düğmesi için).
    custom: Vec<Command>,
}

/// macOS'ta varsayılan kısayoldaki `ctrl` → `cmd` (Ctrl+Tab gibi sekme geçişleri hariç).
fn platform_default(d: &str) -> String {
    if cfg!(target_os = "macos") && !d.ends_with("+tab") {
        d.split('+').map(|p| if p == "ctrl" { "cmd" } else { p }).collect::<Vec<_>>().join("+")
    } else {
        d.to_string()
    }
}

impl Keymap {
    pub fn new(overrides: &HashMap<String, String>, errors: &mut Vec<String>) -> Self {
        let mut map = Keymap::default();
        for info in COMMANDS {
            let list = match overrides.get(info.id) {
                Some(text) => {
                    map.custom.push(info.command);
                    let mut list = Vec::new();
                    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                        match Binding::parse(part) {
                            Some(b) => list.push(b),
                            None => errors.push(crate::i18n::pick(
                                format!("[keys] {}: \"{part}\" anlaşılmadı", info.id),
                                format!("[keys] {}: \"{part}\" not understood", info.id),
                                format!("[keys] {}: \"{part}\" nicht erkannt", info.id),
                            )),
                        }
                    }
                    list
                }
                // macOS: varsayılan kısayollarda Ctrl yerine Cmd (Ctrl terminalde kalır).
                None => info.defaults.iter().filter_map(|d| Binding::parse(&platform_default(d))).collect(),
            };
            map.bindings.push((info.command, list));
        }
        for id in overrides.keys() {
            if !COMMANDS.iter().any(|i| i.id == id) {
                errors.push(crate::i18n::pick(
                    format!("[keys] bilinmeyen komut: {id}"),
                    format!("[keys] unknown command: {id}"),
                    format!("[keys] unbekannter Befehl: {id}"),
                ));
            }
        }
        map
    }

    pub fn bindings(&self, command: Command) -> &[Binding] {
        self.bindings.iter().find(|(c, _)| *c == command).map_or(&[], |(_, b)| b.as_slice())
    }

    pub fn is_custom(&self, command: Command) -> bool {
        self.custom.contains(&command)
    }

    /// Basılan tuşa bağlı komut.
    pub fn lookup(&self, k: &Keystroke) -> Option<Command> {
        self.bindings.iter().find(|(_, list)| list.iter().any(|b| b.matches(k))).map(|(c, _)| *c)
    }

    /// Bu tuşu kullanan başka komut.
    pub fn conflict(&self, b: &Binding, except: Command) -> Option<Command> {
        self.bindings.iter().find(|(c, list)| *c != except && list.contains(b)).map(|(c, _)| *c)
    }

    /// Paletteki ipucu için ilk kısayol ("" = yok).
    pub fn hint(&self, command: Command) -> String {
        self.bindings(command).first().map(Binding::display).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ks(s: &str) -> Keystroke {
        Keystroke::parse(s).unwrap()
    }

    #[test]
    fn parse_and_format() {
        crate::i18n::set_lang(crate::i18n::Lang::En); // "Ctrl" (Almancada "Strg")
        let b = Binding::parse("Ctrl+Shift+T").unwrap();
        assert_eq!(b.to_config(), "ctrl+shift+t");
        assert_eq!(b.display(), "Ctrl+Shift+T");
        assert_eq!(Binding::parse("ctrl++").unwrap().key, "+");
        let alt = if cfg!(target_os = "macos") { "Option" } else { "Alt" };
        assert_eq!(Binding::parse("ctrl+alt+right").unwrap().display(), format!("Ctrl+{alt}+→"));
        assert!(Binding::parse("hyper+x").is_none());
    }

    #[test]
    fn overrides_and_lookup() {
        let mut errors = Vec::new();
        let mut o = HashMap::new();
        o.insert("new_tab".to_string(), "ctrl+t".to_string());
        o.insert("toggle_ai".to_string(), String::new());
        let map = Keymap::new(&o, &mut errors);
        assert!(errors.is_empty());
        // Varsayılanlar macOS'ta Cmd ile gelir; ayardan verilenler olduğu gibi kalır.
        let m = if cfg!(target_os = "macos") { "cmd" } else { "ctrl" };
        assert_eq!(map.lookup(&ks("ctrl-t")), Some(Command::NewTab));
        assert_eq!(map.lookup(&ks(&format!("{m}-shift-t"))), None);
        assert_eq!(map.lookup(&ks(&format!("{m}-shift-a"))), None);
        assert_eq!(map.lookup(&ks(&format!("{m}-shift-d"))), Some(Command::SplitRight));
        assert_eq!(map.lookup(&ks(&format!("{m}-shift-="))), Some(Command::ZoomIn));
        assert!(map.is_custom(Command::NewTab));
        let b = Binding::parse(&format!("{m}+shift+d")).unwrap();
        assert_eq!(map.conflict(&b, Command::NewTab), Some(Command::SplitRight));
        assert_eq!(map.conflict(&b, Command::SplitRight), None);
    }
}
