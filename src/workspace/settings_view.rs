//! Ayarlar ekranı (⚙, ana alanın tamamında; solda kategoriler): tr("Görünüm", "Appearance", "Darstellung"), tr("Genel", "General", "Allgemein") ve tr("Klavye kısayolları", "Keyboard shortcuts", "Tastenkürzel") sayfaları.
//!
//! Her seçim `config.toml`'a yazılır (yorumlar korunur) ve hemen uygulanır. Saydamlık
//! kaydırıcısı sürüklenirken yalnızca bellekte değişir, bırakınca dosyaya yazılır.

use gpui::{
    AnyElement, Context, MouseButton, MouseDownEvent, SharedString, Window, canvas, div, prelude::*, px,
};

use super::{
    Action, Workspace, hex,
    view::{SIDEBAR_OPEN_W, alpha, icon, panel_bg},
};
use crate::{
    i18n::{pick, t as tr},
    settings::{Backdrop, CursorKind, Settings, ThemeMode, Weight},
    theme::Theme,
};

/// Önerilen eş aralıklı yazı tipleri (kurulu olanlar gösterilir; Hack her zaman var).
#[cfg(windows)]
const FONTS: [&str; 7] = ["Hack", "Cascadia Mono", "Cascadia Code", "Consolas", "JetBrains Mono", "Fira Code", "Lucida Console"];
#[cfg(target_os = "macos")]
const FONTS: [&str; 7] = ["Hack", "SF Mono", "Menlo", "Monaco", "JetBrains Mono", "Fira Code", "Courier New"];
#[cfg(all(not(windows), not(target_os = "macos")))]
const FONTS: [&str; 7] = ["Hack", "DejaVu Sans Mono", "Ubuntu Mono", "Noto Sans Mono", "JetBrains Mono", "Fira Code", "Liberation Mono"];
const ACCENTS: [u32; 6] = [0xd9a35e, 0x8fa3b8, 0x8fae8a, 0xb48ead, 0xc28c7a, 0xb0b4ba];

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsPage {
    #[default]
    Appearance,
    General,
    Keys,
}

fn quoted(s: &str) -> Option<String> {
    Some(format!("\"{s}\""))
}

fn flag(b: bool) -> Option<String> {
    Some(b.to_string())
}

impl Workspace {
    /// Ayarlar ekranı: Warp'taki gibi ana alanın tamamını kaplar; solda kategoriler.
    pub(super) fn settings_screen(&self, t: &Theme, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let s = cx.global::<Settings>().clone();

        let nav_item = |id: &'static str, label: &'static str, code: u32, page: SettingsPage, cx: &mut Context<Self>| {
            let on = self.settings_page == page;
            div()
                .id(id)
                .h(px(32.))
                .px(px(10.))
                .rounded(px(7.))
                .flex()
                .items_center()
                .gap(px(9.))
                .text_size(px(13.))
                .text_color(if on { t.ui_text } else { t.ui_muted })
                .when(on, |d| d.bg(t.ui_hover))
                .cursor_pointer()
                .hover(|st| st.bg(t.ui_hover).text_color(t.ui_text))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.settings_page = page;
                    this.recording = None;
                    this.key_note = None;
                    if page == SettingsPage::Keys {
                        this.ensure_key_search(window, cx);
                    }
                    cx.notify();
                }))
                .child(icon(code, 12.))
                .child(label)
        };

        let page = match self.settings_page {
            SettingsPage::Appearance => self.appearance_page(&s, t, window, cx),
            SettingsPage::General => self.general_page(&s, t, cx),
            SettingsPage::Keys => self.keys_page(&s, t, cx),
        };

        let back = div()
            .id("settings-back")
            .h(px(32.))
            .px(px(10.))
            .mb(px(6.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .gap(px(9.))
            .text_size(px(13.))
            .text_color(t.ui_muted)
            .cursor_pointer()
            .hover(|st| st.bg(t.ui_hover).text_color(t.ui_text))
            .on_click(cx.listener(|this, _, window, cx| this.perform(Action::CloseSettings, window, cx)))
            .child(icon(0xE76B, 10.))
            .child(tr("Terminale dön", "Back to terminal", "Zurück zum Terminal"))
            .child(div().ml_auto().text_size(px(10.5)).child("Esc"));

        let nav = div()
            .w(px(SIDEBAR_OPEN_W))
            .flex_none()
            .h_full()
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(2.))
            .bg(panel_bg(t))
            .border_r_1()
            .border_color(t.ui_border)
            .child(back)
            .child(
                div()
                    .px(px(10.))
                    .pt(px(4.))
                    .pb(px(6.))
                    .text_size(px(11.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(t.ui_muted)
                    .child(tr("AYARLAR", "SETTINGS", "EINSTELLUNGEN")),
            )
            .child(nav_item("nav-appearance", tr("Görünüm", "Appearance", "Darstellung"), 0xE790, SettingsPage::Appearance, cx))
            .child(nav_item("nav-general", tr("Genel", "General", "Allgemein"), 0xE713, SettingsPage::General, cx))
            .child(nav_item("nav-keys", tr("Klavye kısayolları", "Keyboard shortcuts", "Tastenkürzel"), 0xE765, SettingsPage::Keys, cx))
            .child(div().flex_1())
            .child(
                div()
                    .id("open-config")
                    .h(px(30.))
                    .px(px(10.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(t.ui_muted)
                    .cursor_pointer()
                    .hover(|st| st.bg(t.ui_hover).text_color(t.ui_text))
                    .on_click(cx.listener(|this, _, window, cx| this.perform(Action::OpenConfigFile, window, cx)))
                    .child(icon(0xE70F, 11.))
                    .child("config.toml"),
            );

        div()
            .id("settings")
            .size_full()
            .flex()
            .text_color(t.ui_text)
            // Kaydırıcı sürüklenirken fare hareketi burada izlenir.
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, window, cx| {
                if this.opacity_drag {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.drag_opacity(ev.position.x, window, cx);
                    } else {
                        this.end_opacity_drag(cx);
                    }
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.end_opacity_drag(cx)))
            .child(nav)
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .bg(t.ui_bg)
                    .child(div().w_full().max_w(px(820.)).px(px(36.)).pb(px(40.)).child(page)),
            )
            .into_any_element()
    }

    // --- Görünüm ------------------------------------------------------------------------

    fn appearance_page(&self, s: &Settings, t: &Theme, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let light_now = s.is_light();

        // Tema kartları
        let theme_card = |id: &'static str, label: &'static str, preview: Theme, mode: ThemeMode, selected: bool, cx: &mut Context<Self>| {
            let p = preview;
            let c = |i: usize| crate::theme::hsla(p.ansi[i]);
            div()
                .id(id)
                .flex()
                .flex_col()
                .gap(px(6.))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.perform(Action::SetConfig("appearance", "theme", quoted(if mode == ThemeMode::Light { "light" } else { "dark" })), window, cx)
                }))
                .child(
                    div()
                        .w(px(176.))
                        .h(px(92.))
                        .rounded(px(8.))
                        .border_2()
                        .border_color(if selected { t.ui_accent } else { t.ui_border })
                        .bg(p.ui_bg)
                        .p(px(10.))
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .font_family("Hack")
                        .text_size(px(9.5))
                        .child(div().flex().gap(px(5.)).child(div().text_color(p.ui_muted).child("PS ~>")).child(div().text_color(c(3)).child("git")).child(div().text_color(p.ui_text).child("status")))
                        .child(div().flex().gap(px(5.)).child(div().text_color(c(2)).child("main")).child(div().text_color(c(1)).child("M src/app.rs")))
                        .child(div().flex().gap(px(5.)).child(div().text_color(c(4)).child("dir")).child(div().text_color(c(5)).child("build.rs")))
                        .child(div().w(px(6.)).h(px(11.)).bg(p.ui_accent)),
                )
                .child(div().text_size(px(12.5)).text_color(if selected { t.ui_text } else { t.ui_muted }).child(label))
        };
        let system = s.theme_mode == ThemeMode::System;
        let themes = div()
            .flex()
            .gap(px(14.))
            .child(theme_card("theme-dark", tr("Koyu", "Dark", "Dunkel"), Theme::default(), ThemeMode::Dark, !light_now, cx))
            .child(theme_card("theme-light", tr("Açık", "Light", "Hell"), Theme::light(), ThemeMode::Light, light_now, cx));

        // Vurgu renkleri
        let current = s.theme.ui_accent;
        let swatches = div()
            .flex()
            .gap(px(8.))
            .children(ACCENTS.into_iter().enumerate().map(|(i, c)| {
                let color = hex(c);
                let on = (color.h - current.h).abs() < 0.01 && (color.s - current.s).abs() < 0.03 && (color.l - current.l).abs() < 0.03;
                let value = if i == 0 { None } else { Some(format!("\"#{c:06x}\"")) };
                div()
                    .id(("accent", i))
                    .size(px(22.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_2()
                    .border_color(if on { t.ui_text } else { gpui::transparent_black() })
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| this.perform(Action::SetConfig("colors", "accent", value.clone()), window, cx)))
                    .child(div().size(px(14.)).rounded_full().bg(color))
            }))
            .into_any_element();

        // Saydamlık kaydırıcısı
        let percent = (s.opacity * 100.).round() as i32;
        let track = self.opacity_track.clone();
        let fill_w = (s.opacity - 0.3) / 0.7;
        let slider = div()
            .id("opacity-slider")
            .w(px(220.))
            .h(px(20.))
            .relative()
            .flex()
            .items_center()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    this.opacity_drag = true;
                    this.drag_opacity(ev.position.x, window, cx);
                    cx.stop_propagation();
                }),
            )
            .child(canvas(move |b, _, _| track.set(b), |_, _, _, _| {}).absolute().size_full())
            .child(div().w_full().h(px(4.)).rounded_full().bg(alpha(t.ui_text, 0.15)))
            .child(div().absolute().left_0().h(px(4.)).w(px(220. * fill_w)).rounded_full().bg(t.ui_accent))
            .child(
                div()
                    .absolute()
                    .left(px(220. * fill_w - 8.))
                    .size(px(16.))
                    .rounded_full()
                    .bg(gpui::white())
                    .border_1()
                    .border_color(alpha(gpui::black(), 0.2)),
            )
            .into_any_element();

        // Yazı tipleri
        let installed = window.text_system().all_font_names();
        let mut fonts: Vec<String> =
            FONTS.iter().filter(|f| **f == "Hack" || installed.iter().any(|n| n == *f)).map(|f| f.to_string()).collect();
        if !fonts.iter().any(|f| *f == s.font_family.as_ref()) {
            fonts.push(s.font_family.to_string());
        }
        let font_chips = choice_aligned(
            "font",
            fonts
                .iter()
                .map(|f| {
                    let label: SharedString = if f == "Hack" { tr("Hack (gömülü)", "Hack (built-in)", "Hack (integriert)").into() } else { f.clone().into() };
                    (label, *f == s.font_family.as_ref(), Action::SetConfig("font", "family", quoted(f)))
                })
                .collect(),
            false,
            t,
            cx,
        );
        let all_fonts_list = self.all_fonts.then(|| {
            let mut names: Vec<String> = installed.clone();
            names.sort_by_key(|n| n.to_lowercase());
            names.dedup();
            div()
                .id("all-fonts")
                .mt(px(8.))
                .max_h(px(200.))
                .overflow_y_scroll()
                .rounded(px(8.))
                .border_1()
                .border_color(t.ui_border)
                .p(px(4.))
                .children(names.into_iter().enumerate().map(|(i, n)| {
                    let on = n == s.font_family.as_ref();
                    let value = quoted(&n);
                    div()
                        .id(("font-row", i))
                        .h(px(26.))
                        .px(px(8.))
                        .rounded(px(5.))
                        .flex()
                        .items_center()
                        .text_size(px(12.5))
                        .text_color(if on { t.ui_accent } else { t.ui_text })
                        .cursor_pointer()
                        .hover(|st| st.bg(t.ui_hover))
                        .on_click(cx.listener(move |this, _, window, cx| this.perform(Action::SetConfig("font", "family", value.clone()), window, cx)))
                        .child(n)
                }))
        });

        let size = s.font_size.round() as i32;
        let lh = (s.line_height * 10.).round() as i32;
        let weights = [(tr("İnce", "Light", "Dünn"), Weight::Light, "light"), ("Normal", Weight::Normal, "normal"), (tr("Orta", "Medium", "Mittel"), Weight::Medium, "medium"), (tr("Kalın", "Bold", "Fett"), Weight::Bold, "bold")]
            .into_iter()
            .map(|(label, w, id)| (SharedString::from(label), s.font_weight == w, Action::SetConfig("font", "weight", quoted(id))))
            .collect();
        let cursors = [(tr("Blok", "Block", "Block"), CursorKind::Block, "block"), (tr("Çubuk", "Bar", "Balken"), CursorKind::Bar, "bar"), (tr("Alt çizgi", "Underline", "Unterstrich"), CursorKind::Underline, "underline")]
            .into_iter()
            .map(|(label, k, id)| (SharedString::from(label), s.cursor_shape == k, Action::SetConfig("cursor", "shape", quoted(id))))
            .collect();
        let pad = s.alt_padding.unwrap_or(0.).round() as i32;

        div()
            .flex()
            .flex_col()
            .child(section(tr("Tema", "Theme", "Design"), t))
            .child(div().py(px(10.)).child(themes))
            .child(row(
                tr("Windows ile eşitle", "Sync with Windows", "Mit Windows synchronisieren"),
                tr("Windows açık/koyu temaya geçince Reyminal de geçer", "Reyminal follows Windows light/dark mode", "Reyminal folgt dem hellen/dunklen Modus von Windows"),
                toggle("sync-os", system, Action::SetConfig("appearance", "theme", quoted(if system { if light_now { "light" } else { "dark" } } else { "system" })), t, cx),
                t,
            ))
            .child(row(tr("Vurgu rengi", "Accent color", "Akzentfarbe"), "", swatches, t))
            .child(section(tr("Pencere", "Window", "Fenster"), t))
            .child(row(
                tr("Arayüz boyutu", "UI size", "Oberflächengröße"),
                tr("Ctrl+tekerlek, Ctrl+= / Ctrl+- / Ctrl+0", "Ctrl+wheel, Ctrl+= / Ctrl+- / Ctrl+0", "Strg+Mausrad, Strg+= / Strg+- / Strg+0"),
                stepper("ui-zoom", {
                    let z = (s.ui_zoom * 100.).round();
                    pick(format!("%{z}"), format!("{z}%"), format!("{z} %"))
                }, Action::ZoomOut, Action::ZoomIn, t, cx),
                t,
            ))
            .child(row_owned(
                pick(
                    format!("Pencere saydamlığı: {percent}"),
                    format!("Window opacity: {percent}"),
                    format!("Fensterdeckkraft: {percent}"),
                ), tr("Sürükleyerek ayarla", "Drag to adjust", "Zum Anpassen ziehen"), slider, t))
            .child(row(
                tr("Arka plan efekti", "Background effect", "Hintergrundeffekt"),
                if s.opacity >= 1. { tr("Saydamlık 100 iken görünmez", "Not visible at 100% opacity", "Bei 100 % Deckkraft nicht sichtbar") } else { tr("Saydam alanın arkası", "Behind transparent areas", "Hinter transparenten Bereichen") },
                choice(
                    "backdrop",
                    vec![
                        (tr("Yok", "None", "Keiner").into(), s.backdrop == Backdrop::None, Action::SetConfig("appearance", "backdrop", quoted("none"))),
                        (tr("Bulanık", "Blur", "Unscharf").into(), s.backdrop == Backdrop::Blur, Action::SetConfig("appearance", "backdrop", quoted("blur"))),
                    ],
                    t,
                    cx,
                ),
                t,
            ))
            .child(section(tr("Bölmeler", "Panes", "Bereiche"), t))
            .child(row(tr("Etkin olmayan bölmeleri soluklaştır", "Dim inactive panes", "Inaktive Bereiche abblenden"), "", toggle("dim", s.dim_inactive, Action::SetConfig("panes", "dim_inactive", flag(!s.dim_inactive)), t, cx), t))
            .child(row(
                tr("Odak fareyi izlesin", "Focus follows mouse", "Fokus folgt der Maus"),
                tr("Fare hangi bölmenin üstündeyse o bölme odaklanır", "The pane under the mouse gets focus", "Der Bereich unter der Maus erhält den Fokus"),
                toggle("ffm", s.focus_follows_mouse, Action::SetConfig("panes", "focus_follows_mouse", flag(!s.focus_follows_mouse)), t, cx),
                t,
            ))
            .child(section(tr("Metin", "Text", "Text"), t))
            .child(
                div()
                    .py(px(10.))
                    .border_b_1()
                    .border_color(t.ui_border)
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(div().text_size(px(13.)).child(tr("Terminal yazı tipi", "Terminal font", "Terminal-Schriftart")))
                    .child(font_chips)
                    .child(
                        div()
                            .id("all-fonts-toggle")
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .text_color(t.ui_muted)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.all_fonts = !this.all_fonts;
                                cx.notify();
                            }))
                            .child(checkbox(self.all_fonts, t))
                            .child(tr("Tüm sistem yazı tiplerini göster", "Show all system fonts", "Alle Systemschriftarten anzeigen")),
                    )
                    .children(all_fonts_list),
            )
            .child(row(tr("Kalınlık", "Weight", "Schriftstärke"), "", choice("weight", weights, t, cx), t))
            .child(row(
                tr("Yazı boyutu", "Font size", "Schriftgröße"),
                tr("Yalnız terminal yazısı (arayüz boyutu: Pencere bölümü)", "Terminal text only (UI size: Window section)", "Nur Terminaltext (Oberflächengröße: Abschnitt Fenster)"),
                stepper(
                    "size",
                    format!("{size}"),
                    Action::SetConfig("font", "size", Some(format!("{}", (size - 1).max(8)))),
                    Action::SetConfig("font", "size", Some(format!("{}", (size + 1).min(32)))),
                    t,
                    cx,
                ),
                t,
            ))
            .child(row(
                tr("Satır aralığı", "Line height", "Zeilenhöhe"),
                "",
                stepper(
                    "lh",
                    format!("{:.1}", lh as f32 / 10.),
                    Action::SetConfig("font", "line_height", Some(format!("{:.1}", ((lh - 1).max(10)) as f32 / 10.))),
                    Action::SetConfig("font", "line_height", Some(format!("{:.1}", ((lh + 1).min(25)) as f32 / 10.))),
                    t,
                    cx,
                ),
                t,
            ))
            .child(row(
                tr("Bitişik harfler", "Ligatures", "Ligaturen"),
                tr("=> != gibi işaretleri tek karakter gösterir (yazı tipi destekliyorsa)", "Shows symbols like => != as a single glyph (if the font supports it)", "Zeigt Zeichen wie => != als ein Symbol (sofern die Schriftart es unterstützt)"),
                toggle("liga", s.ligatures, Action::SetConfig("font", "ligatures", flag(!s.ligatures)), t, cx),
                t,
            ))
            .child(section(tr("İmleç", "Cursor", "Cursor"), t))
            .child(row(tr("İmleç tipi", "Cursor style", "Cursorform"), "", choice("cursor", cursors, t, cx), t))
            .child(row(
                tr("Yanıp sönen imleç", "Blinking cursor", "Blinkender Cursor"),
                tr("Yalnızca odaktaki terminalde çalışır", "Only in the focused terminal", "Nur im fokussierten Terminal"),
                toggle("blink", s.cursor_blink, Action::SetConfig("cursor", "blink", flag(!s.cursor_blink)), t, cx),
                t,
            ))
            .child(section(tr("Sekmeler", "Tabs", "Tabs"), t))
            .child(row(
                tr("Sekme göstergeleri", "Tab indicators", "Tab-Anzeigen"),
                tr("Son komutun sonucu (✓ / ✗) ve arka planda biten komut noktası", "Last command result (✓ / ✗) and a dot when a background command finishes", "Ergebnis des letzten Befehls (✓ / ✗) und Punkt, wenn ein Hintergrundbefehl fertig ist"),
                toggle("indicators", s.tab_indicators, Action::SetConfig("tabs", "indicators", flag(!s.tab_indicators)), t, cx),
                t,
            ))
            .child(row(
                tr("Kapatma düğmesi", "Close button", "Schließen-Schaltfläche"),
                "",
                choice(
                    "close-side",
                    vec![
                        (tr("Solda", "Left", "Links").into(), s.close_on_left, Action::SetConfig("tabs", "close_button", quoted("left"))),
                        (tr("Sağda", "Right", "Rechts").into(), !s.close_on_left, Action::SetConfig("tabs", "close_button", quoted("right"))),
                    ],
                    t,
                    cx,
                ),
                t,
            ))
            .child(row(
                tr("Yeni sekme etkin sekmenin rengini alsın", "New tabs inherit the active tab's color", "Neue Tabs übernehmen die Farbe des aktiven Tabs"),
                "",
                toggle("inherit", s.inherit_color, Action::SetConfig("tabs", "inherit_color", flag(!s.inherit_color)), t, cx),
                t,
            ))
            .child(section(tr("Tam ekran uygulamalar", "Full-screen apps", "Vollbild-Apps"), t))
            .child(row(
                tr("Özel kenar boşluğu", "Custom padding", "Eigener Rand"),
                tr("vim, htop, less gibi tam ekran programlarda", "In full-screen programs like vim, htop, less", "In Vollbildprogrammen wie vim, htop, less"),
                toggle(
                    "alt-pad",
                    s.alt_padding.is_some(),
                    Action::SetConfig("terminal", "alt_screen_padding", if s.alt_padding.is_some() { None } else { Some("0".into()) }),
                    t,
                    cx,
                ),
                t,
            ))
            .when(s.alt_padding.is_some(), |d| {
                d.child(row(
                    tr("Kenar boşluğu (piksel)", "Padding (pixels)", "Rand (Pixel)"),
                    "",
                    stepper(
                        "alt-pad-px",
                        format!("{pad}"),
                        Action::SetConfig("terminal", "alt_screen_padding", Some(format!("{}", (pad - 2).max(0)))),
                        Action::SetConfig("terminal", "alt_screen_padding", Some(format!("{}", (pad + 2).min(60)))),
                        t,
                        cx,
                    ),
                    t,
                ))
            })
            .into_any_element()
    }

    // --- Genel --------------------------------------------------------------------------

    fn general_page(&self, s: &Settings, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let program = s.shell_program.clone().unwrap_or_default().to_ascii_lowercase();
        let file = program.rsplit(['\\', '/']).next().unwrap_or("").to_string();
        let mut shells: Vec<(SharedString, bool, Action)> =
            vec![(tr("Otomatik", "Automatic", "Automatisch").into(), program.is_empty(), Action::SetConfig("shell", "program", None))];
        if cfg!(windows) {
            let has_pwsh =
                std::env::var_os("PATH").is_some_and(|paths| std::env::split_paths(&paths).any(|p| p.join("pwsh.exe").is_file()));
            if has_pwsh {
                shells.push(("PowerShell 7".into(), file == "pwsh.exe" || file == "pwsh", Action::SetConfig("shell", "program", quoted("pwsh.exe"))));
            }
            shells.push((
                "Windows PowerShell".into(),
                file == "powershell.exe" || file == "powershell",
                Action::SetConfig("shell", "program", quoted("powershell.exe")),
            ));
            shells.push((tr("Komut İstemi", "Command Prompt", "Eingabeaufforderung").into(), file == "cmd.exe" || file == "cmd", Action::SetConfig("shell", "program", quoted("cmd.exe"))));
        } else {
            // Linux / macOS: /etc/shells'te kayıtlı kabuklardan bilinenler (her biri bir kez).
            let listed = std::fs::read_to_string("/etc/shells").unwrap_or_default();
            let mut seen: Vec<&str> = Vec::new();
            for path in listed.lines().map(str::trim).filter(|l| l.starts_with('/')) {
                let name = path.rsplit('/').next().unwrap_or(path);
                if !matches!(name, "bash" | "zsh" | "fish" | "pwsh" | "nu") || seen.contains(&name) || !std::path::Path::new(path).exists() {
                    continue;
                }
                seen.push(name);
                shells.push((name.to_string().into(), file == name, Action::SetConfig("shell", "program", quoted(path))));
            }
        }

        let models = [("Haiku", "haiku"), ("Sonnet", "sonnet"), ("Opus", "opus")]
            .into_iter()
            .map(|(label, id)| (SharedString::from(label), s.ai_model == id, Action::SetConfig("ai", "model", quoted(id))))
            .collect();

        use crate::i18n::{Lang, LangPref};
        let sys = match crate::i18n::system_lang() {
            Lang::Tr => "Türkçe",
            Lang::En => "English",
            Lang::De => "Deutsch",
        };
        let mut langs: Vec<(SharedString, bool, Action)> = vec![(
            format!("{} ({sys})", tr("Otomatik", "Automatic", "Automatisch")).into(),
            s.language == LangPref::Auto,
            Action::SetConfig("general", "language", quoted("auto")),
        )];
        for (label, lang) in [("Türkçe", Lang::Tr), ("English", Lang::En), ("Deutsch", Lang::De)] {
            let pref = LangPref::Fixed(lang);
            langs.push((label.into(), s.language == pref, Action::SetConfig("general", "language", quoted(pref.to_config()))));
        }

        div()
            .flex()
            .flex_col()
            .child(section(tr("Dil", "Language", "Sprache"), t))
            .child(row(tr("Arayüz dili", "Interface language", "Sprache der Oberfläche"), tr("Otomatik: Windows diline göre; bilinmeyen dillerde İngilizce", "Automatic: follows the Windows language; English for unsupported languages", "Automatisch: folgt der Windows-Sprache; sonst Englisch"), choice("language", langs, t, cx), t))
            .child(section(tr("Kabuk", "Shell", "Shell"), t))
            .child(row(tr("Varsayılan kabuk", "Default shell", "Standard-Shell"), tr("Yeni açılan terminallerde geçerli", "Applies to newly opened terminals", "Gilt für neu geöffnete Terminals"), choice("shell", shells, t, cx), t))
            .child(section(tr("AI asistan", "AI assistant", "KI-Assistent"), t))
            .child(row(tr("Model", "Model", "Modell"), tr(
                    "\"Özetle\" düğmesi bu Claude modelini kullanır",
                    "The \"Summarize\" button uses this Claude model",
                    "Die Schaltfläche „Zusammenfassen“ nutzt dieses Claude-Modell",
                ), choice("model", models, t, cx), t))
            .into_any_element()
    }

    /// Saydamlık kaydırıcısı sürükleniyor: yalnızca bellekte uygula.
    pub(super) fn drag_opacity(&mut self, x: gpui::Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let b = self.opacity_track.get();
        if b.size.width <= px(0.) {
            return;
        }
        let frac = ((x - b.origin.x) / b.size.width).clamp(0., 1.);
        let value = ((0.3 + frac * 0.7) * 100.).round() / 100.;
        cx.update_global::<Settings, _>(|s, _| s.set_opacity(value));
        window.refresh();
    }

    /// Kaydırıcı bırakıldı: değeri dosyaya yaz.
    pub(super) fn end_opacity_drag(&mut self, cx: &mut Context<Self>) {
        if !self.opacity_drag {
            return;
        }
        self.opacity_drag = false;
        let value = (cx.global::<Settings>().opacity * 100.).round();
        if let Err(e) = Settings::set_value("appearance", "opacity", Some(&format!("{value}"))) {
            self.show_toast(
                pick(
                    format!("Ayar kaydedilemedi: {e}"),
                    format!("Couldn't save setting: {e}"),
                    format!("Einstellung konnte nicht gespeichert werden: {e}"),
                ),
                cx,
            );
        }
    }
}

// --- Parçalar -------------------------------------------------------------------------------

fn section(title: &'static str, t: &Theme) -> impl IntoElement {
    div()
        .pt(px(22.))
        .pb(px(4.))
        .border_b_1()
        .border_color(t.ui_border)
        .text_size(px(14.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(title)
}

fn row(title: &'static str, hint: &'static str, control: AnyElement, t: &Theme) -> impl IntoElement {
    row_owned(title.to_string(), hint, control, t)
}

fn row_owned(title: String, hint: &'static str, control: AnyElement, t: &Theme) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .py(px(10.))
        .border_b_1()
        .border_color(alpha(t.ui_border, 0.6))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(13.)).child(title))
                .when(!hint.is_empty(), |d| d.child(div().text_size(px(11.5)).text_color(t.ui_muted).child(hint))),
        )
        .child(div().flex_none().child(control))
}

fn toggle(id: &'static str, on: bool, action: Action, t: &Theme, cx: &mut Context<Workspace>) -> AnyElement {
    div()
        .id(id)
        .w(px(36.))
        .h(px(20.))
        .flex_none()
        .rounded_full()
        .p(px(2.))
        .flex()
        .when(on, |d| d.justify_end())
        .bg(if on { t.ui_accent } else { alpha(t.ui_text, 0.2) })
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, window, cx| this.perform(action.clone(), window, cx)))
        .child(div().size(px(16.)).rounded_full().bg(gpui::white()))
        .into_any_element()
}

fn checkbox(on: bool, t: &Theme) -> impl IntoElement {
    div()
        .size(px(14.))
        .rounded(px(3.))
        .border_1()
        .border_color(if on { t.ui_accent } else { alpha(t.ui_text, 0.35) })
        .bg(if on { t.ui_accent } else { gpui::transparent_black() })
        .flex()
        .items_center()
        .justify_center()
        .text_color(t.ui_menu)
        .when(on, |d| d.child(icon(0xE73E, 9.)))
}

fn choice(id: &'static str, options: Vec<(SharedString, bool, Action)>, t: &Theme, cx: &mut Context<Workspace>) -> AnyElement {
    choice_aligned(id, options, true, t, cx)
}

fn choice_aligned(id: &'static str, options: Vec<(SharedString, bool, Action)>, end: bool, t: &Theme, cx: &mut Context<Workspace>) -> AnyElement {
    div()
        .flex()
        .flex_wrap()
        .when(end, |d| d.justify_end().max_w(px(360.)))
        .gap(px(4.))
        .children(options.into_iter().enumerate().map(|(i, (label, on, action))| {
            div()
                .id((id, i))
                .h(px(26.))
                .px(px(10.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .text_size(px(12.))
                .border_1()
                .border_color(if on { t.ui_accent } else { t.ui_border })
                .bg(if on { alpha(t.ui_accent, 0.12) } else { gpui::transparent_black() })
                .text_color(if on { t.ui_text } else { t.ui_muted })
                .cursor_pointer()
                .hover(|st| st.bg(t.ui_hover).text_color(t.ui_text))
                .on_click(cx.listener(move |this, _, window, cx| this.perform(action.clone(), window, cx)))
                .child(label)
        }))
        .into_any_element()
}

fn stepper(id: &'static str, value: String, minus: Action, plus: Action, t: &Theme, cx: &mut Context<Workspace>) -> AnyElement {
    let button = |n: usize, label: &'static str, action: Action, cx: &mut Context<Workspace>| {
        div()
            .id((id, n))
            .size(px(26.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .border_1()
            .border_color(t.ui_border)
            .text_color(t.ui_muted)
            .cursor_pointer()
            .hover(|st| st.bg(t.ui_hover).text_color(t.ui_text))
            .on_click(cx.listener(move |this, _, window, cx| this.perform(action.clone(), window, cx)))
            .child(label)
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(button(0, "−", minus, cx))
        .child(div().w(px(44.)).flex().justify_center().text_size(px(13.)).child(value))
        .child(button(1, "+", plus, cx))
        .into_any_element()
}

