use super::*;
use parts::{Items, run};

impl Workbench {
    pub(in crate::workbench::view) fn scm_status_bar(
        &self,
        mut bar: Stateful<Div>,
        items: &Items,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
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
                    .says(item.text.clone())
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay()),
            );
        }
        bar
    }

    pub(super) fn provider_view(&self, handle: usize, cx: &mut Context<Self>) -> Div {
        let controls = self.provider_controls(handle, cx);
        let view = col().flex_1().min_h_0().children(controls);
        view.child(self.change_list(cx))
    }

    /// The field for a message, and the buttons of a provider.
    pub(super) fn provider_controls(&self, handle: usize, cx: &mut Context<Self>) -> Option<Div> {
        let colors = theme::palette(cx);
        let entry = self.scm.entries.get(&handle)?;
        let model = &entry.model;
        let mut body = col().flex_shrink_0();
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
                            }))
                            .map(|s| self.message_part(s, cx)),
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
                .child(self.message_box(&entry.input, Some(handle), !enabled, cx));
            if let Some(validation) = &model.input.validation {
                let level = match validation.severity {
                    3 => "error",
                    2 => "warn",
                    _ => "info",
                };
                controls = controls.child(
                    row().gap(px(6.)).child(severity(level, cx)).child(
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
                            .named(Role::Button, title.clone())
                            .h(px(26.))
                            .px(px(6.))
                            .justify_center()
                            .rounded(px(2.))
                            .text_size(px(12.))
                            .filled(colors)
                            .child(div().truncate().child(title.clone()))
                            .when(!enabled, |s| s.opacity(0.5))
                            .when(enabled, |s| {
                                s.cursor_pointer()
                                    .hover(|s| s.bg(rgb(colors.button_hover)))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.scm_input(handle, true, cx)
                                    }))
                                    .map(|s| self.message_part(s, cx))
                            }),
                    );
            }
            body = body.child(controls);
        }

        Some(body)
    }
}
