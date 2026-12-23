use super::*;
use menus::ScmTarget;
use parts::{Items, run};

impl Workbench {
    pub(in crate::workbench::view) fn scm_status_bar(
        &self,
        mut bar: Div,
        items: &Items,
        cx: &mut Context<Self>,
    ) -> Div {
        let Some(handle) = self.scm.active else {
            return bar;
        };
        let model = &self.scm.entries[&handle].model;
        let version = model.status_version;
        let colors = self.status_palette(cx);
        for (index, item) in model.status.iter().enumerate() {
            let press = run(move |app, _, cx| app.scm_status_command(handle, index, version, cx));
            let tip = item.tooltip.clone().unwrap_or_else(|| model.label.clone());
            let label = row()
                .max_w(px(200.))
                .gap(px(4.))
                .when_some(item.icon.and_then(icons::codicon), |s, glyph| {
                    s.child(icon(
                        self.product_icons
                            .get(item.icon_id.as_deref().unwrap_or_default(), &glyph),
                        14.,
                        colors.status_text,
                    ))
                })
                .child(div().truncate().child(item.text.clone()));
            bar = bar.child(
                items
                    .add(format!("scm-status-{index}"), label, press, cx)
                    .hover(|s| s.bg(rgb(colors.hover)))
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx)),
            );
        }
        bar
    }

    pub(super) fn provider_picker(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let badge = self.settings.get("scm.providerCountBadge", "");
        let least = match badge.as_str() {
            Some("visible") => 0,
            Some("auto") => 1,
            _ => u64::MAX,
        };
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
                            true,
                            cx,
                        )
                    })
                    .when(count >= least, |s| s.child(count_badge(count, colors)))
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
                .child(self.message_box(&entry.input, !enabled, cx));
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
            if let Some(title) = model.accept.as_ref().filter(|_| self.shows_commit_button()) {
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

        body.child(self.change_list(cx))
    }
}
