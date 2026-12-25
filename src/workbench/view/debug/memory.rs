//! The bytes of a value.
use super::*;
use crate::workbench::{
    debug::memory::{self, MemoryAction, WIDTH, letter},
    developer::tool::Tool,
};
use gpui::{AnyElement, ClickEvent, MouseDownEvent, uniform_list};
use std::ops::Range;

/// How wide the letters of the editor are, for its size.
const LETTER: f32 = 0.6;

/// A space alone would be no name.
fn letter_words(byte: Option<u8>) -> String {
    match letter(byte) {
        ' ' => "space".into(),
        letter => letter.to_string(),
    }
}

/// "48, H" for the byte 0x48
fn byte_words(byte: Option<u8>) -> String {
    match byte {
        Some(number) => match letter(byte) {
            '.' if number != b'.' => format!("{number:02x}"),
            _ => format!("{number:02x}, {}", letter_words(byte)),
        },
        None => "unreadable".into(),
    }
}

impl Workbench {
    /// The byte with the cursor. The view keeps the keyboard.
    pub(in crate::workbench::view) fn memory_byte(&self) -> Option<roles::Current> {
        let state = &self.debug.memory;
        let at = state.head();
        let byte = state.bytes.get(at)?;
        let more = match state.selected().len() {
            0 | 1 => String::new(),
            count => format!("{count} bytes selected"),
        };
        let place = format!("{:#x}", state.place(at));
        Some(roles::Current {
            role: Role::Cell,
            name: roles::words([byte_words(*byte), place, more]),
            index: at,
            depth: 0,
            open: None,
        })
    }

    pub(in crate::workbench::view) fn memory_view(
        &self,
        page: &Tool,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let state = &self.debug.memory;
        let count = state.bytes.len().div_ceil(WIDTH);
        let note = |text: String| {
            div()
                .p(px(14.))
                .text_size(px(13.))
                .text_color(rgb(colors.dim))
                .child(text)
        };
        let view = col()
            .flex_1()
            .min_h_0()
            .bg(rgb(colors.editor))
            .text_color(rgb(colors.editor_text));
        if !state.is_open() {
            return view.child(note(
                "Choose View Binary Data for a value in Variables or Watch.".into(),
            ));
        }
        let metrics = self.metrics(None, "");
        let font = self.settings.editor_font(None, "", cx);
        let cell = metrics.font * LETTER * 3.;
        let head = row()
            .flex_shrink_0()
            .h(px(metrics.height + 8.))
            .px(px(14.))
            .font(font)
            .text_size(px(metrics.font))
            .text_color(rgb(colors.dim))
            .child(
                div()
                    .w(px(metrics.font * LETTER * 20.))
                    .truncate()
                    .child(state.title.clone()),
            )
            .children((0..WIDTH).map(|at| {
                let gap = if at == WIDTH / 2 { cell / 3. } else { 0. };
                div()
                    .w(px(cell))
                    .ml(px(gap))
                    .text_center()
                    .child(format!("{at:02x}"))
            }));
        let body = if count == 0 {
            let text = match &state.message {
                Some(message) => format!("This memory cannot be read. {message}"),
                None => "This memory cannot be read.".into(),
            };
            col().flex_1().child(note(text))
        } else {
            col().flex_1().min_h_0().child(
                uniform_list(
                    "memory",
                    count,
                    cx.processor(|app, range: Range<usize>, _, cx| app.memory_rows(range, cx)),
                )
                .track_scroll(&page.scroll)
                .with_decoration(self.bars(&page.scroll))
                .flex_1()
                .min_h_0(),
            )
        };
        let selected = state.selected();
        let from = state.bytes.get(selected.start..).unwrap_or_default();
        let numbers = memory::numbers(from).into_iter().map(|(name, value)| {
            row()
                .gap(px(5.))
                .child(div().text_color(rgb(colors.dim)).child(name))
                .child(value)
        });
        let place = match (from.is_empty(), selected.len()) {
            (true, _) => String::new(),
            (_, 0 | 1) => format!("{:#x}", state.place(selected.start)),
            (_, len) => format!("{:#x} · {len} bytes", state.place(selected.start)),
        };
        let foot = row()
            .flex_wrap()
            .flex_shrink_0()
            .gap_x(px(16.))
            .gap_y(px(2.))
            .px(px(14.))
            .py(px(6.))
            .border_t_1()
            .border_color(rgb(colors.border))
            .text_size(px(12.))
            .child(place)
            .children(numbers)
            .child(spacer())
            .child(
                super::super::running::link("memory-address", "Go to Address…", cx).on_click(
                    cx.listener(|app, _, w, cx| app.memory_action(&MemoryAction::GoTo, w, cx)),
                ),
            );
        view.child(head)
            .child(body)
            .child(foot)
            .key_context("Memory")
    }

    fn memory_rows(&mut self, range: Range<usize>, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let count = self.debug.memory.bytes.len().div_ceil(WIDTH);
        let rows = range.clone().map(|row| self.memory_row(row, cx)).collect();
        // One row is drawn first to learn its height.
        if range.len() > 1 || count == 1 {
            self.saw_memory(&range, count);
        }
        rows
    }

    fn memory_row(&self, line: usize, cx: &mut Context<Self>) -> AnyElement {
        let colors = theme::palette(cx);
        let state = &self.debug.memory;
        let metrics = self.metrics(None, "");
        let letter_width = metrics.font * LETTER;
        let first = line * WIDTH;
        let selected = state.selected();
        let byte = |at: usize, in_text: bool, cx: &mut Context<Self>| {
            let Some(byte) = state.bytes.get(at).copied() else {
                let width = if in_text { 1. } else { 3. };
                return div().w(px(letter_width * width)).into_any_element();
            };
            let is_head = at == state.head();
            let text = match (in_text, state.digit()) {
                (true, _) => letter(byte).to_string(),
                (false, Some(digit)) if is_head => format!("{digit:x}_"),
                (false, _) => byte.map_or("??".into(), |byte| format!("{byte:02x}")),
            };
            let is_dim = byte.is_none() || in_text && letter(byte) == '.' && byte != Some(b'.');
            div()
                .id((
                    if in_text {
                        "memory-letter"
                    } else {
                        "memory-byte"
                    },
                    at,
                ))
                .named(
                    Role::Cell,
                    match in_text {
                        true => letter_words(byte),
                        false => byte_words(byte),
                    },
                )
                .w(px(letter_width * if in_text { 1. } else { 3. }))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .when(is_dim, |s| s.text_color(rgb(colors.dim)))
                .when(selected.contains(&at), |s| s.bg(rgb(colors.selected)))
                .when(is_head && in_text == state.in_text, |s| s.outlined(colors))
                .child(text)
                .on_click(cx.listener(move |app, event: &ClickEvent, w, cx| {
                    app.select_byte(at, in_text, event.modifiers().shift, w, cx);
                }))
                .into_any_element()
        };
        let mut row = row()
            .id(("memory-row", line))
            .named(Role::Row, format!("{:#010x}", state.place(first)))
            .h(px(metrics.height))
            .w_full()
            .px(px(14.))
            .whitespace_nowrap()
            .font(self.settings.editor_font(None, "", cx))
            .text_size(px(metrics.font))
            .child(
                div()
                    .w(px(letter_width * 20.))
                    .text_color(rgb(colors.dim))
                    .child(format!("{:#010x}", state.place(first))),
            );
        for at in first..first + WIDTH {
            if at == first + WIDTH / 2 {
                row = row.child(div().w(px(letter_width)));
            }
            row = row.child(byte(at, false, cx));
        }
        row = row.child(div().w(px(letter_width * 2.)));
        for at in first..first + WIDTH {
            row = row.child(byte(at, true, cx));
        }
        row.on_mouse_down(
            MouseButton::Right,
            cx.listener(|app, event: &MouseDownEvent, w, cx| {
                app.memory_menu(event.position, w, cx);
            }),
        )
        .into_any_element()
    }
}
