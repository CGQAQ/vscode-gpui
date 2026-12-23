//! The bar with an icon for each view of the primary side bar.
use super::*;
use gpui::App;
use parts::{Container, Items, run};
use view_locations::{Side, Stack};

struct Look<'a> {
    title: String,
    art: Art<'a>,
    badge: Option<u64>,
}

enum Art<'a> {
    Glyph(std::borrow::Cow<'a, [u8]>),
    Picture(std::sync::Arc<gpui::Image>),
}

impl Workbench {
    /// A container has a picture of its own. So does a view that was moved.
    fn stack_look(&self, id: &str, cx: &App) -> Look<'_> {
        let layout = &self.view_locations;
        let icons = &self.product_icons;
        let stack = (self.stacks(Side::Primary).into_iter())
            .find(|stack| stack.id == id)
            .unwrap_or_else(|| Stack::alone(id));
        let origin = layout.came_from(id);
        let origin = origin.map(|kind| Container::Side(kind.sidebar()));
        let chosen = self.stack_art(id);
        let named = chosen.and_then(|art| icons.glyph(art.icon_id.as_deref(), art.icon));
        let tree = match self.loaded_view(id) {
            Some(loaded) => matches!(loaded, view_locations::Loaded::Tree(_)),
            None => layout.contribution(id).is_none_or(|view| view.tree),
        };
        let art = match (named, chosen.and_then(|art| self.picture(art))) {
            (Some(glyph), _) => Art::Glyph(glyph.into()),
            (None, Some(menus::TitleArt::Glyph(glyph))) => Art::Glyph(glyph.as_slice().into()),
            (None, Some(menus::TitleArt::Images(images))) => {
                Art::Picture(toolbar_image(images.clone(), cx))
            }
            (None, None) => match &origin {
                Some(origin) => self.container_look(origin, cx).art,
                None if tree => Art::Glyph(icons.get("folder-opened", icons::FOLDER_OPENED).into()),
                None => Art::Glyph(icons.get("preview", icons::PREVIEW).into()),
            },
        };
        let badge = self.stack_badge(&stack);
        Look {
            title: self.with_badges(self.stack_heading(&stack), &stack),
            art,
            badge: (badge > 0).then_some(badge),
        }
    }

    fn with_badges(&self, title: String, stack: &Stack) -> String {
        let badges = (stack.views.iter()).filter_map(|view| self.view_badge(view));
        badges.fold(title, |title, badge| match badge.tooltip.as_str() {
            "" => title,
            text => format!("{title} - {text}"),
        })
    }

    fn container_look(&self, container: &Container, cx: &App) -> Look<'_> {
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
            Container::Side(side) => (self.side_title(title, *side), self.side_badge(*side)),
            Container::Views(_) => (title, None),
        };
        Look {
            title,
            art: Art::Glyph(glyph.into()),
            badge,
        }
    }

    fn side_title(&self, title: String, side: Sidebar) -> String {
        match side.builtin() {
            Some(kind) => self.with_badges(title, &self.view_locations.guests(kind)),
            None => title,
        }
    }

    /// What a built-in container and the views of extensions in it count.
    pub(in crate::workbench) fn side_badge(&self, side: Sidebar) -> Option<u64> {
        let guests = self.view_locations.guests(side.builtin()?);
        let own = match side {
            Sidebar::Git => self.scm_count(),
            _ => 0,
        };
        Some(own.saturating_add(self.stack_badge(&guests))).filter(|count| *count > 0)
    }

    fn activity(
        &self,
        container: Container,
        items: &Items,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let Look { title, art, badge } = self.container_look(&container, cx);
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
        let art = match art {
            Art::Glyph(glyph) => icon(&glyph, 24., tint).into_any_element(),
            Art::Picture(image) => gpui::img(image)
                .size(px(24.))
                .flex_shrink_0()
                .when(!active, |s| s.opacity(0.6))
                .into_any_element(),
        };
        let press = run(move |app, w, cx| {
            if active {
                app.command(&Cmd("sidebar"), w, cx);
            } else {
                app.show_container(&container, w, cx);
            }
        });
        let item = row()
            .w_full()
            .h(px(48.))
            .relative()
            .border_l_2()
            .border_color(rgb(if active {
                colors.accent
            } else {
                colors.activity
            }))
            .pr(px(2.))
            .justify_center()
            .text_color(rgb(tint))
            .child(art)
            .when_some(badge, |s, count| {
                s.child(
                    count_badge(count, colors)
                        .absolute()
                        .right(px(5.))
                        .bottom(px(6.)),
                )
            });
        items
            .add(id, item, press, cx)
            .hover(|s| s.text_color(rgb(colors.activity_text)))
            .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
            .when_some(views, |s, id| tree_drag::rail(s, id, cx))
    }

    pub(super) fn activities(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let rail = col()
            .w(px(self.activity_width()))
            .flex_shrink_0()
            .relative()
            .border_r_1()
            .bg(rgb(colors.activity))
            .border_color(rgb(colors.border))
            .track_focus(&self.parts.activity.focus)
            .capture_any_mouse_down(|_, w, _| w.prevent_default())
            .on_key_down(cx.listener(Self::activity_key))
            .children(self.compact_menu(window, cx));
        let ring = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
        // The keyboard starts on the view that is shown, also after Tab.
        if self.parts.activity.focus.is_focused(window) && !self.parts.activity.selected() {
            let shown = self.shown_container();
            let shown = (self.containers().iter())
                .find(|container| **container == shown)
                .map(|container| self.container_id(container));
            self.parts.activity.at = shown;
        }
        let containers = self.containers();
        let bar = &self.parts.activity;
        if bar.focus.is_focused(window)
            && let Some(at) = &bar.at
            && let Some(ix) = (containers.iter()).position(|c| self.container_id(c) == *at)
        {
            bar.scroll.scroll_to_item(ix);
        }
        let items = self.parts.activity.draw(ring, 0., window);
        let views: Vec<_> = (containers.into_iter())
            .map(|container| self.activity(container, &items, cx))
            .collect();
        let gear = self
            .product_icons
            .get("settings-gear", icons::SETTINGS_GEAR);
        let settings = row()
            .h(px(48.))
            .justify_center()
            .text_color(rgb(colors.activity_dim))
            .child(icon(gear, 24., colors.activity_dim));
        let press = run(|app, w, cx| app.command(&Cmd("settings"), w, cx));
        let settings = items
            .add("manage", settings, press, cx)
            .hover(|s| s.text_color(rgb(colors.activity_text)))
            .tooltip(|w, cx| Tooltip::new("Settings").build(w, cx));
        // Icons of extensions may need more room than there is.
        let views = col()
            .id("activity-views")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.parts.activity.scroll)
            .children(views.into_iter().map(|view| view.flex_shrink_0()));
        rail.child(views).child(settings).children(items.finish())
    }
}
