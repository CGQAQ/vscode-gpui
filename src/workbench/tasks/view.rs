use super::*;
use gpui::{
    ClipboardItem, Div, ListHorizontalSizingBehavior, Stateful, div, px, rgb, uniform_list,
};

fn button(
    colors: crate::theme::Palette,
    id: &'static str,
    label: &'static str,
    primary: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(10.))
        .py(px(4.))
        .rounded(px(3.))
        .text_size(px(12.))
        .flex_shrink_0()
        .cursor_pointer()
        .bg(rgb(if primary {
            colors.button
        } else {
            colors.selected
        }))
        .text_color(rgb(if primary {
            colors.button_text
        } else {
            colors.text
        }))
        .hover(move |s| {
            s.bg(rgb(if primary {
                colors.button_hover
            } else {
                colors.hover
            }))
        })
        .child(label)
}

impl Workbench {
    pub(in crate::workbench) fn tasks_view(&self, cx: &mut Context<Self>) -> Div {
        let colors = crate::theme::palette(cx);
        let tasks = &self.tasks;
        let panel = div()
            .flex()
            .flex_col()
            .size_full()
            .px(px(18.))
            .pb(px(8.))
            .gap(px(8.))
            .text_size(px(13.));
        let heading = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .flex_shrink_0()
            .h(px(30.));
        if let Phase::Review(id, review) = &tasks.phase {
            let id = *id;
            let (title, accept, note) = if review.input_command {
                (
                    "Review input command".to_owned(),
                    "Run Command",
                    "This command runs immediately and can change your workspace. Its result supplies a configuration value.",
                )
            } else if review.total > 1 {
                (
                    format!("Review {} of {}", review.step, review.total),
                    if review.more {
                        "Approve & Continue"
                    } else {
                        "Run All"
                    },
                    "No task starts until you approve every step. Cancel skips the entire group.",
                )
            } else {
                (
                    "Review task".to_owned(),
                    "Run",
                    "Run only if you trust this task and its workspace.",
                )
            };
            // Debug quoting makes control characters and argument boundaries visible.
            let command = review
                .command
                .iter()
                .map(|s| format!("{s:?}"))
                .collect::<Vec<_>>()
                .join("  ");
            let command = if review.input_command {
                let id = review.command.first().map_or("", String::as_str);
                let argument = review.command.get(1).map_or("(none)", String::as_str);
                format!("Command  {id:?}\nArgument  {argument}")
            } else if let Some(definition) = &review.definition {
                format!("Extension pseudoterminal  {definition}")
            } else {
                command
            };
            let details = div()
                .id("task-review")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .text_color(rgb(colors.text))
                .line_height(px(20.))
                .child(div().child(format!("Source    {:?}", review.source)))
                .child(div().child(format!(
                    "{}    {:?}",
                    if review.input_command {
                        "Workspace"
                    } else {
                        "Directory"
                    },
                    review.cwd
                )))
                .when(!review.environment.is_empty(), |s| {
                    s.child(div().child(format!("Environment keys    {:?}", review.environment)))
                })
                .child(
                    div()
                        .mt(px(5.))
                        .p(px(8.))
                        .rounded(px(3.))
                        .bg(rgb(colors.editor))
                        .font_family("Menlo")
                        .text_size(px(12.))
                        .child(command),
                );
            return panel
                .child(
                    heading
                        .child(div().text_color(rgb(colors.modified)).child(title))
                        .child(div().flex_1().truncate().child(review.name.clone()))
                        .child(button(colors, "task-decline", "Cancel", false).on_click(
                            cx.listener(move |this, _, _, cx| this.answer_task(id, false, cx)),
                        ))
                        .child(button(colors, "task-approve", accept, true).on_click(
                            cx.listener(move |this, _, _, cx| this.answer_task(id, true, cx)),
                        )),
                )
                .child(div().text_size(px(12.)).child(note))
                .child(details);
        }
        let (status, color) = match &tasks.phase {
            Phase::Failed(message) => (message.to_string(), 0xf48771),
            Phase::Resolving(_) => ("Waiting for command…".into(), colors.link),
            Phase::Starting => ("Starting…".into(), colors.link),
            Phase::Running => ("Running".into(), colors.link),
            Phase::Restarting => ("Restarting…".into(), colors.link),
            Phase::Stopping => ("Stopping…".into(), colors.link),
            Phase::Cancelled => ("Cancelled".into(), colors.dim),
            Phase::Exited(Some(code)) => (
                format!("Exited with code {code}"),
                if *code == 0 { colors.added } else { 0xf48771 },
            ),
            Phase::Exited(None) => ("Stopped".into(), colors.dim),
            _ => (String::new(), colors.dim),
        };
        let heading = heading
            .child(div().truncate().child(if tasks.name.is_empty() {
                "No task selected".to_string()
            } else {
                tasks.name.clone()
            }))
            .child(div().text_color(rgb(color)).child(status))
            .child(div().flex_1())
            .when(!tasks.lines.is_empty(), |s| {
                s.child(
                    button(colors, "task-copy", "Copy Output", false).on_click(cx.listener(
                        |this, _, _, cx| {
                            let text = this
                                .tasks
                                .lines
                                .iter()
                                .map(String::as_str)
                                .collect::<Vec<_>>()
                                .join("\n");
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                        },
                    )),
                )
            })
            .when(
                tasks.repeatable
                    && matches!(
                        tasks.phase,
                        Phase::Running | Phase::Exited(_) | Phase::Cancelled | Phase::Failed(_)
                    ),
                |s| {
                    let (label, command) = if tasks.busy() {
                        ("Restart", "restartTask")
                    } else {
                        ("Rerun", "rerunTask")
                    };
                    s.child(button(colors, "task-repeat", label, false).on_click(
                        cx.listener(move |this, _, w, cx| this.task_command(command, w, cx)),
                    ))
                },
            )
            .when_else(
                tasks.busy(),
                |s| {
                    s.child(
                        button(
                            colors,
                            "task-stop",
                            if matches!(tasks.phase, Phase::Resolving(_)) {
                                "Stop Waiting"
                            } else {
                                "Stop"
                            },
                            false,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.task_command("stopTask", window, cx)
                        })),
                    )
                },
                |s| {
                    s.child(button(colors, "task-pick", "Run Task…", true).on_click(
                        cx.listener(|this, _, window, cx| this.task_command("runTask", window, cx)),
                    ))
                },
            );
        let mut panel = panel.child(heading);
        if tasks.lines.is_empty() {
            if tasks.name.is_empty() {
                panel = panel.child(
                    div()
                        .text_color(rgb(colors.dim))
                        .child("Choose a task from .vscode/tasks.json or a loaded extension."),
                );
            }
            return panel;
        }
        panel.child(
            uniform_list(
                "task-output",
                tasks.lines.len(),
                cx.processor(|this, range: std::ops::Range<usize>, _, _| {
                    range
                        .map(|ix| {
                            div()
                                .h(px(18.))
                                .whitespace_nowrap()
                                .child(this.tasks.lines[ix].clone())
                        })
                        .collect()
                }),
            )
            .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
            .track_scroll(&tasks.scroll)
            .font_family("Menlo")
            .text_size(px(12.))
            .line_height(px(18.))
            .flex_1()
            .min_h_0(),
        )
    }
}
