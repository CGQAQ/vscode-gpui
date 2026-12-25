//! The bar above a page, the list below its address, and what an empty tab
//! shows.
use super::*;
use crate::workbench::locale::{Input, NativeMenu};
use crate::workbench::parts::ByKey;
use crate::workbench::view::roles::{self, Spoken as _};
use crate::{
    theme::Marks as _,
    workbench::view::{icon, tool_button, webview_cutout, with_keys},
};
use gpui::{Div, Role, Stateful, StatefulInteractiveElement as _, deferred, div, img, px, rgb};
use gpui_kit::component::input::{Escape, MoveDown, MoveUp};
use suggest::{Icon, Row};

fn row() -> Div {
    div().flex().flex_row().items_center()
}

fn col() -> Div {
    div().flex().flex_col()
}

impl Workbench {
    pub(super) fn drawn(&self, (name, glyph): (&str, char), size: f32, tint: u32) -> gpui::Svg {
        icon(
            self.product_icons.get(name, icons::drawn(glyph)),
            size,
            tint,
        )
    }

    fn row_icon(&self, picture: &Icon, tint: u32) -> gpui::AnyElement {
        match picture {
            Icon::Drawn(name, glyph) => self.drawn((name, *glyph), 16., tint).into_any_element(),
            Icon::Picture(image) => img(image.clone())
                .size(px(16.))
                .flex_shrink_0()
                .into_any_element(),
        }
    }

    /// The icon on the tab, which tells that a page loads.
    pub(in crate::workbench) fn browser_icon(&self, page: &Page, tint: u32) -> gpui::AnyElement {
        if page.loads_now() {
            return self
                .drawn(("loading", '\u{eb19}'), 16., tint)
                .into_any_element();
        }
        let picture = page.icon().map_or(suggest::GLOBE, Icon::Picture);
        self.row_icon(&picture, tint)
    }

    pub(super) fn bar_button(
        &self,
        page: &Page,
        command: &'static str,
        title: &'static str,
        picture: (&str, char),
        enabled: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let id = page.id.clone();
        let tint = if enabled { colors.text } else { colors.dim };
        let button = tool_button((command, page.address.entity_id().as_u64()), title, cx)
            .child(self.drawn(picture, 16., tint));
        if !enabled {
            return button.opacity(0.5).cursor_default();
        }
        button.on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
            // Alt asks the server for the page again.
            let command = match command {
                RELOAD if event.modifiers().alt => HARD_RELOAD,
                command => command,
            };
            app.browser_action(&id, command, w, cx);
        }))
    }

    /// The size that was just chosen.
    fn zoom_pill(&self, page: &Page, cx: &gpui::App) -> Option<Div> {
        let (larger, _) = page.zoomed.as_ref()?;
        let colors = theme::palette(cx);
        let picture = match larger {
            true => ("zoom-in", '\u{eb81}'),
            false => ("zoom-out", '\u{eb82}'),
        };
        Some(
            row()
                .flex_shrink_0()
                .gap(px(4.))
                .px(px(7.))
                .h(px(22.))
                .rounded(px(11.))
                .bg(rgb(colors.input))
                .border_1()
                .border_color(rgb(colors.input_border))
                .text_size(px(12.))
                .child(self.drawn(picture, 14., colors.text))
                .child(zoom::percent(page.zoom)),
        )
    }

    /// The commands that have no button of their own.
    fn show_bar_menu(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(ix) = self.browser_index(id) else {
            return;
        };
        if ix != self.active {
            self.activate(ix, w, cx);
        }
        let Some(page) = self.browser_page(id) else {
            return;
        };
        let has_url = page.url != BLANK;
        let shown = has_url && page.failure.is_none();
        let can_zoom = |larger| shown && page.next_zoom(larger).is_some();
        let (larger, smaller) = (can_zoom(true), can_zoom(false));
        let clear = match page.shared.kind {
            storage::Kind::Global => ("Clear Storage (Global)", CLEAR_GLOBAL),
            storage::Kind::Workspace => ("Clear Storage (Workspace)", CLEAR_WORKSPACE),
            storage::Kind::Ephemeral => ("Clear Storage (Ephemeral)", CLEAR_PRIVATE),
        };
        let emulated = page.emulated.is_some();
        let follows = page.file.is_some().then(|| self.refreshes(page));
        let star = match self.is_favorite(&page.url) {
            true => "Remove from Favorites",
            false => "Add to Favorites",
        };
        let run = |id: &'static str| Box::new(Cmd(id));
        let mut menu = NativeMenu::new()
            .menu("New Tab", run(NEW))
            .menu("Quick Open Browser Tab...", run(LIST))
            .separator()
            .menu("Hard Reload", run(HARD_RELOAD));
        if let Some(on) = follows {
            menu = menu.menu_with_check("Refresh Automatically", on, run(FOLLOW));
        }
        menu = menu
            .menu_with_disabled("Open in External Browser", !has_url, run(OUTSIDE))
            .separator()
            .menu_with_disabled("Find in Page", !shown, run(FIND))
            .menu_with_disabled("Zoom In", !larger, run(ZOOM_IN))
            .menu_with_disabled("Zoom Out", !smaller, run(ZOOM_OUT))
            .menu_with_disabled("Reset Zoom", !shown, run(ZOOM_RESET));
        if offers(DEVICE) {
            menu = menu.menu_with_check("Device Emulation", emulated, run(DEVICE));
        }
        menu = menu
            .separator()
            .menu("History", run(HISTORY))
            .menu_with_disabled(star, !has_url, run(FAVORITE));
        if offers(RIGHTS) {
            menu = menu.menu_with_disabled("Site Permissions", !has_url, run(RIGHTS));
        }
        let menu = menu
            .menu(clear.0, run(clear.1))
            .separator()
            .menu("Browser Settings", run(SETTINGS));
        self.open_menu_of("browser-more", menu, w, cx);
    }

    fn suggestion(
        &self,
        id: &str,
        ix: usize,
        item: &Row,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let (text, dim) = match active {
            true => (colors.active_text, colors.active_text),
            false => (colors.text, colors.dim),
        };
        let button = item.extra.clone().map(|extra| {
            let id = id.to_owned();
            tool_button(("suggestion-button", ix), extra.tip(), cx)
                .when(!active, |s| {
                    s.invisible().group_hover("suggestion", |s| s.visible())
                })
                .child(self.drawn(extra.picture(), 14., text))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.press_suggestion(&id, extra.clone(), w, cx);
                }))
        });
        let (id, act) = (id.to_owned(), item.act.clone());
        row()
            .id(("suggestion", ix))
            .role(Role::ListBoxOption)
            .says(roles::words([&item.title, &item.detail]))
            .aria_selected(active)
            .group("suggestion")
            .h(px(24.))
            .px(px(7.))
            .gap(px(7.))
            .rounded(px(3.))
            .cursor_pointer()
            .text_color(rgb(text))
            .when(active, |s| s.bg(rgb(colors.active)).outlined(colors))
            .when(!active, |s| s.hover(|s| s.chosen(colors)))
            .child(self.row_icon(&item.icon, text))
            .child(div().min_w_0().truncate().child(item.title.clone()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .text_color(rgb(dim))
                    .child(item.detail.clone()),
            )
            .children(button)
            .on_click(
                cx.listener(move |app, _, w, cx| app.take_suggestion(&id, act.clone(), w, cx)),
            )
    }

    fn address_list(&self, page: &Page, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let list = page.list.as_ref().filter(|list| !list.rows.is_empty())?;
        let colors = theme::palette(cx);
        let mut rows = vec![];
        for (ix, item) in list.rows.iter().enumerate() {
            let line = self.suggestion(&page.id, ix, item, list.active == Some(ix), cx);
            // The heading belongs to its first row, so that rows keep their numbers.
            let heading = item.group.map(|name| {
                div()
                    .px(px(7.))
                    .pt(px(6.))
                    .pb(px(2.))
                    .when(ix > 0, |s| {
                        s.mt(px(4.)).border_t_1().border_color(rgb(colors.border))
                    })
                    .text_size(px(11.))
                    .text_color(rgb(colors.dim))
                    .child(name)
            });
            rows.push(col().children(heading).child(line));
        }
        let shown = col()
            .id("suggestions")
            .named(Role::ListBox, "Suggestions")
            .aria_size_of_set(list.rows.len())
            .absolute()
            .top(px(30.))
            .left_0()
            .right_0()
            .p(px(4.))
            .max_h(px(380.))
            .overflow_y_scroll()
            .track_scroll(&list.scroll)
            .bg(rgb(colors.picker))
            .rounded(px(5.))
            .border_1()
            .border_color(rgb(colors.input_border))
            .shadow_lg()
            .occlude()
            // The address keeps the keyboard.
            .on_mouse_down(gpui::MouseButton::Left, |_, w, _| w.prevent_default())
            .children(rows);
        Some(
            deferred(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .child(shown.children(webview_cutout(cx))),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    fn address_field(&self, page: &Page, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let id = || page.id.clone();
        let favorite = page.url != BLANK && self.is_favorite(&page.url);
        let star = match favorite {
            true => ("Remove from Favorites", ("star-full", '\u{eb59}')),
            false => ("Add to Favorites", ("star-empty", '\u{ea6a}')),
        };
        let (up, down, leave, press) = (id(), id(), id(), id());
        div()
            .relative()
            .flex_1()
            .min_w_0()
            .mx(px(5.))
            .capture_action(cx.listener(move |app, _: &MoveUp, _, cx| {
                cx.stop_propagation();
                app.step_address(&up, true, cx);
            }))
            .capture_action(cx.listener(move |app, _: &MoveDown, _, cx| {
                cx.stop_propagation();
                app.step_address(&down, false, cx);
            }))
            .capture_action(cx.listener(move |app, _: &Escape, w, cx| {
                cx.stop_propagation();
                app.leave_address(&leave, w, cx);
            }))
            // The first click selects the address, to type another one.
            .capture_any_mouse_down(cx.listener(move |app, _, w, cx| {
                if let Some(page) = app.browser_page_mut(&press) {
                    page.fresh = !page.address.focus_handle(cx).is_focused(w);
                }
            }))
            .capture_any_mouse_up({
                let id = id();
                cx.listener(move |app, _, w, cx| app.settle_click(&id, w, cx))
            })
            .child(
                Input::new(&page.address)
                    .field(colors)
                    .h(px(28.))
                    .when_some(self.security_mark(page, cx), |input, mark| {
                        input.prefix(mark)
                    })
                    .when(page.url != BLANK, |input| {
                        input.suffix(self.bar_button(page, FAVORITE, star.0, star.1, true, cx))
                    }),
            )
            .children(self.address_list(page, cx))
            .children(self.security_note(page, cx))
    }

    fn settle_click(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        if !std::mem::take(&mut page.fresh) {
            return;
        }
        let address = page.address.clone();
        // The field has to see the end of the click first.
        w.defer(cx, move |w, cx| {
            address.update(cx, |field, cx| {
                if field.selected_range().is_empty() && field.focus_handle(cx).is_focused(w) {
                    field.set_selected_range(0..field.value().len(), cx);
                }
            });
        });
    }

    /// The button next to the tabs, while the editor has a page.
    pub(in crate::workbench) fn page_file_button(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let path = self.shown_page_file()?;
        let colors = theme::palette(cx);
        Some(
            tool_button(OPEN_FILE, "Open in Integrated Browser", cx)
                .child(self.drawn(("globe", '\u{eb01}'), 16., colors.text))
                .on_click(cx.listener(move |app, _, w, cx| app.open_page_file(&path, w, cx))),
        )
    }

    /// The button in the title bar.
    pub(in crate::workbench) fn browser_button(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let shown = self.settings.get("workbench.browser.showInTitleBar", "");
        let shown = HERE && shown.as_bool().unwrap_or_else(|| self.has_browsers());
        let colors = theme::palette(cx);
        shown.then(|| {
            tool_button("browser-button", "Browser", cx)
                .mr(px(3.))
                .child(self.drawn(("globe", '\u{eb01}'), 16., colors.text))
                .on_click(cx.listener(|app, _, w, cx| app.browser_command(OPEN_OR_LIST, w, cx)))
                .by_key(self, cx)
        })
    }

    fn empty_browser(&self, cx: &gpui::App) -> Div {
        let colors = theme::palette(cx);
        col()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .child(self.drawn(("globe", '\u{eb01}'), 48., colors.dim))
            .child(div().text_size(px(20.)).child("Browser"))
            .child(
                div()
                    .text_color(rgb(colors.dim))
                    .child("Enter a URL above to get started."),
            )
    }

    pub(in crate::workbench) fn browser_view(
        &self,
        page: &Page,
        area: Div,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let (back, forward) = page.ways;
        let kept = page.failure.as_ref().is_some_and(|failure| failure.kept);
        let back = back || (kept && page.has_page());
        let follows = self.refreshes(page);
        let load = match page.loading.is_some() {
            true => self.bar_button(page, STOP, "Stop", ("close", '\u{ea76}'), true, cx),
            false => {
                let (picture, title) = match follows {
                    true => (("sync", '\u{ea77}'), "Reload (Automatic Refresh Enabled)"),
                    false => (
                        ("refresh", '\u{eb37}'),
                        with_keys(
                            "Reload (⌥Click for Hard Reload)",
                            "Reload (Alt+Click for Hard Reload)",
                        ),
                    ),
                };
                let enabled = page.url != BLANK;
                self.bar_button(page, RELOAD, title, picture, enabled, cx)
            }
        };
        let id = page.id.clone();
        let more = tool_button(
            ("browser-more", page.address.entity_id().as_u64()),
            "More Actions...",
            cx,
        )
        .child(self.drawn(("ellipsis", '\u{ea7c}'), 16., colors.text))
        .on_click(cx.listener(move |app, _, w, cx| app.show_bar_menu(&id, w, cx)));
        let bar = row()
            .flex_shrink_0()
            .h(px(40.))
            .px(px(7.))
            .gap(px(3.))
            .border_b_1()
            .border_color(rgb(colors.border))
            .child(self.bar_button(page, BACK, "Go Back", ("arrow-left", '\u{ea9b}'), back, cx))
            .child(self.bar_button(
                page,
                FORWARD,
                "Go Forward",
                ("arrow-right", '\u{ea9c}'),
                forward,
                cx,
            ))
            .child(load)
            .child(self.address_field(page, cx))
            .children(self.zoom_pill(page, cx))
            .children(offers(TOOLS).then(|| {
                let shown = page.url != BLANK && page.failure.is_none();
                let picture = ("tools", '\u{eb6d}');
                self.bar_button(page, TOOLS, "Developer Tools", picture, shown, cx)
            }))
            .child(more);
        // What stands in for a page has its keyboard too.
        let instead = match &page.failure {
            Some(failure) => Some(self.failure_view(page, failure, cx).into_any_element()),
            None if page.is_new() => Some(self.empty_browser(cx).into_any_element()),
            None => None,
        };
        let content = match instead {
            Some(content) => div()
                .size_full()
                .track_focus(&page.browser.focus_handle(cx))
                .child(content)
                .into_any_element(),
            None => match self.device_view(page, cx) {
                Some(view) => view.into_any_element(),
                None => page.browser.element(),
            },
        };
        let finder = self.finder_bar(page, cx);
        area.key_context(match finder {
            Some(_) => "IntegratedBrowser BrowserFound",
            None => "IntegratedBrowser",
        })
        .on_action(cx.listener(Self::run_page_act))
        .child(bar)
        .children(self.device_bar(page, cx))
        .children(finder)
        .child(div().flex_1().min_h_0().size_full().child(content))
    }
}
