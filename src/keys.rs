//! Klavye olaylarını terminalin beklediği bayt dizilerine çevirir.
//!
//! Düz metin (Türkçe harfler, AltGr ile girilen @ { } gibi işaretler, IME) burada
//! ele alınmaz: `None` dönünce Windows olayı WM_CHAR olarak gönderir ve metin
//! `EntityInputHandler::replace_text_in_range` üzerinden gelir.

use alacritty_terminal::term::TermMode;
use gpui::Keystroke;

/// xterm değiştirici parametresi: 1 + shift(1) + alt(2) + ctrl(4).
fn modifier_param(k: &Keystroke) -> u8 {
    let m = &k.modifiers;
    1 + m.shift as u8 + 2 * m.alt as u8 + 4 * m.control as u8
}

pub fn to_esc(k: &Keystroke, mode: TermMode) -> Option<Vec<u8>> {
    let m = &k.modifiers;
    let mp = modifier_param(k);
    let app_cursor = mode.contains(TermMode::APP_CURSOR);
    // AltGr, Windows'ta Ctrl+Alt olarak görünür; o tuşun ürettiği karakter metin yolundan gelsin.
    let altgr_text = m.control && m.alt && k.key_char.as_deref().is_some_and(|c| !c.is_empty());

    let csi_letter = |letter: char| -> Vec<u8> {
        if mp > 1 {
            format!("\x1b[1;{mp}{letter}").into_bytes()
        } else if app_cursor {
            format!("\x1bO{letter}").into_bytes()
        } else {
            format!("\x1b[{letter}").into_bytes()
        }
    };
    let csi_tilde = |n: u8| -> Vec<u8> {
        if mp > 1 { format!("\x1b[{n};{mp}~").into_bytes() } else { format!("\x1b[{n}~").into_bytes() }
    };
    let ss3_fkey = |letter: char| -> Vec<u8> {
        if mp > 1 { format!("\x1b[1;{mp}{letter}").into_bytes() } else { format!("\x1bO{letter}").into_bytes() }
    };

    let bytes: Vec<u8> = match k.key.as_str() {
        "enter" => {
            if m.shift || m.alt {
                // Claude Code ve çoğu TUI, ESC+CR'yi "yeni satır ekle" olarak anlar.
                b"\x1b\r".to_vec()
            } else {
                b"\r".to_vec()
            }
        }
        "backspace" => match (m.control, m.alt) {
            (true, _) => b"\x08".to_vec(),
            (false, true) => b"\x1b\x7f".to_vec(),
            _ => b"\x7f".to_vec(),
        },
        "tab" => {
            if m.shift {
                b"\x1b[Z".to_vec()
            } else {
                b"\t".to_vec()
            }
        }
        "escape" => b"\x1b".to_vec(),
        "up" => csi_letter('A'),
        "down" => csi_letter('B'),
        "right" => csi_letter('C'),
        "left" => csi_letter('D'),
        "home" => csi_letter('H'),
        "end" => csi_letter('F'),
        "pageup" => csi_tilde(5),
        "pagedown" => csi_tilde(6),
        "insert" => csi_tilde(2),
        "delete" => csi_tilde(3),
        "f1" => ss3_fkey('P'),
        "f2" => ss3_fkey('Q'),
        "f3" => ss3_fkey('R'),
        "f4" => ss3_fkey('S'),
        "f5" => csi_tilde(15),
        "f6" => csi_tilde(17),
        "f7" => csi_tilde(18),
        "f8" => csi_tilde(19),
        "f9" => csi_tilde(20),
        "f10" => csi_tilde(21),
        "f11" => csi_tilde(23),
        "f12" => csi_tilde(24),
        "space" if m.control && !m.alt => vec![0],
        _ if altgr_text => return None,
        key if m.control && !m.alt => {
            let mut chars = key.chars();
            let c = chars.next()?;
            if chars.next().is_some() {
                return None;
            }
            let b = match c.to_ascii_lowercase() {
                c @ 'a'..='z' => c as u8 - b'a' + 1,
                '@' | '2' => 0,
                '[' | '3' => 0x1b,
                '\\' | '4' => 0x1c,
                ']' | '5' => 0x1d,
                '^' | '6' => 0x1e,
                '_' | '-' | '7' => 0x1f,
                '?' | '8' => 0x7f,
                _ => return None,
            };
            vec![b]
        }
        _ if m.alt && !m.control => {
            // Alt+harf: ESC önekli karakter (readline kısayolları için).
            let text = k.key_char.as_deref().unwrap_or(k.key.as_str());
            if text.chars().count() != 1 {
                return None;
            }
            let mut v = vec![0x1b];
            v.extend_from_slice(text.as_bytes());
            v
        }
        _ => return None,
    };
    Some(bytes)
}

/// Yapıştırılacak metni hazırlar: satır sonlarını CR'ye çevirir, program bracketed
/// paste istiyorsa metni işaretler arasına alır (Claude Code bunu ister).
pub fn paste_bytes(text: &str, mode: TermMode) -> Vec<u8> {
    let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
    if mode.contains(TermMode::BRACKETED_PASTE) {
        // İçerideki bitiş işaretini temizle; yoksa yapıştırılan metin kaçabilir.
        let safe = normalized.replace("\x1b[201~", "");
        format!("\x1b[200~{safe}\x1b[201~").into_bytes()
    } else {
        normalized.into_bytes()
    }
}
