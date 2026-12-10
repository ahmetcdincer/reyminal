//! Panodaki görseli ve dosyaları terminale yapıştırılabilir hale getirir.
//!
//! Görsel geçici bir PNG dosyasına yazılır ve terminale dosyanın yolu yapıştırılır.
//! Claude Code gibi araçlar yapıştırılan görsel yolunu ek olarak tanır ("[Image #1]").
//! Yalnızca Ctrl+V'ye basıldığında çalışır; arka planda hiçbir şey yapılmaz.

use std::{
    io::Cursor,
    path::PathBuf,
    time::{Duration, SystemTime},
};

#[cfg(windows)]
pub use win::{copied_files, dib_as_png};

/// Windows panosu (CF_HDROP dosya listesi, CF_DIB bit eşlem).
#[cfg(windows)]
mod win {
    use super::png_from_dib;

    const CF_DIB: u32 = 8;
    const CF_HDROP: u32 = 15;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(hwnd: isize) -> i32;
        fn CloseClipboard() -> i32;
        fn GetClipboardData(format: u32) -> isize;
        fn IsClipboardFormatAvailable(format: u32) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalLock(h: isize) -> *const u8;
        fn GlobalUnlock(h: isize) -> i32;
        fn GlobalSize(h: isize) -> usize;
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn DragQueryFileW(hdrop: isize, index: u32, buf: *mut u16, len: u32) -> u32;
    }

    /// Pano açıkken `f`'i çalıştırır.
    fn with_clipboard<T>(f: impl FnOnce() -> Option<T>) -> Option<T> {
        unsafe {
            if OpenClipboard(0) == 0 {
                return None;
            }
            let out = f();
            CloseClipboard();
            out
        }
    }

    /// Gezginden kopyalanan dosyaların yolları.
    pub fn copied_files() -> Option<Vec<String>> {
        if unsafe { IsClipboardFormatAvailable(CF_HDROP) } == 0 {
            return None;
        }
        with_clipboard(|| unsafe {
            let h = GetClipboardData(CF_HDROP);
            if h == 0 {
                return None;
            }
            let count = DragQueryFileW(h, u32::MAX, std::ptr::null_mut(), 0);
            let mut paths = Vec::new();
            for i in 0..count {
                let len = DragQueryFileW(h, i, std::ptr::null_mut(), 0);
                let mut buf = vec![0u16; len as usize + 1];
                let got = DragQueryFileW(h, i, buf.as_mut_ptr(), buf.len() as u32);
                if got > 0 {
                    paths.push(String::from_utf16_lossy(&buf[..got as usize]));
                }
            }
            (!paths.is_empty()).then_some(paths)
        })
    }

    /// Panodaki bit eşlem (DIB) görseli PNG'ye çevirir (ekran alıntısı araçları çoğu zaman
    /// yalnızca bunu koyar).
    pub fn dib_as_png() -> Option<Vec<u8>> {
        if unsafe { IsClipboardFormatAvailable(CF_DIB) } == 0 {
            return None;
        }
        let dib = with_clipboard(|| unsafe {
            let h = GetClipboardData(CF_DIB);
            if h == 0 {
                return None;
            }
            let ptr = GlobalLock(h);
            if ptr.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(ptr, GlobalSize(h)).to_vec();
            GlobalUnlock(h);
            Some(bytes)
        })?;
        png_from_dib(&dib)
    }
}

/// Linux/macOS: dosya listesi ve bit eşlem panodan GPUI üzerinden (metin ya da görsel
/// olarak) gelir; ayrıca okunacak bir şey yok.
#[cfg(not(windows))]
pub fn copied_files() -> Option<Vec<String>> {
    None
}

#[cfg(not(windows))]
pub fn dib_as_png() -> Option<Vec<u8>> {
    None
}

/// Dosya yöneticilerinin kopyaladığı `file:///…` satırlarını yollara çevirir
/// (Linux'ta Nautilus/Dolphin, panoya metin olarak böyle koyar).
pub fn uri_list_paths(text: &str) -> Option<Vec<String>> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
    if lines.is_empty() || !lines.iter().all(|l| l.starts_with("file://")) {
        return None;
    }
    Some(
        lines
            .iter()
            .map(|l| {
                let rest = &l["file://".len()..];
                percent_decode(&rest[rest.find('/').unwrap_or(0)..])
            })
            .collect(),
    )
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// DIB'in başına BMP dosya başlığı ekleyip PNG olarak yeniden kodlar.
#[cfg_attr(not(windows), allow(dead_code))]
fn png_from_dib(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() < 40 {
        return None;
    }
    let u32_at = |o: usize| u32::from_le_bytes([dib[o], dib[o + 1], dib[o + 2], dib[o + 3]]);
    let header = u32_at(0) as usize;
    let bits = u16::from_le_bytes([dib[14], dib[15]]) as u32;
    let compression = u32_at(16);
    let colors = u32_at(32);
    let palette = if colors > 0 { colors * 4 } else if bits <= 8 { (1 << bits) * 4 } else { 0 };
    // BITMAPINFOHEADER + BI_BITFIELDS: başlıktan sonra 3 renk maskesi gelir.
    let masks = if header == 40 && compression == 3 { 12 } else if header == 40 && compression == 6 { 16 } else { 0 };
    let offset = 14 + header as u32 + palette + masks;

    let mut bmp = Vec::with_capacity(14 + dib.len());
    bmp.extend_from_slice(b"BM");
    bmp.extend_from_slice(&((14 + dib.len()) as u32).to_le_bytes());
    bmp.extend_from_slice(&0u32.to_le_bytes());
    bmp.extend_from_slice(&offset.to_le_bytes());
    bmp.extend_from_slice(dib);

    let img = image::load_from_memory_with_format(&bmp, image::ImageFormat::Bmp).ok()?;
    // 32 bitlik DIB'lerde alfa çoğu zaman boştur; görüntü saydam çıkmasın.
    let img = image::DynamicImage::ImageRgb8(img.to_rgb8());
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Görseli geçici klasöre yazar; bir günden eski kopyaları siler.
pub fn save(bytes: &[u8], ext: &str) -> Option<PathBuf> {
    let dir = std::env::temp_dir().join("reyminal-pano");
    std::fs::create_dir_all(&dir).ok()?;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        let day = Duration::from_secs(24 * 3600);
        for e in entries.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|age| age > day));
            if old {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let path = dir.join(format!("gorsel-{stamp}.{ext}"));
    std::fs::write(&path, bytes).ok()?;
    Some(path)
}

/// Yolu terminale yapıştırılacak biçimde döndürür (boşluk varsa tırnak içinde).
pub fn shell_path(path: &str) -> String {
    let plain = !path.contains([' ', '\'', '"', '(', ')', '&', ';', '$', '`']);
    if plain {
        path.to_string()
    } else if cfg!(windows) {
        format!("\"{path}\"")
    } else {
        format!("'{}'", path.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::png_from_dib;

    #[test]
    fn uri_lists() {
        assert_eq!(
            super::uri_list_paths("file:///home/me/My%20File.png\nfile:///tmp/a").unwrap(),
            vec!["/home/me/My File.png".to_string(), "/tmp/a".to_string()]
        );
        assert!(super::uri_list_paths("hello").is_none());
    }

    /// Gerçek panoyla deneme: `cargo test -- --ignored clipboard_live`
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn clipboard_live() {
        let png = super::dib_as_png().expect("panoda görsel yok");
        let path = super::save(&png, "png").expect("kaydedilemedi");
        let img = image::open(&path).unwrap();
        println!("{} {}x{}", path.display(), img.width(), img.height());
    }

    #[test]
    fn dib_to_png() {
        // 2x1, 24 bit, BI_RGB: kırmızı ve mavi piksel (satır 4 bayta hizalı).
        let mut dib = Vec::new();
        dib.extend_from_slice(&40u32.to_le_bytes());
        dib.extend_from_slice(&2i32.to_le_bytes());
        dib.extend_from_slice(&1i32.to_le_bytes());
        dib.extend_from_slice(&1u16.to_le_bytes());
        dib.extend_from_slice(&24u16.to_le_bytes());
        dib.extend_from_slice(&[0u8; 24]);
        dib.extend_from_slice(&[0, 0, 255, 255, 0, 0, 0, 0]);
        let png = png_from_dib(&dib).expect("png");
        let img = image::load_from_memory(&png).unwrap().to_rgb8();
        assert_eq!(img.get_pixel(0, 0).0, [255, 0, 0]);
        assert_eq!(img.get_pixel(1, 0).0, [0, 0, 255]);
    }
}
