//! What a list or a text field of an extension shows around its rows: title,
//! buttons, the prompt or a message, and a line while it is busy.
use super::*;
use crate::{
    host::{ButtonPlace, PickButton},
    workbench::quick_input,
};
use gpui::App;
use item_look::with_keys;

/// An extension can leave the text of a button out. Its icon has a name.
fn button_words(button: &PickButton) -> String {
    match &button.look {
        Some(host::TreeIcon::Glyph { id, .. }) => id.replace('-', " "),
        _ => format!("Button {}", button.handle + 1),
    }
}

impl Workbench {
    fn quick_button(
        &self,
        button: &PickButton,
        item: Option<usize>,
        live: host::LiveInput,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let handle = button.handle;
        let id = SharedString::from(format!("quick-{item:?}-{handle}"));
        let look = (button.look.as_ref())
            .and_then(|look| self.item_picture(look, false, colors.icon, colors.picker, cx));
        tool_button(id, button.tooltip.clone(), cx)
            .children(look)
            .when(button.tooltip.trim().is_empty(), |s| {
                s.named(Role::Button, button_words(button))
            })
            .when(button.checked == Some(true), |s| s.toggled(cx))
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                if app.live_input() != Some(live) {
                    return;
                }
                let mut message = json!({"type":"quickInput","session":live.session,
                    "revision":live.revision,"action":"button","handle":handle});
                if let Some(id) = item {
                    message["item"] = json!(id);
                }
                app.send(message);
            }))
    }

    /// The buttons of a row.
    pub(super) fn quick_row_buttons(
        &self,
        item: &host::PickItem,
        live: host::LiveInput,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let buttons = item.buttons.iter();
        let buttons = buttons.map(|button| self.quick_button(button, Some(item.handle), live, cx));
        (!item.buttons.is_empty()).then(|| {
            row()
                .flex_shrink_0()
                .gap(px(2.))
                // They would hide the texts of all rows otherwise.
                .when(!active, |s| {
                    s.invisible().group_hover("choice", |s| s.visible())
                })
                .children(buttons)
        })
    }

    pub(super) fn quick_header(
        &self,
        title: Option<&String>,
        input: &quick_input::State,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let colors = theme::palette(cx);
        let options = &input.options;
        // Lists that stay open show a line instead.
        let busy = options.busy && options.live.is_none();
        let titled = |button: &&PickButton| button.place == ButtonPlace::Title;
        let buttons = options.buttons.iter().filter(titled).collect::<Vec<_>>();
        if title.is_none() && !busy && buttons.is_empty() {
            return None;
        }
        let back = theme::line(cx, "quickInputTitle.background");
        let live = options.live;
        let show = |button: &PickButton, cx: &mut Context<Self>| {
            live.map(|live| self.quick_button(button, None, live, cx))
        };
        let (left, right): (Vec<_>, Vec<_>) =
            buttons.into_iter().partition(|button| button.handle == -1);
        let left: Vec<_> = left.iter().filter_map(|b| show(b, cx)).collect();
        let right: Vec<_> = right.iter().filter_map(|b| show(b, cx)).collect();
        let names = options.rename_session.map(|session| {
            let title = if busy { say("Stop") } else { "Suggest Names" };
            button_base("rename-suggestions", title, cx)
                .tooltip(move |w, cx| {
                    Tooltip::new(if busy {
                        "Stop generating names"
                    } else {
                        "Request new names (Ctrl+Space)"
                    })
                    .build(w, cx)
                })
                .tooltip_show_delay(tip_delay::delay())
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.request_rename_suggestions(session, busy, cx);
                    w.focus(&app.query.focus_handle(cx), cx);
                }))
        });
        let working = busy.then(|| {
            div()
                .text_size(px(11.))
                .text_color(rgb(colors.dim))
                .child(say("Working…"))
        });
        let title = div()
            .flex_1()
            .min_w_0()
            .child(title.cloned().unwrap_or_default());
        Some(
            row()
                .mb(px(6.))
                .gap(px(4.))
                .bg(back)
                .children(left)
                .child(title)
                .children(names)
                .children(working)
                .children(right),
        )
    }

    /// The buttons in the field with the text, or behind it.
    pub(super) fn quick_field_buttons(
        &self,
        picker: &Picker,
        place: ButtonPlace,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let Some(options) = picker.input().map(|input| &input.options) else {
            return vec![];
        };
        let Some(live) = options.live else {
            return vec![];
        };
        let buttons = options.buttons.iter().filter(|b| b.place == place);
        buttons
            .map(|button| self.quick_button(button, None, live, cx))
            .collect()
    }

    /// Moves below the field while the extension looks for something.
    pub(super) fn quick_progress(&self, picker: &Picker, cx: &App) -> Option<Div> {
        let slow = match picker {
            Picker::Path(dialog) => dialog.is_slow(),
            picker => picker.input().is_some_and(|input| input.is_slow()),
        };
        let line = div().relative().h(px(2.)).mt(px(2.)).overflow_hidden();
        slow.then(|| line.child(notice_view::progress_bar(u64::MAX, None, cx)))
    }

    /// The prompt, or the message in its place.
    pub(super) fn quick_note(&self, picker: &Picker, cx: &mut Context<Self>) -> Option<Div> {
        let Picker::Extension { input, items, .. } = picker else {
            return None;
        };
        let options = &input.options;
        let level = input.validation.as_ref().map(|found| match found.severity {
            3 => "error",
            2 => "warn",
            1 => "info",
            _ => "",
        });
        if options.live.is_none() {
            let prompt = options.prompt.clone();
            let prompt =
                prompt.map(|prompt| div().pt(px(5.)).text_size(px(12.)).child(prompt.clone()));
            let message = (input.validation.as_ref().zip(level))
                .map(|(found, level)| remark(level, found.message.clone(), cx));
            return Some(col().children(prompt).children(message));
        }
        let line = match level {
            None if items.is_none() => &with_keys(options.note.as_ref()),
            _ => options.note.as_ref()?,
        };
        let parts = line.nodes.iter().flat_map(|node| &node.parts);
        let glyphs = status::glyphs(parts);
        let text = self.empty_view_text("quick-input", 0, line, true, &glyphs, cx);
        let text = text.min_w_0().text_size(px(12.));
        Some(match level.filter(|level| !level.is_empty()) {
            Some(level) => remark_with(level, text, cx),
            None => div().pt(px(5.)).child(text),
        })
    }
}
