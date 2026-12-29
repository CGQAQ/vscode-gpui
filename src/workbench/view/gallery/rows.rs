//! The rows of the Extensions view. All rows of a shelf have one height, so
//! that long lists only draw what is visible.
use super::*;
use crate::workbench::gallery::shelves::Shelf;

/// The parts of a row that differ between lists.
struct Row<'a> {
    id: &'a str,
    name: &'a str,
    about: &'a str,
    /// The publisher and the version, or why it doesn't run.
    state: String,
    /// What is known about it if there is no button.
    known: &'static str,
    /// The time that it took to start, or how many use it.
    corner: Option<(gpui::Svg, String)>,
    action: Option<gpui::AnyElement>,
    dim: bool,
}

const HISTORY: char = '\u{ea82}';
const WARNING: char = '\u{ea6c}';

impl Workbench {
    pub(super) fn shelf_row(
        &self,
        shelf: Shelf,
        id: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if shelf.recommends() {
            return self.recommendation_row(shelf, id, cx);
        }
        let state = &self.gallery.shelves;
        let chosen = state.selected.as_ref();
        let chosen = chosen.is_some_and(|(own, row)| *own == shelf && row == id);
        let list = chosen.then(|| &state.focus(shelf).body);
        let bar = self.row_buttons("extension", list, &(shelf, id));
        let listing = (self.shelf_listings(shelf).iter()).find(|item| item.id == id);
        let line = match listing {
            Some(item) => self.listing_row(shelf, item, cx),
            None => self.local_row(shelf, id, cx),
        };
        bar.close(line, cx)
    }

    fn listing_row(&self, shelf: Shelf, item: &Listing, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let id = item.id.as_str();
        let publisher = id.split_once('.').map_or(id, |parts| parts.0);
        let installed = self.is_anywhere(id);
        let installing = self.gallery.installing.as_deref() == Some(id);
        let update = self.can_update(item);
        let known = if installing {
            say("Checking…")
        } else if update {
            ""
        } else if self.refusal(id).is_some() {
            "Not Allowed"
        } else if installed && self.disabled_reason(id).is_some() {
            say("Disabled")
        } else if installed {
            say("Installed")
        } else if self.is_loaded(id) {
            say("Loaded")
        } else {
            ""
        };
        let action = if !known.is_empty() {
            let text = div()
                .flex_shrink_0()
                .text_size(px(11.))
                .text_color(rgb(colors.dim))
                .child(known);
            text.into_any_element()
        } else {
            let listing = item.clone();
            let title = if update {
                say("Update")
            } else {
                say("Install")
            };
            self.row_button(title, cx, move |app, w, cx| {
                app.install_listing(listing.clone(), w, cx)
            })
        };
        let row = Row {
            id,
            name: &item.display_name,
            about: &item.description,
            state: format!("{publisher}  v{}", item.version),
            known,
            corner: Some((icon(DOWNLOAD, 12., colors.dim), downloads(item.downloads))),
            action: Some(action),
            dim: false,
        };
        self.extension_row(shelf, row, cx)
    }

    fn local_row(&self, shelf: Shelf, id: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let info = self.local_info(id);
        let publisher = id.split_once('.').map_or(id, |parts| parts.0);
        let off = self.disabled_reason(id).is_some();
        let state = if self.explicitly_disabled(id) {
            format!("{publisher}  Disabled")
        } else if off {
            let limits = self.restricted_limits(id);
            let state = if self.refusal(id).is_some() {
                "Not Allowed"
            } else if limits.is_some_and(|limits| limits.wait_for_trust()) {
                say("Restricted")
            } else if limits.is_some_and(|limits| limits.off.is_some()) {
                say("Disabled")
            } else {
                say("Blocked")
            };
            format!("{publisher}  {state}")
        } else {
            match info {
                Some(ext) => format!("{publisher}  v{}", ext.version),
                None => format!("{publisher}  Not loaded"),
            }
        };
        let runtime = self.extension_runtime.get(&id.to_ascii_lowercase());
        let runtime = runtime.filter(|_| !off);
        let corner = if self.is_deprecated(id)
            || runtime.is_some_and(|runtime| runtime.errors > 0 || runtime.status.contains("fail"))
        {
            let color = theme::tint(cx, "problemsWarningIcon.foreground", 0xcca700, 0xbf8803);
            icons::codicon(WARNING).map(|svg| (icon(&svg, 13., color), String::new()))
        } else {
            let time = runtime.and_then(|runtime| runtime.total);
            let mark = icons::codicon(HISTORY).filter(|_| time.is_some());
            mark.map(|svg| {
                let text = format!("{}ms", time.unwrap_or_default());
                (icon(&svg, 12., colors.dim), text)
            })
        };
        let update = self.newer_version(id).is_some() && self.gallery.installing.is_none();
        let ready = self.ready_version(id).is_some();
        let action = update.then(|| {
            let id = id.to_owned();
            let title = if ready { say("Restart") } else { say("Update") };
            self.row_button(title, cx, move |app, w, cx| match ready {
                true => app.apply_updates(w, cx),
                false => app.update_extension(&id, w, cx),
            })
        });
        let action = action.or_else(|| {
            let (title, aim) = self.other_side(id)?;
            let id = id.to_owned();
            let button = self.row_button(title, cx, move |app, w, cx| {
                app.install_on(&id, aim, w, cx);
            });
            Some(button)
        });
        let row = Row {
            id,
            name: info.map_or(id, |ext| &ext.name),
            about: info.map_or("", |ext| &ext.description),
            state,
            known: "",
            corner,
            action,
            dim: off,
        };
        self.extension_row(shelf, row, cx)
    }

    /// A button that never opens the page behind it.
    fn row_button(
        &self,
        title: impl Into<SharedString>,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> gpui::AnyElement {
        let title = title.into();
        let colors = theme::extension_button(cx, true);
        let busy = self.gallery.installing.is_some();
        let button = row()
            .id("row-button")
            .named(Role::Button, title.clone())
            .h(px(18.))
            .px(px(7.))
            .flex_shrink_0()
            .rounded(px(2.))
            .text_size(px(11.))
            .filled(colors)
            .child(title)
            .when(busy, |s| s.opacity(0.5))
            .when(!busy, |s| {
                s.cursor_pointer()
                    .hover(|s| s.bg(rgb(colors.button_hover)))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        run(app, w, cx);
                    }))
            });
        let button = match busy {
            true => button,
            false => self.in_row("action", button, cx),
        };
        button.into_any_element()
    }

    /// What all rows do: a click opens the page, and a right click the menu.
    fn row_base(&self, shelf: Shelf, id: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let state = &self.gallery.shelves;
        let chosen = match &state.selected {
            Some((own, row)) => *own == shelf && row == id,
            None => self.previewing(id, !shelf.remote()),
        };
        let [open, menu] = [0; 2].map(|_| id.to_owned());
        row()
            .id(SharedString::from(format!("{}-{id}", shelf.id())))
            .w_full()
            .h(px(shelf.row_height()))
            .px(px(12.))
            .gap(px(10.))
            .overflow_hidden()
            .cursor_pointer()
            .role(Role::TreeItem)
            .aria_selected(chosen)
            .follows(chosen, self)
            .when(chosen, |s| s.chosen(colors))
            .hover(|s| s.hovered(colors))
            .tooltip(Self::show_card(self.extension_card(shelf, id)))
            .tooltip_show_delay(tip_delay::delay())
            .on_click(cx.listener(move |app, _, w, cx| app.open_shelf_row(shelf, &open, w, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &gpui::MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.gallery.shelves.selected = Some((shelf, menu.clone()));
                    app.extension_menu(&menu, false, event.position, w, cx);
                    cx.notify();
                }),
            )
    }

    fn extension_row(&self, shelf: Shelf, item: Row, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let width = self.side_width(Sidebar::Extensions);
        let page = match self.tabs.get(self.active) {
            Some(Tab::Extension(page)) if page.listing.id.eq_ignore_ascii_case(item.id) => {
                page.icon()
            }
            _ => None,
        };
        let own = self.gallery.icons.get(item.id);
        let logo = match own.filter(|_| !shelf.remote()).or(page) {
            Some(image) => gpui::img(image)
                .size(px(36.))
                .flex_shrink_0()
                .into_any_element(),
            None => icon(icons::EXTENSIONS, 32., colors.dim).into_any_element(),
        };
        let menu = item.id.to_owned();
        let gear = self.product_icons.get("gear", icons::SETTINGS_GEAR);
        let gear = tool_button("manage-extension", "Manage", cx)
            .size(px(20.))
            .child(icon(gear, 14., colors.dim))
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                cx.stop_propagation();
                app.gallery.shelves.selected = Some((shelf, menu.clone()));
                app.extension_menu(&menu, false, event.position(), w, cx);
                cx.notify();
            }));
        let gear = self.in_row("manage", gear, cx);
        let small = || div().text_size(px(11.)).text_color(rgb(colors.dim));
        self.row_base(shelf, item.id, cx)
            .says(roles::words([
                item.name,
                &item.state,
                item.known,
                item.about,
            ]))
            .when(width >= 230., |s| {
                s.child(
                    row()
                        .w(px(36.))
                        .flex_shrink_0()
                        .justify_center()
                        .when(item.dim, |s| s.opacity(0.5))
                        .child(logo),
                )
            })
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(1.))
                    .child(
                        row()
                            .gap(px(5.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(item.name.to_owned()),
                            )
                            .when_some(item.corner.filter(|_| width >= 200.), |s, (svg, text)| {
                                s.child(
                                    row()
                                        .flex_shrink_0()
                                        .gap(px(3.))
                                        .child(svg)
                                        .child(small().child(text)),
                                )
                            }),
                    )
                    .child(div().truncate().child(match item.about {
                        "" => " ".to_owned(),
                        about => about.to_owned(),
                    }))
                    .child(
                        row()
                            .h(px(20.))
                            .gap(px(5.))
                            .child(small().flex_1().min_w_0().truncate().child(item.state))
                            .children(item.action)
                            .children(self.has_extension(item.id).then_some(gear)),
                    ),
            )
    }

    /// Only the ID is known, until someone looks it up on Open VSX.
    fn recommendation_row(&self, shelf: Shelf, id: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let (publisher, name) = id.split_once('.').unwrap_or(("", id));
        self.row_base(shelf, id, cx)
            .says(roles::words([name, publisher]))
            .child(icon(icons::EXTENSIONS, 22., colors.dim))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name.to_owned()),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(11.))
                            .text_color(rgb(colors.dim))
                            .child(publisher.to_owned()),
                    ),
            )
            .child(icon(icons::SEARCH, 14., colors.dim))
    }
}
