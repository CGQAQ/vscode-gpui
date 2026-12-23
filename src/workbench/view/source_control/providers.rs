use super::*;
use menus::ScmTarget;

impl Workbench {
    pub(in crate::workbench::view) fn scm_status_bar(
        &self,
        mut bar: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(handle) = self.scm.active else {
            return bar;
        };
        let model = &self.scm.entries[&handle].model;
        let version = model.status_version;
        let colors = self.status_palette(cx);
        for (index, item) in model.status.iter().enumerate() {
            let tip = item.tooltip.clone().unwrap_or_else(|| model.label.clone());
            bar = bar.child(
                row()
                    .id(("scm-status", index))
                    .max_w(px(200.))
                    .gap(px(4.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(colors.hover)))
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .when_some(item.icon.and_then(icons::codicon), |s, glyph| {
                        s.child(icon(
                            self.product_icons
                                .get(item.icon_id.as_deref().unwrap_or_default(), &glyph),
                            14.,
                            colors.status_text,
                        ))
                    })
                    .child(div().truncate().child(item.text.clone()))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.scm_status_command(handle, index, version, cx)
                    })),
            );
        }
        bar
    }

    pub(super) fn provider_picker(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let git = (
            None,
            "Git",
            Some(self.git_root()),
            self.git.changes.len() as u64,
        );
        let providers = self.scm.entries.iter().map(|(&id, entry)| {
            let model = &entry.model;
            (
                Some(id),
                model.label.as_str(),
                model.root.as_deref(),
                model.count,
            )
        });
        let mut list = col()
            .id("scm-provider-picker")
            .max_h(px(110.))
            .overflow_y_scroll();
        for (ix, (handle, title, root, count)) in std::iter::once(git).chain(providers).enumerate()
        {
            let tip = root.map_or_else(
                || title.to_owned(),
                |path| format!("{title} — {}", path.display()),
            );
            list = list.child(
                list_row(ix, self.scm.active == handle, colors)
                    .flex_shrink_0()
                    .pl(px(12.))
                    .text_size(px(12.))
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .child(icon(icons::SOURCE_CONTROL, 14., colors.sidebar_text))
                    .child(div().min_w_0().truncate().child(title.to_owned()))
                    .when_some(root, |s, root| {
                        s.child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_color(rgb(colors.dim))
                                .child(name(root)),
                        )
                    })
                    .child(spacer())
                    .when_some(handle, |s, handle| {
                        self.scm_row_actions(
                            s,
                            ScmTarget {
                                handle,
                                group: None,
                                resource: None,
                                menu: 0,
                            },
                            cx,
                        )
                    })
                    .when(count > 0, |s| s.child(count_badge(count, colors)))
                    .on_click(cx.listener(move |app, _, _, cx| app.select_provider(handle, cx))),
            );
        }
        col()
            .flex_shrink_0()
            .mb(px(6.))
            .pb(px(5.))
            .border_b_1()
            .border_color(rgb(colors.border))
            .child(list)
    }

    pub(super) fn provider_view(&self, handle: usize, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let entry = &self.scm.entries[&handle];
        let model = &entry.model;
        let mut body = col().flex_1().min_h_0();
        if model.has_history_provider || model.has_artifact_provider {
            let mut controls = row().flex_shrink_0().px(px(12.)).gap(px(6.)).mb(px(6.));
            for (visible, op, id, title) in [
                (
                    model.has_history_provider,
                    "history",
                    "scm-history",
                    "History",
                ),
                (
                    model.has_artifact_provider,
                    "artifacts",
                    "scm-artifacts",
                    "Artifacts",
                ),
            ] {
                if visible {
                    controls = controls.child(
                        button_base(id, title, cx)
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.browse_scm_provider(handle, op, cx)
                            })),
                    );
                }
            }
            body = body.child(controls);
        }
        if model.input.visible {
            let enabled = model.input.enabled;
            let mut controls = col()
                .flex_shrink_0()
                .px(px(12.))
                .gap(px(6.))
                .mb(px(6.))
                .child(
                    div()
                        .h(px(48.))
                        .when(model.accept.is_some() && enabled, |s| {
                            s.capture_key_down(cx.listener(move |app, e: &KeyDownEvent, w, cx| {
                                if e.keystroke.key == "enter"
                                    && e.keystroke.modifiers == gpui::Modifiers::secondary_key(cx)
                                    && app
                                        .scm
                                        .entries
                                        .get(&handle)
                                        .is_some_and(|e| !e.input.read(cx).is_composing())
                                {
                                    w.prevent_default();
                                    cx.stop_propagation();
                                    app.scm_input(handle, true, cx);
                                }
                            }))
                        })
                        .child(
                            self.commit_text(Textarea::new(&entry.input), cx)
                                .h(px(48.))
                                .readonly(!enabled),
                        ),
                );
            if let Some(validation) = &model.input.validation {
                let level = match validation.severity {
                    3 => "error",
                    2 => "warn",
                    _ => "info",
                };
                controls = controls.child(
                    row().gap(px(6.)).child(severity(level)).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .child(validation.message.clone()),
                    ),
                );
            }
            if let Some(title) = &model.accept {
                controls =
                    controls.child(
                        row()
                            .id("scm-accept")
                            .h(px(26.))
                            .px(px(6.))
                            .justify_center()
                            .rounded(px(2.))
                            .text_size(px(12.))
                            .bg(rgb(colors.button))
                            .text_color(rgb(colors.button_text))
                            .child(div().truncate().child(title.clone()))
                            .when(!enabled, |s| s.opacity(0.5))
                            .when(enabled, |s| {
                                s.cursor_pointer()
                                    .hover(|s| s.bg(rgb(colors.button_hover)))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.scm_input(handle, true, cx)
                                    }))
                            }),
                    );
            }
            body = body.child(controls);
        }

        // Store one range per group. Row widgets are built only for the visible
        // portion of the list, including for very large changesets.
        let mut count = 0;
        let offsets: Vec<usize> = model
            .groups
            .iter()
            .map(|g| {
                let start = count;
                count += 1;
                if !entry.collapsed.contains(&g.handle) {
                    count += g.resources.len();
                }
                start
            })
            .collect();
        body.child(
            uniform_list(
                ("scm-resources", handle),
                count,
                cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                    let entry = &app.scm.entries[&handle];
                    range
                        .map(|ix| {
                            let index = offsets.partition_point(|&offset| offset <= ix) - 1;
                            let group = &entry.model.groups[index];
                            let id = group.handle;
                            let row = list_row(ix, false, colors).text_size(px(13.));
                            if ix == offsets[index] {
                                let chevron = if entry.collapsed.contains(&id) {
                                    icons::CHEVRON_RIGHT
                                } else {
                                    icons::CHEVRON_DOWN
                                };
                                return row
                                    .pl(px(4.))
                                    .child(icon(chevron, 16., colors.sidebar_text))
                                    .child(label(group.label.to_uppercase()))
                                    .child(spacer())
                                    .map(|s| {
                                        app.scm_row_actions(
                                            s,
                                            ScmTarget {
                                                handle,
                                                group: Some(id),
                                                resource: None,
                                                menu: group.menu,
                                            },
                                            cx,
                                        )
                                    })
                                    .child(count_badge(group.resources.len() as u64, colors))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        if let Some(e) = app.scm.entries.get_mut(&handle) {
                                            if !e.collapsed.remove(&id) {
                                                e.collapsed.insert(id);
                                            }
                                            cx.notify();
                                        }
                                    }));
                            }
                            let resource = &group.resources[ix - offsets[index] - 1];
                            let item = resource.handle;
                            let path = &resource.path;
                            let tip = resource.tooltip.clone();
                            row.pl(px(21.))
                                .when(resource.faded, |s| s.opacity(0.65))
                                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                                .child(app.file_icons.file(path, document::language(path), cx))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .when(resource.strike, |s| s.line_through())
                                        .child(resource.name.clone()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(11.))
                                        .text_color(rgb(colors.dim))
                                        .child(resource.folder.clone()),
                                )
                                .map(|s| {
                                    app.scm_row_actions(
                                        s,
                                        ScmTarget {
                                            handle,
                                            group: Some(id),
                                            resource: Some(item),
                                            menu: resource.menu,
                                        },
                                        cx,
                                    )
                                })
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.scm_resource(handle, id, item, cx)
                                }))
                        })
                        .collect()
                }),
            )
            .flex_1()
            .min_h_0(),
        )
    }
}
