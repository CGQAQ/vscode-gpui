//! Native Extensions sidebar. Searching never fetches publisher-hosted artwork.
use super::*;
use crate::registry::Listing;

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
                    .child(format!("Installing {id}…")),
            );
        }
        if term.is_empty() {
            return view
                .child(
                    div()
                        .mx(px(13.))
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child("Search terms are sent to Open VSX."),
                )
                .child(self.local_extensions(cx));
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
        let action = if installed || loaded || installing {
            let text = if installed {
                "Installed"
            } else if loaded {
                "Loaded"
            } else {
                "Installing…"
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
                .child("Install")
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
            .when(self.sidebar_width >= 230., |s| {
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
                            .when(self.sidebar_width >= 200., |s| {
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

    fn local_extensions(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let mut list = col().pt(px(4.));
        if !self.installed.is_empty() {
            list = list.child(section(
                "INSTALLED FOR WORKSPACE",
                self.installed.len(),
                colors,
            ));
        }
        for (ix, path) in self.installed.iter().enumerate() {
            let package = path.clone();
            let id = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let extension = id.clone();
            list = list.child(
                row()
                    .id(("installed", ix))
                    .cursor_pointer()
                    .when(self.previewing(&id, true), |s| s.bg(rgb(colors.selected)))
                    .hover(|s| s.bg(rgb(colors.hover)))
                    .on_click(
                        cx.listener(move |app, _, w, cx| app.preview_local(&extension, w, cx)),
                    )
                    .px(px(12.))
                    .h(px(25.))
                    .gap(px(6.))
                    .child(div().flex_1().truncate().child(id))
                    .child(
                        div()
                            .id(("uninstall", ix))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(rgb(colors.link))
                            .hover(|s| s.underline())
                            .child("Uninstall")
                            .on_click(cx.listener(move |app, _, w, cx| {
                                cx.stop_propagation();
                                app.uninstall_vsix(package.clone(), w, cx)
                            })),
                    ),
            );
        }
        list = list.child(section("LOADED", self.extensions.len(), colors));
        if self.extensions.is_empty() {
            list = list.child(
                div()
                    .px(px(12.))
                    .text_color(rgb(colors.dim))
                    .child("No extensions loaded in this workspace."),
            );
        }
        for ext in &self.extensions {
            let extension = ext.id.clone();
            list = list.child(
                row()
                    .id(SharedString::from(format!("loaded-{}", ext.id)))
                    .cursor_pointer()
                    .when(self.previewing(&ext.id, true), |s| {
                        s.bg(rgb(colors.selected))
                    })
                    .hover(|s| s.bg(rgb(colors.hover)))
                    .on_click(
                        cx.listener(move |app, _, w, cx| app.preview_local(&extension, w, cx)),
                    )
                    .px(px(12.))
                    .gap(px(9.))
                    .py(px(5.))
                    .child(icon(icons::EXTENSIONS, 25., colors.sidebar_text))
                    .child(
                        col()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(ext.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(colors.dim))
                                    .truncate()
                                    .child(format!("{}  v{}", ext.id, ext.version)),
                            ),
                    ),
            );
            for cmd in &ext.commands {
                let id = cmd.id.clone();
                list = list.child(
                    div()
                        .id(SharedString::from(format!("ext-{id}")))
                        .px(px(13.))
                        .py(px(1.))
                        .text_color(rgb(colors.link))
                        .cursor_pointer()
                        .hover(|s| s.underline())
                        .child(cmd.title.clone())
                        .on_click(cx.listener(move |app, _, _, _| app.execute(&id))),
                );
            }
        }
        let mut local = col()
            .mt(px(8.))
            .py(px(7.))
            .border_t_1()
            .border_color(rgb(colors.border));
        for (id, title, glyph) in [
            ("install", "Install VSIX for Workspace…", DOWNLOAD),
            ("vsix", "Load from VSIX…", icons::FILE),
            ("load", "Load Extension Directory…", icons::FOLDER_OPENED),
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
