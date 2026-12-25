//! The bar with an icon for each view of a side bar.
use super::*;
use arrangement::{ActivityBar, ICONS_COMPACT, ICONS_DEFAULT};
use gpui::App;
use parts::{Container, Items, run};
use test_view::Sign;
use view_locations::{Builtin, Side, Stack};

pub(super) struct Look<'a> {
    pub title: String,
    pub art: Art<'a>,
    pub badge: Option<Badge>,
}

/// What stands at the icon of a view.
#[derive(Clone, Copy)]
pub(super) enum Badge {
    Count(u64),
    /// Its extension works.
    Clock,
    /// Tests run.
    Runs,
    /// Tests run again after each change.
    Watches,
}

impl Badge {
    pub fn count(self) -> Option<u64> {
        match self {
            Self::Count(count) => Some(count),
            Self::Clock | Self::Runs | Self::Watches => None,
        }
    }
}

pub(super) enum Art<'a> {
    Glyph(std::borrow::Cow<'a, [u8]>),
    Picture(std::sync::Arc<gpui::Image>),
}

/// The colors of the icons in a side bar.
struct Inks {
    active: u32,
    back: gpui::Rgba,
    line: gpui::Rgba,
    dim: u32,
}

impl Inks {
    fn new(cx: &App) -> Self {
        let back = theme::palette(cx).sidebar;
        let active = theme::tint(cx, "activityBarTop.foreground", 0xe7e7e7, 0x424242);
        let faint = |alpha: u32| active << 8 | alpha;
        let key = "activityBarTop.inactiveForeground";
        let dim = theme::ink(cx, key, faint(0x99), faint(0xbf));
        Self {
            active,
            back: theme::line(cx, "activityBarTop.activeBackground"),
            line: theme::line(cx, "activityBarTop.activeBorder"),
            dim: theme::over(dim, back),
        }
    }
}

impl Art<'_> {
    pub fn draw(self, size: f32, tint: u32, active: bool) -> gpui::AnyElement {
        match self {
            Self::Glyph(glyph) => icon(&glyph, size, tint).into_any_element(),
            Self::Picture(image) => gpui::img(image)
                .size(px(size))
                .flex_shrink_0()
                .when(!active, |s| s.opacity(0.6))
                .into_any_element(),
        }
    }
}

impl Workbench {
    /// The name of the view in the primary side bar.
    pub(super) fn shown_title(&self, cx: &App) -> String {
        self.container_look(&self.shown_container(), cx).title
    }

    /// A container has a picture of its own. So does a view that was moved.
    pub(super) fn stack_look(&self, id: &str, cx: &App) -> Look<'_> {
        let layout = &self.view_locations;
        let icons = &self.product_icons;
        let stack = self.stack_named(id).unwrap_or_else(|| Stack::alone(id));
        // A container without views of its own looks like its first one.
        let face = layout.face(&stack);
        let tab = match face {
            Some(view) => Bottom::of_view(view),
            None => Bottom::named(id),
        };
        let origin = face.and_then(|view| layout.came_from(view));
        let origin = origin.map(|kind| Container::Side(kind.sidebar()));
        let view = face.map_or(id, |view| view);
        let tree = match self.loaded_view(view) {
            Some(loaded) => matches!(loaded, view_locations::Loaded::Tree(_)),
            None => layout.contribution(view).is_none_or(|view| view.tree),
        };
        let chosen = self.stack_art(&stack);
        let chosen = chosen.and_then(|art| self.drawn_art(art, cx));
        let art = chosen.unwrap_or_else(|| match (tab, &origin) {
            (Some(tab), _) => Art::Glyph(panel::glyph(icons, tab).into()),
            (_, Some(origin)) => self.container_look(origin, cx).art,
            _ if tree => Art::Glyph(icons.get("folder-opened", icons::FOLDER_OPENED).into()),
            _ => Art::Glyph(icons.get("preview", icons::PREVIEW).into()),
        });
        let badge = match layout.counts(id) {
            true => self.stack_badge(&stack),
            false => 0,
        };
        Look {
            title: self.with_badges(self.stack_heading(&stack), &stack),
            art,
            badge: self.badge_or_clock(
                Some(badge).filter(|badge| *badge > 0),
                stack.views.iter().map(String::as_str).chain([id]),
            ),
        }
    }

    fn drawn_art(&self, art: &host::ViewArt, cx: &App) -> Option<Art<'_>> {
        let named = (self.product_icons).glyph(art.icon_id.as_deref(), art.icon);
        if let Some(glyph) = named {
            return Some(Art::Glyph(glyph.into()));
        }
        Some(match self.picture(art)? {
            menus::TitleArt::Glyph(glyph) => Art::Glyph(glyph.as_slice().into()),
            menus::TitleArt::Images(images) => Art::Picture(toolbar_image(images.clone(), cx)),
        })
    }

    /// The picture of one view, or else that of its container.
    pub(super) fn view_art(&self, view: &str, cx: &App) -> Art<'_> {
        let layout = &self.view_locations;
        if let Some(tab) = Bottom::of_view(view) {
            return Art::Glyph(panel::glyph(&self.product_icons, tab).into());
        }
        let own = (layout.contribution(view)).and_then(|view| view.art.as_ref());
        let art = own.or_else(|| layout.origin(view)?.art.as_ref());
        let drawn = art.and_then(|art| self.drawn_art(art, cx));
        let window = || icons::drawn('\u{eb7f}');
        drawn.unwrap_or_else(|| Art::Glyph(self.product_icons.get("window", window()).into()))
    }

    fn with_badges(&self, title: String, stack: &Stack) -> String {
        let badges = (stack.views.iter()).filter_map(|view| self.view_badge(view));
        badges.fold(title, |title, badge| match badge.tooltip.as_str() {
            "" => title,
            text => format!("{title} - {text}"),
        })
    }

    pub(super) fn container_look(&self, container: &Container, cx: &App) -> Look<'_> {
        let icons = &self.product_icons;
        // A theme can replace the icon of a view, or else the general one.
        let own = |view, name, glyph| icons.get(view, icons.get(name, glyph));
        let (title, glyph) = match container {
            Container::Side(Sidebar::Explorer) => (
                "Explorer".to_owned(),
                own("explorer-view-icon", "files", icons::FILES),
            ),
            Container::Side(Sidebar::Search) => {
                let glyph = icons.get("search", icons::SEARCH);
                let glyph = own("search-view-icon", "search-large", glyph);
                ("Search".to_owned(), glyph)
            }
            Container::Side(Sidebar::Git) => (
                "Source Control".to_owned(),
                own(
                    "source-control-view-icon",
                    "source-control",
                    icons::SOURCE_CONTROL,
                ),
            ),
            Container::Side(Sidebar::Debug) => (
                "Run and Debug".to_owned(),
                own("run-view-icon", "debug-alt", debug::ICON),
            ),
            Container::Side(Sidebar::Extensions) => (
                "Extensions".to_owned(),
                own("extensions-view-icon", "extensions", icons::EXTENSIONS),
            ),
            Container::Side(Sidebar::Testing) => (
                "Testing".to_owned(),
                own("test-view-icon", "beaker", testing::ICON),
            ),
            Container::Side(Sidebar::Hierarchy) => (
                (self.hierarchy.as_ref())
                    .map(|view| view.page.title().to_owned())
                    .unwrap_or_default(),
                hierarchy_view::glyph(),
            ),
            Container::Side(Sidebar::Empty | Sidebar::Views) => (String::new(), icons::PREVIEW),
            Container::Views(id) => return self.stack_look(id, cx),
        };
        let (title, badge) = match container {
            Container::Side(side) => {
                let title = say(&title).to_owned();
                let views = side.builtin().map(Builtin::container);
                let guests = (side.builtin()).map(|kind| self.view_locations.guests(kind).views);
                let guests = guests.iter().flatten().map(String::as_str);
                let badge = self.badge_or_clock(self.side_badge(*side), guests.chain(views));
                let badge = badge.or_else(|| match self.test_sign() {
                    _ if *side != Sidebar::Testing => None,
                    Sign::Runs => Some(Badge::Runs),
                    Sign::Watches => Some(Badge::Watches),
                    _ => None,
                });
                (self.side_title(title, *side), badge)
            }
            Container::Views(_) => (title, None),
        };
        Look {
            title,
            art: Art::Glyph(glyph.into()),
            badge,
        }
    }

    fn badge_or_clock<'a>(
        &self,
        count: Option<u64>,
        views: impl IntoIterator<Item = &'a str>,
    ) -> Option<Badge> {
        let clock = || self.works(views).then_some(Badge::Clock);
        count.map(Badge::Count).or_else(clock)
    }

    /// The badge at an icon.
    pub(super) fn drawn_badge(&self, badge: Badge, colors: theme::Palette) -> Div {
        let (name, glyph) = match badge {
            Badge::Count(count) => return bar_badge(count, colors),
            Badge::Clock => ("clock", '\u{ea82}'),
            Badge::Runs => ("loading", '\u{eb19}'),
            Badge::Watches => ("testing-continuous-is-on", '\u{ea70}'),
        };
        let glyph = self.product_icons.get(name, icons::drawn(glyph));
        bar_clock(icon(glyph, 10., colors.badge_text), colors)
    }

    fn side_title(&self, title: String, side: Sidebar) -> String {
        let title = match side {
            Sidebar::Extensions => match self.extension_badge().1 {
                text if text.is_empty() => title,
                text => format!("{title} - {text}"),
            },
            Sidebar::Testing => match self.test_sign() {
                Sign::None => title,
                Sign::Runs => format!("{title} - {}", say("Tests are running")),
                Sign::Count(_, text) => format!("{title} - {}", phrase(&text)),
                Sign::Watches => {
                    format!("{title} - {}", say("Tests are being watched for changes"))
                }
            },
            _ => title,
        };
        match side.builtin() {
            Some(kind) => self.with_badges(title, &self.view_locations.guests(kind)),
            None => title,
        }
    }

    /// What a built-in container and the views of extensions in it count.
    pub(in crate::workbench) fn side_badge(&self, side: Sidebar) -> Option<u64> {
        let kind = side.builtin();
        if kind.is_some_and(|kind| !self.view_locations.counts(kind.container())) {
            return None;
        }
        let own = match side {
            Sidebar::Git => self.scm_count(),
            Sidebar::Extensions => self.extension_badge().0,
            Sidebar::Testing => match self.test_sign() {
                Sign::Count(count, _) => count,
                _ => 0,
            },
            _ => 0,
        };
        let guests = side.builtin().map(|kind| self.view_locations.guests(kind));
        let guests = guests.map_or(0, |guests| self.stack_badge(&guests));
        Some(own.saturating_add(guests)).filter(|count| *count > 0)
    }

    fn activity(
        &self,
        container: Container,
        items: &Items,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let Look { title, art, badge } = self.container_look(&container, cx);
        let spoken = look_words(&title, badge.and_then(Badge::count));
        let badge = badge.map(|badge| self.drawn_badge(badge, theme::palette(cx)));
        let active = self.sidebar_visible && container == self.shown_container();
        let tint = if active {
            colors.activity_text
        } else {
            colors.activity_dim
        };
        let id = self.container_id(&container);
        let views = match &container {
            // Only a container with views of extensions takes their drags.
            Container::Side(side) => (side.builtin())
                .map(|kind| self.view_locations.guests(kind))
                .filter(|stack| !stack.views.is_empty())
                .map(|stack| stack.id),
            Container::Views(id) => Some(id.clone()),
        };
        let place = bars::container_id(&container);
        let closes = active && self.icon_closes();
        let press = run(move |app, w, cx| {
            if closes {
                app.command(&Cmd("sidebar"), w, cx);
            } else {
                app.show_container(&container, w, cx);
            }
        });
        let item = if self.activity_bar().inside() {
            let inks = Inks::new(cx);
            let tint = if active { inks.active } else { inks.dim };
            icon_tab(art.draw(16., tint, active), active, badge, &inks)
        } else {
            let small = self.compact_icons();
            let line = theme::line(cx, "activityBar.activeBorder");
            let back = theme::line(cx, "activityBar.activeBackground");
            row()
                .w_full()
                .h(px(if small { 28. } else { 48. }))
                .relative()
                .group("activity")
                .children(theme::frame(
                    colors,
                    if small { 2. } else { 6. },
                    active,
                    "activity",
                ))
                .map(|s| match self.side_right() {
                    true => s.border_r_2().pl(px(2.)),
                    false => s.border_l_2().pr(px(2.)),
                })
                .border_color(gpui::transparent_black())
                .when(active, |s| s.border_color(line).bg(back))
                .justify_center()
                .text_color(rgb(tint))
                .child(art.draw(if small { 16. } else { 24. }, tint, active))
                .when_some(badge, |s, badge| {
                    let (right, bottom) = if small { (1., 1.) } else { (5., 6.) };
                    s.child(badge.absolute().right(px(right)).bottom(px(bottom)))
                })
        };
        let item = items
            .add(id, item, press, cx)
            .tab(spoken, active)
            .hover(|s| s.text_color(rgb(colors.activity_text)))
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .tooltip_show_delay(tip_delay::delay())
            .when_some(views, |s, id| tree_drag::rail(s, id, cx));
        match place {
            Some(id) => self.bar_item(item, id, Side::Primary, cx),
            None => item,
        }
    }

    /// Give the keyboard to the icon of the view that is shown.
    fn mark_shown(&mut self, window: &Window) {
        let bar = &self.parts.activity;
        if bar.focus.is_focused(window) && !bar.selected() {
            let shown = self.shown_container();
            let shown = (self.containers().iter())
                .find(|container| **container == shown)
                .map(|container| self.container_id(container));
            self.parts.activity.at = shown;
        }
        let bar = &self.parts.activity;
        if bar.focus.is_focused(window)
            && let Some(at) = &bar.at
            && let Some(ix) =
                (self.containers().iter()).position(|view| self.container_id(view) == *at)
        {
            bar.scroll.scroll_to_item(ix);
        }
    }

    /// The icons at the top or at the bottom of the primary side bar.
    pub(super) fn activity_row(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let containers = self.containers();
        if !self.activity_bar().inside() || self.hides_bar(containers.len()) {
            return None;
        }
        self.mark_shown(window);
        let ring = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
        let items = self.parts.activity.draw(ring, 0., window);
        let views: Vec<_> = (containers.into_iter())
            .map(|container| self.activity(container, &items, cx).flex_shrink_0())
            .collect();
        let row = self
            .icon_row(Side::Primary, cx)
            .id("activity-bar")
            .named(Role::TabList, "Activity Bar")
            .map(|row| self.bar_keys(row, Side::Primary, cx))
            .child(
                row()
                    .id("activity-views")
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .overflow_x_scroll()
                    .track_scroll(&self.parts.activity.scroll)
                    .children(views)
                    .children(self.bar_rest(Side::Primary, cx)),
            );
        Some(row.children(items.finish()))
    }

    /// The icons at the top or at the bottom of the secondary side bar.
    pub(super) fn secondary_row(&self, w: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let count = self.bar(Side::Secondary).len();
        if !self.activity_bar().inside() || self.hides_bar(count) {
            return None;
        }
        let icons = self.secondary_icons(w, cx);
        Some(self.icon_row(Side::Secondary, cx).child(icons))
    }

    pub(super) fn secondary_icons(&self, w: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let ring = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
        let items = self.parts.others.draw(ring, 0., w);
        let inks = Inks::new(cx);
        let native = self.secondary_builtin();
        let shown = self.shown_stack(Side::Secondary).map(|stack| stack.id);
        let mut icons = vec![];
        for view in self.bar_containers(Side::Secondary) {
            let active = match &view {
                Container::Side(side) => native == Some(*side),
                Container::Views(id) => shown.as_ref() == Some(id),
            };
            let Look { title, art, badge } = self.container_look(&view, cx);
            let spoken = look_words(&title, badge.and_then(Badge::count));
            let badge = badge.map(|badge| self.drawn_badge(badge, colors));
            let art = art.draw(16., if active { inks.active } else { inks.dim }, active);
            let id = self.container_id(&view);
            let place = bars::container_id(&view);
            let open = view.clone();
            let item = icon_tab(art, active, badge, &inks)
                .id(SharedString::from(format!("secondary-{id}")))
                .tab(spoken, active)
                .cursor_pointer()
                .flex_shrink_0()
                .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay())
                .on_click(cx.listener(move |app, _, w, cx| app.show_container(&view, w, cx)));
            icons.push(match place {
                Some(id) => {
                    let show = run(move |app, w, cx| app.show_container(&open, w, cx));
                    let item = items.known(id.clone(), item, show);
                    self.bar_item(item, id, Side::Secondary, cx)
                }
                None => item,
            });
        }
        row()
            .id("secondary-icons")
            .named(Role::TabList, "Secondary Side Bar Views")
            .h_full()
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .track_scroll(&self.parts.others.scroll)
            .map(|row| self.bar_keys(row, Side::Secondary, cx))
            .relative()
            .children(icons)
            .children(self.bar_rest(Side::Secondary, cx))
            .children(items.finish())
    }

    fn icon_row(&self, side: Side, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let back = theme::named_color(cx, "activityBarTop.background", colors.sidebar);
        let below = self.activity_bar() == ActivityBar::Bottom;
        let line = [
            "sideBarActivityBarTop.border",
            "sideBarSectionHeader.border",
        ];
        let line = theme::first_line(cx, &line);
        row()
            .h(px(35.))
            .flex_shrink_0()
            .relative()
            .px(px(8.))
            .bg(rgb(back.unwrap_or(colors.sidebar)))
            .map(|s| {
                if below {
                    s.border_t_1()
                } else {
                    s.border_b_1()
                }
            })
            .border_color(line)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, _, w, cx| app.bar_menu(side, None, w, cx)),
            )
    }

    pub(super) fn checked_menu(
        &self,
        entries: impl IntoIterator<Item = (&'static str, &'static str)>,
    ) -> NativeMenu {
        entries
            .into_iter()
            .fold(NativeMenu::new(), |menu, (label, id)| {
                menu.menu_with_check(label, self.layout_checked(id), Box::new(Cmd(id)))
            })
    }

    /// What a right click on the icons or on the title of a side bar offers.
    /// `place` is the container whose icon was clicked.
    pub(super) fn bar_menu(
        &self,
        side: Side,
        place: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = place.map_or_else(NativeMenu::new, |id| self.place_menu(id));
        self.bar_menu_after(menu, side, place.unwrap_or("bar"), w, cx);
    }

    pub(in crate::workbench) fn bar_menu_after(
        &self,
        menu: NativeMenu,
        side: Side,
        about: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let places = ActivityBar::MENU.map(|(label, id, _)| (label, id));
        let mut menu = self.bar_list(side, menu);
        let primary = side == Side::Primary;
        if primary && self.activity_bar() == ActivityBar::Side {
            menu = self.accounts_toggle(menu).separator();
        }
        menu = menu.submenu("Activity Bar Position", self.checked_menu(places));
        if primary && self.activity_bar() == ActivityBar::Side {
            let sizes = [("Default", ICONS_DEFAULT), ("Compact", ICONS_COMPACT)];
            menu = menu.submenu("Activity Bar Size", self.checked_menu(sizes));
        }
        // Icons inside the side bar have no names.
        if !primary && self.activity_bar() == ActivityBar::Side {
            menu = menu.menu(
                labels_title(self.secondary_labels()),
                Box::new(Cmd(arrangement::TOGGLE_SECONDARY_LABELS)),
            );
        }
        let (name, hide) = match primary {
            true => ("Primary", Cmd("sidebar")),
            false => ("Secondary", Cmd("secondary")),
        };
        let to = if self.side_right() == primary {
            "Left"
        } else {
            "Right"
        };
        menu = menu.menu(
            format!("Move {name} Side Bar {to}"),
            Box::new(Cmd(arrangement::TOGGLE_SIDE)),
        );
        if self.side_open(side) {
            menu = menu.menu(format!("Hide {name} Side Bar"), Box::new(hide));
        }
        self.open_menu(about, menu, w, cx);
    }

    pub(super) fn activities(&mut self, window: &Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        self.mark_shown(window);
        let small = self.compact_icons();
        let rail = col()
            .id("activity-bar")
            .named(Role::TabList, "Activity Bar")
            .w(px(self.activity_width()))
            .flex_shrink_0()
            .relative()
            .map(|s| match self.side_right() {
                true => s.border_l_1(),
                false => s.border_r_1(),
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|app, _, w, cx| app.bar_menu(Side::Primary, None, w, cx)),
            )
            .bg(rgb(colors.activity))
            .border_color(theme::line(cx, "activityBar.border"))
            .map(|rail| self.bar_keys(rail, Side::Primary, cx))
            .children(self.compact_menu(window, cx));
        let ring = theme::color(
            cx,
            "activityBar.activeFocusBorder",
            colors.activity,
            colors.accent,
        );
        let containers = self.containers();
        let items = self.parts.activity.draw(ring, 0., window);
        let views: Vec<_> = (containers.into_iter())
            .map(|container| self.activity(container, &items, cx))
            .collect();
        let gear = self
            .product_icons
            .get("settings-gear", icons::SETTINGS_GEAR);
        let profile = self.profiles.mark();
        let (gear, badge) = match profile {
            Some((_, Some(name))) => (profiles::page::glyph(Some(name)), None),
            Some((name, None)) => {
                let letters = name.chars().take(2).flat_map(char::to_uppercase);
                (gear, Some(letters.collect::<String>()))
            }
            None => (gear, None),
        };
        let update = self.update_mark(cx);
        let badge = badge.filter(|_| update.is_none());
        let button = |glyph, id| {
            row()
                .h(px(if small { 28. } else { 48. }))
                .flex_shrink_0()
                .justify_center()
                .relative()
                .text_color(rgb(colors.activity_dim))
                .child(self.place_of(id))
                .child(icon(
                    glyph,
                    if small { 16. } else { 24. },
                    colors.activity_dim,
                ))
        };
        let add = |id: &'static str, item, hint: String, cx: &mut Context<Self>| {
            let press = run(move |app, w, cx| app.account_command(id, w, cx));
            (items.add(id, item, press, cx))
                .says(hint.clone())
                .hover(|s| s.text_color(rgb(colors.activity_text)))
                .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                .tooltip_show_delay(tip_delay::delay())
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.hide_menu(id, w, cx);
                    }),
                )
        };
        let people = self.accounts_shown().then(|| {
            let glyph = (self.product_icons).get("accounts-view-bar-icon", icons::account());
            let (right, bottom) = if small { (1., 1.) } else { (5., 6.) };
            let badge = self.account_badge().map(|count| {
                (count_badge(count, colors).absolute())
                    .right(px(right))
                    .bottom(px(bottom))
            });
            let item = button(glyph, accounts::ACCOUNTS).children(badge);
            add(accounts::ACCOUNTS, item, self.accounts_hint().into(), cx)
        });
        let manage = button(gear, accounts::MANAGE).children(badge.map(|letters| {
            div()
                .absolute()
                .right(px(5.))
                .bottom(px(8.))
                .px(px(3.))
                .rounded(px(3.))
                .text_size(px(9.))
                .line_height(px(13.))
                .bg(theme::line(cx, "profileBadge.background"))
                .text_color(theme::line(cx, "profileBadge.foreground"))
                .child(letters)
        }));
        let manage = manage.children(update.map(|mark| {
            let (right, bottom) = if small { (1., 1.) } else { (5., 6.) };
            mark.absolute().right(px(right)).bottom(px(bottom))
        }));
        let manage = add(accounts::MANAGE, manage, self.manage_hint(cx), cx);
        // Icons of extensions may need more room than there is.
        let views = col()
            .id("activity-views")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.parts.activity.scroll)
            .children(views.into_iter().map(|view| view.flex_shrink_0()))
            .children(self.bar_rest(Side::Primary, cx));
        (rail.child(views).children(people).child(manage)).children(items.finish())
    }
}

/// "Source Control, 3"
fn look_words(title: &str, badge: Option<u64>) -> String {
    let count = badge.map(|count| count.to_string());
    roles::words([title, count.as_deref().unwrap_or_default()])
}

pub(super) fn labels_title(shown: bool) -> &'static str {
    if shown { "Show Icons" } else { "Show Labels" }
}

/// An icon in a row, with a line below the one that is shown.
fn icon_tab(art: gpui::AnyElement, active: bool, badge: Option<Div>, inks: &Inks) -> Div {
    row()
        .h_full()
        .relative()
        .px(px(8.))
        .justify_center()
        .when(active, |s| s.bg(inks.back))
        .child(art)
        .children(badge.map(|badge| badge.absolute().right_0().bottom(px(3.))))
        .when(active, |s| {
            s.child(
                div()
                    .absolute()
                    .left(px(4.))
                    .right(px(4.))
                    .bottom_0()
                    .h(px(1.))
                    .bg(inks.line),
            )
        })
}
