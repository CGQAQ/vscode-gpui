use super::*;
use crate::theme;
use gpui::{Div, div, prelude::*, px, rgb};

impl MergeEditor {
    pub(in crate::workbench) fn render(
        &self,
        doc: &Document,
        hide_numbers: bool,
        cx: &mut Context<Workbench>,
    ) -> Div {
        let colors = theme::palette(cx);
        let key = doc.editor.entity_id().as_u64();
        let version = doc.version;
        let cursor = doc.editor.read(cx).selected_range().start;
        let bar = || {
            div()
                .flex()
                .flex_row()
                .items_center()
                .h(px(29.))
                .flex_shrink_0()
                .gap(px(5.))
                .px(px(8.))
                .overflow_hidden()
                .text_size(px(12.))
                .text_color(rgb(colors.dim))
                .border_b_1()
                .border_color(rgb(colors.border))
        };
        let button =
            |id: &'static str, title: &'static str, active: bool, cx: &mut Context<Workbench>| {
                div()
                    .id((id, key as usize))
                    .px(px(6.))
                    .py(px(2.))
                    .flex_shrink_0()
                    .rounded(px(3.))
                    .cursor_pointer()
                    .text_color(rgb(colors.text))
                    .when(active, |d| {
                        d.bg(rgb(colors.button)).text_color(rgb(colors.button_text))
                    })
                    .hover(move |s| {
                        if active {
                            s.bg(rgb(colors.button_hover))
                        } else {
                            s.bg(rgb(colors.hover))
                        }
                    })
                    .child(title)
                    .on_click(cx.listener(move |app, _, w, cx| {
                        if app
                            .tabs
                            .get(app.active)
                            .and_then(Tab::doc)
                            .is_some_and(|d| {
                                d.editor.entity_id().as_u64() == key && d.version == version
                            })
                        {
                            app.merge_command(id, w, cx);
                        }
                    }))
            };
        let mut controls = bar().child(button(INPUTS, "Current ↔ Incoming", self.pane == 0, cx));
        if self.panes.len() == 3 {
            controls = controls
                .child(button(BASE_CURRENT, "Base ↔ Current", self.pane == 1, cx))
                .child(button(BASE_INCOMING, "Base ↔ Incoming", self.pane == 2, cx));
        } else {
            controls = controls.child("No common base");
        }
        let mut inputs = div().flex_1().min_w_0().truncate();
        if let Review::Local(local) = self.review.as_ref() {
            let [current, incoming, base] = local.inputs();
            let (left, right) = match self.pane {
                1 => (base, current),
                2 => (base, incoming),
                _ => (current, incoming),
            };
            inputs = inputs.child(format!(
                "{} ↔ {}",
                name(left).escape_debug(),
                name(right).escape_debug()
            ));
        }
        controls = controls
            .child(inputs)
            .child(button(ABORT, "Abort…", false, cx));
        let options = self.review.git().and_then(|git| {
            if let Some(side) = git.deleted() {
                let keep = if git.stamp().is_some() {
                    "Keep Result"
                } else {
                    "Create File"
                };
                Some(
                    bar()
                        .child(match side {
                            Side::Current => "Deleted in Current",
                            Side::Incoming => "Deleted in Incoming",
                        })
                        .child(button(
                            KEEP,
                            keep,
                            self.choice.is_some() && !self.deleting(),
                            cx,
                        ))
                        .child(button(DELETE, "Delete File", self.deleting(), cx)),
                )
            } else if git.needs_choice() {
                let executable = git.side(Side::Current) == Resolution::Keep { executable: true };
                Some(
                    bar()
                        .child("File Mode")
                        .child(button(
                            CURRENT_MODE,
                            if executable {
                                "Current · Executable"
                            } else {
                                "Current · Regular"
                            },
                            self.choice == Some(Side::Current),
                            cx,
                        ))
                        .child(button(
                            INCOMING_MODE,
                            if executable {
                                "Incoming · Regular"
                            } else {
                                "Incoming · Executable"
                            },
                            self.choice == Some(Side::Incoming),
                            cx,
                        )),
                )
            } else {
                None
            }
        });
        let mut result = bar().child("Result");
        match &self.conflicts {
            _ if self.deleting() => {
                result = result
                    .child("File will be deleted")
                    .child(div().flex_1())
                    .child(button(ACCEPT, "Confirm Deletion…", true, cx))
            }
            Ok(v) if v.is_empty() && !self.ready() => {
                result = result.child(
                    if self.review.git().is_some_and(|git| git.deleted().is_some()) {
                        "Choose whether to keep this file"
                    } else {
                        "Choose a file mode"
                    },
                )
            }
            Err(_) => result = result.child("Incomplete markers · Edit the result manually"),
            Ok(v) if v.is_empty() => {
                result = result
                    .child("No remaining conflicts")
                    .child(div().flex_1())
                    .child(button(ACCEPT, "Complete Merge…", true, cx))
            }
            Ok(v) => {
                result = result
                    .child(format!("{} remaining", v.len()))
                    .child(button(PREVIOUS, "↑", false, cx))
                    .child(button(NEXT, "↓", false, cx));
                if self.at(cursor).is_some() {
                    result = result
                        .child("Accept")
                        .child(button(CURRENT, "Current", false, cx))
                        .child(button(INCOMING, "Incoming", false, cx))
                        .child(button(BOTH, "Both", false, cx));
                } else {
                    result = result.child("Press F7 to select a conflict");
                }
            }
        }
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .when_some(
                self.review
                    .git()
                    .and_then(|git| git.rename.as_ref().map(|r| r.label(git.root()))),
                |s, paths| {
                    s.child(
                        bar()
                            .child("Rename / Delete")
                            .child(div().min_w_0().truncate().child(paths)),
                    )
                },
            )
            .child(controls)
            .child(self.panes[self.pane].render(hide_numbers, cx))
            .children(options)
            .child(result)
    }
}
