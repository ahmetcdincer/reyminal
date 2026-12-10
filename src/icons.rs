//! Simgeler ve arayüz yazı tipleri, platforma göre.
//!
//! Arayüz simgeleri Segoe Fluent Icons kod noktalarıyla yazılır (`0xE713` = ayarlar gibi).
//! Windows'ta yazı tipi sistemde var. Segoe yazı tipleri başka sistemlere dağıtılamadığı
//! için macOS ve Linux'ta her kod, programa gömülü VS Code Codicons yazı tipindeki
//! (CC-BY-4.0, `assets/fonts/CODICON-LICENSE.txt`) en yakın simgeye çevrilir.

/// Git dalı simgesi (Fluent'te karşılığı yok; Windows'ta Segoe UI Symbol'den gelir).
pub const BRANCH: u32 = 0x2387;

/// Arayüz yazı tipi.
#[cfg(windows)]
pub const UI_FONT: &str = "Segoe UI";
/// Arayüz yazı tipi (GPUI'de sistemin arayüz yazı tipi: macOS'ta San Francisco; Linux'ta
/// bulunamazsa GPUI'nin yedek listesinden Ubuntu / Cantarell / Noto Sans / DejaVu Sans).
#[cfg(not(windows))]
pub const UI_FONT: &str = ".SystemUIFont";

/// Arayüzdeki eş aralıklı yazılar (kısayol ipuçları, rozetler).
#[cfg(windows)]
pub const MONO: &str = "Cascadia Mono";
/// Arayüzdeki eş aralıklı yazılar: programa gömülü Hack.
#[cfg(not(windows))]
pub const MONO: &str = "Hack";

#[cfg(windows)]
const ICON_FONT: &str = "Segoe Fluent Icons";
/// Gömülü Codicons yazı tipinin aile adı.
#[cfg(not(windows))]
const ICON_FONT: &str = "codicon";

/// Bir simgeyi çizmek için yazı tipi, karakter ve boyut çarpanı.
pub fn glyph(code: u32) -> (&'static str, char, f32) {
    #[cfg(windows)]
    {
        if code == BRANCH {
            return ("Segoe UI Symbol", char::from_u32(code).unwrap_or(' '), 1.25);
        }
        (ICON_FONT, char::from_u32(code).unwrap_or(' '), 1.)
    }
    #[cfg(not(windows))]
    {
        // Codicons, Fluent simgelerinden biraz küçük çizilir.
        (ICON_FONT, char::from_u32(codicon(code)).unwrap_or(' '), 1.15)
    }
}

/// Simgeyi çizen öğe (boyut piksel olarak; platformun yazı tipine göre ölçeklenir).
pub fn element(code: u32, size: f32) -> gpui::Div {
    use gpui::{ParentElement, Styled};
    let (font, c, scale) = glyph(code);
    gpui::div().flex_none().font_family(font).text_size(gpui::px(size * scale)).child(c.to_string())
}

/// Segoe Fluent Icons kod noktası → Codicons kod noktası.
#[cfg_attr(windows, allow(dead_code))]
fn codicon(code: u32) -> u32 {
    match code {
        BRANCH => 0xEC6F,  // git-branch
        0xE700 => 0xEB94,  // GlobalNavButton → menu
        0xE70F => 0xEA73,  // Edit → edit
        0xE710 => 0xEA60,  // Add → add
        0xE711 => 0xEA76,  // Cancel → close
        0xE712 => 0xEA7C,  // More → ellipsis
        0xE713 => 0xEB51,  // Setting → settings-gear
        0xE718 => 0xEBA0,  // Pin → pinned
        0xE719 => 0xEB29,  // Shop → package
        0xE71F => 0xEB82,  // ZoomOut → zoom-out
        0xE721 => 0xEA6D,  // Search → search
        0xE72C => 0xEB37,  // Refresh → refresh
        0xE72D => 0xEB9D,  // Share (oturum çıktısı) → output
        0xE734 => 0xEA6A,  // FavoriteStar → star-empty
        0xE73E => 0xEAB2,  // CheckMark → check
        0xE73F => 0xEB4D,  // BackToWindow → screen-normal
        0xE740 => 0xEB4C,  // FullScreen → screen-full
        0xE74A => 0xEAA1,  // Up → arrow-up
        0xE74B => 0xEA9A,  // Down → arrow-down
        0xE74E => 0xEB4B,  // Save → save
        0xE753 => 0xEBAA,  // Cloud → cloud
        0xE756 => 0xEA85,  // CommandPrompt → terminal
        0xE762 => 0xEAB3,  // MultiSelect → checklist
        0xE765 => 0xEA65,  // Keyboard → keyboard
        0xE768 => 0xEB2C,  // Play → play
        0xE76B => 0xEAB5,  // ChevronLeft → chevron-left
        0xE76C => 0xEAB6,  // ChevronRight → chevron-right
        0xE774 => 0xEB01,  // Globe → globe
        0xE77A => 0xEB2B,  // Unpin → pin
        0xE790 => 0xEB5C,  // Color → symbol-color
        0xE7A7 => 0xEAE2,  // Undo → discard
        0xE7FB => 0xEB56,  // (böl) → split-horizontal
        0xE7FC => 0xEC17,  // Game → game
        0xE81C => 0xEA82,  // History → history
        0xE838 => 0xEAF7,  // FolderOpen → folder-opened
        0xE896 => 0xEB40,  // Download (git pull) → repo-pull
        0xE89F => 0xEBF3,  // ClosePane → layout-sidebar-left
        0xE8A0 => 0xEBF4,  // OpenPane → layout-sidebar-right
        0xE8A3 => 0xEB81,  // ZoomIn → zoom-in
        0xE8A5 => 0xEA7B,  // Document → file
        0xE8A9 => 0xEBEB,  // ViewAll → layout
        0xE8AC => 0xEA73,  // Rename → edit
        0xE8B7 => 0xEA83,  // Folder → folder
        0xE8BB => 0xEA76,  // ChromeClose → close
        0xE8C8 => 0xEBCC,  // Copy → copy
        0xE8E5 => 0xEA94,  // OpenFile → go-to-file
        0xE8EA => 0xEADB,  // CellPhone → device-mobile
        0xE8F4 => 0xEA80,  // NewFolder → new-folder
        0xE921 => 0xEABA,  // ChromeMinimize → chrome-minimize
        0xE922 => 0xEAB9,  // ChromeMaximize → chrome-maximize
        0xE923 => 0xEABB,  // ChromeRestore → chrome-restore
        0xE943 => 0xEAC4,  // Code → code
        0xE945 => 0xEC10,  // LightningBolt (AI) → sparkle
        0xE99A => 0xEC20,  // Robot → robot
        0xE9D9 => 0xEA68,  // Diagnostic (git status) → source-control
        0xEB51 => 0xEB05,  // Heart → heart
        _ => 0xEA71,       // bilinmeyen → circle-filled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_used_icon_has_a_codicon() {
        // Arayüzde kullanılan bütün Fluent kodları açıkça eşlenmiş olmalı (yedeğe düşmesin).
        let used = [
            0xE700, 0xE70F, 0xE710, 0xE711, 0xE712, 0xE713, 0xE718, 0xE719, 0xE71F, 0xE721, 0xE72C, 0xE72D, 0xE734, 0xE73E,
            0xE73F, 0xE740, 0xE74A, 0xE74B, 0xE74E, 0xE753, 0xE756, 0xE762, 0xE765, 0xE768, 0xE76B, 0xE76C, 0xE774, 0xE77A,
            0xE790, 0xE7A7, 0xE7FB, 0xE7FC, 0xE81C, 0xE838, 0xE896, 0xE89F, 0xE8A0, 0xE8A3, 0xE8A5, 0xE8A9, 0xE8AC, 0xE8B7,
            0xE8BB, 0xE8C8, 0xE8E5, 0xE8EA, 0xE8F4, 0xE921, 0xE922, 0xE923, 0xE943, 0xE945, 0xE99A, 0xE9D9, 0xEB51, BRANCH,
        ];
        for code in used {
            assert_ne!(codicon(code), 0xEA71, "{code:#X} eşlenmemiş");
        }
    }
}
