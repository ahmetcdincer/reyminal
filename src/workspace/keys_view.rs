//! Ayarlar → Klavye kısayolları: liste, arama, tıklayıp yeni tuşa basarak değiştirme.

use gpui::{AnyElement, Context, Focusable, KeyDownEvent, SharedString, div, prelude::*, px};

use super::{
    Action, Workspace,
    view::{alpha, icon},
};
use crate::{
    i18n::{pick, t as tr},
    input::{InputEvent, TextInput},
    keymap::{Binding, COMMANDS, Command, info_of},
    settings::Settings,
    theme::Theme,
};

impl Workspace {
    /// Arama kutusunu hazırlar (sayfa ilk açıldığında).
    pub(super) fn ensure_key_search(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if self.key_search.is_none() {
            let input = cx.new(|cx| TextInput::new("", tr("Kısayol ara…", "Search shortcuts…", "Tastenkürzel suchen…"), cx));
            cx.subscribe(&input, |_, _, ev: &InputEvent, cx| {
                if matches!(ev, InputEvent::Changed) {
                    cx.notify();
                }
            })
            .detach();
            self.key_search = Some(input);
        }
        if let Some(input) = &self.key_search {
            // Dil oturum içinde değişmiş olabilir.
            input.update(cx, |i, _| i.set_placeholder(tr("Kısayol ara…", "Search shortcuts…", "Tastenkürzel suchen…")));
            window.focus(&input.focus_handle(cx));
        }
    }

    /// Kayıt sırasında basılan tuşu işler.
    pub(super) fn record_key(&mut self, command: Command, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let key = k.key.to_lowercase();
        let m = &k.modifiers;
        let plain = !m.control && !m.alt && !m.shift && !m.platform;
        let info = info_of(command);
        if key == "escape" && plain {
            self.recording = None;
            cx.notify();
            return;
        }
        if (key == "backspace" || key == "delete") && plain {
            self.write_keys(info.id, Some(String::new()), cx);
            self.recording = None;
            self.key_note = Some((command, tr("Kısayol kaldırıldı", "Shortcut removed", "Tastenkürzel entfernt").into()));
            return;
        }
        let Some(binding) = Binding::from_keystroke(k) else { return }; // yalnız Ctrl/Shift/Alt basıldı
        let function_key = binding.key.len() > 1 && binding.key.starts_with('f') && binding.key[1..].chars().all(|c| c.is_ascii_digit());
        if !(binding.ctrl || binding.alt || binding.win || function_key) {
            self.key_note = Some((command, tr(
                    "Ctrl, Alt ya da Win ile birlikte basmalısın (F tuşları hariç)",
                    "Press together with Ctrl, Alt or Win (except F keys)",
                    "Zusammen mit Strg, Alt oder Win drücken (außer F-Tasten)",
                )
                .into()));
            cx.notify();
            return;
        }
        let keymap = cx.global::<Settings>().keymap.clone();
        let mut note: Option<SharedString> = None;
        if let Some(other) = keymap.conflict(&binding, command) {
            // Tuş başka komuttaysa oradan alınır.
            let rest: Vec<String> = keymap.bindings(other).iter().filter(|b| **b != binding).map(Binding::to_config).collect();
            self.write_keys(info_of(other).id, Some(rest.join(", ")), cx);
            let name = info_of(other).label();
            note = Some(
                pick(
                    format!("“{name}” komutundan alındı"),
                    format!("Taken from “{name}”"),
                    format!("Von „{name}“ übernommen"),
                )
                .into(),
            );
        }
        self.write_keys(info.id, Some(binding.to_config()), cx);
        self.recording = None;
        self.key_note = note.map(|n| (command, n));
        Settings::reload(cx);
    }

    /// `[keys]` altına yazar; `None` satırı siler (varsayılana döner).
    pub(super) fn write_keys(&mut self, id: &'static str, value: Option<String>, cx: &mut Context<Self>) {
        let value = value.map(|v| format!("\"{v}\""));
        match Settings::set_value("keys", id, value.as_deref()) {
            Ok(()) => Settings::reload(cx),
            Err(e) => self.show_toast(
                pick(
                    format!("Kısayol kaydedilemedi: {e}"),
                    format!("Couldn't save shortcut: {e}"),
                    format!("Tastenkürzel konnte nicht gespeichert werden: {e}"),
                ),
                cx,
            ),
        }
    }

    pub(super) fn keys_page(&self, s: &Settings, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let query = self.key_search.as_ref().map(|i| i.read(cx).text().trim().to_lowercase()).unwrap_or_default();
        let keymap = s.keymap.clone();
        let any_custom = COMMANDS.iter().any(|i| keymap.is_custom(i.command));

        let mut list = div().flex().flex_col();
        let mut category = "";
        let mut shown = 0;
        for info in COMMANDS {
            let bindings = keymap.bindings(info.command);
            let text = bindings.iter().map(Binding::display).collect::<Vec<_>>().join(" ").to_lowercase();
            if !query.is_empty() && !info.label().to_lowercase().contains(&query) && !text.contains(&query) {
                continue;
            }
            shown += 1;
            if info.category() != category {
                category = info.category();
                list = list.child(
                    div()
                        .pt(px(18.))
                        .pb(px(4.))
                        .text_size(px(11.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(t.ui_muted)
                        .child(category.to_uppercase()),
                );
            }
            list = list.child(self.key_row(info.command, info.label(), bindings, keymap.is_custom(info.command), t, cx));
        }
        if shown == 0 {
            list = list.child(div().py(px(24.)).text_size(px(12.5)).text_color(t.ui_muted).child(tr("Eşleşen kısayol yok", "No matching shortcuts", "Keine passenden Tastenkürzel")));
        }

        let search = div()
            .flex_1()
            .h(px(30.))
            .px(px(10.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .gap(px(8.))
            .bg(alpha(t.ui_text, 0.04))
            .border_1()
            .border_color(t.ui_border)
            .text_size(px(12.5))
            .child(icon(0xE721, 11.).text_color(t.ui_muted))
            .children(self.key_search.clone().map(|i| div().flex_1().child(i)));

        let reset_all = div()
            .id("keys-reset-all")
            .flex_none()
            .h(px(30.))
            .px(px(12.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .border_1()
            .border_color(t.ui_border)
            .text_color(if any_custom { t.ui_text } else { t.ui_muted })
            .when(any_custom, |d| d.cursor_pointer().hover(|st| st.bg(t.ui_hover)))
            .when(any_custom, |d| d.on_click(cx.listener(|this, _, window, cx| this.perform(Action::ResetAllKeys, window, cx))))
            .child(icon(0xE72C, 10.))
            .child(tr("Tümünü sıfırla", "Reset all", "Alle zurücksetzen"));

        div()
            .flex()
            .flex_col()
            .child(div().pt(px(22.)).pb(px(4.)).text_size(px(14.)).font_weight(gpui::FontWeight::SEMIBOLD).child(tr("Klavye kısayolları", "Keyboard shortcuts", "Tastenkürzel")))
            .child(
                div()
                    .pb(px(10.))
                    .text_size(px(11.5))
                    .text_color(t.ui_muted)
                    .child(tr(
                        "Değiştirmek için kısayola tıkla ve yeni tuşlara bas. Esc vazgeçer, Backspace kısayolu kaldırır.",
                        "Click a shortcut and press new keys to change it. Esc cancels, Backspace removes the shortcut.",
                        "Zum Ändern auf ein Tastenkürzel klicken und neue Tasten drücken. Esc bricht ab, Rücktaste entfernt das Tastenkürzel.",
                    )),
            )
            .child(div().flex().gap(px(8.)).child(search).child(reset_all))
            .child(list)
            .into_any_element()
    }

    fn key_row(&self, command: Command, label: &'static str, bindings: &[Binding], custom: bool, t: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let recording = self.recording == Some(command);
        let note = self.key_note.as_ref().filter(|(c, _)| *c == command).map(|(_, n)| n.clone());
        let id = info_of(command).id;

        let kbd = |part: String| {
            div()
                .h(px(22.))
                .min_w(px(22.))
                .px(px(6.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .bg(alpha(t.ui_text, 0.06))
                .border_1()
                .border_color(t.ui_border)
                .text_size(px(11.5))
                .text_color(t.ui_text)
                .child(part)
        };

        let chips: AnyElement = if recording {
            div().text_size(px(12.)).text_color(t.ui_accent).child(tr("Tuşlara bas…", "Press keys…", "Tasten drücken…")).into_any_element()
        } else if bindings.is_empty() {
            div().text_size(px(12.)).text_color(alpha(t.ui_muted, 0.8)).child(tr("Yok", "None", "Keine")).into_any_element()
        } else {
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .children(bindings.iter().enumerate().flat_map(|(n, b)| {
                    let sep = (n > 0).then(|| div().text_size(px(11.)).text_color(t.ui_muted).child(tr("ya da", "or", "oder")).into_any_element());
                    let keys = div().flex().items_center().gap(px(3.)).children(b.display_parts().into_iter().map(kbd)).into_any_element();
                    sep.into_iter().chain(std::iter::once(keys))
                }))
                .into_any_element()
        };

        let control = div()
            .id(("key-edit", id_hash(id)))
            .min_w(px(140.))
            .h(px(32.))
            .px(px(8.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_end()
            .border_1()
            .border_color(if recording { alpha(t.ui_accent, 0.7) } else { gpui::transparent_black() })
            .when(recording, |d| d.bg(alpha(t.ui_accent, 0.08)))
            .cursor_pointer()
            .hover(|st| st.border_color(t.ui_border).bg(t.ui_hover))
            .on_click(cx.listener(move |this, _, window, cx| {
                let next = if this.recording == Some(command) { None } else { Some(command) };
                this.perform(Action::RecordKey(next), window, cx);
            }))
            .child(chips);

        let reset = div()
            .id(("key-reset", id_hash(id)))
            .size(px(24.))
            .flex_none()
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .text_color(t.ui_muted)
            .when(!custom, |d| d.invisible())
            .when(custom, |d| {
                d.cursor_pointer()
                    .hover(|st| st.bg(t.ui_hover).text_color(t.ui_text))
                    .on_click(cx.listener(move |this, _, window, cx| this.perform(Action::ResetKey(command), window, cx)))
            })
            .child(icon(0xE72C, 10.));

        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .py(px(4.))
            .border_b_1()
            .border_color(alpha(t.ui_border, 0.6))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().text_size(px(13.)).child(label))
                    .when(custom && note.is_none(), |d| d.child(div().text_size(px(11.)).text_color(t.ui_muted).child(tr("Değiştirildi", "Modified", "Geändert"))))
                    .children(note.map(|n| div().text_size(px(11.)).text_color(t.ui_accent).child(n))),
            )
            .child(control)
            .child(reset)
            .into_any_element()
    }
}

fn id_hash(id: &str) -> usize {
    COMMANDS.iter().position(|i| i.id == id).unwrap_or(0)
}
