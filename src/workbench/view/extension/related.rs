//! The extensions that one needs, or that come with it.
use super::*;
use crate::workbench::gallery::needs::nested;

impl Workbench {
    pub(super) fn related_extensions(
        &self,
        ids: &[String],
        pack: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let list = div()
            .id("related-extensions")
            .size_full()
            .overflow_y_scroll();
        // Only extensions on this computer tell what they need themselves.
        let all = nested(ids, |id| {
            let info = self.local_info(id);
            info.map_or(&[], |own| if pack { &own.pack } else { &own.dependencies })
        });
        let rows = all.into_iter().enumerate().map(|(index, (depth, id))| {
            let info = self.local_info(&id);
            let local = info.is_some() || self.is_installed(&id);
            let available = local || !self.disable_extensions;
            let label = if self.disabled_reason(&id).is_some() {
                say("Disabled")
            } else if self.is_anywhere(&id) {
                say("Installed")
            } else if self.is_builtin(&id) {
                say("Built-in")
            } else if local {
                "Loaded for Session"
            } else if available {
                "Search Open VSX"
            } else {
                "Not Installed"
            };
            let listing = self.listing(&id);
            let name = info.map(|own| own.name.clone());
            let name = name.or_else(|| listing.map(|own| own.display_name.clone()));
            let about = info.map(|own| own.description.clone());
            let about = about.or_else(|| listing.map(|own| own.description.clone()));
            let dim = || div().text_size(px(12.)).text_color(rgb(colors.dim));
            let logo = match self.gallery.icons.get(&id) {
                Some(image) => gpui::img(image)
                    .size(px(28.))
                    .flex_shrink_0()
                    .into_any_element(),
                None => icon(icons::EXTENSIONS, 26., colors.dim).into_any_element(),
            };
            let title = row()
                .gap(px(8.))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(name.clone().unwrap_or_else(|| id.clone())),
                )
                .when(name.is_some(), |s| {
                    s.child(dim().truncate().child(id.clone()))
                });
            let shown = name.as_deref().unwrap_or(&id);
            let spoken = roles::words([shown, about.as_deref().unwrap_or_default(), label]);
            let button = row();
            #[cfg(feature = "smoke")]
            let button = measure_button(button, id.clone(), cx);
            button
                .id(index)
                .role(if available {
                    Role::Link
                } else {
                    Role::Paragraph
                })
                .says(spoken)
                .py(px(6.))
                .pl(px(24. * depth as f32))
                .gap(px(12.))
                .border_b_1()
                .border_color(rgb(colors.border))
                .child(
                    row().flex_1().min_w_0().gap(px(12.)).child(logo).child(
                        col().flex_1().min_w_0().child(title).children(
                            about
                                .filter(|text| !text.is_empty())
                                .map(|text| dim().truncate().child(text)),
                        ),
                    ),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(12.))
                        .text_color(rgb(if available { colors.link } else { colors.dim }))
                        .child(label),
                )
                .when(available, |s| {
                    s.cursor_pointer()
                        .hover(|s| s.hovered(colors))
                        .on_click(cx.listener(move |app, _, window, cx| {
                            if local {
                                app.preview_local(&id, window, cx);
                            } else {
                                app.lookup_extension(&id, window, cx);
                            }
                        }))
                })
        });
        list.children(rows.collect::<Vec<_>>())
    }
}
