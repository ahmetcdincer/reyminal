//! Renk teması. 2. adımda `config.toml` dosyasından okunacak; şimdilik varsayılan
//! "Reyminal Gece" teması burada sabit.

use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use gpui::{Hsla, Rgba};

#[derive(Clone)]
pub struct Theme {
    /// 0-15: ANSI renkleri, 16-255: xterm küpü ve gri tonları.
    pub ansi: [Rgb; 256],
    pub foreground: Rgb,
    pub background: Rgb,
    pub cursor: Rgb,
    pub selection: Hsla,

    // Arayüz renkleri
    pub ui_bg: Hsla,
    pub ui_titlebar: Hsla,
    pub ui_border: Hsla,
    pub ui_text: Hsla,
    pub ui_muted: Hsla,
    pub ui_accent: Hsla,
    pub ui_accent2: Hsla,
    pub ui_hover: Hsla,
    pub ui_danger: Hsla,
    /// Başarılı / hatalı durum rozetleri ve açılır menü arka planı.
    pub ui_success: Hsla,
    pub ui_error: Hsla,
    pub ui_menu: Hsla,
    /// Pencere saydamlığı (1 = opak). Arka planlar bu kadar opak çizilir.
    pub bg_alpha: f32,
}

const fn rgb(hex: u32) -> Rgb {
    Rgb { r: (hex >> 16) as u8, g: (hex >> 8) as u8, b: hex as u8 }
}

pub fn hsla(c: Rgb) -> Hsla {
    Rgba { r: c.r as f32 / 255.0, g: c.g as f32 / 255.0, b: c.b as f32 / 255.0, a: 1.0 }.into()
}

fn hex(h: u32) -> Hsla {
    hsla(rgb(h))
}

fn hex_a(h: u32, a: f32) -> Hsla {
    let mut c = hex(h);
    c.a = a;
    c
}

impl Default for Theme {
    fn default() -> Self {
        let base16 = [
            0x1b2230, 0xf7768e, 0x4ade80, 0xfbbf24, 0x60a5fa, 0xc084fc, 0x22d3ee, 0xcbd5e1, //
            0x475569, 0xfb7185, 0x86efac, 0xfde68a, 0x93c5fd, 0xd8b4fe, 0x67e8f9, 0xf8fafc,
        ];
        let mut ansi = [Rgb { r: 0, g: 0, b: 0 }; 256];
        for (i, c) in base16.iter().enumerate() {
            ansi[i] = rgb(*c);
        }
        // 16-231: 6x6x6 renk küpü
        let steps = [0u8, 95, 135, 175, 215, 255];
        for i in 0..216 {
            ansi[16 + i] = Rgb { r: steps[i / 36], g: steps[(i / 6) % 6], b: steps[i % 6] };
        }
        // 232-255: gri tonları
        for i in 0..24 {
            let v = 8 + 10 * i as u8;
            ansi[232 + i] = Rgb { r: v, g: v, b: v };
        }

        Self {
            ansi,
            foreground: rgb(0xdcdde0),
            background: rgb(0x111214),
            cursor: rgb(0xd9a35e),
            selection: hex_a(0x8a96a8, 0.30),

            ui_bg: hex(0x111214),
            ui_titlebar: hex(0x16171a),
            ui_border: hex(0x26282c),
            ui_text: hex(0xdcdde0),
            ui_muted: hex(0x868a92),
            ui_accent: hex(0xd9a35e),
            ui_accent2: hex(0x939cab),
            ui_hover: hex_a(0xffffff, 0.06),
            ui_danger: hex(0xe81123),
            ui_success: hex(0x8db38f),
            ui_error: hex(0xd98080),
            ui_menu: hex(0x1b1c20),
            bg_alpha: 1.,
        }
    }
}

impl Theme {
    /// Açık tema.
    pub fn light() -> Self {
        let mut t = Self::default();
        let base16 = [
            0x383a42, 0xd1453a, 0x3f8f3e, 0xb07800, 0x2a6fc0, 0x9a2b98, 0x0e8296, 0xd4d5d9, //
            0x6b6f7a, 0xe0564b, 0x4fa64d, 0xc98d0d, 0x3b82d6, 0xb43cb2, 0x1597ad, 0xf4f4f5,
        ];
        for (i, c) in base16.iter().enumerate() {
            t.ansi[i] = rgb(*c);
        }
        t.foreground = rgb(0x24272e);
        t.background = rgb(0xfafafa);
        t.cursor = rgb(0xb5761a);
        t.selection = hex_a(0x3b82d6, 0.22);
        t.ui_bg = hex(0xfafafa);
        t.ui_titlebar = hex(0xf0f0f2);
        t.ui_border = hex(0xdcdde1);
        t.ui_text = hex(0x24272e);
        t.ui_muted = hex(0x6b6f7a);
        t.ui_accent = hex(0xb5761a);
        t.ui_accent2 = hex(0x5d6675);
        t.ui_hover = hex_a(0x000000, 0.05);
        t.ui_success = hex(0x2f8a4c);
        t.ui_error = hex(0xc6403a);
        t.ui_menu = hex(0xffffff);
        t
    }

    /// Pencere saydamlığını arka plan renklerine uygular.
    pub fn set_opacity(&mut self, opacity: f32) {
        self.bg_alpha = opacity;
        self.ui_bg.a = opacity;
        self.ui_titlebar.a = opacity;
    }
}

fn parse_hex(value: &str) -> Option<Rgb> {
    let v = value.trim().trim_start_matches('#');
    if v.len() != 6 {
        return None;
    }
    u32::from_str_radix(v, 16).ok().map(rgb)
}

impl Theme {
    /// config.toml'daki `[colors]` girdisini uygular.
    pub fn set_color(&mut self, name: &str, value: &str) -> Result<(), String> {
        let c = parse_hex(value).ok_or_else(|| match crate::i18n::lang() {
            crate::i18n::Lang::Tr => format!("renk anlaşılamadı: {name} = \"{value}\" (#rrggbb olmalı)"),
            crate::i18n::Lang::En => format!("invalid color: {name} = \"{value}\" (expected #rrggbb)"),
            crate::i18n::Lang::De => format!("ungültige Farbe: {name} = \"{value}\" (erwartet #rrggbb)"),
        })?;
        const ANSI: [&str; 16] = [
            "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white", //
            "bright_black", "bright_red", "bright_green", "bright_yellow", "bright_blue",
            "bright_magenta", "bright_cyan", "bright_white",
        ];
        if let Some(i) = ANSI.iter().position(|n| *n == name) {
            self.ansi[i] = c;
            return Ok(());
        }
        match name {
            "background" => {
                self.background = c;
                self.ui_bg = hsla(c);
            }
            "foreground" => {
                self.foreground = c;
                self.ui_text = hsla(c);
            }
            "cursor" => self.cursor = c,
            "selection" => {
                let mut s = hsla(c);
                s.a = 0.28;
                self.selection = s;
            }
            "accent" => self.ui_accent = hsla(c),
            "accent2" => self.ui_accent2 = hsla(c),
            _ => return Err(format!("{}: {name}", crate::i18n::t("bilinmeyen renk adı", "unknown color name", "unbekannter Farbname"))),
        }
        Ok(())
    }

    /// Terminal rengini çözer; program OSC 4/10/11 ile bir rengi değiştirdiyse onu kullanır.
    pub fn resolve(&self, color: Color, overrides: &alacritty_terminal::term::color::Colors) -> Rgb {
        match color {
            Color::Spec(rgb) => rgb,
            Color::Indexed(i) => overrides[i as usize].unwrap_or(self.ansi[i as usize]),
            Color::Named(n) => overrides[n].unwrap_or_else(|| self.named(n)),
        }
    }

    fn named(&self, n: NamedColor) -> Rgb {
        let idx = n as usize;
        if idx < 16 {
            return self.ansi[idx];
        }
        match n {
            NamedColor::Foreground | NamedColor::BrightForeground => self.foreground,
            NamedColor::Background => self.background,
            NamedColor::Cursor => self.cursor,
            NamedColor::DimForeground => dim(self.foreground),
            // DimBlack..DimWhite
            _ => {
                let base = (idx - NamedColor::DimBlack as usize).min(7);
                dim(self.ansi[base])
            }
        }
    }

    /// OSC 4/10/11/12 sorguları için rengin şu anki değeri.
    pub fn color_for_index(&self, idx: usize, overrides: &alacritty_terminal::term::color::Colors) -> Rgb {
        if let Some(c) = overrides[idx] {
            return c;
        }
        match idx {
            0..=255 => self.ansi[idx],
            256 => self.foreground,
            257 => self.background,
            258 => self.cursor,
            _ => self.foreground,
        }
    }
}

fn dim(c: Rgb) -> Rgb {
    Rgb { r: (c.r as f32 * 0.66) as u8, g: (c.g as f32 * 0.66) as u8, b: (c.b as f32 * 0.66) as u8 }
}
