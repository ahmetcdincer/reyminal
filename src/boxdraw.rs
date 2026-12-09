//! Kutu çizim (U+2500–U+257F) ve blok (U+2580–U+259F) karakterlerini yazı tipinden
//! almak yerine hücreye tam oturacak şekilde kendimiz çizeriz. Böylece satır aralığı
//! ne olursa olsun çizgiler birbirine değer; Claude Code'un giriş kutusu kusursuz görünür.

use gpui::{Bounds, Hsla, PathBuilder, Pixels, Window, fill, point, px, size};

/// Kol kalınlığı: 0 yok, 1 ince, 2 kalın, 3 çift.
type Arms = [u8; 4]; // yukarı, sağ, aşağı, sol

fn arms(c: char) -> Option<Arms> {
    Some(match c {
        '─' => [0, 1, 0, 1],
        '│' => [1, 0, 1, 0],
        '┌' => [0, 1, 1, 0],
        '┐' => [0, 0, 1, 1],
        '└' => [1, 1, 0, 0],
        '┘' => [1, 0, 0, 1],
        '├' => [1, 1, 1, 0],
        '┤' => [1, 0, 1, 1],
        '┬' => [0, 1, 1, 1],
        '┴' => [1, 1, 0, 1],
        '┼' => [1, 1, 1, 1],
        '━' => [0, 2, 0, 2],
        '┃' => [2, 0, 2, 0],
        '┏' => [0, 2, 2, 0],
        '┓' => [0, 0, 2, 2],
        '┗' => [2, 2, 0, 0],
        '┛' => [2, 0, 0, 2],
        '┣' => [2, 2, 2, 0],
        '┫' => [2, 0, 2, 2],
        '┳' => [0, 2, 2, 2],
        '┻' => [2, 2, 0, 2],
        '╋' => [2, 2, 2, 2],
        '═' => [0, 3, 0, 3],
        '║' => [3, 0, 3, 0],
        '╔' => [0, 3, 3, 0],
        '╗' => [0, 0, 3, 3],
        '╚' => [3, 3, 0, 0],
        '╝' => [3, 0, 0, 3],
        '╠' => [3, 3, 3, 0],
        '╣' => [3, 0, 3, 3],
        '╦' => [0, 3, 3, 3],
        '╩' => [3, 3, 0, 3],
        '╬' => [3, 3, 3, 3],
        '╴' => [0, 0, 0, 1],
        '╵' => [1, 0, 0, 0],
        '╶' => [0, 1, 0, 0],
        '╷' => [0, 0, 1, 0],
        '╸' => [0, 0, 0, 2],
        '╹' => [2, 0, 0, 0],
        '╺' => [0, 2, 0, 0],
        '╻' => [0, 0, 2, 0],
        _ => return None,
    })
}

/// Bu karakteri kendimiz mi çiziyoruz?
pub fn is_builtin(c: char) -> bool {
    arms(c).is_some() || matches!(c, '╭' | '╮' | '╯' | '╰' | '\u{2580}'..='\u{259F}')
}

/// Çizimi pikselle hizalar; bulanık çizgi oluşmasın.
fn snap(v: Pixels) -> Pixels {
    v.round()
}

pub fn paint(c: char, cell: Bounds<Pixels>, color: Hsla, window: &mut Window) {
    let (x0, y0) = (snap(cell.origin.x), snap(cell.origin.y));
    let (x1, y1) = (snap(cell.origin.x + cell.size.width), snap(cell.origin.y + cell.size.height));
    let (w, h) = (x1 - x0, y1 - y0);
    let light = (w / 7.).round().max(px(1.));
    let cx = snap(x0 + w / 2. - light / 2.);
    let cy = snap(y0 + h / 2. - light / 2.);

    let rect = |window: &mut Window, x: Pixels, y: Pixels, rw: Pixels, rh: Pixels, color: Hsla| {
        window.paint_quad(fill(Bounds::new(point(x, y), size(rw, rh)), color));
    };

    if let Some([up, right, down, left]) = arms(c) {
        // Her kol için: (kalınlık, çift mi)
        let spec = |weight: u8| match weight {
            2 => (light * 2., false),
            3 => (light, true),
            _ => (light, false),
        };
        let gap = light; // çift çizgide iki çizgi arası
        let draw_v = |window: &mut Window, from: Pixels, to: Pixels, weight: u8| {
            let (t, double) = spec(weight);
            if double {
                rect(window, cx - gap, from, t, to - from, color);
                rect(window, cx + gap, from, t, to - from, color);
            } else {
                rect(window, cx + light / 2. - t / 2., from, t, to - from, color);
            }
        };
        let draw_h = |window: &mut Window, from: Pixels, to: Pixels, weight: u8| {
            let (t, double) = spec(weight);
            if double {
                rect(window, from, cy - gap, to - from, t, color);
                rect(window, from, cy + gap, to - from, t, color);
            } else {
                rect(window, from, cy + light / 2. - t / 2., to - from, t, color);
            }
        };
        // Kollar merkezde, karşı kolun kalınlığı kadar üst üste biner: köşede ne boşluk
        // ne de dışarı taşan çıkıntı kalır.
        let half = |weight: u8| match weight {
            0 => px(0.),
            2 => light,
            3 => gap + light / 2.,
            _ => light / 2.,
        };
        let (mx, my) = (cx + light / 2., cy + light / 2.);
        let h_ext = half(left.max(right));
        let v_ext = half(up.max(down));
        if up > 0 {
            draw_v(window, y0, if h_ext > px(0.) { my + h_ext } else { my }, up);
        }
        if down > 0 {
            draw_v(window, if h_ext > px(0.) { my - h_ext } else { my }, y1, down);
        }
        if left > 0 {
            draw_h(window, x0, if v_ext > px(0.) { mx + v_ext } else { mx }, left);
        }
        if right > 0 {
            draw_h(window, if v_ext > px(0.) { mx - v_ext } else { mx }, x1, right);
        }
        return;
    }

    match c {
        '╭' | '╮' | '╯' | '╰' => {
            // Yuvarlatılmış köşe: kenarın ortasından diğer kenarın ortasına çeyrek elips.
            let mid_x = cx + light / 2.;
            let mid_y = cy + light / 2.;
            let (from, to, sweep) = match c {
                '╭' => (point(x1, mid_y), point(mid_x, y1), false),
                '╮' => (point(x0, mid_y), point(mid_x, y1), true),
                '╯' => (point(x0, mid_y), point(mid_x, y0), false),
                _ => (point(x1, mid_y), point(mid_x, y0), true),
            };
            let radii = point((from.x - to.x).abs(), (from.y - to.y).abs());
            let mut b = PathBuilder::stroke(light);
            b.move_to(from);
            b.arc_to(radii, px(0.), false, sweep, to);
            if let Ok(path) = b.build() {
                window.paint_path(path, color);
            }
        }
        '█' => rect(window, x0, y0, w, h, color),
        '▀' => rect(window, x0, y0, w, snap(h / 2.), color),
        '▌' => rect(window, x0, y0, snap(w / 2.), h, color),
        '▐' => {
            let half = snap(w / 2.);
            rect(window, x0 + half, y0, w - half, h, color)
        }
        '▔' => rect(window, x0, y0, w, snap(h / 8.).max(px(1.)), color),
        '▕' => {
            let t = snap(w / 8.).max(px(1.));
            rect(window, x1 - t, y0, t, h, color)
        }
        '░' | '▒' | '▓' => {
            let mut c2 = color;
            c2.a *= match c {
                '░' => 0.25,
                '▒' => 0.5,
                _ => 0.75,
            };
            rect(window, x0, y0, w, h, c2)
        }
        // ▁▂▃▄▅▆▇: alttan 1/8 ... 7/8
        '\u{2581}'..='\u{2587}' => {
            let eighths = c as u32 - 0x2580;
            let bh = snap(h * eighths as f32 / 8.);
            rect(window, x0, y1 - bh, w, bh, color)
        }
        // ▉▊▋▌▍▎▏: soldan 7/8 ... 1/8
        '\u{2589}'..='\u{258F}' => {
            let eighths = 8 - (c as u32 - 0x2588);
            rect(window, x0, y0, snap(w * eighths as f32 / 8.), h, color)
        }
        // Çeyrek bloklar ▖▗▘▙▚▛▜▝▞▟ (Claude'un maskotu bunlarla çizilir).
        '\u{2596}'..='\u{259F}' => {
            // bitler: sol üst, sağ üst, sol alt, sağ alt
            let q: u8 = match c {
                '▖' => 0b0010,
                '▗' => 0b0001,
                '▘' => 0b1000,
                '▙' => 0b1011,
                '▚' => 0b1001,
                '▛' => 0b1110,
                '▜' => 0b1101,
                '▝' => 0b0100,
                '▞' => 0b0110,
                _ => 0b0111, // ▟
            };
            let (hw, hh) = (snap(w / 2.), snap(h / 2.));
            if q & 0b1000 != 0 {
                rect(window, x0, y0, hw, hh, color);
            }
            if q & 0b0100 != 0 {
                rect(window, x0 + hw, y0, w - hw, hh, color);
            }
            if q & 0b0010 != 0 {
                rect(window, x0, y0 + hh, hw, h - hh, color);
            }
            if q & 0b0001 != 0 {
                rect(window, x0 + hw, y0 + hh, w - hw, h - hh, color);
            }
        }
        _ => {}
    }
}
