//! Terminal çıktısının kalıcı kaydı.
//!
//! Her terminal bölmesinin çıktısı (renkleriyle, ANSI olarak) `%APPDATA%\reyminal\history\
//! <kimlik>.ans` dosyasında tutulur. Komut bittiğinde ve program kapanırken yazılır; sekme
//! yeniden açılınca kabuk başlamadan önce ekrana basılır. Zamanlayıcı yok.

use std::{collections::HashSet, path::PathBuf};

use crate::settings::Settings;

/// Bölme başına saklanan en fazla satır.
pub const MAX_LINES: usize = 3000;

fn dir() -> Option<PathBuf> {
    Settings::config_dir().map(|d| d.join("history"))
}

fn path(id: &str) -> Option<PathBuf> {
    // Kimlik dosya adına gider: yalnızca güvenli karakterler.
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return None;
    }
    dir().map(|d| d.join(format!("{id}.ans")))
}

/// Yeni, benzersiz bir kimlik.
pub fn new_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    format!("{ms:x}-{:x}", SEQ.fetch_add(1, Ordering::Relaxed))
}

/// Kaydı okur; sondaki boş satırlar ve araya çıktı girmemiş "önceki oturum"
/// ayırıcıları atılır (açıp kapattıkça birikmesin).
pub fn load(id: &str) -> Option<Vec<u8>> {
    let text = String::from_utf8(std::fs::read(path(id)?).ok()?).ok()?;
    let text = strip_trailing_separators(&text);
    (!text.trim().is_empty()).then(|| text.into_bytes())
}

/// ANSI kaçışları olmadan satırın metni.
fn plain(line: &str) -> String {
    let mut out = String::new();
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            // CSI: ESC [ ... harf
            if chars.peek() == Some(&'[') {
                chars.next();
                for d in chars.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn strip_trailing_separators(text: &str) -> String {
    let mut lines: Vec<&str> = text.split("\r\n").collect();
    while let Some(last) = lines.last() {
        let p = plain(last);
        let p = p.trim();
        if p.is_empty() || (p.starts_with("────") && p.ends_with("────")) {
            lines.pop();
        } else {
            break;
        }
    }
    let mut out = lines.join("\r\n");
    out.push_str("\x1b[0m\r\n");
    out
}

/// Dosyaya yazar (çağıran arka plan iş parçacığında çalıştırır).
pub fn store(id: &str, text: &str) {
    let Some(p) = path(id) else { return };
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // Yarım dosya kalmasın: önce geçici dosyaya yaz, sonra yerine taşı.
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}

#[allow(dead_code)]
pub fn remove(id: &str) {
    if let Some(p) = path(id) {
        let _ = std::fs::remove_file(p);
    }
}

/// Artık hiçbir bölmeye ait olmayan kayıtları siler (açılışta bir kez).
pub fn cleanup(keep: &HashSet<String>) {
    let Some(d) = dir() else { return };
    let Ok(rd) = std::fs::read_dir(d) else { return };
    for e in rd.filter_map(Result::ok) {
        let p = e.path();
        let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        if !keep.contains(&stem) {
            let _ = std::fs::remove_file(p);
        }
    }
}

/// Geri yüklenen çıktının altına konan ayırıcı satır.
pub fn separator(modified: Option<std::time::SystemTime>) -> String {
    let when = modified
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| format_local(d.as_secs() as i64))
        .unwrap_or_default();
    let label = crate::i18n::t("önceki oturum", "previous session", "vorherige Sitzung");
    format!("\x1b[0m\r\n\x1b[2;90m──── {label}{}{when} ────\x1b[0m\r\n\r\n", if when.is_empty() { "" } else { " · " })
}

pub fn modified(id: &str) -> Option<std::time::SystemTime> {
    std::fs::metadata(path(id)?).ok()?.modified().ok()
}

/// Yerel saatle "10.12.2026 11:30" (saat dilimi Windows'tan).
fn format_local(unix: i64) -> String {
    let offset = local_offset_secs();
    let t = unix + offset;
    let days = t.div_euclid(86_400);
    let secs = t.rem_euclid(86_400);
    // Gün sayısından takvim tarihi (Howard Hinnant'ın algoritması).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{d:02}.{m:02}.{y} {:02}:{:02}", secs / 3600, secs % 3600 / 60)
}

#[cfg(windows)]
fn local_offset_secs() -> i64 {
    #[repr(C)]
    struct SystemTime([u16; 8]);
    #[repr(C)]
    struct TimeZoneInformation {
        bias: i32,
        standard_name: [u16; 32],
        standard_date: SystemTime,
        standard_bias: i32,
        daylight_name: [u16; 32],
        daylight_date: SystemTime,
        daylight_bias: i32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetTimeZoneInformation(tz: *mut TimeZoneInformation) -> u32;
    }
    let mut tz: TimeZoneInformation = unsafe { std::mem::zeroed() };
    let r = unsafe { GetTimeZoneInformation(&mut tz) };
    let bias = match r {
        1 => tz.bias + tz.standard_bias,
        2 => tz.bias + tz.daylight_bias,
        0xFFFF_FFFF => 0,
        _ => tz.bias,
    };
    -(bias as i64) * 60
}

/// Linux/macOS: libc `localtime_r` (glibc ve macOS'ta `tm_gmtoff` alanı aynı yerde).
#[cfg(not(windows))]
fn local_offset_secs() -> i64 {
    #[repr(C)]
    struct Tm {
        sec: i32,
        min: i32,
        hour: i32,
        mday: i32,
        mon: i32,
        year: i32,
        wday: i32,
        yday: i32,
        isdst: i32,
        gmtoff: std::ffi::c_long,
        zone: *const std::ffi::c_char,
    }
    unsafe extern "C" {
        fn time(t: *mut i64) -> i64;
        fn localtime_r(t: *const i64, out: *mut Tm) -> *mut Tm;
    }
    unsafe {
        let now = time(std::ptr::null_mut());
        let mut tm: Tm = std::mem::zeroed();
        if localtime_r(&now, &mut tm).is_null() { 0 } else { tm.gmtoff as i64 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_safe_and_unique() {
        let a = new_id();
        let b = new_id();
        assert_ne!(a, b);
        assert!(path(&a).is_some());
        assert!(path("../x").is_none());
        assert!(path("").is_none());
    }

    #[test]
    fn separators_do_not_pile_up() {
        let sep = separator(None);
        let once = format!("PS> echo hi\r\nhi\r\n{sep}");
        let twice = format!("{}{sep}", strip_trailing_separators(&once));
        let cleaned = strip_trailing_separators(&twice);
        assert_eq!(plain(&cleaned).trim_end(), "PS> echo hi\r\nhi");
    }

    #[test]
    fn calendar() {
        // 2026-12-10 08:30 UTC
        let unix = 1_796_891_400;
        let offset = local_offset_secs();
        let s = format_local(unix - offset);
        assert_eq!(s, "10.12.2026 08:30");
    }
}
