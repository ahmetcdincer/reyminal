//! Çalışma alanının görünümü.

use gpui::{
    AnyElement, BoxShadow, Context, Corner, Hsla, MouseButton, MouseDownEvent, SharedString, Window,
    WindowControlArea, anchored, canvas, deferred, div, point, prelude::*, px,
};

use std::path::PathBuf;

use super::{Action, AiState, Axis, Content, Group, Node, Pane, PaletteMode, ICONS, PALETTE, Tab, Target, Workspace, hex};
use crate::{i18n::t as tr, settings::Settings, theme::Theme};

use crate::icons::{BRANCH, MONO, UI_FONT};
pub(super) const SIDEBAR_OPEN_W: f32 = 236.;
const SIDEBAR_RAIL_W: f32 = 56.;
const PANEL_W: f32 = 300.;

pub(super) fn alpha(mut c: Hsla, a: f32) -> Hsla {
    c.a = a;
    c
}

/// Simge (Segoe Fluent kod noktasıyla; macOS/Linux'ta Codicons karşılığı, bkz. `icons.rs`).
pub(super) fn icon(code: u32, size: f32) -> gpui::Div {
    crate::icons::element(code, size)
}

const TITLEBAR_H: f32 = 34.;

thread_local! {
    /// Linux: başlık çubuğunda sol tuşa basıldı, fare kıpırdarsa pencere taşınacak.
    static TITLE_DRAG: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Panel açma/kapama düğmesi (kenar çubuğu ve AI paneli için ortak görünüm).
fn pane_button(id: &'static str, code: u32, t: &Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(26.))
        .flex_none()
        .rounded(px(7.))
        .flex()
        .items_center()
        .justify_center()
        .text_color(t.ui_muted)
        .cursor_pointer()
        .hover(|s| s.bg(t.ui_hover).text_color(t.ui_text))
        .child(icon(code, 13.))
}

/// Uygulama logosu (exe'ye gömülü; bir kez çözülür, GPUI önbelleğinde kalır).
fn embedded_png(bytes: &'static [u8], cell: &'static std::sync::OnceLock<std::sync::Arc<gpui::Image>>) -> std::sync::Arc<gpui::Image> {
    cell.get_or_init(|| std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes.to_vec()))).clone()
}

/// Terminal işareti (kare).
fn logo(size: f32) -> impl IntoElement {
    static MARK: std::sync::OnceLock<std::sync::Arc<gpui::Image>> = std::sync::OnceLock::new();
    gpui::img(embedded_png(include_bytes!("../../assets/icon.png"), &MARK)).flex_none().size(px(size))
}

/// İşaret + "reyminal" yazısı (başlık çubuğu).
/// Grup/sekme simgesi: seçilmiş Fluent simgesi ya da varsayılan ">_".
fn badge_content(icon_code: Option<u32>, size: f32) -> AnyElement {
    match icon_code {
        Some(code) => icon(code, size).into_any_element(),
        None => div().font_family(MONO).font_weight(gpui::FontWeight::BOLD).text_size(px(size)).child(">_").into_any_element(),
    }
}

pub(super) fn panel_bg(t: &Theme) -> Hsla {
    t.ui_titlebar
}

fn card(t: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(10.))
        .bg(alpha(gpui::white(), 0.025))
        .border_1()
        .border_color(t.ui_border)
}

fn card_title(t: &Theme, code: u32, title: &'static str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(13.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(icon(code, 12.).text_color(t.ui_muted))
        .child(title)
}

pub struct PaletteItem {
    pub label: SharedString,
    pub hint: SharedString,
    pub icon: u32,
    pub action: Action,
}

/// Türkçe büyük/küçük harf farkını gözetmeyen, harf sırası eşleştirmesi ("ywn" → "Yeni sekme" değil,
/// "ysek" → "Yeni sekme").
fn fuzzy(haystack: &str, needle: &str) -> bool {
    // Türkçe arayüzde I → ı; diğer dillerde I → i (İngilizce/Almanca etiketler).
    let turkish = crate::i18n::lang() == crate::i18n::Lang::Tr;
    let lower = |s: &str| if turkish { s.replace('I', "ı").replace('İ', "i").to_lowercase() } else { s.replace('İ', "i").to_lowercase() };
    let hay = lower(haystack);
    let mut chars = hay.chars();
    lower(needle).chars().filter(|c| !c.is_whitespace()).all(|n| chars.any(|h| h == n))
}

impl Workspace {
    pub(super) fn palette_items(&self, cx: &gpui::App) -> Vec<PaletteItem> {
        let Some(palette) = &self.palette else { return Vec::new() };
        let query = palette.input.read(cx).text().trim().to_string();
        let mut items = Vec::new();

        if palette.mode == PaletteMode::All {
            for (g, group) in self.groups.iter().enumerate() {
                for (t, tab) in group.tabs.iter().enumerate() {
                    items.push(PaletteItem {
                        label: format!("{} › {}", group.label(), tab.label(cx)).into(),
                        hint: tab.dir().to_string_lossy().into_owned().into(),
                        icon: 0xE756,
                        action: Action::ActivateTab(g, t),
                    });
                }
            }
            let km = cx.global::<Settings>().keymap.clone();
            let h = |c: crate::keymap::Command| km.hint(c);
            use crate::keymap::Command as C;
            let commands: Vec<(&str, String, u32, Action)> = vec![
                (tr("Dosya aç (bu klasörde ara)", "Open file (search this folder)", "Datei öffnen (in diesem Ordner suchen)"), h(C::OpenFile), 0xE8E5, Action::OpenFilePalette),
                (tr("Dosya aç (gezgin)…", "Open file (browse)…", "Datei öffnen (durchsuchen)…"), String::new(), 0xE838, Action::OpenFileDialog),
                (tr("Yeni sekme", "New tab", "Neuer Tab"), h(C::NewTab), 0xE710, Action::NewTab),
                (tr("Sağa böl", "Split right", "Rechts teilen"), h(C::SplitRight), 0xE7FB, Action::Split(Axis::Row)),
                (tr("Aşağı böl", "Split down", "Unten teilen"), h(C::SplitDown), 0xE7FB, Action::Split(Axis::Column)),
                (tr("Bölmeyi kapat", "Close pane", "Bereich schließen"), h(C::ClosePane), 0xE8BB, self.active_tab().map_or(Action::NewTab, |tab| {
                    Action::ClosePane(self.active, self.groups[self.active].active_tab, tab.focused)
                })),
                (tr("Terminalde ara", "Find in terminal", "Im Terminal suchen"), h(C::Find), 0xE721, Action::FindInTerminal),
                (tr("Bölmeyi tam ekran yap / geri al", "Toggle maximized pane", "Bereich maximieren / wiederherstellen"), h(C::ToggleZoom), 0xE740, Action::ToggleZoom),
                (tr("Sonraki bölme", "Next pane", "Nächster Bereich"), h(C::NextPane), 0xE76C, Action::CyclePane(1)),
                (tr("Kapatılan sekmeyi geri aç", "Reopen closed tab", "Geschlossenen Tab wieder öffnen"), h(C::ReopenClosed), 0xE7A7, Action::ReopenClosed),
                (tr("Yeni grup", "New group", "Neue Gruppe"), h(C::NewGroup), 0xE8F4, Action::NewGroup),
                (tr("Kenar çubuğunu aç/kapat", "Toggle sidebar", "Seitenleiste ein-/ausblenden"), h(C::ToggleSidebar), 0xE700, Action::ToggleSidebar),
                (tr("AI panelini aç/kapat", "Toggle AI panel", "KI-Panel ein-/ausblenden"), h(C::ToggleAi), 0xE945, Action::TogglePanel),
                (tr("Ayarlar", "Settings", "Einstellungen"), h(C::Settings), 0xE713, Action::OpenSettings),
                (tr("Ayar dosyasını aç (config.toml)", "Open settings file (config.toml)", "Einstellungsdatei öffnen (config.toml)"), String::new(), 0xE70F, Action::OpenConfigFile),
                (tr("Arayüzü büyüt", "Zoom in UI", "Oberfläche vergrößern"), h(C::ZoomIn), 0xE8A3, Action::ZoomIn),
                (tr("Arayüzü küçült", "Zoom out UI", "Oberfläche verkleinern"), h(C::ZoomOut), 0xE71F, Action::ZoomOut),
                (tr("Arayüz boyutunu sıfırla", "Reset UI zoom", "Oberflächengröße zurücksetzen"), h(C::ZoomReset), 0xE72C, Action::ZoomReset),
                (tr("Bu grubu yapılandırma olarak kaydet", "Save this group as configuration", "Diese Gruppe als Konfiguration speichern"), String::new(), 0xE74E, Action::SaveConfig(self.active)),
                (tr("Klavye kısayolları", "Keyboard shortcuts", "Tastenkürzel"), String::new(), 0xE765, Action::OpenKeys),
            ];
            for (label, hint, icon, action) in commands {
                items.push(PaletteItem { label: label.into(), hint: hint.into(), icon, action });
            }
            for snip in &palette.snippets {
                items.push(PaletteItem {
                    label: snip.name.clone().into(),
                    hint: snip.command.clone().into(),
                    icon: 0xE768,
                    action: Action::RunCommand(snip.command.clone()),
                });
            }
            items.push(PaletteItem {
                label: tr("Kayıtlı komutları düzenle", "Edit saved commands", "Gespeicherte Befehle bearbeiten").into(),
                hint: "snippets.toml".into(),
                icon: 0xE70F,
                action: Action::EditSnippets,
            });
            for (name, path) in &palette.launch_configs {
                items.push(PaletteItem {
                    label: format!("{}: {name}", tr("Yapılandırmayı aç", "Open configuration", "Konfiguration öffnen")).into(),
                    hint: tr("kayıtlı grup", "saved group", "gespeicherte Gruppe").into(),
                    icon: 0xE8E5,
                    action: Action::Launch(path.clone()),
                });
            }
            if !query.is_empty() {
                items.retain(|i| fuzzy(&i.label, &query) || fuzzy(&i.hint, &query));
            }
        }

        // Dosyalar: dosya modunda hep, genel modda yalnızca bir şey yazılınca.
        if palette.mode == PaletteMode::Files || !query.is_empty() {
            match &palette.files {
                None if palette.mode == PaletteMode::Files => items.push(PaletteItem {
                    label: tr("Dosyalar taranıyor…", "Scanning files…", "Dateien werden durchsucht…").into(),
                    hint: palette.root.to_string_lossy().into_owned().into(),
                    icon: 0xE721,
                    action: Action::OpenFilePalette,
                }),
                None => {}
                Some(files) => {
                    let q = query.to_lowercase();
                    let mut matches: Vec<(u8, usize, &PathBuf)> = files
                        .iter()
                        .filter_map(|f| {
                            if q.is_empty() {
                                return Some((2, f.as_os_str().len(), f));
                            }
                            let name = f.file_name()?.to_string_lossy().to_lowercase();
                            let full = f.to_string_lossy().to_lowercase();
                            let rank = if name.starts_with(&q) {
                                0
                            } else if name.contains(&q) {
                                1
                            } else if full.contains(&q) {
                                2
                            } else if fuzzy(&full, &q) {
                                3
                            } else {
                                return None;
                            };
                            Some((rank, full.len(), f))
                        })
                        .collect();
                    matches.sort_by_key(|(r, len, _)| (*r, *len));
                    for (_, _, f) in matches.into_iter().take(60) {
                        items.push(PaletteItem {
                            label: f.file_name().unwrap_or_default().to_string_lossy().into_owned().into(),
                            hint: f.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default().into(),
                            icon: 0xE8A5,
                            action: Action::OpenFile(palette.root.join(f), None),
                        });
                    }
                }
            }
        }
        items
    }

    // --- Başlık çubuğu ------------------------------------------------------------

    fn titlebar(&self, t: &Theme, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Windows: düğmeler ve sürükleme işletim sisteminin isabet testiyle (WindowControlArea) çalışır.
        // macOS: sistemin trafik ışıkları çizilir, kendi düğmelerimiz gizlenir.
        // Linux: pencere yöneticisi çerçeve çiziyorsa (sunucu taraflı) düğmeler gizlenir; çizmiyorsa
        // (GNOME Wayland gibi) düğmeler ve sürükleme açık tıklama olaylarıyla yapılır.
        let linux = cfg!(target_os = "linux");
        let own_controls = if cfg!(windows) {
            true
        } else if cfg!(target_os = "macos") {
            false
        } else {
            matches!(window.window_decorations(), gpui::Decorations::Client { .. })
        };
        let control = |id: &'static str, code: u32, area: WindowControlArea, hover: Hsla| {
            div()
                .id(id)
                .w(px(46.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(t.ui_muted)
                .hover(move |s| s.bg(hover).text_color(gpui::white()))
                .window_control_area(area)
                .child(icon(code, 10.))
        };
        let max_code = if window.is_maximized() { 0xE923 } else { 0xE922 };
        // Linux sürükleme: basılıp fare kıpırdayınca taşıma başlar (çift tıklama büyütür).
        let drag_area = |id: &'static str| {
            div().id(id).h_full().window_control_area(WindowControlArea::Drag).when(linux, |d| {
                d.on_mouse_down(MouseButton::Left, |ev, window, _| {
                    if ev.click_count >= 2 {
                        TITLE_DRAG.set(false);
                        window.zoom_window();
                    } else {
                        TITLE_DRAG.set(true);
                    }
                })
                .on_mouse_up(MouseButton::Left, |_, _, _| TITLE_DRAG.set(false))
                .on_mouse_move(|ev, window, _| {
                    if TITLE_DRAG.get() && ev.pressed_button == Some(MouseButton::Left) {
                        TITLE_DRAG.set(false);
                        window.start_window_move();
                    }
                })
            })
        };

        // Arama kutusu sürükleme alanının içinde olursa tıklama pencereyi sürükler;
        // bu yüzden iki sürükleme alanının arasında, kardeş öğe olarak duruyor.
        let search = div()
            .id("search")
            .flex_none()
            .w(px(420.))
            .h(px(24.))
            .px(px(10.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .gap(px(8.))
            .bg(alpha(gpui::white(), 0.04))
            .border_1()
            .border_color(t.ui_border)
            .text_color(t.ui_muted)
            .text_size(px(12.))
            .cursor_pointer()
            .hover(|s| s.border_color(alpha(t.ui_accent, 0.5)).text_color(t.ui_text))
            .on_click(cx.listener(|this, _, window, cx| this.open_palette(super::PaletteMode::All, window, cx)))
            .child(icon(0xE721, 11.))
            .child(div().flex_1().child(tr("Sekme, grup ya da komut ara…", "Search tabs, groups or commands…", "Tabs, Gruppen oder Befehle suchen…")))
            .child(div().text_size(px(11.)).child(cx.global::<Settings>().keymap.hint(crate::keymap::Command::Palette)));

        div()
            .h(px(TITLEBAR_H))
            .flex()
            .flex_none()
            .items_center()
            .bg(t.ui_titlebar)
            .child(
                drag_area("drag-left")
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    // macOS: soldaki trafik ışıklarına yer bırak.
                    .pl(px(if cfg!(target_os = "macos") { 78. } else { 12. }))
                    .child(logo(18.)),
            )
            .child(search)
            .child(drag_area("drag-right").flex_1())
            .child(
                div()
                    .id("settings-button")
                    .flex_none()
                    .size(px(26.))
                    .mr(px(6.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(if self.settings_open { t.ui_text } else { t.ui_muted })
                    .when(self.settings_open, |d| d.bg(t.ui_hover))
                    .cursor_pointer()
                    .hover(|s| s.bg(t.ui_hover).text_color(t.ui_text))
                    .on_click(cx.listener(|this, _, window, cx| this.perform(Action::OpenSettings, window, cx)))
                    .child(icon(0xE713, 13.)),
            )
            .when(!own_controls, |d| d.child(div().w(px(6.)).flex_none()))
            .when(own_controls, |d| {
                d.child(
                    div()
                        .h_full()
                        .flex()
                        .flex_none()
                        .child(
                            control("min", 0xE921, WindowControlArea::Min, t.ui_hover)
                                .when(linux, |b| b.on_click(|_, window, _| window.minimize_window())),
                        )
                        .child(
                            control("max", max_code, WindowControlArea::Max, t.ui_hover)
                                .when(linux, |b| b.on_click(|_, window, _| window.zoom_window())),
                        )
                        .child(control("close", 0xE8BB, WindowControlArea::Close, t.ui_danger).when(linux, |b| {
                            b.on_click(cx.listener(|this, _, window, cx| {
                                this.save_all_history(cx);
                                window.remove_window();
                            }))
                        })),
                )
            })
    }

    // --- Sol çubuk: gruplar -------------------------------------------------------

    fn sidebar(&self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.sidebar_open;
        let add_button = div()
            .id("add-group")
            .size(px(26.))
            .flex_none()
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .bg(t.ui_hover)
            .text_color(t.ui_text)
            .cursor_pointer()
            .hover(|s| s.bg(alpha(t.ui_text, 0.12)))
            .on_click(cx.listener(|this, _, window, cx| this.perform(Action::NewGroup, window, cx)))
            .child(icon(0xE710, 11.));

        let collapse = pane_button("toggle-sidebar", if open { 0xE89F } else { 0xE8A0 }, t)
            .on_click(cx.listener(|this, _, window, cx| this.perform(Action::ToggleSidebar, window, cx)));

        let header = if open {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.))
                .pl(px(14.))
                .pr(px(8.))
                .h(px(42.))
                .child(div().flex_1().text_size(px(11.)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(t.ui_muted).child(tr("GRUPLAR", "GROUPS", "GRUPPEN")))
                .child(add_button)
                .child(collapse)
        } else {
            div().flex().flex_col().flex_none().items_center().gap(px(6.)).pt(px(8.)).pb(px(8.)).child(collapse).child(add_button)
        };

        let cards: Vec<AnyElement> = (0..self.groups.len()).map(|g| self.group_card(g, t, cx)).collect();

        div()
            .w(px(if open { SIDEBAR_OPEN_W } else { SIDEBAR_RAIL_W }))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(panel_bg(t))
            .border_r_1()
            .border_color(t.ui_border)
            .child(header)
            .child(
                div()
                    .id("group-list")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .px(px(8.))
                    .pb(px(8.))
                    .children(cards),
            )
    }

    fn rename_box(&self, t: &Theme, size: f32) -> Option<AnyElement> {
        let rename = self.rename.as_ref()?;
        Some(
            div()
                .flex_1()
                .min_w_0()
                .h(px(size + 10.))
                .px(px(6.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .bg(t.ui_bg)
                .border_1()
                .border_color(t.ui_accent)
                .text_size(px(size))
                .text_color(t.ui_text)
                .child(rename.input.clone())
                .into_any_element(),
        )
    }

    fn group_card(&self, g: usize, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let drop_bg = alpha(t.ui_accent, 0.14);
        let card = self.group_card_inner(g, t, cx);
        div()
            .id(("group-drop", g))
            .drag_over::<DraggedTab>(move |s, _, _, _| s.bg(drop_bg).rounded(px(10.)))
            .on_drop(cx.listener(move |this, d: &DraggedTab, window, cx| this.perform(Action::DropTab(d.g, d.t, g, None), window, cx)))
            .child(card)
            .into_any_element()
    }

    fn group_card_inner(&self, g: usize, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let group: &Group = &self.groups[g];
        let active = g == self.active;
        let open = self.sidebar_open;
        let awake = group.is_awake();
        let color = group.color();
        let hover_group: SharedString = format!("group-{g}").into();
        let renaming = self.rename.as_ref().is_some_and(|r| r.target == Target::Group(g));

        let n = group.tabs.len();
        let count = format!("{n} {}", crate::i18n::pick("sekme", if n == 1 { "tab" } else { "tabs" }, if n == 1 { "Tab" } else { "Tabs" }));
        let subtitle = if awake { count } else { format!("{count} · {}", tr("uykuda", "asleep", "ruht")) };

        let badge = div()
            .relative()
            .size(px(34.))
            .flex_none()
            .rounded(px(9.))
            .flex()
            .items_center()
            .justify_center()
            .bg(alpha(color, if awake { 0.2 } else { 0.1 }))
            .text_color(alpha(color, if awake { 1. } else { 0.6 }))
            .child(badge_content(group.icon, if group.icon.is_some() { 14. } else { 12. }))
            .when(awake, |d| {
                d.child(
                    div()
                        .absolute()
                        .right(px(-3.))
                        .bottom(px(-3.))
                        .size(px(9.))
                        .rounded_full()
                        .bg(t.ui_success)
                        .border_2()
                        .border_color(t.ui_titlebar),
                )
            })
            .when(group.tabs.iter().any(|tab| tab.needs_attention()), |d| {
                // Bu grupta arka planda uzun bir komut bitti.
                d.child(
                    div()
                        .absolute()
                        .right(px(-3.))
                        .top(px(-3.))
                        .size(px(10.))
                        .rounded_full()
                        .bg(t.ui_accent)
                        .border_2()
                        .border_color(t.ui_titlebar),
                )
            });

        let branch = group.active().and_then(|tab| tab.branch());

        div()
            .id(("group", g))
            .group(hover_group.clone())
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .p(px(if open { 9. } else { 3. }))
            .when(!open, |d| d.justify_center())
            .rounded(px(10.))
            .border_1()
            .border_color(if active { alpha(color, 0.6) } else { gpui::transparent_black() })
            .when(active, |d| d.bg(alpha(color, 0.07)))
            .when(!active, |d| d.hover(|st| st.bg(t.ui_hover)))
            .cursor_pointer()
            .when(!renaming, |d| {
                d.on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                    if ev.click_count() >= 2 {
                        this.perform(Action::Rename(Target::Group(g)), window, cx);
                    } else {
                        this.perform(Action::ActivateGroup(g), window, cx);
                    }
                }))
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.open_menu(Target::Group(g), ev.position, cx)),
            )
            .child(badge)
            .when(open, |d| {
                let name_el = if renaming {
                    self.rename_box(t, 13.).unwrap_or_else(|| div().into_any_element())
                } else {
                    div()
                        .text_size(px(13.5))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(if active { t.ui_text } else { alpha(t.ui_text, 0.85) })
                        .truncate()
                        .child(group.label())
                        .into_any_element()
                };
                d.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(name_el)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .min_w_0()
                                .text_size(px(11.5))
                                .text_color(t.ui_muted)
                                .child(div().flex_none().child(subtitle))
                                .children(branch.map(|b| {
                                    div()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(3.))
                                        .child("·")
                                        .child(icon(BRANCH, 9.).text_color(alpha(color, 0.8)))
                                        .child(div().truncate().child(b))
                                })),
                        ),
                )
                .when(!renaming, |d| {
                    d.child(
                        div()
                            .id(("group-more", g))
                            .size(px(22.))
                            .flex_none()
                            .rounded(px(6.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(t.ui_muted)
                            .opacity(0.)
                            .group_hover(hover_group, |st| st.opacity(1.))
                            .hover(|st| st.bg(t.ui_hover).text_color(t.ui_text))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.open_menu(Target::Group(g), ev.position, cx);
                                }),
                            )
                            .child(icon(0xE712, 11.)),
                    )
                })
            })
            .into_any_element()
    }

    // --- Sekme çubuğu ---------------------------------------------------------------

    fn tab_bar(&self, t: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let g = self.active;
        let group = &self.groups[g];
        let tabs: Vec<AnyElement> = group.tabs.iter().enumerate().map(|(i, tab)| self.tab_el(g, i, tab, t, cx)).collect();

        let new_tab = div()
            .id("new-tab")
            .size(px(28.))
            .mb(px(3.))
            .ml(px(4.))
            .flex_none()
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .text_color(t.ui_muted)
            .cursor_pointer()
            .hover(|s| s.bg(t.ui_hover).text_color(t.ui_text))
            .on_click(cx.listener(|this, _, window, cx| this.perform(Action::NewTab, window, cx)))
            .child(icon(0xE710, 11.));


        div()
            .h(px(42.))
            .flex_none()
            .flex()
            .items_end()
            .bg(t.ui_titlebar)
            .border_b_1()
            .border_color(t.ui_border)
            .child(
                div()
                    .id("tab-strip")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_end()
                    .gap(px(3.))
                    .px(px(10.))
                    .overflow_x_scroll()
                    .children(tabs)
                    .child(new_tab),
            )
            .when(group.active().is_some_and(|tab| tab.zoomed), |d| {
                d.child(
                    div()
                        .id("zoom-chip")
                        .flex_none()
                        .h(px(24.))
                        .px(px(9.))
                        .mb(px(5.))
                        .mr(px(6.))
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(11.5))
                        .text_color(t.ui_accent)
                        .bg(alpha(t.ui_accent, 0.1))
                        .cursor_pointer()
                        .hover(|s| s.bg(alpha(t.ui_accent, 0.18)))
                        .on_click(cx.listener(|this, _, window, cx| this.perform(Action::ToggleZoom, window, cx)))
                        .child(icon(0xE73F, 10.))
                        .child(tr("Tam ekran bölme", "Maximized pane", "Maximierter Bereich")),
                )
            })
    }

    fn tab_el(&self, g: usize, i: usize, tab: &Tab, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let active = i == self.groups[g].active_tab;
        let hover_group: SharedString = format!("tab-{i}").into();
        let color = tab.color();
        let renaming = self.rename.as_ref().is_some_and(|r| matches!(r.target, Target::Tab(rg, ri) | Target::Pane(rg, ri, _) if rg == g && ri == i));
        let label = tab.label(cx);
        let (indicators, close_on_left) = {
            let st = cx.global::<Settings>();
            (st.tab_indicators, st.close_on_left)
        };
        let close = (!tab.pinned && !renaming).then(|| self.tab_close_button(g, i, active, hover_group.clone(), t, cx));
        let (close_left, close_right) = if close_on_left { (close, None) } else { (None, close) };

        let drag = DraggedTab {
            g,
            t: i,
            label: label.clone(),
            color,
            bg: t.ui_titlebar,
            border: t.ui_border,
            text: t.ui_text,
        };
        let drop_line = t.ui_accent;
        div()
            .id(("tab", i))
            .group(hover_group.clone())
            .relative()
            .on_drag(drag, |d, _, _, cx| cx.new(|_| d.clone()))
            .drag_over::<DraggedTab>(move |s, _, _, _| s.border_l_2().border_color(drop_line))
            .on_drop(cx.listener(move |this, d: &DraggedTab, window, cx| this.perform(Action::DropTab(d.g, d.t, g, Some(i)), window, cx)))
            .flex_none()
            .h(px(34.))
            .min_w(px(if tab.pinned { 60. } else { 120. }))
            .max_w(px(230.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded_t(px(9.))
            .cursor_pointer()
            .when(active, |d| {
                d.bg(t.ui_bg).border_1().border_b_0().border_color(t.ui_border).child(
                    div()
                        .absolute()
                        .top(px(-1.))
                        .left(px(10.))
                        .right(px(10.))
                        .h(px(2.))
                        .rounded_b(px(2.))
                        .bg(color),
                )
            })
            .when(!active, |d| d.text_color(t.ui_muted).hover(|st| st.bg(t.ui_hover)))
            .when(!renaming, |d| {
                d.on_click(cx.listener(move |this, ev: &gpui::ClickEvent, window, cx| {
                    if ev.click_count() >= 2 {
                        this.perform(Action::Rename(Target::Tab(g, i)), window, cx);
                    } else {
                        this.perform(Action::ActivateTab(g, i), window, cx);
                    }
                }))
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.open_menu(Target::Tab(g, i), ev.position, cx)),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| this.perform(Action::CloseTab(g, i), window, cx)),
            )
            .children(close_left)
            .child(div().text_color(if active { color } else { alpha(color, 0.6) }).child(badge_content(tab.icon.or((!tab.focused_pane().is_terminal()).then_some(0xE8A5)), 12.)))
            .when(tab.pinned, |d| d.child(icon(0xE718, 10.).text_color(alpha(t.ui_muted, 0.8))))
            .child(if renaming {
                self.rename_box(t, 12.5).unwrap_or_else(|| div().into_any_element())
            } else {
                div().flex_1().min_w_0().text_size(px(12.5)).truncate().child(label).into_any_element()
            })
            .map(|d| {
                // Durum rozeti: arka planda uzun komut bittiyse vurgu noktası, yoksa son
                // komutun sonucu (✓ / ✗).
                if !indicators {
                    d
                } else if tab.needs_attention() {
                    d.child(div().flex_none().size(px(7.)).rounded_full().bg(t.ui_accent))
                } else if let Some(last) = &tab.focused_pane().last {
                    let ok = last.exit == 0;
                    d.child(
                        icon(if ok { 0xE73E } else { 0xE711 }, 9.)
                            .text_color(if ok { t.ui_success } else { t.ui_error }),
                    )
                } else {
                    d
                }
            })
            .when(i < 8 && !renaming, |d| {
                let hint = cx.global::<Settings>().keymap.hint(crate::keymap::Command::Tab(i as u8 + 1));
                d.when(!hint.is_empty(), |d| d.child(div().flex_none().text_size(px(10.5)).text_color(alpha(t.ui_muted, 0.7)).child(hint)))
            })
            .children(close_right)
            .into_any_element()
    }

    fn tab_close_button(&self, g: usize, i: usize, active: bool, hover_group: SharedString, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        {
            {
                {
                    div()
                        .id(("close-tab", i))
                        .size(px(18.))
                        .flex_none()
                        .rounded(px(5.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(t.ui_muted)
                        .when(!active, |d| d.opacity(0.).group_hover(hover_group, |st| st.opacity(1.)))
                        .hover(|st| st.bg(t.ui_hover).text_color(t.ui_text))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.perform(Action::CloseTab(g, i), window, cx);
                        }))
                        .child(icon(0xE8BB, 8.))
                        .into_any_element()
                }
            }
        }
    }

    // --- Sağ panel: AI asistan ------------------------------------------------------

    fn ai_panel(&self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        if !self.panel_open {
            return div()
                .id("panel-rail")
                .w(px(SIDEBAR_RAIL_W))
                .flex_none()
                .h_full()
                .flex()
                .flex_col()
                .items_center()
                .pt(px(8.))
                .bg(panel_bg(t))
                .border_l_1()
                .border_color(t.ui_border)
                .child(
                    div()
                        .id("panel-open")
                        .size(px(30.))
                        .rounded(px(8.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(14.))
                        .text_color(t.ui_accent)
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .cursor_pointer()
                        .hover(|s| s.bg(alpha(t.ui_accent, 0.12)).border_color(alpha(t.ui_accent, 0.35)))
                        .on_click(cx.listener(|this, _, window, cx| this.perform(Action::TogglePanel, window, cx)))
                        .child("✦"),
                )
                .into_any_element();
        }

        let group = self.groups.get(self.active);
        let tab = group.and_then(Group::active);
        let context = group.map(|g| g.label()).unwrap_or_default();

        let row = |code: u32, label: &'static str, value: AnyElement| {
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .h(px(28.))
                .text_size(px(12.5))
                .child(icon(code, 12.).text_color(t.ui_muted))
                .child(div().flex_none().text_color(t.ui_muted).child(label))
                .child(div().flex_1().min_w_0().flex().justify_end().child(value))
        };
        let pill = |text: SharedString, color: Hsla| {
            div()
                .max_w_full()
                .px(px(8.))
                .py(px(1.))
                .rounded_full()
                .bg(alpha(color, 0.14))
                .border_1()
                .border_color(alpha(color, 0.4))
                .text_color(color)
                .text_size(px(11.5))
                .truncate()
                .child(text)
                .into_any_element()
        };

        let session = card(t)
            .child(card_title(t, 0xE756, tr("Oturum", "Session", "Sitzung")))
            .child(row(
                0xE8B7,
                tr("Klasör", "Folder", "Ordner"),
                div()
                    .truncate()
                    .text_color(t.ui_text)
                    .child(tab.map(|x| x.dir().to_string_lossy().into_owned()).unwrap_or_default())
                    .into_any_element(),
            ))
            .child(row(
                BRANCH,
                tr("Dal", "Branch", "Branch"),
                match tab.and_then(|x| x.branch()) {
                    Some(b) => pill(b, t.ui_success),
                    None => div().text_color(t.ui_muted).child(tr("git deposu değil", "not a git repository", "kein Git-Repository")).into_any_element(),
                },
            ))
            .child(row(
                0xE8A9,
                tr("Sekmeler", "Tabs", "Tabs"),
                pill(format!("{}", group.map_or(0, |g| g.tabs.len())).into(), t.ui_accent),
            ))
            .children(tab.and_then(|x| x.focused_pane().last.clone()).map(|last| {
                let ok = last.exit == 0;
                let secs = last.ms as f32 / 1000.;
                let time = if secs < 1. { format!("{} ms", last.ms) } else if secs < 60. { format!("{secs:.1} {}", tr("sn", "s", "s")) } else { format!("{:.0} {} {:.0} {}", (secs / 60.).floor(), tr("dk", "min", "min"), secs % 60., tr("sn", "s", "s")) };
                let status = if ok { format!("✓ {time}") } else { format!("✗ {} {} · {time}", tr("çıkış", "exit", "Exit"), last.exit) };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .pt(px(4.))
                    .border_t_1()
                    .border_color(t.ui_border)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .text_size(px(12.5))
                            .child(icon(0xE756, 12.).text_color(t.ui_muted))
                            .child(div().flex_none().text_color(t.ui_muted).child(tr("Son komut", "Last command", "Letzter Befehl")))
                            .child(div().flex_1().min_w_0().flex().justify_end().child(pill(status.into(), if ok { t.ui_success } else { t.ui_error }))),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .px(px(8.))
                                    .py(px(4.))
                                    .rounded(px(6.))
                                    .bg(t.ui_bg)
                                    .font_family(MONO)
                                    .text_size(px(11.5))
                                    .text_color(t.ui_text)
                                    .truncate()
                                    .child({
                                        // Çok satırlı komutta ilk satır gösterilir.
                                        let mut lines = last.command.lines().filter(|l| !l.trim().is_empty());
                                        let mut shown = lines.next().unwrap_or("").trim().to_string();
                                        if lines.next().is_some() {
                                            shown.push_str(" …");
                                        }
                                        shown
                                    }),
                            )
                            .child({
                                let (again, save) = (last.command.clone(), last.command.clone());
                                div()
                                    .flex_none()
                                    .flex()
                                    .gap(px(4.))
                                    .child(
                                        div()
                                            .id("rerun")
                                            .size(px(24.))
                                            .rounded(px(6.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_color(t.ui_muted)
                                            .cursor_pointer()
                                            .hover(|s| s.bg(t.ui_hover).text_color(t.ui_text))
                                            .on_click(cx.listener(move |this, _, window, cx| this.perform(Action::RunCommand(again.clone()), window, cx)))
                                            .child(icon(0xE72C, 11.)),
                                    )
                                    .child(
                                        div()
                                            .id("save-snippet")
                                            .size(px(24.))
                                            .rounded(px(6.))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_color(t.ui_muted)
                                            .cursor_pointer()
                                            .hover(|s| s.bg(t.ui_hover).text_color(t.ui_accent))
                                            .on_click(cx.listener(move |this, _, window, cx| this.perform(Action::SaveSnippet(save.clone()), window, cx)))
                                            .child(icon(0xE734, 11.)),
                                    )
                            }),
                    )
            }));

        let (g, ti) = (self.active, group.map_or(0, |g| g.active_tab));
        let ai_state = tab.map(|x| &x.ai);
        let can_run = tab.is_some_and(|x| x.ai_terminal().is_some());
        let loading = matches!(ai_state, Some(AiState::Loading));

        let ai_button = |label: &'static str| {
            div()
                .id("summarize")
                .mt(px(2.))
                .h(px(30.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(8.))
                .border_1()
                .border_color(t.ui_border)
                .bg(if loading { gpui::transparent_black() } else { t.ui_hover })
                .text_color(if loading { t.ui_muted } else { t.ui_text })
                .text_size(px(12.5))
                .when(!loading && can_run, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(alpha(t.ui_text, 0.1)))
                        .on_click(cx.listener(move |this, _, window, cx| this.perform(Action::Summarize(g, ti), window, cx)))
                })
                .child("✦")
                .child(if loading { tr("Claude düşünüyor…", "Claude is thinking…", "Claude denkt nach…") } else { label })
        };

        let mut summary = card(t).child(card_title(t, 0xE8A5, tr("Özet", "Summary", "Zusammenfassung")));
        let mut steps_card = None;
        let mut ai_actions: Vec<(SharedString, SharedString)> = Vec::new();
        match ai_state {
            Some(AiState::Done { insight, done }) => {
                summary = summary
                    .child(div().text_size(px(12.5)).line_height(px(18.)).child(insight.summary.clone()))
                    .child(ai_button(tr("Yeniden özetle", "Summarize again", "Erneut zusammenfassen")));
                if !insight.next_steps.is_empty() {
                    let rows: Vec<AnyElement> = insight
                        .next_steps
                        .iter()
                        .enumerate()
                        .map(|(i, step)| {
                            let checked = done.get(i).copied().unwrap_or(false);
                            div()
                                .id(("step", i))
                                .flex()
                                .items_start()
                                .gap(px(9.))
                                .py(px(3.))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, window, cx| this.perform(Action::ToggleStep(g, ti, i), window, cx)))
                                .child(
                                    div()
                                        .mt(px(2.))
                                        .size(px(14.))
                                        .flex_none()
                                        .rounded(px(4.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .border_1()
                                        .border_color(if checked { t.ui_success } else { alpha(t.ui_muted, 0.6) })
                                        .bg(if checked { t.ui_success } else { gpui::transparent_black() })
                                        .text_color(t.ui_bg)
                                        .when(checked, |d| d.child(icon(0xE73E, 9.))),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(12.5))
                                        .line_height(px(18.))
                                        .when(checked, |d| d.line_through().text_color(t.ui_muted))
                                        .child(step.clone()),
                                )
                                .into_any_element()
                        })
                        .collect();
                    steps_card = Some(card(t).child(card_title(t, 0xE762, tr("Sonraki adımlar", "Next steps", "Nächste Schritte"))).children(rows));
                }
                ai_actions = insight
                    .actions
                    .iter()
                    .filter(|a| !a.command.trim().is_empty())
                    .take(3)
                    .map(|a| (SharedString::from(a.label.clone()), SharedString::from(a.command.clone())))
                    .collect();
            }
            Some(AiState::Failed(e)) => {
                summary = summary
                    .child(div().text_size(px(12.5)).text_color(t.ui_error).child(e.clone()))
                    .child(ai_button(tr("Tekrar dene", "Try again", "Erneut versuchen")));
            }
            _ => {
                summary = summary
                    .child(div().text_size(px(12.5)).text_color(t.ui_muted).line_height(px(18.)).child(if can_run {
                        tr(
                            "Bu sekmenin son çıktısını Claude'a gönderir; özet, sonraki adımlar ve komut önerileri getirir. Yalnızca bastığında çalışır.",
                            "Sends this tab's recent output to Claude and returns a summary, next steps and command suggestions. Runs only when you click.",
                            "Sendet die letzte Ausgabe dieses Tabs an Claude und liefert eine Zusammenfassung, nächste Schritte und Befehlsvorschläge. Läuft nur, wenn du klickst.",
                        )
                    } else {
                        tr(
                            "Bu sekmede çalışan bir terminal yok. Özet, terminal çıktısından çıkarılır.",
                            "No terminal is running in this tab. The summary is built from terminal output.",
                            "In diesem Tab läuft kein Terminal. Die Zusammenfassung wird aus der Terminalausgabe erstellt.",
                        )
                    }))
                    .when(can_run, |d| d.child(ai_button(tr("Özetle", "Summarize", "Zusammenfassen"))));
            }
        }

        let has_git = tab.is_some_and(|x| x.branch().is_some());
        // (ad, simge, ipucu, iş, Claude önerisi mi)
        let mut actions: Vec<(SharedString, u32, SharedString, Action, bool)> = Vec::new();
        for (label, command) in ai_actions {
            actions.push((label, 0xE945, command.clone(), Action::RunCommand(command.to_string()), true));
        }
        let new_tab_hint = cx.global::<Settings>().keymap.hint(crate::keymap::Command::NewTab);
        let mut fixed = |label: &'static str, code: u32, hint: &str, action: Action| {
            actions.push((label.into(), code, SharedString::from(hint.to_string()), action, false));
        };
        if has_git {
            fixed(tr("Git durumunu göster", "Show git status", "Git-Status anzeigen"), 0xE9D9, "git status", Action::RunCommand("git status".into()));
            fixed(tr("Son değişiklikleri çek", "Pull latest changes", "Neueste Änderungen abrufen"), 0xE896, "git pull", Action::RunCommand("git pull".into()));
            fixed(tr("Son commit'ler", "Recent commits", "Letzte Commits"), 0xE81C, "git log", Action::RunCommand("git log --oneline -10".into()));
        }
        fixed(tr("Bu klasörde yeni sekme", "New tab in this folder", "Neuer Tab in diesem Ordner"), 0xE710, &new_tab_hint, Action::NewTab);
        fixed(tr("Klasör yolunu kopyala", "Copy folder path", "Ordnerpfad kopieren"), 0xE8C8, "", Action::CopyDir(g, ti));
        fixed(tr("Ayarlar", "Settings", "Einstellungen"), 0xE713, "", Action::OpenSettings);

        let quick = card(t).child(card_title(t, 0xE945, tr("Hızlı işlemler", "Quick actions", "Schnellaktionen"))).children(actions.into_iter().enumerate().map(
            |(i, (label, code, hint, action, suggested))| {
                let tint = if suggested { t.ui_accent } else { t.ui_muted };
                div()
                    .id(("quick", i))
                    .min_h(px(32.))
                    .when(suggested, |d| d.py(px(6.)))
                    .px(px(10.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .border_1()
                    .border_color(t.ui_border)
                    .text_size(px(12.5))
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.ui_hover))
                    .on_click(cx.listener(move |this, _, window, cx| this.perform(action.clone(), window, cx)))
                    .child(if suggested { div().flex_none().text_color(tint).child("✦") } else { icon(code, 12.).text_color(tint) })
                    .when(suggested, |d| {
                        // Claude önerisi: ad üstte, çalışacak komut altında (tıklamadan önce görülsün).
                        d.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().truncate().child(label.clone()))
                                .child(div().truncate().font_family(MONO).text_size(px(10.5)).text_color(t.ui_muted).child(hint.clone())),
                        )
                    })
                    .when(!suggested, |d| {
                        d.child(div().flex_1().min_w_0().truncate().child(label))
                            .child(div().flex_none().text_size(px(10.5)).text_color(t.ui_muted).child(hint))
                    })
            },
        ));

        div()
            .w(px(PANEL_W))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(panel_bg(t))
            .border_l_1()
            .border_color(t.ui_border)
            .child(
                div()
                    .flex_none()
                    .h(px(42.))
                    .pl(px(14.))
                    .pr(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().text_color(t.ui_accent).text_size(px(13.)).child("✦"))
                    .child(div().text_size(px(13.5)).font_weight(gpui::FontWeight::SEMIBOLD).child(tr("AI Asistan", "AI Assistant", "KI-Assistent")))
                    .child(div().flex_1())
                    .child(
                        pane_button("panel-close", 0xE8A0, t)
                            .on_click(cx.listener(|this, _, window, cx| this.perform(Action::TogglePanel, window, cx))),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(14.))
                    .pb(px(10.))
                    .text_size(px(12.))
                    .text_color(t.ui_muted)
                    .child(format!("{}: {context}", tr("Bağlam", "Context", "Kontext"))),
            )
            .child(
                div()
                    .id("panel-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(12.))
                    .pb(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(session)
                    .child(summary)
                    .children(steps_card)
                    .child(quick),
            )
            .into_any_element()
    }

    // --- Sağ tık menüsü ---------------------------------------------------------------

    fn menu_el(&self, t: &Theme, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.menu.as_ref()?;
        let generation = menu.generation;
        let target = menu.target;

        enum Entry {
            Item(&'static str, u32, Action),
            Sep,
        }
        use Entry::*;
        let (current_color, current_icon, entries): (Option<u32>, Option<u32>, Vec<Entry>) = match target {
            Target::Group(g) => {
                let group = self.groups.get(g)?;
                let (at, tab) = (group.active_tab, group.active()?);
                let mut e = vec![
                    Item(tr("Yeniden adlandır", "Rename", "Umbenennen"), 0xE8AC, Action::Rename(target)),
                    Item(tr("Yeni sekme", "New tab", "Neuer Tab"), 0xE710, Action::NewTab),
                    Item(tr("Yukarı taşı", "Move up", "Nach oben"), 0xE74A, Action::MoveGroup(g, -1)),
                    Item(tr("Aşağı taşı", "Move down", "Nach unten"), 0xE74B, Action::MoveGroup(g, 1)),
                    Sep,
                    Item(tr("Çalışma klasörünü kopyala", "Copy working folder", "Arbeitsordner kopieren"), 0xE8C8, Action::CopyDir(g, at)),
                ];
                if tab.branch().is_some() {
                    e.push(Item(tr("Dal adını kopyala", "Copy branch name", "Branch-Namen kopieren"), BRANCH, Action::CopyBranch(g, at)));
                }
                e.extend([
                    Item(tr("Yapılandırma olarak kaydet", "Save as configuration", "Als Konfiguration speichern"), 0xE74E, Action::SaveConfig(g)),
                    Sep,
                    Item(tr("Grubu kapat", "Close group", "Gruppe schließen"), 0xE8BB, Action::CloseGroup(g)),
                    Item(tr("Diğer grupları kapat", "Close other groups", "Andere Gruppen schließen"), 0xE8BB, Action::CloseOtherGroups(g)),
                ]);
                (group.color, group.icon, e)
            }
            Target::Tab(g, i) => {
                let tab = self.groups.get(g)?.tabs.get(i)?;
                let mut e = vec![
                    Item(tr("Sekmeyi yeniden adlandır", "Rename tab", "Tab umbenennen"), 0xE8AC, Action::Rename(target)),
                    Item(if tab.pinned { tr("Sabitlemeyi kaldır", "Unpin tab", "Tab lösen") } else { tr("Sekmeyi sabitle", "Pin tab", "Tab anheften") }, if tab.pinned { 0xE77A } else { 0xE718 }, Action::TogglePin(g, i)),
                    Item(tr("Sola taşı", "Move left", "Nach links"), 0xE76B, Action::MoveTab(g, i, -1)),
                    Item(tr("Sağa taşı", "Move right", "Nach rechts"), 0xE76C, Action::MoveTab(g, i, 1)),
                    Item(tr("Bu sekmeyle yeni grup", "New group with this tab", "Neue Gruppe mit diesem Tab"), 0xE8F4, Action::TabToNewGroup(g, i)),
                ];
                let is_active = g == self.active && self.groups[g].active_tab == i;
                let multi = tab.panes().len() > 1;
                if is_active {
                    e.extend([
                        Sep,
                        Item(tr("Sağa böl", "Split right", "Rechts teilen"), 0xE7FB, Action::Split(Axis::Row)),
                        Item(tr("Aşağı böl", "Split down", "Unten teilen"), 0xE7FB, Action::Split(Axis::Column)),
                    ]);
                }
                if multi {
                    e.push(Item(tr("Bölmeyi yeniden adlandır", "Rename pane", "Bereich umbenennen"), 0xE8AC, Action::Rename(Target::Pane(g, i, tab.focused))));
                    e.push(Item(tr("Bölme başlığını kopyala", "Copy pane title", "Bereichstitel kopieren"), 0xE8C8, Action::CopyPaneTitle(g, i)));
                }
                e.extend([Sep, Item(tr("Çalışma klasörünü kopyala", "Copy working folder", "Arbeitsordner kopieren"), 0xE8C8, Action::CopyDir(g, i))]);
                if tab.branch().is_some() {
                    e.push(Item(tr("Dal adını kopyala", "Copy branch name", "Branch-Namen kopieren"), BRANCH, Action::CopyBranch(g, i)));
                }
                e.extend([
                    Item(tr("Başlığı kopyala", "Copy title", "Titel kopieren"), 0xE8C8, Action::CopyTitle(g, i)),
                    Item(tr("Oturum çıktısını kopyala", "Copy session output", "Sitzungsausgabe kopieren"), 0xE72D, Action::CopyOutput(g, i)),
                    Item(tr("Grubu yapılandırma olarak kaydet", "Save group as configuration", "Gruppe als Konfiguration speichern"), 0xE74E, Action::SaveConfig(g)),
                    Sep,
                    Item(tr("Sekmeyi kapat", "Close tab", "Tab schließen"), 0xE8BB, Action::CloseTab(g, i)),
                    Item(tr("Diğer sekmeleri kapat", "Close other tabs", "Andere Tabs schließen"), 0xE8BB, Action::CloseOtherTabs(g, i)),
                ]);
                if multi {
                    e.push(Item(tr("Bölmeyi kapat", "Close pane", "Bereich schließen"), 0xE8BB, Action::ClosePane(g, i, tab.focused)));
                }
                if !self.closed.is_empty() {
                    e.push(Item(tr("Kapatılan sekmeyi geri aç", "Reopen closed tab", "Geschlossenen Tab wieder öffnen"), 0xE7A7, Action::ReopenClosed));
                }
                (tab.color, tab.icon, e)
            }
            Target::Pane(..) => return None,
        };

        let swatch = |id: (&'static str, usize), color: Option<u32>| {
            let selected = color == current_color;
            let c = color.map(hex).unwrap_or(t.ui_muted);
            div()
                .id(id)
                .size(px(18.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .border_2()
                .border_color(if selected { t.ui_text } else { gpui::transparent_black() })
                .child(
                    div()
                        .size(px(12.))
                        .rounded_full()
                        .when(color.is_some(), |d| d.bg(c))
                        .when(color.is_none(), |d| d.border_1().border_color(c)),
                )
                .hover(|s| s.border_color(alpha(t.ui_text, 0.6)))
                .on_click(cx.listener(move |this, _, window, cx| this.perform(Action::SetColor(target, color), window, cx)))
        };
        let colors = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(8.))
            .h(px(30.))
            .child(div().w(px(40.)).text_size(px(11.5)).text_color(t.ui_muted).child(tr("Renk", "Color", "Farbe")))
            .child(swatch(("color", 99), None))
            .children(PALETTE.iter().enumerate().map(|(i, c)| swatch(("color", i), Some(*c))));

        let icon_btn = |id: (&'static str, usize), code: Option<u32>| {
            let selected = code == current_icon;
            div()
                .id(id)
                .size(px(24.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .text_color(if selected { t.ui_accent } else { t.ui_muted })
                .bg(if selected { alpha(t.ui_accent, 0.12) } else { gpui::transparent_black() })
                .hover(|s| s.bg(t.ui_hover).text_color(t.ui_text))
                .on_click(cx.listener(move |this, _, window, cx| this.perform(Action::SetIcon(target, code), window, cx)))
                .child(badge_content(code, 11.))
        };
        let icons = div()
            .flex()
            .flex_wrap()
            .gap(px(2.))
            .px(px(8.))
            .pb(px(4.))
            .child(icon_btn(("icon", 99), None))
            .children(ICONS.iter().enumerate().map(|(i, c)| icon_btn(("icon", i), Some(*c))));

        let items: Vec<AnyElement> = entries
            .into_iter()
            .enumerate()
            .map(|(i, e)| match e {
                Sep => div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(t.ui_border).into_any_element(),
                Item(label, code, action) => {
                    let danger = matches!(action, Action::CloseTab(..) | Action::CloseGroup(..));
                    div()
                        .id(("menu-item", i))
                        .h(px(30.))
                        .px(px(10.))
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .text_size(px(12.5))
                        .text_color(if danger { t.ui_error } else { t.ui_text })
                        .cursor_pointer()
                        .hover(|s| s.bg(t.ui_hover))
                        .on_click(cx.listener(move |this, _, window, cx| this.perform(action.clone(), window, cx)))
                        .child(icon(code, 12.).text_color(if danger { t.ui_error } else { t.ui_muted }))
                        .child(label)
                        .into_any_element()
                }
            })
            .collect();

        let body = div()
            .id("menu")
            .occlude()
            .w(px(260.))
            .p(px(5.))
            .rounded(px(10.))
            .bg(t.ui_menu)
            .border_1()
            .border_color(t.ui_border)
            .shadow(vec![BoxShadow {
                color: alpha(gpui::black(), 0.5),
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
            }])
            .text_color(t.ui_text)
            .on_mouse_down_out(cx.listener(move |this, _, _, cx| this.close_menu(generation, cx)))
            .child(colors)
            .child(icons)
            .child(div().h(px(1.)).mx(px(6.)).my(px(4.)).bg(t.ui_border))
            .children(items);

        Some(
            deferred(anchored().position(menu.position).anchor(Corner::TopLeft).snap_to_window_with_margin(px(8.)).child(body))
                .with_priority(1)
                .into_any_element(),
        )
    }

    // --- Arama paleti -------------------------------------------------------------------

    fn palette_el(&self, t: &Theme, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let palette = self.palette.as_ref()?;
        let items = self.palette_items(cx);
        let selected = palette.selected.min(items.len().saturating_sub(1));
        let width = 600.;
        let x = (window.viewport_size().width - px(width)) / 2.;

        // Seçili satır görünür kalsın diye liste kayar.
        let start = selected.saturating_sub(11);
        let rows: Vec<AnyElement> = items
            .into_iter()
            .enumerate()
            .skip(start)
            .take(12)
            .map(|(i, item)| {
                let action = item.action;
                div()
                    .id(("palette-item", i))
                    .h(px(34.))
                    .px(px(10.))
                    .rounded(px(7.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .when(i == selected, |d| d.bg(alpha(t.ui_accent, 0.12)))
                    .hover(|s| s.bg(t.ui_hover))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_palette(window, cx);
                        this.perform(action.clone(), window, cx);
                    }))
                    .child(icon(item.icon, 12.).text_color(if i == selected { t.ui_accent } else { t.ui_muted }))
                    .child(div().flex_1().min_w_0().truncate().child(item.label))
                    .child(div().flex_none().max_w(px(220.)).truncate().text_size(px(11.)).text_color(t.ui_muted).child(item.hint))
                    .into_any_element()
            })
            .collect();
        let empty = rows.is_empty();

        let body = div()
            .id("palette")
            .occlude()
            .w(px(width))
            .p(px(8.))
            .rounded(px(12.))
            .bg(t.ui_menu)
            .border_1()
            .border_color(alpha(t.ui_accent, 0.35))
            .shadow(vec![BoxShadow {
                color: alpha(gpui::black(), 0.55),
                offset: point(px(0.), px(12.)),
                blur_radius: px(32.),
                spread_radius: px(0.),
            }])
            .text_color(t.ui_text)
            .on_mouse_down_out(cx.listener(|this, _, window, cx| this.close_palette(window, cx)))
            .child(
                div()
                    .h(px(38.))
                    .px(px(10.))
                    .mb(px(6.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .bg(t.ui_bg)
                    .border_1()
                    .border_color(t.ui_border)
                    .text_size(px(14.))
                    .child(icon(0xE721, 13.).text_color(t.ui_accent))
                    .child(div().flex_1().min_w_0().child(palette.input.clone()))
                    .child(div().text_size(px(11.)).text_color(t.ui_muted).child("Esc")),
            )
            .children(rows)
            .when(empty, |d| d.child(div().p(px(12.)).text_size(px(12.5)).text_color(t.ui_muted).child(tr("Sonuç yok", "No results", "Keine Ergebnisse"))));

        Some(deferred(anchored().position(point(x, px(48.))).child(body)).with_priority(2).into_any_element())
    }

    fn toast_el(&self, t: &Theme, window: &Window) -> Option<AnyElement> {
        let (text, _) = self.toast.as_ref()?;
        let size = window.viewport_size();
        let body = div()
            .px(px(14.))
            .py(px(8.))
            .rounded(px(9.))
            .bg(t.ui_menu)
            .border_1()
            .border_color(alpha(t.ui_accent, 0.4))
            .text_size(px(12.5))
            .text_color(t.ui_text)
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon(0xE73E, 11.).text_color(t.ui_accent))
            .child(text.clone());
        Some(
            deferred(anchored().position(point(size.width / 2., size.height - px(24.))).anchor(Corner::BottomLeft).child(body))
                .with_priority(3)
                .into_any_element(),
        )
    }

    // --- Bölmeler ---------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn node_el(&self, g: usize, ti: usize, node: &Node, focused: u64, multi: bool, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        match node {
            Node::Leaf(pane) => self.pane_el(g, ti, pane, pane.id == focused && multi, t, cx),
            Node::Split { id, axis, children, sizes } => {
                let (split, axis) = (*id, *axis);
                let row = axis == Axis::Row;
                let mut kids: Vec<AnyElement> = Vec::new();
                for (i, child) in children.iter().enumerate() {
                    if i > 0 {
                        // Ayırıcı: 5 piksellik tutma alanı, ortasında 1 piksellik çizgi.
                        let line = t.ui_border;
                        let accent = t.ui_accent;
                        kids.push(
                            div()
                                .id(("divider", (split as usize) * 64 + i))
                                .group("divider")
                                .flex_none()
                                .flex()
                                .justify_center()
                                .items_center()
                                .when(row, |d| d.w(px(5.)).h_full().flex_row().cursor_col_resize())
                                .when(!row, |d| d.h(px(5.)).w_full().flex_col().cursor_row_resize())
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.start_drag(g, ti, split, i, axis, ev.position, cx)),
                                )
                                .child(
                                    div()
                                        .bg(line)
                                        .group_hover("divider", move |s| s.bg(accent))
                                        .when(row, |d| d.w(px(1.)).h_full())
                                        .when(!row, |d| d.h(px(1.)).w_full()),
                                )
                                .into_any_element(),
                        );
                    }
                    let grow = sizes.get(i).copied().unwrap_or(1.);
                    let mut cell = div().flex_basis(px(0.)).min_w_0().min_h_0().flex();
                    cell.style().flex_grow = Some(grow);
                    cell.style().flex_shrink = Some(1.);
                    kids.push(cell.child(self.node_el(g, ti, child, focused, multi, t, cx)).into_any_element());
                }
                let bounds = self.split_bounds.clone();
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .when(!row, |d| d.flex_col())
                    .child(
                        canvas(move |b, _, _| {
                            bounds.borrow_mut().insert(split, b);
                        }, |_, _, _, _| {})
                        .absolute()
                        .size_full(),
                    )
                    .children(kids)
                    .into_any_element()
            }
        }
    }

    fn pane_el(&self, g: usize, ti: usize, pane: &Pane, highlight: bool, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let id = pane.id;
        let content: AnyElement = match &pane.content {
            Content::Terminal(Some(term)) => term.clone().into_any_element(),
            Content::File(_, Some(file)) => file.clone().into_any_element(),
            _ => div().size_full().flex().items_center().justify_center().text_color(t.ui_muted).child(tr("uykuda", "asleep", "ruht")).into_any_element(),
        };
        let settings = cx.global::<Settings>();
        let (dim_setting, follow) = (settings.dim_inactive, settings.focus_follows_mouse);
        let (multi, is_focused) = self.tab(g, ti).map_or((false, true), |tab| (tab.panes().len() > 1, tab.focused == id));
        let dim = dim_setting && multi && !is_focused;
        div()
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .when(dim, |d| d.opacity(0.55))
            .capture_any_mouse_down(cx.listener(move |this, _, _, cx| this.note_focus(g, ti, id, cx)))
            .when(follow && multi && !is_focused, |d| {
                d.on_mouse_move(cx.listener(move |this, _, window, cx| this.focus_pane(g, ti, id, window, cx)))
            })
            .child(content)
            .when(highlight, |d| {
                // Birden fazla bölme varken odaktakinin üstünde ince bir vurgu çizgisi.
                d.child(div().absolute().top_0().left_0().right_0().h(px(2.)).bg(alpha(t.ui_accent, 0.7)))
            })
            .into_any_element()
    }

    fn empty_state(&self, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        div()
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(14.))
            .bg(t.ui_bg)
            .child(logo(56.))
            .child(div().text_size(px(18.)).font_weight(gpui::FontWeight::SEMIBOLD).child(tr("Terminal açık değil", "No terminal open", "Kein Terminal geöffnet")))
            .children(self.spawn_error.clone().map(|e| div().text_size(px(12.5)).text_color(t.ui_error).child(e)))
            .child(
                div()
                    .id("empty-action")
                    .mt(px(6.))
                    .h(px(36.))
                    .px(px(16.))
                    .rounded(px(9.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .bg(alpha(t.ui_accent, 0.12))
                    .border_1()
                    .border_color(alpha(t.ui_accent, 0.5))
                    .text_color(t.ui_accent)
                    .cursor_pointer()
                    .hover(|s| s.bg(alpha(t.ui_accent, 0.2)))
                    .on_click(cx.listener(|this, _, window, cx| this.perform(Action::NewTab, window, cx)))
                    .child(div().text_size(px(13.)).font_weight(gpui::FontWeight::SEMIBOLD).child(tr("Yeni terminal", "New terminal", "Neues Terminal")))
                    .child(div().text_size(px(11.)).text_color(alpha(t.ui_accent, 0.7)).child(cx.global::<Settings>().keymap.hint(crate::keymap::Command::NewTab))),
            )
            .into_any_element()
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = cx.global::<Settings>().clone();
        let t = settings.theme.clone();

        let backdrop = if settings.opacity >= 1. {
            gpui::WindowBackgroundAppearance::Opaque
        } else if settings.backdrop == crate::settings::Backdrop::Blur {
            gpui::WindowBackgroundAppearance::Blurred
        } else {
            gpui::WindowBackgroundAppearance::Transparent
        };
        if self.backdrop_applied != Some(backdrop) {
            self.backdrop_applied = Some(backdrop);
            window.set_background_appearance(backdrop);
        }

        let title: SharedString = self.active_tab().map(|tab| tab.label(cx)).unwrap_or_else(|| "Reyminal".into());
        if title != self.last_title {
            window.set_window_title(&format!("{title} — Reyminal"));
            self.last_title = title;
        }

        let awake = self.active_tab().is_some_and(|tab| tab.is_awake());
        let main: AnyElement = if awake {
            let (g, ti) = (self.active, self.groups[self.active].active_tab);
            let tab = &self.groups[g].tabs[ti];
            let multi = tab.panes().len() > 1;
            let body = if tab.zoomed {
                // Tam ekran: yalnızca odaktaki bölme.
                self.pane_el(g, ti, tab.focused_pane(), false, &t, cx)
            } else {
                self.node_el(g, ti, &tab.root, tab.focused, multi, &t, cx)
            };
            div()
                .size_full()
                .flex()
                .flex_col()
                .child(self.tab_bar(&t, cx))
                .child(div().flex_1().min_h_0().flex().child(body))
                .into_any_element()
        } else {
            self.empty_state(&t, cx)
        };

        // Not: kök öğeye odak takibi (track_focus) koymuyoruz. Koyarsak her fare basışını
        // sahiplenir ve başlık çubuğundaki tıklamalar Windows'a ulaşmaz (sürükleme, küçült,
        // büyüt, kapat çalışmaz).
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.ui_bg)
            .text_color(t.ui_text)
            .font_family(UI_FONT)
            .capture_key_down(cx.listener(Self::on_key))
            .on_scroll_wheel(cx.listener(|this, ev: &gpui::ScrollWheelEvent, _, cx| {
                // Ctrl+tekerlek her yerde bütün arayüzü büyütür/küçültür.
                if !ev.modifiers.control {
                    return;
                }
                this.zoom_acc += f32::from(ev.delta.pixel_delta(px(40.)).y);
                if this.zoom_acc.abs() >= 40. {
                    let dir = if this.zoom_acc > 0. { 1 } else { -1 };
                    this.zoom_acc = 0.;
                    crate::settings::step_zoom(dir, cx);
                }
            }))
            .on_mouse_move(cx.listener(|this, ev: &gpui::MouseMoveEvent, window, cx| {
                if this.opacity_drag {
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.drag_opacity(ev.position.x, window, cx);
                    } else {
                        this.end_opacity_drag(cx);
                    }
                }
                if this.drag.is_some() {
                    // Fare pencere dışında bırakıldıysa sürükleme biter.
                    if ev.pressed_button == Some(MouseButton::Left) {
                        this.drag_move(ev.position, cx);
                    } else {
                        this.end_drag();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.end_drag();
                    this.end_opacity_drag(cx);
                }),
            )
            .child(self.titlebar(&t, window, cx))
            .children(settings.error.clone().map(|e| {
                div()
                    .flex_none()
                    .px(px(14.))
                    .py(px(7.))
                    .bg(alpha(t.ui_danger, 0.16))
                    .border_b_1()
                    .border_color(alpha(t.ui_danger, 0.5))
                    .text_size(px(12.5))
                    .child(e)
            }))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .border_t_1()
                    .border_color(t.ui_border)
                    .when(self.settings_open, |d| d.child(self.settings_screen(&t, window, cx)))
                    .when(!self.settings_open, |d| {
                        d.child(self.sidebar(&t, cx))
                            .child(div().flex_1().min_w_0().h_full().child(main))
                            .child(self.ai_panel(&t, cx))
                    }),
            )
            .children(self.menu_el(&t, cx))
            .children(self.palette_el(&t, window, cx))
            .children(self.toast_el(&t, window))
    }
}

/// Sürüklenen sekme (sekme çubuğunda yeniden sıralama, gruba bırakma).
#[derive(Clone)]
pub struct DraggedTab {
    g: usize,
    t: usize,
    label: SharedString,
    color: Hsla,
    bg: Hsla,
    border: Hsla,
    text: Hsla,
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .h(px(30.))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .rounded(px(8.))
            .bg(self.bg)
            .border_1()
            .border_color(self.border)
            .shadow_lg()
            .text_size(px(12.5))
            .text_color(self.text)
            .child(div().size(px(7.)).rounded_full().bg(self.color))
            .child(self.label.clone())
    }
}
