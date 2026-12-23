//! The bar with an icon for each view of the primary side bar.
use super::*;
use parts::{Container, Items, run};

struct Look<'a> {
    title: String,
    glyph: &'a [u8],
    badge: Option<u64>,
}

impl Workbench {
    fn container_look(&self, container: &Container) -> Look<'_> {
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
            Container::Side(Sidebar::Contributed(ix)) => {
                let view = &self.views[*ix];
                return Look {
                    title: view_tooltip(view.title.clone(), view),
                    glyph: icons.get("preview", icons::PREVIEW),
                    badge: view.badge.as_ref().map(|badge| badge.value),
                };
            }
            Container::Side(Sidebar::Tree(ix)) => (
                self.trees[*ix].0.title.clone(),
                icons.get("folder-opened", icons::FOLDER_OPENED),
            ),
            Container::Side(Sidebar::Hierarchy) => (
                (self.hierarchy.as_ref())
                    .map(|view| view.page.title().to_owned())
                    .unwrap_or_default(),
                hierarchy_view::glyph(),
            ),
            Container::Side(Sidebar::Empty) => (String::new(), icons::PREVIEW),
            Container::Waiting(id) => {
                let view = self.view_locations.contribution(id);
                let glyph = if view.is_some_and(|view| view.tree) {
                    icons.get("folder-opened", icons::FOLDER_OPENED)
                } else {
                    icons.get("preview", icons::PREVIEW)
                };
                let title = view.map(|view| view.title.clone()).unwrap_or_default();
                (title, glyph)
            }
        };
        let count = self.scm_count();
        let git = *container == Container::Side(Sidebar::Git);
        Look {
            title,
            glyph,
            badge: (git && count > 0).then_some(count),
        }
    }

    fn activity(
        &self,
        container: Container,
        items: &Items,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let Look {
            title,
            glyph,
            badge,
        } = self.container_look(&container);
        let side = match container {
            Container::Side(side) => Some(side),
            Container::Waiting(_) => None,
        };
        let active = self.sidebar_visible && side == Some(self.sidebar);
        let tint = if active {
            colors.activity_text
        } else {
            colors.activity_dim
        };
        let id = self.container_id(&container);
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
            .child(icon(glyph, 24., tint))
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
            .map(|s| match side {
                Some(side) => tree_drag::rail(s, side, cx),
                None => s,
            })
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
            let shown = Container::Side(self.sidebar);
            let shown = (self.containers().iter())
                .find(|container| **container == shown)
                .map(|container| self.container_id(container));
            self.parts.activity.at = shown;
        }
        let items = self.parts.activity.draw(ring, 0., window);
        let views: Vec<_> = (self.containers().into_iter())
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
        rail.children(views)
            .child(spacer())
            .child(settings)
            .children(items.finish())
    }
}
