//! Draws the shelves of the Extensions view one above the other. The open ones
//! share the room, but none gets more than its rows need while others follow.
use super::*;
use shelves::{HEADER, LEAST, Shelf};
use view_locations::Builtin;

/// Heights of what can stand around the rows, only to limit short shelves.
const NOTE: f32 = 34.;
const FOOTER: f32 = 28.;

#[derive(Clone)]
struct ShelfDrag(Shelf, String);

impl Render for ShelfDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        label(cards::heading(&self.1))
            .px(px(10.))
            .py(px(5.))
            .shadow_md()
            .bg(rgb(colors.sidebar))
            .text_color(rgb(colors.sidebar_text))
            .border_1()
            .border_color(rgb(colors.accent))
    }
}

impl Workbench {
    pub(super) fn extension_shelf_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let side = self.view_locations.builtin_side(Builtin::Extensions);
        let line = header_line(side, false, cx);
        let state = &self.gallery.shelves;
        state.bounds.borrow_mut().clear();
        let shelves = self.extension_shelves();
        let last = (shelves.iter().copied()).rfind(|shelf| !state.collapsed(*shelf));
        let mut above = None;
        let mut list = col()
            .id("extension-shelves")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for (at, shelf) in shelves.iter().copied().enumerate() {
            let open = !state.collapsed(shelf);
            let edge = above.filter(|_| open).map(|above| [above, shelf]);
            let pane = self.shelf_pane(shelf, last == Some(shelf), edge, cx);
            list = list.child(pane.when(at > 0, |s| s.border_t_1().border_color(line)));
            if open {
                above = Some(shelf);
            }
        }
        if shelves.is_empty() {
            list = list.child(hint(
                "All views are hidden. The … button above shows them again.",
                colors,
            ));
        }
        list.on_drop(cx.listener(|app, paths: &gpui::ExternalPaths, w, cx| {
            let files = paths.paths().iter();
            let files = files.filter(|path| crate::workbench::gallery::manage::is_vsix(path));
            app.install_files(files.cloned().collect(), w, cx);
        }))
    }

    fn shelf_pane(
        &self,
        shelf: Shelf,
        last: bool,
        edge: Option<[Shelf; 2]>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let state = &self.gallery.shelves;
        let open = !state.collapsed(shelf);
        let count = self.shelf_ids(shelf).len();
        let bounds = state.bounds.clone();
        let measure = gpui::canvas(
            move |area, _, _| {
                if open {
                    bounds.borrow_mut().insert(shelf, area);
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let edge = edge.map(|shelves| gpui::deferred(self.shelf_edge(shelves, cx)));
        let (share, sized) = state.share(shelf);
        let pane = col()
            .id(shelf.id())
            .relative()
            .flex_shrink_0()
            .overflow_hidden()
            .on_hover(cx.listener(move |app, hovered: &bool, _, cx| {
                app.gallery.shelves.point(shelf, *hovered);
                cx.notify();
            }))
            .child(measure)
            .child(self.shelf_header(shelf, count, cx));
        let pane = if open {
            let notes = self.shelf_notes(shelf, count, cx);
            let footer = self.shelf_footer(shelf, cx);
            let around = notes.len() as f32 * NOTE + footer.as_ref().map_or(0., |_| FOOTER);
            let height = HEADER + around + count as f32 * shelf.row_height() + 2.;
            let mut pane = pane.min_h(px(LEAST.min(height.max(HEADER + NOTE))));
            let style = pane.style();
            style.flex_grow = Some(share);
            style.flex_basis = Some(px(0.).into());
            pane.when(!last && !sized, |s| s.max_h(px(height)))
                .child(self.shelf_body(shelf, count, notes, footer, cx))
        } else {
            pane
        };
        pane.children(edge).children(self.shelf_targets(shelf, cx))
    }

    /// Another header can be dropped on the upper or the lower half.
    fn shelf_targets(&self, shelf: Shelf, cx: &mut Context<Self>) -> Vec<Div> {
        if !cx.has_active_drag() {
            return vec![];
        }
        let accent = theme::palette(cx).accent;
        let half = |after: bool| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .h(gpui::relative(0.5))
                .map(|s| if after { s.bottom_0() } else { s.top_0() })
                .drag_over::<ShelfDrag>(move |s, _, _, _| {
                    let s = s.border_color(rgb(accent));
                    if after {
                        s.border_b_2()
                    } else {
                        s.border_t_2()
                    }
                })
                .on_drop(cx.listener(move |app, drag: &ShelfDrag, _, cx| {
                    app.move_shelf(drag.0, shelf, after, cx);
                }))
        };
        vec![half(false), half(true)]
    }

    fn shelf_edge(&self, shelves: [Shelf; 2], cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        div()
            .id("shelf-edge")
            .absolute()
            .top(px(-2.))
            .left_0()
            .right_0()
            .h(px(5.))
            .cursor_row_resize()
            .hover(|s| s.bg(rgb(colors.accent)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    match event.click_count {
                        2 => app.even_shelves(shelves),
                        _ => app.start_shelf_drag(shelves, f32::from(event.position.y)),
                    }
                    cx.notify();
                }),
            )
    }

    fn shelf_header(&self, shelf: Shelf, count: usize, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let state = &self.gallery.shelves;
        let open = !state.collapsed(shelf);
        let arrow = match open {
            true => (self.product_icons).get("chevron-down", icons::CHEVRON_DOWN),
            false => (self.product_icons).get("chevron-right", icons::CHEVRON_RIGHT),
        };
        let ring = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
        // Popular ones never have a number. The others have none before
        // somebody asked for them.
        let known = match shelf {
            Shelf::Popular => false,
            Shelf::Registry => !self.gallery.searching,
            Shelf::Outdated | Shelf::Deprecated => self.gallery.updates.checked || count > 0,
            _ => true,
        };
        let detail = self.shelf_detail(shelf);
        let number = if known {
            count.to_string()
        } else {
            String::new()
        };
        let more = detail.as_deref().unwrap_or_default();
        let title = self.shelf_title(shelf);
        let drag = ShelfDrag(shelf, title.clone());
        let spoken = roles::words([&*title, more, &number]);
        let side = self.view_locations.builtin_side(Builtin::Extensions);
        header_colors(row(), side, cx)
            .h(px(HEADER))
            .flex_shrink_0()
            .pr(px(6.))
            .gap(px(2.))
            .border_1()
            .border_color(gpui::transparent_black())
            .when(state.head == Some(shelf), |s| s.border_color(rgb(ring)))
            .child(
                row()
                    .id("shelf-heading")
                    .named(Role::Button, spoken)
                    .aria_expanded(open)
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .pl(px(2.))
                    .gap(px(3.))
                    .cursor_pointer()
                    .track_focus(&state.focus(shelf).head)
                    .on_key_down(cx.listener(move |app, event, w, cx| {
                        app.shelf_head_key(shelf, event, w, cx);
                    }))
                    .child(icon(arrow, 16., colors.sidebar_text))
                    .child(label(cards::heading(&title)).min_w_0().truncate())
                    .children(detail.map(|detail| {
                        div()
                            .ml(px(4.))
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(colors.dim))
                            .child(detail)
                    }))
                    .when(known, |s| {
                        s.child(count_badge(count as u64, colors).ml(px(4.)))
                    })
                    .on_click(cx.listener(move |app, _, w, cx| app.toggle_shelf(shelf, w, cx)))
                    .on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone())),
            )
            .child(self.tool_row(shelf.id(), &title, cx, |cx| {
                let tools = self.shelf_tools(shelf, count, cx).into_iter().enumerate();
                let id = shelf.id();
                let tools =
                    tools.map(|(ix, tool)| self.in_header_as(format!("{id}-tool-{ix}"), tool, cx));
                row().gap(px(2.)).children(tools.collect::<Vec<_>>())
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.shelf_menu(shelf, event.position, w, cx);
                }),
            )
    }

    /// The buttons of a header.
    fn shelf_tools(
        &self,
        shelf: Shelf,
        count: usize,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let icons = &self.product_icons;
        let refresh = icons.get("refresh", icons::REFRESH);
        let busy = self.gallery.installing.is_some();
        match shelf {
            Shelf::Outdated => {
                let all = (count > 0 && !busy)
                    .then(|| tool(installs::UPDATE_ALL, DOWNLOAD, "Update All Extensions…", cx));
                let check = (self.all_installed().next().is_some()
                    && !self.gallery.updates.checking)
                    .then(|| tool(updates::CHECK, refresh, "Check for Updates", cx));
                all.into_iter().chain(check).collect()
            }
            Shelf::Recommended | Shelf::Workspace => {
                let install = (count > 0 && !busy).then(|| {
                    let title = "Install Workspace Recommended Extensions…";
                    tool(recommend::INSTALL, DOWNLOAD, title, cx)
                });
                let command = match self.workspace.project.file {
                    Some(_) => recommend::CONFIGURE,
                    None => recommend::CONFIGURE_FOLDER,
                };
                let edit = icons::codicon('\u{ea73}').unwrap_or_default();
                let edit = icons.get("edit", &edit);
                let edit = (!self.workspace.project.is_empty())
                    .then(|| tool(command, edit, "Configure Recommended Extensions", cx));
                install.into_iter().chain(edit).collect()
            }
            Shelf::Popular | Shelf::Registry => {
                let state = &self.gallery.shelves.popular;
                let ready = match shelf {
                    Shelf::Popular => state.loaded && !state.loading,
                    _ => !self.gallery.searching,
                };
                let title = "Refresh Search Results";
                let again = ready.then(|| {
                    tool_button("refresh-shelf", title, cx)
                        .child(icon(refresh, 16., theme::palette(cx).text))
                        .on_click(cx.listener(move |app, _, _, cx| match shelf {
                            Shelf::Popular => app.load_popular(true, cx),
                            _ => app.search_extensions(cx),
                        }))
                });
                again.into_iter().collect()
            }
            Shelf::There => {
                let send = icons.get("cloud-download", DOWNLOAD);
                let title = self.title_there(installs::sides::THERE, "");
                let title = title.filter(|_| !busy);
                let button = title.map(|title| tool(installs::sides::THERE, send, title, cx));
                button.into_iter().collect()
            }
            _ => vec![],
        }
    }

    fn shelf_body(
        &self,
        shelf: Shelf,
        count: usize,
        notes: Vec<gpui::AnyElement>,
        footer: Option<Stateful<Div>>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let state = &self.gallery.shelves;
        // Another search starts at the top again.
        let name = format!("{}-{}", shelf.id(), self.gallery.asked.text);
        let rows = uniform_list(
            SharedString::from(name),
            count,
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                let first = range.start;
                let ids = app.shelf_ids(shelf);
                let ids = ids.get(range).unwrap_or_default().iter();
                let rows = ids.zip(first..);
                rows.map(|(id, ix)| app.shelf_row(shelf, id, cx).aria_position_in_set(ix))
                    .collect()
            }),
        )
        .track_scroll(state.scroll(shelf))
        .with_decoration(self.bars(state.scroll(shelf)))
        .flex_1()
        .min_h_0();
        col()
            .id("shelf-rows")
            .rows(self.shelf_title(shelf), count)
            .flex_1()
            .min_h_0()
            .track_focus(&state.focus(shelf).body)
            .children(notes)
            .child(rows)
            .children(footer)
    }

    /// What stands above the rows, or instead of them.
    fn shelf_notes(
        &self,
        shelf: Shelf,
        count: usize,
        cx: &mut Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        let colors = theme::palette(cx);
        let note = |text: String| hint(text, colors).pt(px(3.)).into_any_element();
        let empty = |text: &str| match count {
            0 => vec![note(text.to_owned())],
            _ => vec![],
        };
        match shelf {
            Shelf::Installed if count == 0 => self.first_steps(cx),
            Shelf::Popular => {
                let state = &self.gallery.shelves.popular;
                if state.loading {
                    vec![note("Searching Open VSX…".to_owned())]
                } else if let Some(error) = &state.error {
                    vec![self.registry_error(error, cx)]
                } else if !state.loaded {
                    let link = shelf_link("popular-load", "Show Popular Extensions", cx);
                    let link = link.on_click(cx.listener(|app, _, _, cx| {
                        app.load_popular(false, cx);
                    }));
                    let link = self.reachable("popular-load", link, cx);
                    let text = "This sends a search to Open VSX.".to_owned();
                    vec![link.into_any_element(), note(text)]
                } else {
                    empty("Open VSX returned no extensions.")
                }
            }
            Shelf::Registry => {
                let gallery = &self.gallery;
                let absent = (!gallery.missing.is_empty())
                    .then(|| format!("Not on Open VSX: {}.", gallery.missing.join(", ")));
                let limits = gallery.asked.limits().map(String::from);
                let mut notes: Vec<_> = limits.into_iter().chain(absent).map(note).collect();
                if let Some(error) = &gallery.error {
                    notes.push(self.registry_error(error, cx));
                } else if gallery.searching && count == 0 {
                    notes.push(note(say("Searching…").to_owned()));
                } else if count == 0 {
                    let text = "No matching extensions. Try a different search.";
                    notes.push(note(text.to_owned()));
                }
                notes
            }
            Shelf::Recommended => vec![],
            Shelf::Workspace if !self.is_trusted() => {
                let text = "Workspace recommendations";
                vec![self.restricted_panel(text, cx).into_any_element()]
            }
            Shelf::Workspace => empty("No matching recommendations in this workspace."),
            Shelf::Others => empty("No extensions suit your files. They may be here already."),
            Shelf::Outdated | Shelf::Deprecated => {
                let updates = &self.gallery.updates;
                if updates.checking {
                    vec![note("Checking for updates…".to_owned())]
                } else if !updates.checked {
                    vec![self.update_check(shelf, cx).into_any_element()]
                } else if shelf == Shelf::Outdated {
                    empty(say("All extensions are up to date."))
                } else {
                    empty("Open VSX calls none of the installed extensions deprecated.")
                }
            }
            Shelf::Restart => empty(
                "Nothing waits for a restart. Extensions that update themselves show up here.",
            ),
            Shelf::Unsupported if count > 0 => {
                let text = "These need a trusted workspace.";
                vec![note(text.to_owned())]
            }
            Shelf::Limited if count > 0 => {
                let text = "These run in Restricted Mode too, but can do less there.";
                vec![note(text.to_owned())]
            }
            Shelf::Virtual | Shelf::VirtualLimited if count > 0 => {
                let text = "These need files on a disk. All workspaces here have them.";
                vec![note(text.to_owned())]
            }
            _ => empty("No matching extensions."),
        }
    }

    fn registry_error(&self, error: &str, cx: &gpui::App) -> gpui::AnyElement {
        row()
            .items_start()
            .px(px(12.))
            .py(px(5.))
            .gap(px(6.))
            .child(severity("error", cx))
            .child(
                roles::said(error.to_owned())
                    .flex_1()
                    .min_w_0()
                    .line_clamp(5),
            )
            .into_any_element()
    }

    /// What a workspace without extensions can do.
    fn first_steps(&self, cx: &mut Context<Self>) -> Vec<gpui::AnyElement> {
        let colors = theme::palette(cx);
        let (text, install) = match self.gallery.profile.name() {
            Some(_) => (
                "No extensions are installed in this profile.",
                "Install VSIX for Profile…",
            ),
            None => (
                "No extensions are installed for this workspace.",
                "Install VSIX for Workspace…",
            ),
        };
        let mut notes = vec![hint(text, colors).pt(px(3.)).into_any_element()];
        for (id, title) in [
            ("install", install),
            ("load", "Load Extension Directory…"),
            (installs::PROFILES, "Switch Extension Profile…"),
        ] {
            let link = shelf_link(id, title, cx)
                .on_click(cx.listener(move |app, _, w, cx| app.command(&Cmd(id), w, cx)));
            let link = self.reachable(format!("first-steps-{id}"), link, cx);
            notes.push(link.into_any_element());
        }
        let text = "Only use extensions you trust. They run as your user.";
        notes.push(hint(text, colors).pt(px(3.)).into_any_element());
        notes
    }

    fn shelf_footer(&self, shelf: Shelf, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let colors = theme::palette(cx);
        let more = match shelf {
            Shelf::Popular => self.gallery.shelves.popular.loaded,
            Shelf::Registry => self.gallery.next.is_some() && !self.gallery.searching,
            _ => false,
        };
        more.then(|| {
            let button = row()
                .id("gallery-more")
                .named(Role::Button, "Show More")
                .h(px(FOOTER))
                .flex_shrink_0()
                .justify_center()
                .border_t_1()
                .border_color(rgb(colors.border))
                .text_color(rgb(colors.link))
                .cursor_pointer()
                .hover(|s| s.hovered(colors))
                .child(say("Show More"))
                .on_click(cx.listener(move |app, _, w, cx| match shelf {
                    Shelf::Popular => app.command(&Cmd(commands::POPULAR), w, cx),
                    _ => app.more_results(cx),
                }));
            self.reachable(format!("{}-more", shelf.id()), button, cx)
        })
    }

    /// The buttons above the view.
    pub(in crate::workbench) fn extensions_tools(
        &self,
        bar: &toolbars::Bar,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let refresh = self.product_icons.get("refresh", icons::REFRESH);
        let refresh = tool(commands::REFRESH, refresh, "Refresh", cx);
        let refresh = self.on_bar(bar, commands::REFRESH, "Refresh", refresh, cx);
        let bar = bar.clone();
        let more = tool_button("extensions-more", "Views and More Actions…", cx)
            .child(icon(
                self.product_icons.get("ellipsis", icons::ELLIPSIS),
                16.,
                theme::palette(cx).text,
            ))
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                app.extensions_menu(&bar, event.position(), w, cx)
            }));
        let more = self.in_header(more, cx);
        refresh.into_iter().chain([more]).collect()
    }
}

fn shelf_link(id: &'static str, title: &'static str, cx: &gpui::App) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(12.))
        .py(px(2.))
        .cursor_pointer()
        .text_color(rgb(theme::palette(cx).link))
        .link(title, cx)
        .child(say(title))
}
