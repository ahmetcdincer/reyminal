//! Arayüz dili: Türkçe, İngilizce, Almanca.
//!
//! Metinler çağrıldıkları yerde üç dilde yazılır: `t("Ayarlar", "Settings", "Einstellungen")`.
//! Böylece anahtar tablosu tutmak gerekmez; çeviri kodun yanında durur. Seçili dil
//! global bir atomikte tutulur (ayarlar her okunduğunda güncellenir) ve arayüz her
//! çizimde metni yeniden seçtiği için dil değişince hemen uygulanır.
//!
//! `[general] language = "auto"` iken Windows'un arayüz dili kullanılır; Türkçe ya da
//! Almanca değilse İngilizce.

use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Tr = 0,
    En = 1,
    De = 2,
}

/// Ayar dosyasındaki dil seçimi.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum LangPref {
    #[default]
    Auto,
    Fixed(Lang),
}

impl LangPref {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "" | "auto" | "system" => LangPref::Auto,
            "tr" | "turkish" | "türkçe" => LangPref::Fixed(Lang::Tr),
            "en" | "english" => LangPref::Fixed(Lang::En),
            "de" | "german" | "deutsch" => LangPref::Fixed(Lang::De),
            _ => return None,
        })
    }

    /// config.toml'a yazılan değer.
    pub fn to_config(self) -> &'static str {
        match self {
            LangPref::Auto => "auto",
            LangPref::Fixed(Lang::Tr) => "tr",
            LangPref::Fixed(Lang::En) => "en",
            LangPref::Fixed(Lang::De) => "de",
        }
    }

    pub fn resolve(self) -> Lang {
        match self {
            LangPref::Auto => system_lang(),
            LangPref::Fixed(l) => l,
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(u8::MAX);

pub fn lang() -> Lang {
    match LANG.load(Ordering::Relaxed) {
        0 => Lang::Tr,
        1 => Lang::En,
        2 => Lang::De,
        _ => {
            let l = system_lang();
            set_lang(l);
            l
        }
    }
}

pub fn set_lang(l: Lang) {
    LANG.store(l as u8, Ordering::Relaxed);
}

/// Seçili dildeki metni döndürür.
#[inline]
pub fn t(tr: &'static str, en: &'static str, de: &'static str) -> &'static str {
    match lang() {
        Lang::Tr => tr,
        Lang::En => en,
        Lang::De => de,
    }
}

/// Seçili dile göre değer seçer (biçimli metinler için: `tx(format!(..), format!(..), ..)`
/// yerine `match lang()` de kullanılabilir).
#[inline]
pub fn pick<T>(tr: T, en: T, de: T) -> T {
    match lang() {
        Lang::Tr => tr,
        Lang::En => en,
        Lang::De => de,
    }
}

/// Windows arayüz dili; bilinmeyen dillerde İngilizce.
pub fn system_lang() -> Lang {
    from_langid(ui_langid())
}

fn from_langid(id: u16) -> Lang {
    match id & 0x3ff {
        0x1f => Lang::Tr,
        0x07 => Lang::De,
        _ => Lang::En,
    }
}

#[cfg(windows)]
fn ui_langid() -> u16 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    unsafe { GetUserDefaultUILanguage() }
}

#[cfg(not(windows))]
fn ui_langid() -> u16 {
    // LC_ALL > LC_MESSAGES > LANG; macOS'ta Dock'tan açılan uygulamada bunlar boş olur,
    // o zaman sistem tercihi (AppleLanguages) bir kez okunur.
    let v = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .find(|v| !v.is_empty() && v != "C" && v != "POSIX")
        .unwrap_or_default();
    #[cfg(target_os = "macos")]
    let v = if !v.is_empty() {
        v
    } else {
        std::process::Command::new("defaults")
            .args(["read", "-g", "AppleLanguages"])
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim_start_matches(|c: char| c == '(' || c == '"' || c.is_whitespace()).to_string())
            .unwrap_or_default()
    };
    let v = v.to_ascii_lowercase();
    if v.starts_with("tr") {
        0x1f
    } else if v.starts_with("de") {
        0x07
    } else {
        0x09
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn langid_mapping() {
        assert_eq!(from_langid(0x041f), Lang::Tr); // tr-TR
        assert_eq!(from_langid(0x0407), Lang::De); // de-DE
        assert_eq!(from_langid(0x0c07), Lang::De); // de-AT
        assert_eq!(from_langid(0x0409), Lang::En); // en-US
        assert_eq!(from_langid(0x040c), Lang::En); // fr-FR → İngilizce
    }

    #[test]
    fn pref_parse() {
        assert_eq!(LangPref::parse("auto"), Some(LangPref::Auto));
        assert_eq!(LangPref::parse("DE"), Some(LangPref::Fixed(Lang::De)));
        assert_eq!(LangPref::parse("xx"), None);
    }
}
