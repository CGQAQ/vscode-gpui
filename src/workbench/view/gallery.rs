//! Native Extensions sidebar. Searching never fetches publisher-hosted artwork.
use super::*;
use crate::registry::Listing;
use crate::workbench::gallery::ExtensionFilter;

pub(super) const DOWNLOAD: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16" fill="none" stroke="black" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"><path d="M8 1v9m-4-4 4 4 4-4M2 10v4h12v-4"/></svg>"#;

pub(super) fn downloads(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..1_000_000 => format!("{:.1}K", count as f64 / 1_000.),
        _ => format!("{:.1}M", count as f64 / 1_000_000.),
    }
}

fn section(title: &'static str, count: usize, colors: theme::Palette) -> Div {
    row()
        .h(px(28.))
        .px(px(12.))
        .gap(px(6.))
        .flex_shrink_0()
        .child(label(title))
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(colors.dim))
                .child(count.to_string()),
        )
}

impl Workbench {
    pub(super) fn extensions_view(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let mut view = col().flex_1().min_h_0().text_size(px(12.));
        if self.disable_extensions {
            return view.px(px(14.)).child("Extensions are disabled. Reopen without --disable-extensions to load or install extensions.");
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
                    .child(label)
                    .on_click(cx.listener(|app, _, w, cx| app.choose_extension_profile(w, cx))),
            );
        }

        let term = self.gallery.term(cx);
        view = view.child(
            div().mx(px(12.)).mb(px(5.)).flex_shrink_0().child(
                Input::new(&self.gallery.query)
                    .prefix(icon(icons::SEARCH, 14., colors.dim))
                    .cleanable(true),
            ),
        );
        if let Some(id) = &self.gallery.installing {
            view = view.child(
                div()
                    .px(px(12.))
                    .py(px(4.))
                    .truncate()
                    .text_color(rgb(colors.link))
                    .child(format!("Checking {id}…")),
            );
        }
        if term.is_empty() {
            return view
                .child(
                    div()
                        .mx(px(13.))
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child("Search Open VSX or type @ to filter."),
                )
                .when(!self.trust.trusted, |v| {
                    v.child(self.restricted_panel("Extension loading", cx))
                })
                .child(self.local_extensions(cx));
        }

        if let Some((filter, query)) = ExtensionFilter::parse(&term) {
            return view.child(self.filtered_extension_list(filter, query, cx));
        }
        let count = self.gallery.results.len();
        let busy = self.gallery.searching;
        view = view.child(
            section("OPEN VSX", count, colors)
                .child(spacer())
                .when(busy, |s| {
                    s.child(
                        div()
                            .truncate()
                            .text_color(rgb(colors.dim))
                            .child("Searching…"),
                    )
                })
                .when(!busy, |s| {
                    s.child(
                        row()
                            .id("gallery-reload")
                            .size(px(22.))
                            .justify_center()
                            .rounded(px(3.))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(colors.hover)))
                            .child(icon(icons::REFRESH, 14., colors.sidebar_text))
                            .tooltip(|w, cx| Tooltip::new("Refresh Search Results").build(w, cx))
                            .on_click(cx.listener(|app, _, _, cx| app.search_extensions(cx))),
                    )
                }),
        );
        if let Some(error) = &self.gallery.error {
            view = view.child(
                row()
                    .items_start()
                    .px(px(12.))
                    .py(px(5.))
                    .gap(px(6.))
                    .child(severity("error"))
                    .child(div().flex_1().min_w_0().line_clamp(5).child(error.clone())),
            );
        } else if !busy && count == 0 {
            view = view.child(
                div()
                    .px(px(12.))
                    .py(px(5.))
                    .text_color(rgb(colors.dim))
                    .child("No matching extensions. Try a different search."),
            );
        }

        // A new term resets scroll position. Appending a page keeps the same list.
        view.child(
            uniform_list(
                SharedString::from(format!("open-vsx-{term}")),
                count,
                cx.processor(|app, range: std::ops::Range<usize>, _, cx| {
                    range
                        .map(|ix| app.gallery_row(&app.gallery.results[ix], cx))
                        .collect()
                }),
            )
            .flex_1()
            .min_h_0(),
        )
        .when(self.gallery.next.is_some() && !busy, |s| {
            s.child(
                row()
                    .id("gallery-more")
                    .h(px(32.))
                    .flex_shrink_0()
                    .justify_center()
                    .border_t_1()
                    .border_color(rgb(colors.border))
                    .text_color(rgb(colors.link))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(colors.hover)))
                    .child("Show More")
                    .on_click(cx.listener(|app, _, _, cx| app.more_results(cx))),
            )
        })
    }

    fn gallery_row(&self, item: &Listing, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let publisher = item
            .id
            .split_once('.')
            .map_or(item.id.as_str(), |(publisher, _)| publisher);
        let details = format!(
            "{}  v{}\n{}\n{} downloads",
            item.id, item.version, item.description, item.downloads
        );
        let installed = self.is_installed(&item.id);
        let loaded = self.is_loaded(&item.id);
        let installing = self.gallery.installing.as_deref() == Some(item.id.as_str());
        let update = self.can_update(item);
        let action = if ((installed || loaded) && !update) || installing {
            let text = if installing {
                "Checking…"
            } else if installed && self.disabled_reason(&item.id).is_some() {
                "Disabled"
            } else if installed {
                "Installed"
            } else {
                "Loaded"
            };
            div()
                .text_size(px(11.))
                .text_color(rgb(colors.dim))
                .child(text)
                .into_any_element()
        } else {
            let listing = item.clone();
            row()
                .id("install-listing")
                .h(px(19.))
                .px(px(8.))
                .rounded(px(2.))
                .text_size(px(11.))
                .bg(rgb(colors.button))
                .text_color(rgb(colors.button_text))
                .child(if update { "Update" } else { "Install" })
                .when(self.gallery.installing.is_some(), |s| s.opacity(0.5))
                .when(self.gallery.installing.is_none(), |s| {
                    s.cursor_pointer()
                        .hover(|s| s.bg(rgb(colors.button_hover)))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.install_listing(listing.clone(), w, cx)
                        }))
                })
                .into_any_element()
        };
        let listing = item.clone();
        row()
            .id(SharedString::from(format!("listing-{}", item.id)))
            .cursor_pointer()
            .when(self.previewing(&item.id, false), |s| {
                s.bg(rgb(colors.selected))
            })
            .on_click(cx.listener(move |app, _, w, cx| app.preview_listing(listing.clone(), w, cx)))
            .w_full()
            .h(px(78.))
            .gap(px(9.))
            .px(px(12.))
            .overflow_hidden()
            .hover(|s| s.bg(rgb(colors.hover)))
            .tooltip(move |w, cx| Tooltip::new(details.clone()).build(w, cx))
            .when(self.side_width(Sidebar::Extensions) >= 230., |s| {
                if let Some(Tab::Extension(page)) = self.tabs.get(self.active)
                    && !page.local
                    && page.listing.id == item.id
                {
                    s.child(extension::extension_logo(page, 30., colors.dim))
                } else {
                    s.child(icon(icons::EXTENSIONS, 30., colors.dim))
                }
            })
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(
                        row()
                            .gap(px(5.))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(item.display_name.clone()),
                            )
                            .when(self.side_width(Sidebar::Extensions) >= 200., |s| {
                                s.child(
                                    row()
                                        .flex_shrink_0()
                                        .gap(px(3.))
                                        .text_color(rgb(colors.dim))
                                        .text_size(px(11.))
                                        .child(icon(DOWNLOAD, 12., colors.dim))
                                        .child(downloads(item.downloads)),
                                )
                            }),
                    )
                    .child(div().truncate().child(item.description.clone()))
                    .child(
                        row()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_size(px(11.))
                                    .text_color(rgb(colors.dim))
                                    .child(format!("{publisher}  v{}", item.version)),
                            )
                            .child(action),
                    ),
            )
    }

    fn local_extension_row(
        &self,
        id: &str,
        loaded: Option<&host::Extension>,
        package: Option<&PathBuf>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let target = id.to_owned();
        let name = loaded.map_or(id, |ext| &ext.name);
        let label = loaded.map_or_else(
            || "Not loaded".to_owned(),
            |ext| {
                let publisher = ext.id.split_once('.').map_or(&*ext.id, |parts| parts.0);
                format!("{publisher}  v{}", ext.version)
            },
        );
        let tooltip = loaded.map_or_else(
            || id.to_owned(),
            |ext| format!("{}  v{}", ext.id, ext.version),
        );
        let (label, tooltip) = if let Some(reason) = self.disabled_reason(id) {
            let tooltip = format!("{tooltip}\n{reason}");
            let label = if self.explicitly_disabled(id) {
                "Disabled"
            } else {
                "Blocked"
            };
            (label.to_owned(), tooltip)
        } else {
            (label, tooltip)
        };
        let mut details = row()
            .gap(px(6.))
            .text_size(px(11.))
            .text_color(rgb(colors.dim))
            .child(div().flex_1().min_w_0().truncate().child(label));
        if let Some(package) = package.cloned() {
            let id = id.to_owned();
            let label = if self.explicitly_disabled(&id) {
                "Enable"
            } else {
                "Disable"
            };
            details = details
                .child(
                    div()
                        .id("toggle-extension")
                        .flex_shrink_0()
                        .cursor_pointer()
                        .text_color(rgb(colors.link))
                        .hover(|s| s.underline())
                        .child(label)
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.request_enablement(&id, w, cx)
                        })),
                )
                .child(
                    div()
                        .id("uninstall")
                        .flex_shrink_0()
                        .cursor_pointer()
                        .text_color(rgb(colors.link))
                        .hover(|s| s.underline())
                        .child("Uninstall")
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.uninstall_vsix(package.clone(), w, cx)
                        })),
                );
        }
        let logo = match self.tabs.get(self.active) {
            Some(Tab::Extension(page)) if self.previewing(id, true) => {
                extension::extension_logo(page, 28., colors.sidebar_text)
            }
            _ => icon(icons::EXTENSIONS, 28., colors.sidebar_text).into_any_element(),
        };
        row()
            .id(SharedString::from(format!("local-extension-{id}")))
            .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
            .cursor_pointer()
            .when(self.previewing(id, true), |s| s.bg(rgb(colors.selected)))
            .hover(|s| s.bg(rgb(colors.hover)))
            .on_click(cx.listener(move |app, _, w, cx| app.preview_local(&target, w, cx)))
            .px(px(12.))
            .gap(px(9.))
            .py(px(5.))
            .child(logo)
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.to_owned()),
                    )
                    .child(details),
            )
    }

    fn recommendation_row(&self, id: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let id = id.to_owned();
        let tooltip = format!("Look up {id} on Open VSX");
        row()
            .id(SharedString::from(format!("recommended-{id}")))
            .h(px(26.))
            .px(px(12.))
            .gap(px(8.))
            .cursor_pointer()
            .hover(|s| s.bg(rgb(colors.hover)))
            .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
            .child(div().flex_1().min_w_0().truncate().child(id.clone()))
            .child(icon(icons::SEARCH, 14., colors.dim))
            .on_click(cx.listener(move |app, _, w, cx| {
                if app.is_recommended(&id) {
                    app.lookup_extension(&id, w, cx);
                }
            }))
    }

    fn filtered_extension_list(
        &self,
        filter: ExtensionFilter,
        query: &str,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        if filter == ExtensionFilter::Help {
            let mut choices = col().px(px(12.)).gap(px(4.)).child(label(filter.label()));
            for (_, name) in ExtensionFilter::CHOICES {
                choices = choices.child(
                    row()
                        .id(name)
                        .h(px(26.))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgb(colors.hover)))
                        .child(name)
                        .on_click(cx.listener(move |app, _, w, cx| {
                            app.set_extension_query(format!("{name} "), w, cx);
                        })),
                );
            }
            return choices.child(
                div()
                    .text_color(rgb(colors.dim))
                    .child("Use @id:publisher.name to search Open VSX."),
            );
        }
        let ids = self.filtered_extensions(filter, query);
        let mut list = col().child(section(filter.label(), ids.len(), colors));
        if filter == ExtensionFilter::Recommended && !self.trust.trusted {
            return list.child(self.restricted_panel("Workspace recommendations", cx));
        }
        if ids.is_empty() {
            return list.child(
                div()
                    .px(px(12.))
                    .text_color(rgb(colors.dim))
                    .child("No matching extensions."),
            );
        }
        if filter == ExtensionFilter::Recommended {
            list = list.child(
                div()
                    .px(px(12.))
                    .pb(px(4.))
                    .text_size(px(11.))
                    .text_color(rgb(colors.dim))
                    .child("Select an ID or press Enter to look it up on Open VSX."),
            );
            for id in ids {
                list = list.child(self.recommendation_row(id, cx));
            }
        } else {
            for id in ids {
                list = list.child(self.local_extension_row(
                    id,
                    self.local_info(id),
                    self.installed_package(id),
                    cx,
                ));
            }
        }
        col().flex_1().min_h_0().child(
            div()
                .id("filtered-extensions")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(list),
        )
    }

    fn local_extensions(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let mut list = col().pt(px(4.));
        if !self.installed.is_empty() {
            list = list.child(section(
                if self.gallery.profile.name().is_some() {
                    "INSTALLED IN PROFILE"
                } else {
                    "INSTALLED FOR WORKSPACE"
                },
                self.installed.len(),
                colors,
            ));
        }
        for path in &self.installed {
            let id = path.file_stem().unwrap_or_default().to_string_lossy();
            let loaded = self.local_info(&id);
            list = list.child(self.local_extension_row(&id, loaded, Some(path), cx));
        }
        let session = self
            .extensions
            .iter()
            .filter(|ext| !self.is_installed(&ext.id))
            .collect::<Vec<_>>();
        let recommended = self.recommended_extensions("");
        if !session.is_empty() {
            list = list.child(section("LOADED FOR SESSION", session.len(), colors));
            for ext in session {
                list = list.child(self.local_extension_row(&ext.id, Some(ext), None, cx));
            }
        } else if self.installed.is_empty() && recommended.is_empty() {
            list = list.child(
                div()
                    .px(px(12.))
                    .text_color(rgb(colors.dim))
                    .child("No extensions loaded in this workspace."),
            );
        }
        if !recommended.is_empty() {
            list = list
                .child(section("RECOMMENDED", recommended.len(), colors))
                .child(
                    div()
                        .px(px(12.))
                        .pb(px(4.))
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child("Select a workspace suggestion to send its ID to Open VSX."),
                );
            for id in recommended {
                list = list.child(self.recommendation_row(id, cx));
            }
        }
        let mut local = col()
            .mt(px(8.))
            .py(px(7.))
            .border_t_1()
            .border_color(rgb(colors.border));
        for (id, title, glyph) in [
            (
                "install",
                if self.gallery.profile.name().is_some() {
                    "Install VSIX for Profile…"
                } else {
                    "Install VSIX for Workspace…"
                },
                DOWNLOAD,
            ),
            ("vsix", "Load from VSIX…", icons::FILE),
            ("load", "Load Extension Directory…", icons::FOLDER_OPENED),
            (
                installs::PROFILES,
                "Switch Extension Profile…",
                icons::EXTENSIONS,
            ),
        ] {
            local = local.child(
                row()
                    .id(SharedString::from(format!("local-{id}")))
                    .gap(px(7.))
                    .px(px(12.))
                    .py(px(3.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(colors.hover)))
                    .child(icon(glyph, 15., colors.dim))
                    .child(div().flex_1().child(title))
                    .on_click(cx.listener(move |app, _, w, cx| app.command(&Cmd(id), w, cx))),
            );
        }
        col().flex_1().min_h_0().child(
            div()
                .id("extension-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(list)
                .child(local)
                .child(
                    div()
                        .px(px(12.))
                        .pb(px(12.))
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child("Only load extensions you trust. They run as your user."),
                ),
        )
    }
}
