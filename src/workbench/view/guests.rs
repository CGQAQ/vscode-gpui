//! Explorer, Source Control, Run and Debug and Testing with the views that
//! extensions add below their own content.
use super::*;
use crate::workbench::explorer::sections::Section;
use view_locations::Builtin;

impl Workbench {
    pub(super) fn with_guests(&self, kind: Builtin, content: Div, cx: &mut Context<Self>) -> Div {
        let layout = &self.view_locations;
        let stack = layout.guests(kind);
        let shown = layout.shown(&stack);
        let targets = self.pane_targets(kind.container(), None, false, cx);
        if shown.is_empty() {
            return content.relative().children(targets);
        }
        let line = rgb(theme::palette(cx).border);
        let own = kind.content().to_owned();
        let heading = kind.heading().is_some();
        let closed = heading && layout.collapsed(&own);
        // With all of its lists closed, Explorer needs no more than its headers.
        let open = !closed && (kind != Builtin::Explorer || self.explorer_open());
        let first = self
            .pane_box(&own, open, None, false, cx)
            .when(open, |s| s.min_h(px(120.)))
            .when(heading, |s| s.child(self.pane_header(&own, !closed, cx)))
            .when(!closed, |s| s.child(content))
            .children(targets);
        let mut above = open.then_some(&own);
        let mut panes = vec![first];
        for view in &shown {
            let open = !layout.collapsed(view);
            let menu = stack.clone();
            let pane = self.pane(view, open, above.filter(|_| open), false, cx);
            panes.push(pane.border_t_1().border_color(line).on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.stack_menu(&menu, None).show(event.position, w, cx);
                }),
            ));
            if open {
                above = Some(view);
            }
        }
        col().flex_1().min_h_0().overflow_hidden().children(panes)
    }

    fn explorer_open(&self) -> bool {
        let below = [Section::Outline, Section::Timeline];
        self.files_open() || below.iter().any(|section| self.section_here(*section))
    }

    /// Which views of a built-in container are shown. None without choices.
    pub(super) fn guests_menu(&self, kind: Builtin) -> Option<NativeMenu> {
        let stack = self.view_locations.guests(kind);
        let some = !stack.views.is_empty() || !self.inner_choices(kind).is_empty();
        some.then(|| self.stack_menu(&stack, None))
    }

    pub(super) fn guests_button(
        &self,
        kind: Builtin,
        bar: &Bar,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if self.guests_menu(kind).is_none() {
            return self.hidden_button(bar, "guests-hidden", cx);
        }
        let glyph = self.product_icons.get("ellipsis", icons::ELLIPSIS);
        let button = tool_button(("guests", kind as usize), "Views and More Actions…", cx)
            .child(icon(glyph, 16., theme::palette(cx).icon))
            .on_click(cx.listener({
                let bar = bar.clone();
                move |app, event: &gpui::ClickEvent, w, cx| {
                    let stack = app.view_locations.guests(kind);
                    let menu = app.stack_menu_after(bar.above(), &stack, None);
                    menu.show(event.position(), w, cx);
                }
            }));
        Some(self.in_header(button, cx))
    }
}
