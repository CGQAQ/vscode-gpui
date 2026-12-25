use super::*;
use crate::workbench::{parts::ByKey, view::roles::Spoken};
use gpui::{
    ClipboardItem, Div, ListHorizontalSizingBehavior, Role, Stateful, div, px, rgb, uniform_list,
};

fn button(
    colors: crate::theme::Palette,
    id: impl Into<gpui::ElementId>,
    label: &'static str,
    primary: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .named(Role::Button, label)
        .px(px(10.))
        .py(px(4.))
        .rounded(px(3.))
        .text_size(px(12.))
        .flex_shrink_0()
        .cursor_pointer()
        .map(|s| match primary {
            true => s.filled(colors),
            false => {
                let s = s.bg(rgb(colors.selected)).text_color(rgb(colors.text));
                s.lined(colors.edge)
            }
        })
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
        // A folder-open proposal is not an execution request. Leave active
        // reviews unobstructed and do not move focus out of the editor.
        let count = self.tasks.folder.count();
        let panel = panel.when(count > 0 && self.tasks.reviewing().is_none(), |panel| {
            panel.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .flex_shrink_0()
                    .child(div().flex_1().truncate().child(format!(
                        "{count} folder-open {} awaiting review",
                        if count == 1 { "task" } else { "tasks" }
                    )))
                    .child(
                        button(colors, "task-folder-review", "Review…", true)
                            .on_click(cx.listener(|app, _, w, cx| app.manage_folder_tasks(w, cx)))
                            .by_key(self, cx),
                    ),
            )
        });
        let Some(tasks) = self.tasks.current() else {
            return panel.child(
                heading
                    .child(
                        div()
                            .flex_1()
                            .text_color(rgb(colors.dim))
                            .child(gpui::text!(
                                "Choose a task from your workspace or a loaded extension."
                            )),
                    )
                    .child(
                        button(colors, "task-pick", "Run Task…", true)
                            .on_click(
                                cx.listener(|this, _, w, cx| this.task_command("runTask", w, cx)),
                            )
                            .by_key(self, cx),
                    ),
            );
        };
        let key = tasks.key;
        if let Phase::Review(id, review) = &tasks.phase {
            let id = *id;
            let (title, accept, note) = if review.debug_terminal {
                (
                    "Review debug terminal".to_owned(),
                    "Run Once",
                    "Runs with your permissions and inherited environment. Review the program, arguments and environment changes.",
                )
            } else if review.input_command {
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
            let command = if review.debug_terminal {
                review
                    .command
                    .iter()
                    .enumerate()
                    .map(|(i, arg)| format!("[{i}]  {arg:?}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            } else if review.input_command {
                let id = review.command.first().map_or("", String::as_str);
                let argument = review.command.get(1).map_or("(none)", String::as_str);
                format!("Command  {id:?}\nArgument  {argument}")
            } else if let Some(definition) = &review.definition {
                format!("Extension pseudoterminal  {definition}")
            } else {
                review
                    .command
                    .iter()
                    .map(|s| format!("{s:?}"))
                    .collect::<Vec<_>>()
                    .join("  ")
            };
            let details = div()
                .id(("task-review", id))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .when(review.debug_terminal, |view| view.overflow_x_scroll())
                .text_color(rgb(colors.text))
                .line_height(px(20.))
                .child(div().child(format!("Source    {:?}", review.source)))
                .when(self.authority().is_some(), |view| {
                    let place = crate::remote::place(self.authority().unwrap_or_default());
                    view.child(div().child(format!("Computer    {place:?}")))
                })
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
                    if review.debug_terminal {
                        s.child(div().child(review.environment.join("\n")))
                    } else {
                        s.child(
                            div().child(format!("Environment keys    {:?}", review.environment)),
                        )
                    }
                })
                .child(
                    div()
                        .mt(px(5.))
                        .p(px(8.))
                        .rounded(px(3.))
                        .bg(rgb(colors.editor))
                        .font_family(fonts::mono(cx))
                        .text_size(px(12.))
                        .child(command),
                );
            let caution = theme::named(cx, "editorWarning.foreground", colors.panel);
            return panel
                .child(
                    heading
                        .child(div().text_color(rgb(caution)).child(title))
                        .child(div().flex_1().truncate().child(review.name.clone()))
                        .child(
                            button(colors, ("task-decline", id), "Cancel", false)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.answer_task(id, false, cx)
                                }))
                                .by_key(self, cx),
                        )
                        .child(
                            button(colors, ("task-approve", id), accept, true)
                                .on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.answer_task(id, true, cx)
                                    }),
                                )
                                .by_key(self, cx),
                        ),
                )
                .child(div().text_size(px(12.)).child(note))
                .child(details);
        }
        let status = tasks.phase.label();
        let failed = theme::named(cx, "errorForeground", colors.panel);
        let color = match &tasks.phase {
            Phase::Failed(_) => failed,
            Phase::Exited(Some(0)) => colors.added,
            Phase::Exited(Some(_)) => failed,
            Phase::Cancelled | Phase::Exited(None) => colors.dim,
            _ => colors.link,
        };
        let heading = heading
            .child(div().truncate().min_w_0().child(tasks.name.clone()))
            .child(div().flex_shrink_0().text_color(rgb(color)).child(status))
            .child(div().flex_1())
            .when(!tasks.lines.is_empty(), |s| {
                s.child(
                    button(colors, ("task-copy", key), "Copy Output", false)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(run) = this.tasks.current().filter(|r| r.key == key) {
                                let text = run
                                    .lines
                                    .iter()
                                    .map(String::as_str)
                                    .collect::<Vec<_>>()
                                    .join("\n");
                                crate::workbench::clipboard::put(
                                    ClipboardItem::new_string(text),
                                    cx,
                                );
                            }
                        }))
                        .by_key(self, cx),
                )
            })
            .when(
                tasks.repeatable && (matches!(tasks.phase, Phase::Running) || !tasks.phase.busy()),
                |s| {
                    let restart = tasks.phase.busy();
                    s.child(
                        button(
                            colors,
                            ("task-repeat", key),
                            if restart { "Restart" } else { "Rerun" },
                            false,
                        )
                        .on_click(cx.listener(move |this, _, w, cx| {
                            if restart {
                                this.choose_task_run(Action::Restart, key, w, cx);
                            } else if let Some(item) = this
                                .tasks
                                .current()
                                .filter(|r| r.key == key && r.repeatable && this.runs_programs())
                            {
                                this.send(json!({"type":"task","op":"rerun","run":item.id}));
                            }
                        }))
                        .by_key(self, cx),
                    )
                },
            )
            .when(tasks.phase.busy(), |s| {
                let label = if matches!(tasks.phase, Phase::Resolving(_)) {
                    "Stop Waiting"
                } else {
                    "Stop"
                };
                s.child(
                    button(colors, ("task-stop", key), label, false)
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.choose_task_run(Action::Stop, key, w, cx)
                        }))
                        .by_key(self, cx),
                )
            })
            .child(
                button(colors, "task-pick", "Run Task…", true)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.task_command("runTask", window, cx)),
                    )
                    .by_key(self, cx),
            );
        let panel = panel.child(heading);
        if tasks.lines.is_empty() {
            return panel;
        }
        panel.child(
            uniform_list(
                ("task-output", key),
                tasks.lines.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _, _| {
                    let Some(run) = this.tasks.current().filter(|r| r.key == key) else {
                        return vec![];
                    };
                    range
                        .map(|ix| {
                            div()
                                .h(px(18.))
                                .whitespace_nowrap()
                                .child(run.lines[ix].clone())
                        })
                        .collect()
                }),
            )
            .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
            .track_scroll(&tasks.scroll)
            .font_family(fonts::mono(cx))
            .text_size(px(12.))
            .line_height(px(18.))
            .flex_1()
            .min_h_0(),
        )
    }
}
