//! A new name for a terminal, typed where the old one was in the list.
use super::{list::ROW, *};
use crate::workbench::view;
use gpui::{Role, Stateful, Subscription};
use gpui_kit::component::input::Input;
use std::time::Duration;

const ABOUT: &str = "Type terminal name. Press Enter to confirm or Escape to cancel.";
const EMPTY: &str = "Providing no name will reset it to the default value";

pub(super) struct Naming {
    id: Id,
    /// All that get the name.
    ids: Vec<Id>,
    pub input: Entity<InputState>,
    _events: [Subscription; 2],
}

/// Without a name, a terminal is called like its program again.
fn wanted(typed: &str) -> Option<String> {
    Some(typed.trim().to_owned()).filter(|name| !name.is_empty())
}

impl Workbench {
    /// Whether the terminal has a row with room for a field.
    pub(super) fn names_in_rows(&self, id: Id) -> bool {
        self.terminals.layout.contains(id)
            && self.tab_open(Bottom::Terminal)
            && self.lists_terminals()
            && !self.narrow_terminal_list()
    }

    pub(super) fn name_in_row(
        &mut self,
        id: Id,
        ids: Vec<Id>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.end_naming(true, false, w, cx);
        let name = self.terminals.panes[&id].face.label.title.clone();
        let input = cx.new(|cx| InputState::new(w, cx));
        input.update(cx, |input, cx| {
            let end = name.len();
            input.set_value(name, w, cx);
            input.set_selected_range(0..end, cx);
        });
        let focus = input.focus_handle(cx);
        let events = [
            cx.on_blur(&focus, w, Self::leave_name),
            cx.subscribe(&input, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        self.terminals.list.at = Some(id);
        self.terminals.naming = Some(Naming {
            id,
            ids,
            input,
            _events: events,
        });
        w.focus(&focus, cx);
        cx.notify();
    }

    /// The name counts when the keyboard goes elsewhere in the window. It
    /// stays open for a menu, and while another program is in front.
    fn leave_name(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = &self.terminals.naming else {
            return;
        };
        if !w.is_window_active() || naming.input.focus_handle(cx).is_focused(w) {
            return;
        }
        if !view::popup_menu::is_open(w, cx) {
            return self.end_naming(true, false, w, cx);
        }
        cx.spawn_in(w, async move |this, cx| {
            let settled = Duration::from_millis(150);
            cx.background_executor().timer(settled).await;
            let _ = this.update_here(cx, Self::leave_name);
        })
        .detach();
    }

    /// `back` gives the list the keyboard.
    fn end_naming(&mut self, accept: bool, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(naming) = self.terminals.naming.take() else {
            return;
        };
        if accept {
            let name = wanted(&naming.input.read(cx).value());
            for id in naming.ids {
                self.name_terminal(id, name.clone(), w, cx);
            }
        }
        if back {
            w.focus(&self.terminals.list.focus, cx);
        }
        cx.notify();
    }

    pub(super) fn naming_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(naming) = &self.terminals.naming else {
            return false;
        };
        if !naming.input.focus_handle(cx).is_focused(w) {
            return false;
        }
        match event.keystroke.key.as_str() {
            "enter" => self.end_naming(true, true, w, cx),
            "escape" => self.end_naming(false, true, w, cx),
            _ => return false,
        }
        true
    }

    /// The row while its name is typed.
    pub(super) fn naming_row(
        &self,
        id: Id,
        line: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let naming = self.terminals.naming.as_ref()?;
        if naming.id != id {
            return None;
        }
        let colors = theme::palette(cx);
        let nameless = wanted(&naming.input.read(cx).value()).is_none();
        let row = div()
            .id("terminal-name")
            .role(Role::TreeItem)
            .aria_label(self.terminal_words(id, line))
            .relative()
            .h(px(ROW))
            .w_full()
            .flex()
            .items_center()
            .gap(px(5.))
            .pl(px(10.))
            .pr(px(4.))
            // The empty part of the list has clicks of its own.
            .on_click(|_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        let row = row.when(!line.is_empty(), |s| {
            let line = div().text_color(rgb(colors.dim)).child(line);
            s.child(line.flex_shrink_0())
        });
        let field = Input::new(&naming.input)
            .aria_label(say(ABOUT))
            .appearance(false)
            .bordered(false)
            .size_full()
            .px_0();
        let row = row
            .child(self.terminal_icon(id, 15., colors.text, cx))
            .child(
                // The typed name stays where the old one was.
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(ROW - 2.))
                    .ml(px(-4.))
                    .px(px(3.))
                    .overflow_hidden()
                    .field(colors)
                    .border_1()
                    .border_color(rgb(colors.accent))
                    // The click that brings the window back moves the keyboard
                    // without a blur.
                    .on_mouse_down_out(cx.listener(|app, _, w, cx| {
                        if !view::popup_menu::is_open(w, cx) {
                            app.end_naming(true, false, w, cx);
                        }
                    }))
                    .child(field),
            );
        Some(row.when(nameless, |s| {
            let note = view::remark("info", say(EMPTY).to_owned(), cx).max_w(px(300.));
            let layer = gpui::deferred(gpui::anchored().child(note)).with_priority(1);
            s.child(
                div()
                    .absolute()
                    .top(px(ROW - 5.))
                    .left(px(26.))
                    .child(layer),
            )
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::wanted;

    #[test]
    fn a_name_of_spaces_is_none() {
        assert_eq!(wanted(" Web server "), Some("Web server".into()));
        assert_eq!(wanted("  "), None);
        assert_eq!(wanted(""), None);
    }
}
