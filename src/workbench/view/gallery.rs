//! Native Extensions sidebar. Searching never fetches publisher-hosted artwork.
use super::*;
use crate::registry::Listing;
use crate::workbench::gallery::{commands, query::Source, recommend, shelves, suggest, updates};

mod card;
mod ready;
mod rows;
mod shelf_list;

pub(super) const DOWNLOAD: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M8 1v9m-4-4 4 4 4-4M2 10v4h12v-4"/></svg>"#;

pub(super) fn downloads(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => format!("{:.1}K", count as f64 / 1_000.),
        _ => format!("{:.1}M", count as f64 / 1_000_000.),
    }
}

/// A line below a title or instead of rows.
fn hint(text: impl Into<SharedString>, colors: theme::Palette) -> Stateful<Div> {
    roles::said(text)
        .px(px(12.))
        .pb(px(4.))
        .text_size(px(11.))
        .text_color(rgb(colors.dim))
}

impl Workbench {
    pub(super) fn extensions_view(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let mut view = col().flex_1().min_h_0().text_size(px(12.));
        if self.disable_extensions {
            return view.px(px(14.)).child(gpui::text!("Extensions are disabled. Reopen without --disable-extensions to load or install extensions."));
        }

        if self.gallery.review_profile || self.gallery.profile.name().is_some() {
            let label = if self.gallery.review_profile {
                "Review Extension Profile…".to_owned()
            } else {
                format!("Profile · {}", self.gallery.profile.name().unwrap())
            };
            view = view.child(
                div()
                    .id("current-extension-profile")
                    .mx(px(12.))
                    .mb(px(5.))
                    .truncate()
                    .cursor_pointer()
                    .text_color(rgb(colors.link))
                    .link(label.clone(), cx)
                    .child(label)
                    .on_click(cx.listener(|app, _, w, cx| app.choose_extension_profile(w, cx))),
            );
        }

        view = view.child(
            row()
                .relative()
                .mx(px(12.))
                .mb(px(5.))
                .gap(px(4.))
                .flex_shrink_0()
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&self.gallery.query)
                            .field(colors)
                            .prefix(icon(icons::SEARCH, 14., colors.dim))
                            .cleanable(true),
                    ),
                )
                .child(
                    tool_button("filter-extensions", "Filter Extensions…", cx)
                        .child(icon(
                            self.product_icons.get("filter", icons::filter()),
                            16.,
                            colors.sidebar_text,
                        ))
                        .on_click(cx.listener(|app, event: &gpui::ClickEvent, w, cx| {
                            app.filter_menu(event.position(), w, cx)
                        }))
                        .by_key(self, cx),
                )
                .children(self.filter_suggestions(cx)),
        );
        if let Some(id) = &self.gallery.installing {
            view = view.child(
                roles::said(format!("Checking {id}…"))
                    .px(px(12.))
                    .py(px(4.))
                    .truncate()
                    .text_color(rgb(colors.link)),
            );
        }
        if self.gallery.asked.is_plain() && !self.trust.trusted {
            view = view.children(self.restricted_extensions(cx));
        }
        if self.gallery.asked.source() == Source::Help {
            return view.child(self.filter_help(cx));
        }
        view.child(self.extension_shelf_list(cx))
    }

    /// The filters that fit the word at the cursor.
    fn filter_suggestions(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        const ROW: f32 = 22.;
        let colors = theme::palette(cx);
        let suggest = self.gallery.suggest.as_ref()?;
        let count = suggest.items.len();
        let list = uniform_list(
            "extension-filters",
            count,
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                let Some(suggest) = &app.gallery.suggest else {
                    return vec![];
                };
                range
                    .filter_map(|ix| {
                        let name = suggest.items.get(ix)?.trim_end().to_owned();
                        let press = cx.listener(move |app, _, w: &mut Window, cx| {
                            // The search field keeps the focus.
                            w.prevent_default();
                            cx.stop_propagation();
                            app.accept_filter(Some(ix), w, cx);
                        });
                        Some(
                            row()
                                .id(ix)
                                .named(Role::ListBoxOption, name.clone())
                                .aria_selected(ix == suggest.selected)
                                .h(px(ROW))
                                .px(px(8.))
                                .w_full()
                                .cursor_pointer()
                                .hover(|s| s.hovered(colors))
                                .when(ix == suggest.selected, |s| s.chosen(colors))
                                .child(div().truncate().child(name))
                                .on_mouse_down(MouseButton::Left, press),
                        )
                    })
                    .collect()
            }),
        )
        .track_scroll(&suggest.scroll)
        .size_full();
        let list = div()
            .absolute()
            .top(px(30.))
            .left_0()
            .right_0()
            .h(px(count.min(suggest::ROWS) as f32 * ROW + 2.))
            .occlude()
            .bg(rgb(colors.picker))
            .border_1()
            .border_color(rgb(colors.border))
            .raised(colors)
            .child(list);
        Some(gpui::deferred(list).with_priority(1))
    }

    /// Every filter, while the text names none of them yet.
    fn filter_help(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let mut choices = col().px(px(12.)).gap(px(1.)).child(label("FILTERS"));
        for (name, title) in [
            ("@installed", "In this workspace or profile"),
            ("@updates", "With a newer version, or updated lately"),
            ("@enabled", "Loaded now"),
            ("@disabled", "Disabled or blocked"),
            ("@builtin", "Part of the editor"),
            ("@recommended", "Suggested by this workspace"),
            ("@popular", "Most downloads on Open VSX"),
            ("@recentlyPublished", "Newest on Open VSX"),
        ] {
            let line = row()
                .id(name)
                .named(Role::Button, roles::words([name, title]))
                .h(px(24.))
                .gap(px(8.))
                .cursor_pointer()
                .hover(|s| s.hovered(colors))
                .child(div().flex_shrink_0().child(name))
                .child(
                    div()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child(title),
                )
                .on_click(cx.listener(move |app, _, w, cx| {
                    app.set_extension_query(format!("{name} "), w, cx);
                }));
            choices = choices.child(self.whole_line(format!("filter-{name}").into(), line, cx));
        }
        choices.child(
            div()
                .pt(px(6.))
                .text_size(px(11.))
                .text_color(rgb(colors.dim))
                .child("Press Ctrl+Space for all filters. Nothing is sent before a filter is complete."),
        )
    }

    fn update_check(&self, shelf: shelves::Shelf, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let updates = &self.gallery.updates;
        if updates.checking {
            return div().child(hint("Checking for updates…", colors));
        }
        let link = div()
            .id("check-extension-updates")
            .px(px(12.))
            .pb(px(6.))
            .cursor_pointer()
            .text_color(rgb(colors.link))
            .link("Check for Updates", cx)
            .child(say("Check for Updates"))
            .tooltip(|w, cx| {
                Tooltip::new("Send the IDs of installed extensions to Open VSX").build(w, cx)
            })
            .tooltip_show_delay(tip_delay::delay())
            .on_click(cx.listener(|app, _, w, cx| app.command(&Cmd(updates::CHECK), w, cx)));
        let link = self.reachable(format!("{}-check", shelf.id()), link, cx);
        col()
            .when(!updates.checked, |s| {
                s.child(hint("Not checked since the window opened.", colors))
            })
            .child(link)
    }
}
