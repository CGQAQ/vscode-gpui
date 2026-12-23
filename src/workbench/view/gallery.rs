//! Native Extensions sidebar. Searching never fetches publisher-hosted artwork.
use super::*;
use crate::registry::Listing;
use crate::workbench::gallery::{query, recommend, suggest, updates};
use query::{Filter, Query, Source};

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

/// A line below a title or instead of rows.
fn hint(text: impl Into<SharedString>, colors: theme::Palette) -> Div {
    div()
        .px(px(12.))
        .pb(px(4.))
        .text_size(px(11.))
        .text_color(rgb(colors.dim))
        .child(text.into())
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
            row()
                .relative()
                .mx(px(12.))
                .mb(px(5.))
                .gap(px(4.))
                .flex_shrink_0()
                .child(
                    div().flex_1().min_w_0().child(
                        Input::new(&self.gallery.query)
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
                        })),
                )
                .children(self.filter_suggestions(cx)),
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

        let query = Query::parse(&term);
        match query.source() {
            Source::Help => return view.child(self.filter_help(cx)),
            Source::Local | Source::Recommended => {
                return view.child(self.filtered_extension_list(&query, cx));
            }
            Source::Registry => {}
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
        let absent = (!self.gallery.missing.is_empty())
            .then(|| format!("Not on Open VSX: {}.", self.gallery.missing.join(", ")));
        for note in query.limits().map(String::from).into_iter().chain(absent) {
            view = view.child(hint(note, colors));
        }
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
        Self::row_with_menu(format!("listing-{}", item.id), &item.id, cx)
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

    /// A row whose right click opens the menu of its extension.
    fn row_with_menu(name: String, id: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = id.to_owned();
        row().id(SharedString::from(name)).on_mouse_down(
            MouseButton::Right,
            cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                cx.stop_propagation();
                app.extension_menu(&id, event.position, w, cx);
            }),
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
        if let Some(version) = self.newer_version(id).map(String::from)
            && self.gallery.installing.is_none()
        {
            let id = id.to_owned();
            details = details.child(
                div()
                    .id("update-extension")
                    .flex_shrink_0()
                    .cursor_pointer()
                    .text_color(rgb(colors.link))
                    .hover(|s| s.underline())
                    .child("Update")
                    .tooltip(move |w, cx| {
                        Tooltip::new(format!("Update to v{version}")).build(w, cx)
                    })
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.update_extension(&id, w, cx)
                    })),
            );
        }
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
        Self::row_with_menu(format!("local-extension-{id}"), id, cx)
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
        Self::row_with_menu(format!("recommended-{id}"), &id, cx)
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
                                .h(px(ROW))
                                .px(px(8.))
                                .w_full()
                                .cursor_pointer()
                                .hover(|s| s.bg(rgb(colors.hover)))
                                .when(ix == suggest.selected, |s| s.bg(rgb(colors.selected)))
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
            .shadow_md()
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
            choices = choices.child(
                row()
                    .id(name)
                    .h(px(24.))
                    .gap(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(colors.hover)))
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
                    })),
            );
        }
        choices.child(
            div()
                .pt(px(6.))
                .text_size(px(11.))
                .text_color(rgb(colors.dim))
                .child("Press Ctrl+Space for all filters. Nothing is sent before a filter is complete."),
        )
    }

    fn update_check(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let updates = &self.gallery.updates;
        if updates.checking {
            return hint("Checking for updates…", colors);
        }
        let link = div()
            .id("check-extension-updates")
            .px(px(12.))
            .pb(px(6.))
            .cursor_pointer()
            .text_color(rgb(colors.link))
            .hover(|s| s.underline())
            .child("Check for Updates")
            .tooltip(|w, cx| {
                Tooltip::new("Send the IDs of installed extensions to Open VSX").build(w, cx)
            })
            .on_click(cx.listener(|app, _, w, cx| app.command(&Cmd(updates::CHECK), w, cx)));
        col()
            .when(!updates.checked, |s| {
                s.child(hint("Not checked since the window opened.", colors))
            })
            .child(link)
    }

    fn filtered_extension_list(&self, query: &Query, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let recommended = query.source() == Source::Recommended;
        let mut list = col();
        for (title, ids) in self.extension_sections(query) {
            list = list.child(section(title, ids.len(), colors));
            if recommended && !self.trust.trusted {
                return list.child(self.restricted_panel("Workspace recommendations", cx));
            }
            if title == "AVAILABLE UPDATES" {
                list = list.child(self.update_check(cx));
            } else if ids.is_empty() {
                list = list.child(hint("No matching extensions.", colors));
            } else if recommended {
                let text = "Select an ID or press Enter to look it up on Open VSX.";
                list = list.child(hint(text, colors));
            } else if query.has(Filter::Unsupported) {
                let text = "Extensions don't run while a workspace isn't trusted.";
                list = list.child(hint(text, colors));
            }
            let install = recommended && !ids.is_empty();
            for id in ids {
                list = list.child(if recommended {
                    self.recommendation_row(id, cx)
                } else {
                    let package = self.installed_package(id);
                    self.local_extension_row(id, self.local_info(id), package, cx)
                });
            }
            if install {
                list = list.child(Self::install_recommended_link(cx));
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

    fn install_recommended_link(cx: &mut Context<Self>) -> Div {
        row().px(px(12.)).py(px(5.)).child(
            div()
                .id("install-recommended")
                .cursor_pointer()
                .text_color(rgb(theme::palette(cx).link))
                .hover(|s| s.underline())
                .child("Install All Recommended…")
                .on_click(
                    cx.listener(|app, _, w, cx| app.command(&Cmd(recommend::INSTALL), w, cx)),
                ),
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
        let recommended = match self.lists_recommendations() {
            true => self.recommended_extensions(""),
            false => vec![],
        };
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
            list = list.child(Self::install_recommended_link(cx));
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
