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
    pub label: &'static str,
    pub category: &'static str,
    pub defaults: &'static [&'static str],
}

const fn info(command: Command, id: &'static str, label: &'static str, category: &'static str, defaults: &'static [&'static str]) -> Info {
    Info { command, id, label, category, defaults }
}

/// Bütün komutlar, ayarlarda görünen sırayla.
pub const COMMANDS: &[Info] = &[
    info(Command::Palette, "palette", "Komut paletini aç", "Genel", &["ctrl+shift+p"]),
    info(Command::OpenFile, "open_file", "Dosya aç (bu klasörde ara)", "Genel", &["ctrl+shift+o"]),
    info(Command::Find, "find", "Terminalde ara", "Genel", &["ctrl+shift+f"]),
    info(Command::Settings, "settings", "Ayarları aç", "Genel", &["ctrl+,"]),
    info(Command::NewTab, "new_tab", "Yeni sekme", "Sekmeler ve gruplar", &["ctrl+shift+t"]),
    info(Command::NewGroup, "new_group", "Yeni grup", "Sekmeler ve gruplar", &["ctrl+shift+n"]),
    info(Command::ClosePane, "close", "Bölmeyi / sekmeyi kapat", "Sekmeler ve gruplar", &["ctrl+shift+w"]),
    info(Command::ReopenClosed, "reopen_closed", "Kapatılan sekmeyi geri aç", "Sekmeler ve gruplar", &[]),
    info(Command::NextTab, "next_tab", "Sonraki sekme", "Sekmeler ve gruplar", &["ctrl+tab"]),
    info(Command::PrevTab, "prev_tab", "Önceki sekme", "Sekmeler ve gruplar", &["ctrl+shift+tab"]),
    info(Command::NextGroup, "next_group", "Sonraki grup", "Sekmeler ve gruplar", &["ctrl+shift+down"]),
    info(Command::PrevGroup, "prev_group", "Önceki grup", "Sekmeler ve gruplar", &["ctrl+shift+up"]),
    info(Command::Tab(1), "tab_1", "1. sekmeye geç", "Sekmeler ve gruplar", &["ctrl+1"]),
    info(Command::Tab(2), "tab_2", "2. sekmeye geç", "Sekmeler ve gruplar", &["ctrl+2"]),
    info(Command::Tab(3), "tab_3", "3. sekmeye geç", "Sekmeler ve gruplar", &["ctrl+3"]),
    info(Command::Tab(4), "tab_4", "4. sekmeye geç", "Sekmeler ve gruplar", &["ctrl+4"]),
    info(Command::Tab(5), "tab_5", "5. sekmeye geç", "Sekmeler ve gruplar", &["ctrl+5"]),
    info(Command::Tab(6), "tab_6", "6. sekmeye geç", "Sekmeler ve gruplar", &["ctrl+6"]),
    info(Command::Tab(7), "tab_7", "7. sekmeye geç", "Sekmeler ve gruplar", &["ctrl+7"]),
    info(Command::Tab(8), "tab_8", "8. sekmeye geç", "Sekmeler ve gruplar", &["ctrl+8"]),
    info(Command::LastTab, "last_tab", "Son sekmeye geç", "Sekmeler ve gruplar", &["ctrl+9"]),
    info(Command::SplitRight, "split_right", "Sağa böl", "Bölmeler", &["ctrl+shift+d"]),
    info(Command::SplitDown, "split_down", "Aşağı böl", "Bölmeler", &["ctrl+shift+e"]),
    info(Command::ToggleZoom, "toggle_zoom", "Bölmeyi tam ekran yap / geri al", "Bölmeler", &["ctrl+shift+enter"]),
    info(Command::NextPane, "next_pane", "Sonraki bölme", "Bölmeler", &["ctrl+alt+right", "ctrl+alt+down"]),
    info(Command::PrevPane, "prev_pane", "Önceki bölme", "Bölmeler", &["ctrl+alt+left", "ctrl+alt+up"]),
    info(Command::ToggleSidebar, "toggle_sidebar", "Kenar çubuğunu aç/kapat", "Görünüm", &["ctrl+shift+b"]),
    info(Command::ToggleAi, "toggle_ai", "AI panelini aç/kapat", "Görünüm", &["ctrl+shift+a"]),
    info(Command::ZoomIn, "zoom_in", "Arayüzü büyüt", "Görünüm", &["ctrl+="]),
    info(Command::ZoomOut, "zoom_out", "Arayüzü küçült", "Görünüm", &["ctrl+-"]),
    info(Command::ZoomReset, "zoom_reset", "Arayüz boyutunu sıfırla", "Görünüm", &["ctrl+0"]),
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
            parts.push("Ctrl".to_string());
        }
        if self.alt {
            parts.push("Alt".to_string());
        }
        if self.shift {
            parts.push("Shift".to_string());
        }
        if self.win {
            parts.push("Win".to_string());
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
        "space" => "Boşluk".into(),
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
                            None => errors.push(format!("[keys] {}: \"{part}\" anlaşılmadı", info.id)),
                        }
                    }
                    list
                }
                None => info.defaults.iter().filter_map(|d| Binding::parse(d)).collect(),
            };
            map.bindings.push((info.command, list));
        }
        for id in overrides.keys() {
            if !COMMANDS.iter().any(|i| i.id == id) {
                errors.push(format!("[keys] bilinmeyen komut: {id}"));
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
        let b = Binding::parse("Ctrl+Shift+T").unwrap();
        assert_eq!(b.to_config(), "ctrl+shift+t");
        assert_eq!(b.display(), "Ctrl+Shift+T");
        assert_eq!(Binding::parse("ctrl++").unwrap().key, "+");
        assert_eq!(Binding::parse("ctrl+alt+right").unwrap().display(), "Ctrl+Alt+→");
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
        assert_eq!(map.lookup(&ks("ctrl-t")), Some(Command::NewTab));
        assert_eq!(map.lookup(&ks("ctrl-shift-t")), None);
        assert_eq!(map.lookup(&ks("ctrl-shift-a")), None);
        assert_eq!(map.lookup(&ks("ctrl-shift-d")), Some(Command::SplitRight));
        assert_eq!(map.lookup(&ks("ctrl-shift-=")), Some(Command::ZoomIn));
        assert!(map.is_custom(Command::NewTab));
        let b = Binding::parse("ctrl+shift+d").unwrap();
        assert_eq!(map.conflict(&b, Command::NewTab), Some(Command::SplitRight));
        assert_eq!(map.conflict(&b, Command::SplitRight), None);
    }
}
