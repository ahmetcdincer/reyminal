//! Tek satırlık metin kutusu: yeniden adlandırma ve arama paleti için.
//!
//! Türkçe karakterler, AltGr ve IME, terminaldeki gibi Windows'un metin yolundan
//! (WM_CHAR → `replace_text_in_range`) gelir.

use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, ElementInputHandler, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, KeyDownEvent, Pixels, Point, Render, SharedString, UTF16Selection,
    Window, canvas, div, prelude::*, px,
};

pub enum InputEvent {
    Changed,
    Submit,
    Cancel,
    /// Yukarı/aşağı ok: palet listesinde gezinmek için.
    Move(isize),
}

pub struct TextInput {
    focus: FocusHandle,
    text: String,
    /// Bayt cinsinden imleç konumu (her zaman karakter sınırında).
    cursor: usize,
    placeholder: SharedString,
    /// Tüm metin seçili mi (yeniden adlandırmada eski ad seçili gelir; yazınca yerine geçer).
    all_selected: bool,
}

impl EventEmitter<InputEvent> for TextInput {}

impl TextInput {
    pub fn set_placeholder(&mut self, placeholder: impl Into<SharedString>) {
        self.placeholder = placeholder.into();
    }

    pub fn new(text: &str, placeholder: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self { focus: cx.focus_handle(), text: text.to_string(), cursor: text.len(), placeholder: placeholder.into(), all_selected: !text.is_empty() }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.text = text.to_string();
        self.cursor = self.text.len();
        self.all_selected = !self.text.is_empty();
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn insert(&mut self, s: &str, cx: &mut Context<Self>) {
        let clean: String = s.chars().filter(|c| !c.is_control()).collect();
        if clean.is_empty() {
            return;
        }
        self.take_selection();
        self.text.insert_str(self.cursor, &clean);
        self.cursor += clean.len();
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    /// Seçim varsa metni siler; silindiyse true.
    fn take_selection(&mut self) -> bool {
        if std::mem::take(&mut self.all_selected) {
            self.text.clear();
            self.cursor = 0;
            return true;
        }
        false
    }

    fn prev_boundary(&self) -> usize {
        self.text[..self.cursor].char_indices().next_back().map_or(0, |(i, _)| i)
    }

    fn next_boundary(&self) -> usize {
        self.text[self.cursor..].chars().next().map_or(self.cursor, |c| self.cursor + c.len_utf8())
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &ev.keystroke;
        let m = &k.modifiers;
        let handled = match k.key.as_str() {
            "enter" => {
                cx.emit(InputEvent::Submit);
                true
            }
            "escape" => {
                cx.emit(InputEvent::Cancel);
                true
            }
            "up" => {
                cx.emit(InputEvent::Move(-1));
                true
            }
            "down" => {
                cx.emit(InputEvent::Move(1));
                true
            }
            "backspace" if self.take_selection() => {
                cx.emit(InputEvent::Changed);
                true
            }
            "delete" if self.take_selection() => {
                cx.emit(InputEvent::Changed);
                true
            }
            "left" | "right" | "home" | "end" if self.all_selected => {
                self.all_selected = false;
                self.cursor = if k.key == "left" || k.key == "home" { 0 } else { self.text.len() };
                true
            }
            "backspace" => {
                if self.cursor > 0 {
                    let start = if m.control {
                        // Ctrl+Backspace: kelimeyi sil
                        let before = self.text[..self.cursor].trim_end();
                        before.rfind(char::is_whitespace).map_or(0, |i| i + 1)
                    } else {
                        self.prev_boundary()
                    };
                    self.text.replace_range(start..self.cursor, "");
                    self.cursor = start;
                    cx.emit(InputEvent::Changed);
                }
                true
            }
            "delete" => {
                if self.cursor < self.text.len() {
                    let end = self.next_boundary();
                    self.text.replace_range(self.cursor..end, "");
                    cx.emit(InputEvent::Changed);
                }
                true
            }
            "left" => {
                self.cursor = self.prev_boundary();
                true
            }
            "right" => {
                self.cursor = self.next_boundary();
                true
            }
            "home" => {
                self.cursor = 0;
                true
            }
            "end" => {
                self.cursor = self.text.len();
                true
            }
            "a" if m.control => {
                self.cursor = self.text.len();
                self.all_selected = !self.text.is_empty();
                true
            }
            "v" if m.control => {
                if let Some(t) = cx.read_from_clipboard().and_then(|c| c.text()) {
                    self.insert(&t.replace(['\r', '\n'], " "), cx);
                }
                true
            }
            "c" if m.control => {
                cx.write_to_clipboard(ClipboardItem::new_string(self.text.clone()));
                true
            }
            _ => false,
        };
        if handled {
            cx.stop_propagation();
            cx.notify();
        }
    }
}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        let entity = cx.entity();
        let focus = self.focus.clone();
        let (before, after) = self.text.split_at(self.cursor);
        let empty = self.text.is_empty();
        let caret = || div().w(px(1.5)).h(px(15.)).bg(gpui::white()).flex_none();

        div()
            .id("text-input")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .relative()
            .flex()
            .items_center()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .when(empty, |d| {
                d.child(div().text_color(gpui::white().opacity(0.4)).child(self.placeholder.clone()))
                    .when(focused, |d| d.child(div().absolute().left_0().child(caret())))
            })
            .when(!empty && self.all_selected, |d| {
                d.child(div().rounded(px(2.)).bg(gpui::rgba(0x8a96a866)).child(self.text.clone()))
            })
            .when(!empty && !self.all_selected, |d| {
                d.child(before.to_string())
                    .when(focused, |d| d.child(caret()))
                    .child(after.to_string())
            })
            .child(
                canvas(|_, _, _| {}, move |bounds, _, window, cx| {
                    window.handle_input(&focus, ElementInputHandler::new(bounds, entity.clone()), cx);
                })
                .absolute()
                .size_full(),
            )
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(&mut self, _: Range<usize>, _: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        None
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        Some(UTF16Selection { range: 0..0, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn replace_text_in_range(&mut self, _: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.insert(text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        _: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
    }

    fn bounds_for_range(&mut self, _: Range<usize>, b: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        Some(b)
    }

    fn character_index_for_point(&mut self, _: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        None
    }
}
