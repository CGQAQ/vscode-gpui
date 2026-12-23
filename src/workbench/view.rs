pub(super) mod comment_gutter;
mod comment_threads_view;
pub(super) mod cursor_layer;
mod debug;
mod extension;
mod file_drop;
mod gallery;
mod guide_layer;
mod hierarchy_view;
mod hints;
mod inline_toolbar;
pub(super) mod language_status;
mod panel;
pub(super) mod preferences;
mod problem_list;
mod repl;
mod replace_review;
mod search;
mod search_results_editor;
mod secondary;
mod source_control;
mod source_editor;
pub(super) mod status;
mod sticky_scroll;
mod suggestions;
mod tab_drag;
mod testing;
mod timeline_actions;
mod timeline_view;
mod tree_actions;
mod tree_drag;
pub(super) mod viewport;
use super::*;
use crate::workbench::debug::Toolbar;
use gpui::{
    Div, FontWeight, MouseButton, MouseMoveEvent, Stateful, WindowControlArea, div, px, relative,
    rgb, uniform_list,
};
use gpui_kit::component::{
    input::{Editor, GutterStyle, Input},
    tooltip::Tooltip,
};

fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn spacer() -> Div {
    div().flex_1()
}

// A WebView2 child window needs to yield the pixels under a GPUI overlay.
// Measure the actual overlay after layout, before any browser is painted.
fn webview_cutout(_cx: &Context<Workbench>) -> Option<gpui::AnyElement> {
    #[cfg(windows)]
    {
        let workbench = _cx.weak_entity();
        Some(
            gpui::canvas(
                move |bounds, _, cx| {
                    if let Some(workbench) = workbench.upgrade() {
                        let app = workbench.read(cx);
                        app.insets.exclude_overlay(bounds);
                        for tab in &app.tabs {
                            if let Tab::Notebook(book) = tab {
                                book.exclude_overlay(bounds);
                            } else if let Tab::Browser(page) = tab {
                                page.browser.exclude_overlay(bounds);
                            }
                        }
                        for pane in app
                            .views
                            .iter()
                            .chain(app.tabs.iter().filter_map(Tab::pane))
                        {
                            pane.panel.exclude_overlay(bounds);
                        }
                    }
                },
                |_, _, _, _| {},
            )
            .absolute()
            .left_0()
            .top_0()
            .size_full()
            .into_any_element(),
        )
    }
    #[cfg(not(windows))]
    None
}
fn badge_label(value: u64) -> String {
    match value {
        0..=999 => value.to_string(),
        _ if value.is_multiple_of(1000) => format!("{}K", value / 1000),
        _ => format!("{}K+", value / 1000),
    }
}

fn count_badge(value: u64, colors: theme::Palette) -> Div {
    row()
        .flex_shrink_0()
        .h(px(16.))
        .min_w(px(16.))
        .max_w(px(40.))
        .px(px(4.))
        .justify_center()
        .rounded_full()
        .bg(rgb(colors.badge))
        .text_size(px(10.))
        .text_color(rgb(colors.badge_text))
        .child(div().truncate().child(badge_label(value)))
}

fn view_tooltip(mut title: String, view: &WebPane) -> String {
    if let Some(description) = &view.description
        && !description.is_empty()
    {
        title.push_str(" · ");
        title.push_str(description);
    }
    if let Some(badge) = &view.badge {
        title.push_str(" · ");
        if badge.tooltip.is_empty() {
            title.push_str(&badge.value.to_string());
        } else {
            title.push_str(&badge.tooltip);
        }
    }
    title
}

fn icon(glyph: &[u8], size: f32, tint: u32) -> gpui::Svg {
    gpui::svg()
        .data(glyph)
        .size(px(size))
        .flex_shrink_0()
        .text_color(rgb(tint))
}
pub(super) fn default_file_icon(path: &Path) -> gpui::Svg {
    let (symbol, color) = match document::language(path) {
        "rust" => (icons::GEAR, 0xe6a578),
        "python" => (icons::CODE, 0xf0c96b),
        "json" | "jsonc" | "toml" | "yaml" => (icons::JSON, 0xe2bc65),
        "markdown" => (icons::MARKDOWN, 0x519aba),
        "typescript" | "typescriptreact" => (icons::CODE, 0x519aba),
        "javascript" | "javascriptreact" => (icons::CODE, 0xcbcb41),
        "css" | "less" => (icons::CODE, 0x519aba),
        "scss" => (icons::CODE, 0xcf649a),
        "html" | "xml" => (icons::CODE, 0xe37933),
        "shellscript" => (icons::TERMINAL, 0x89d185),
        "go" | "c" | "cpp" => (icons::CODE, 0x75beff),
        _ => (icons::FILE, 0xa8a8a8),
    };
    icon(symbol, 16., color)
}
pub(super) fn toolbar_image(
    [light, dark]: [std::sync::Arc<gpui::Image>; 2],
    cx: &gpui::App,
) -> std::sync::Arc<gpui::Image> {
    if matches!(
        cx.global::<theme::Active>().kind.as_str(),
        "light" | "hcLight"
    ) {
        light
    } else {
        dark
    }
}
fn toolbar_icon(art: menus::TitleArt, cx: &gpui::App) -> gpui::AnyElement {
    match art {
        menus::TitleArt::Glyph(svg) => icon(&svg, 16., theme::palette(cx).text).into_any_element(),
        menus::TitleArt::Images(images) => gpui::img(toolbar_image(images, cx))
            .size(px(16.))
            .flex_shrink_0()
            .into_any_element(),
    }
}

pub(super) fn notebook_button(
    index: usize,
    button: menus::NotebookButton,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    let tool = tool_button(("notebook-action", index), button.label.clone(), cx);
    let tool = if let Some(art) = button.art {
        tool.child(toolbar_icon(art, cx))
    } else {
        tool.w(px(button.width))
            .px(px(5.))
            .child(div().truncate().child(button.label))
    };
    tool.when(!button.enabled, |s| s.opacity(0.5).cursor_default())
        .on_click(cx.listener(move |app, _, w, cx| {
            cx.stop_propagation();
            if button.enabled {
                app.run_notebook_toolbar(&button.action, w, cx);
            }
        }))
}

fn tool_button(
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
    cx: &gpui::App,
) -> Stateful<Div> {
    let colors = theme::palette(cx);
    let title = title.into();
    row()
        .id(id)
        .size(px(23.))
        .flex_shrink_0()
        .justify_center()
        .rounded(px(4.))
        .cursor_pointer()
        .text_color(rgb(colors.text))
        .hover(|s| s.bg(rgb(colors.hover)).text_color(rgb(colors.bright)))
        .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
}
fn tool(
    id: &'static str,
    glyph: &[u8],
    title: &'static str,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    tool_button(id, title, cx)
        .child(icon(glyph, 16., theme::palette(cx).text))
        .on_click(cx.listener(move |this, _, w, cx| this.command(&Cmd(id), w, cx)))
}
fn label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .truncate()
        .child(text.into())
}
fn button(id: &'static str, text: &'static str, cx: &mut Context<Workbench>) -> Stateful<Div> {
    button_base(id, text, cx)
        .on_click(cx.listener(move |this, _, w, cx| this.command(&Cmd(id), w, cx)))
}
fn button_base(id: &'static str, text: &'static str, cx: &gpui::App) -> Stateful<Div> {
    let colors = theme::palette(cx);
    row()
        .id(id)
        .h(px(26.))
        .px(px(10.))
        .text_size(px(12.))
        .justify_center()
        .bg(rgb(colors.button))
        .text_color(rgb(colors.button_text))
        .rounded(px(2.))
        .hover(|s| s.bg(rgb(colors.button_hover)))
        .cursor_pointer()
        .child(text)
}
fn list_row(ix: usize, selected: bool, colors: theme::Palette) -> Stateful<Div> {
    row()
        .id(ix)
        .w_full()
        .h(px(22.))
        .gap(px(5.))
        .pr(px(8.))
        .cursor_pointer()
        .overflow_hidden()
        .when(selected, |s| s.bg(rgb(colors.selected)))
        .when(!selected, |s| s.hover(|s| s.bg(rgb(colors.hover))))
}
fn severity(level: &str) -> gpui::Svg {
    let (glyph, color) = match level {
        "error" => (icons::ERROR, 0xf48771),
        "warn" => (icons::WARNING, 0xcca700),
        _ => (icons::INFO, 0x75beff),
    };
    icon(glyph, 15., color)
}

impl Workbench {
    fn titlebar(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        row()
            .h(px(35.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(colors.border))
            .bg(rgb(colors.title))
            .text_color(rgb(colors.title_text))
            .window_control_area(WindowControlArea::Drag)
            .child(spacer())
            .child(
                row()
                    .gap(px(1.))
                    .child(
                        tool(
                            "back",
                            self.product_icons.get("arrow-left", icons::ARROW_LEFT),
                            "Go Back",
                            cx,
                        )
                        .when(self.history_index == 0, |s| s.opacity(0.35)),
                    )
                    .child(
                        tool(
                            "forward",
                            self.product_icons.get("arrow-right", icons::ARROW_RIGHT),
                            "Go Forward",
                            cx,
                        )
                        .when(self.history_index + 1 >= self.history.len(), |s| {
                            s.opacity(0.35)
                        }),
                    ),
            )
            .child(
                row()
                    .id("center-command")
                    .w(relative(0.39))
                    .max_w(px(610.))
                    .mx(px(10.))
                    .gap(px(7.))
                    .h(px(23.))
                    .justify_center()
                    .bg(rgb(colors.command))
                    .border_1()
                    .border_color(rgb(colors.input_border))
                    .rounded(px(6.))
                    .text_size(px(12.))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(colors.hover)).border_color(rgb(colors.dim)))
                    .child(icon(
                        self.product_icons.get("search", icons::SEARCH),
                        14.,
                        colors.text,
                    ))
                    .child(div().truncate().child(self.workspace.project.name()))
                    .on_click(cx.listener(|this, _, w, cx| this.command(&Cmd("quick"), w, cx))),
            )
            .when(
                self.debug_toolbar_location() == Toolbar::CommandCenter,
                |s| s.child(self.debug_toolbar(Toolbar::CommandCenter, 0., 0., cx)),
            )
            .child(spacer())
            .child(
                row()
                    .gap(px(3.))
                    .mr(px(9.))
                    .child(tool(
                        "sidebar",
                        self.product_icons
                            .get("layout-sidebar-left", icons::LAYOUT_SIDEBAR_LEFT),
                        "Toggle Primary Side Bar",
                        cx,
                    ))
                    .child(
                        tool(
                            "panel",
                            self.product_icons.get("layout-panel", icons::LAYOUT_PANEL),
                            "Toggle Panel",
                            cx,
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|app, _, w, cx| app.panel_menu(w, cx)),
                        ),
                    )
                    .child(
                        tool(
                            "secondary",
                            self.product_icons
                                .get("layout-sidebar-right", secondary::ICON),
                            "Toggle Secondary Side Bar",
                            cx,
                        )
                        .relative()
                        .when(self.secondary.visible, |s| s.bg(rgb(colors.hover)))
                        .when(!self.secondary.visible, |s| {
                            let count = self.secondary_badge_count();
                            s.when(count > 0, |s| {
                                s.child(
                                    count_badge(count, colors)
                                        .absolute()
                                        .right(px(-5.))
                                        .bottom(px(-4.)),
                                )
                            })
                        }),
                    ),
            )
    }

    fn activities(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let mut rail = col()
            .w(px(self.activity_width()))
            .flex_shrink_0()
            .border_r_1()
            .bg(rgb(colors.activity))
            .border_color(rgb(colors.border));
        for (id, glyph, title, side) in [
            (
                "explorer",
                self.product_icons.get("files", icons::FILES),
                "Explorer",
                Sidebar::Explorer,
            ),
            (
                "search",
                self.product_icons.get("search", icons::SEARCH),
                "Search",
                Sidebar::Search,
            ),
            (
                "scm",
                self.product_icons
                    .get("source-control", icons::SOURCE_CONTROL),
                "Source Control",
                Sidebar::Git,
            ),
            (
                "debug.view",
                self.product_icons.get("debug-alt", debug::ICON),
                "Run and Debug",
                Sidebar::Debug,
            ),
            (
                "extensions",
                self.product_icons.get("extensions", icons::EXTENSIONS),
                "Extensions",
                Sidebar::Extensions,
            ),
            (
                "workbench.view.testing",
                self.product_icons.get("beaker", testing::ICON),
                "Testing",
                Sidebar::Testing,
            ),
        ] {
            if self.moved_builtin(side) {
                continue;
            }
            let role = match side {
                Sidebar::Explorer => "explorer-view-icon",
                Sidebar::Search => "search-view-icon",
                Sidebar::Git => "source-control-view-icon",
                Sidebar::Debug => "run-view-icon",
                Sidebar::Extensions => "extensions-view-icon",
                Sidebar::Testing => "test-view-icon",
                _ => "",
            };
            let glyph = if side == Sidebar::Search {
                self.product_icons.get("search-large", glyph)
            } else {
                glyph
            };
            let glyph = self.product_icons.get(role, glyph);
            let active = self.sidebar_visible && self.sidebar == side;
            rail = rail.child(
                row()
                    .id(id)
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
                    .cursor_pointer()
                    .text_color(rgb(if active {
                        colors.activity_text
                    } else {
                        colors.activity_dim
                    }))
                    .hover(|s| s.text_color(rgb(colors.activity_text)))
                    .child(icon(
                        glyph,
                        24.,
                        if active {
                            colors.activity_text
                        } else {
                            colors.activity_dim
                        },
                    ))
                    .when(side == Sidebar::Git && self.scm_count() > 0, |s| {
                        s.child(
                            count_badge(self.scm_count(), colors)
                                .absolute()
                                .right(px(5.))
                                .bottom(px(6.)),
                        )
                    })
                    .tooltip(move |w, cx| Tooltip::new(title).build(w, cx))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if active {
                            this.command(&Cmd("sidebar"), w, cx)
                        } else {
                            this.show_side(side, w, cx)
                        }
                    })),
            );
        }
        let webviews = self
            .views
            .iter()
            .enumerate()
            .filter(|(_, view)| {
                view.view_id
                    .as_deref()
                    .is_some_and(|id| self.view_locations.in_primary(id))
            })
            .map(|(ix, view)| {
                (
                    Sidebar::Contributed(ix),
                    view_tooltip(view.title.clone(), view),
                    self.product_icons.get("preview", icons::PREVIEW),
                    view.badge.as_ref().map(|badge| badge.value),
                )
            });
        let trees = self
            .trees
            .iter()
            .enumerate()
            .filter(|(_, (tree, _))| self.view_locations.in_primary(&tree.id))
            .map(|(ix, (tree, _))| {
                (
                    Sidebar::Tree(ix),
                    tree.title.clone(),
                    self.product_icons
                        .get("folder-opened", icons::FOLDER_OPENED),
                    None,
                )
            });
        let hierarchy = self.hierarchy.as_ref().map(|view| {
            (
                Sidebar::Hierarchy,
                view.page.title().to_owned(),
                hierarchy_view::glyph(),
                None,
            )
        });
        for (ix, (side, title, glyph, badge)) in webviews.chain(trees).chain(hierarchy).enumerate()
        {
            let role = match side {
                Sidebar::Explorer => "explorer-view-icon",
                Sidebar::Search => "search-view-icon",
                Sidebar::Git => "source-control-view-icon",
                Sidebar::Debug => "run-view-icon",
                Sidebar::Extensions => "extensions-view-icon",
                Sidebar::Testing => "test-view-icon",
                _ => "",
            };
            let glyph = if side == Sidebar::Search {
                self.product_icons.get("search-large", glyph)
            } else {
                glyph
            };
            let glyph = self.product_icons.get(role, glyph);
            let active = self.sidebar_visible && self.sidebar == side;
            rail = rail.child(
                row()
                    .id(("view", ix))
                    .relative()
                    .w_full()
                    .h(px(48.))
                    .border_l_2()
                    .border_color(rgb(if active {
                        colors.accent
                    } else {
                        colors.activity
                    }))
                    .justify_center()
                    .cursor_pointer()
                    .child(icon(
                        glyph,
                        24.,
                        if active {
                            colors.activity_text
                        } else {
                            colors.activity_dim
                        },
                    ))
                    .when_some(badge, |s, count| {
                        s.child(
                            count_badge(count, colors)
                                .absolute()
                                .right(px(5.))
                                .bottom(px(6.)),
                        )
                    })
                    .map(|s| tree_drag::rail(s, side, cx))
                    .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        if active {
                            this.command(&Cmd("sidebar"), w, cx)
                        } else {
                            this.show_side(side, w, cx)
                        }
                    })),
            );
        }
        // A moved contribution may not have a live provider yet after
        // restarting the window. Keep its activity entry available on demand.
        for view in self
            .view_locations
            .promoted()
            .filter(|v| self.loaded_view(&v.view_id).is_none())
        {
            let id = view.view_id.clone();
            let title = view.title.clone();
            let glyph = if view.tree {
                self.product_icons
                    .get("folder-opened", icons::FOLDER_OPENED)
            } else {
                self.product_icons.get("preview", icons::PREVIEW)
            };
            rail = rail.child(
                row()
                    .id(SharedString::from(format!("moved-view-{id}")))
                    .w_full()
                    .h(px(48.))
                    .justify_center()
                    .cursor_pointer()
                    .child(icon(glyph, 24., colors.activity_dim))
                    .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
                    .on_click(
                        cx.listener(move |app, _, w, cx| app.present_view(&id, false, w, cx)),
                    ),
            );
        }
        rail.child(spacer()).child(
            row()
                .id("manage")
                .h(px(48.))
                .justify_center()
                .text_color(rgb(colors.activity_dim))
                .cursor_pointer()
                .hover(|s| s.text_color(rgb(colors.activity_text)))
                .child(icon(
                    self.product_icons
                        .get("settings-gear", icons::SETTINGS_GEAR),
                    24.,
                    colors.activity_dim,
                ))
                .tooltip(|w, cx| Tooltip::new("Settings").build(w, cx))
                .on_click(cx.listener(|this, _, w, cx| this.command(&Cmd("settings"), w, cx))),
        )
    }

    fn side_body(&self, side: Sidebar, cx: &mut Context<Self>) -> (&str, Div) {
        match side {
            Sidebar::Empty => (
                "PRIMARY SIDE BAR",
                col().flex_1().p(px(12.)).child("No views").child(button(
                    view_locations::RESET,
                    "Reset View Locations",
                    cx,
                )),
            ),
            Sidebar::Explorer => ("EXPLORER", self.tree(cx)),
            Sidebar::Hierarchy => self.hierarchy_view(cx),
            Sidebar::Search => ("SEARCH", self.search_results(cx)),
            Sidebar::Git => ("SOURCE CONTROL", self.changes(cx)),
            Sidebar::Debug => ("RUN AND DEBUG", self.debug_view(cx)),
            Sidebar::Testing => ("TESTING", self.testing_view(cx)),
            Sidebar::Extensions => ("EXTENSIONS", self.extensions_view(cx)),
            Sidebar::Tree(ix) => (self.trees[ix].0.title.as_str(), self.extension_tree(ix, cx)),
            Sidebar::Contributed(ix) => {
                let view = &self.views[ix];
                (
                    view.title.as_str(),
                    div().flex_1().min_h_0().child(view.panel.element()),
                )
            }
        }
    }

    fn sidebar_actions(&self, side: Sidebar, secondary: bool, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        row()
            .gap(px(2.))
            .flex_shrink_0()
            .when_some(side.builtin(), |s, kind| {
                s.child(self.move_view_button(self.builtin_move_choice(kind), secondary, cx))
            })
            .when_some(self.view_id(side), |s, id| {
                s.child(self.view_header_actions(id, false, cx))
            })
            .map(|s| match side {
                Sidebar::Tree(ix) => s.children(self.tree_buttons(&self.trees[ix].0, None, cx)),
                _ => s,
            })
            .when(side == Sidebar::Hierarchy, |s| {
                let page = &self.hierarchy.as_ref().unwrap().page;
                let close = if page.calls {
                    "editor.closeCallHierarchy"
                } else {
                    "editor.closeTypeHierarchy"
                };
                s.when(page.back, |s| {
                    s.child(tool(
                        "hierarchy.back",
                        self.product_icons.get("arrow-left", icons::ARROW_LEFT),
                        "Go Back",
                        cx,
                    ))
                })
                .child(tool(
                    close,
                    self.product_icons.get("close", icons::CLOSE),
                    "Close Hierarchy",
                    cx,
                ))
            })
            .when(side == Sidebar::Search, |s| {
                s.child(tool(
                    search_editor::HANDOFF,
                    self.product_icons.get("go-to-file", icons::GO_TO_FILE),
                    "Open Results in Editor",
                    cx,
                ))
            })
            .when(side == Sidebar::Testing, |s| {
                let s = s.when(self.testing.history_size > 0, |s| {
                    s.child(tool(
                        "testing.showHistory",
                        self.product_icons.get("history", icons::HISTORY),
                        "Test Run History",
                        cx,
                    ))
                });
                let s = s.when(self.testing.watching || self.testing.can_watch, |s| {
                    s.child(self.continuous_control(cx))
                });
                if self.testing.running {
                    s.child(tool(
                        "testing.cancelRun",
                        testing::STOP,
                        "Cancel Test Run",
                        cx,
                    ))
                } else {
                    s.child(tool(
                        "testing.refreshTests",
                        self.product_icons.get("refresh", icons::REFRESH),
                        "Refresh Tests",
                        cx,
                    ))
                    .child(tool(
                        "testing.runAll",
                        testing::RUN,
                        "Run All Tests",
                        cx,
                    ))
                }
            })
            .when(side == Sidebar::Explorer, |s| {
                s.child(tool(
                    "explorer.file",
                    self.product_icons.get("new-file", icons::NEW_FILE),
                    "New File…",
                    cx,
                ))
                .child(tool(
                    "explorer.folder",
                    self.product_icons.get("new-folder", icons::NEW_FOLDER),
                    "New Folder…",
                    cx,
                ))
            })
            .when(
                side == Sidebar::Git && self.trust.trusted && self.scm.active.is_none(),
                |s| s.child(self.git_actions_button(cx)),
            )
            .when(
                matches!(
                    side,
                    Sidebar::Explorer | Sidebar::Search | Sidebar::Git | Sidebar::Tree(_)
                ),
                |s| {
                    s.child(
                        tool_button(("refresh", usize::from(secondary)), "Refresh", cx)
                            .child(icon(
                                self.product_icons.get("refresh", icons::REFRESH),
                                16.,
                                colors.text,
                            ))
                            .on_click(cx.listener(move |app, _, _, cx| app.refresh_side(side, cx))),
                    )
                },
            )
            .when(side == Sidebar::Explorer, |s| {
                s.child(tool(
                    "explorer.collapse",
                    self.product_icons.get("collapse-all", icons::COLLAPSE),
                    "Collapse Folders",
                    cx,
                ))
            })
            .when(
                side == Sidebar::Extensions && !self.disable_extensions,
                |s| {
                    s.when(
                        !self.installed.is_empty() && self.gallery.installing.is_none(),
                        |s| {
                            s.child(tool(
                                installs::UPDATE_ALL,
                                self.product_icons.get("refresh", icons::REFRESH),
                                "Update All Extensions",
                                cx,
                            ))
                        },
                    )
                    .child(tool(
                        "load",
                        self.product_icons.get("add", icons::ADD),
                        "Load Extension Directory",
                        cx,
                    ))
                },
            )
    }

    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let description = match self.sidebar {
            Sidebar::Contributed(ix) => self.views[ix].description.as_ref(),
            _ => None,
        };
        let (title, body) = self.side_body(self.sidebar, cx);
        col()
            .track_focus(&self.parts.primary)
            .capture_any_mouse_down(cx.listener(|app, _, w, cx| {
                app.note_view_focus(false);
                if matches!(app.sidebar, Sidebar::Tree(_)) {
                    w.focus(&app.parts.primary, cx);
                }
            }))
            .w(px(self.sidebar_width))
            .flex_shrink_0()
            .min_h_0()
            .overflow_hidden()
            .relative()
            .bg(rgb(colors.sidebar))
            .text_color(rgb(colors.sidebar_text))
            .border_r_1()
            .border_color(rgb(colors.border))
            .child(
                row()
                    .h(px(35.))
                    .flex_shrink_0()
                    .pl(px(20.))
                    .pr(px(8.))
                    .gap(px(2.))
                    .child(div().text_size(px(11.)).truncate().child(title.to_string()))
                    .when_some(description, |s, text| {
                        s.child(
                            div()
                                .ml(px(5.))
                                .text_size(px(11.))
                                .text_color(rgb(colors.dim))
                                .truncate()
                                .child(text.clone()),
                        )
                    })
                    .child(spacer())
                    .child(self.sidebar_actions(self.sidebar, false, cx)),
            )
            .child(body)
            .child(
                div()
                    .absolute()
                    .right_0()
                    .top_0()
                    .bottom_0()
                    .w(px(4.))
                    .id("sidebar-edge")
                    .cursor_col_resize()
                    .children(webview_cutout(cx))
                    .hover(|s| s.bg(rgb(colors.accent)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.resizing = Some(Resize::Primary)),
                    ),
            )
    }

    fn extension_tree(&self, ix: usize, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let (tree, scroll) = &self.trees[ix];
        col().flex_1().min_h_0()
            .map(|s| tree_drag::target(s, tree, None, cx))
            .when_some(tree.message.clone(), |s, message| {
                s.child(div().px(px(16.)).py(px(6.)).text_size(px(12.)).child(message))
            })
            .child(uniform_list(("extension-tree", ix), tree.rows.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    let (tree, _) = &this.trees[ix];
                    let selected_resource = tree.selection.len() > 1 && !tree.drag_types.is_empty()
                        && tree.rows.iter().any(|item| item.resource && tree.selection.contains(&item.handle));
                    range.map(|row| {
                        let item = &tree.rows[row];
                        let event = |action: &str| {
                            json!({"type":"treeAction","action":action,"id":tree.id,"handle":item.handle,"version":tree.version})
                        };
                        let open = event("open");
                        let toggle = event("toggle");
                        let check = event("check");
                        list_row(row, tree.selection.contains(&item.handle), colors)
                            .pl(px(8. + 12. * item.depth as f32))
                            .child(div().id(("branch",row)).w(px(16.)).flex_shrink_0().when(item.branch, |s| {
                                s.child(icon(if item.expanded { this.product_icons.get("chevron-down",icons::CHEVRON_DOWN) } else { this.product_icons.get("chevron-right",icons::CHEVRON_RIGHT) }, 16., colors.sidebar_text))
                                .on_click(cx.listener(move |this, event, _, cx| {
                                    cx.stop_propagation();
                                    this.click_tree_item(toggle.clone(), event, cx);
                                }))
                            }))
                            .when_some(item.checked, |s, checked| s.child(div().id(("check",row))
                                .child(if checked { "☑" } else { "☐" })
                                .on_click(cx.listener(move |this,_,_,cx| {
                                    cx.stop_propagation();
                                    this.send(check.clone());
                                }))))
                            .child(div().truncate().child(item.label.clone()))
                            .when_some(item.description.clone(), |s,d| s.child(div().text_color(rgb(colors.dim)).truncate().child(d)))
                            .when_some(item.tooltip.clone(), |s,t| s.tooltip(move |w,cx| Tooltip::new(t.clone()).build(w,cx)))
                            .map(|s| this.tree_row_actions(s, tree, row, cx))
                            .map(|s| tree_drag::source(s, tree, item, selected_resource, cx))
                            .map(|s| tree_drag::target(s, tree, Some(item), cx))
                            .on_click(cx.listener(move |this, event, _, cx| {
                                this.click_tree_item(open.clone(), event, cx);
                            }))
                    }).collect::<Vec<_>>()
                })
            ).track_scroll(scroll).flex_1().min_h_0())
    }

    fn decorate_file_row(
        &self,
        mut row: Stateful<Div>,
        path: &Path,
        tab: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let Some(item) = self.file_decorations.entries.get(path) else {
            return row;
        };
        let palette = theme::palette(cx);
        let (badges, colors, surface) = if tab {
            (
                "workbench.editor.decorations.badges",
                "workbench.editor.decorations.colors",
                palette.tab,
            )
        } else {
            (
                "explorer.decorations.badges",
                "explorer.decorations.colors",
                palette.sidebar,
            )
        };
        if self.settings.at(Some(path), colors, "") != false
            && let Some(color) = item
                .color
                .as_deref()
                .and_then(|id| theme::named_color(cx, id, surface))
        {
            row = row.text_color(rgb(color));
        }
        if self.settings.at(Some(path), badges, "") != false
            && let Some(badge) = &item.badge
        {
            row = row.child(
                div()
                    .flex_shrink_0()
                    .max_w(px(58.))
                    .truncate()
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(badge.clone()),
            );
        }
        if let Some(text) = item.tooltip.clone() {
            row = row.tooltip(move |w, cx| Tooltip::new(text.clone()).build(w, cx));
        }
        row
    }

    fn tree(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let edit = self.explorer.edit.as_ref().and_then(|edit| {
            let (index, depth) = edit.row(&self.workspace)?;
            Some((index, depth, edit.folder, !edit.rename))
        });
        let inserted = edit.is_some_and(|(_, _, _, insert)| insert);
        col()
            .flex_1()
            .min_h_0()
            .child(
                row()
                    .id("root")
                    .when(!self.workspace.project.multi(), |s| {
                        file_drop::folder_target(s, self.workspace.root.clone(), cx)
                    })
                    .track_focus(&self.explorer.focus)
                    .key_context("Explorer")
                    .h(px(22.))
                    .flex_shrink_0()
                    .pl(px(3.))
                    .gap(px(2.))
                    .cursor_pointer()
                    .child(icon(
                        if self.expanded {
                            self.product_icons.get("chevron-down", icons::CHEVRON_DOWN)
                        } else {
                            self.product_icons
                                .get("chevron-right", icons::CHEVRON_RIGHT)
                        },
                        16.,
                        colors.sidebar_text,
                    ))
                    .children(
                        self.file_icons
                            .folder(&self.workspace.root, true, self.expanded, cx),
                    )
                    .child(label(self.workspace.project.name().to_uppercase()))
                    .when(!self.workspace.project.multi(), |s| {
                        self.decorate_file_row(s, &self.workspace.root, false, cx)
                    })
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, e: &gpui::MouseDownEvent, w, cx| {
                            if !this.workspace.project.multi() {
                                this.explorer_menu(
                                    this.workspace.root.clone(),
                                    true,
                                    e.position,
                                    w,
                                    cx,
                                )
                            }
                        }),
                    )
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.explorer.selection.single(None);
                        w.focus(&this.explorer.focus, cx);
                        this.expanded = !this.expanded;
                        cx.notify();
                    })),
            )
            .when(self.explorer.copying(), |s| {
                s.child(
                    row()
                        .id("cancel-explorer-copy")
                        .h(px(22.))
                        .px(px(12.))
                        .flex_shrink_0()
                        .child(label("Copying files…"))
                        .child(spacer())
                        .child(label("Cancel").text_color(rgb(colors.link)))
                        .cursor_pointer()
                        .on_click(cx.listener(|app, _, _, cx| {
                            if app.explorer.copying() {
                                app.explorer.cancel_pending();
                                app.message("info", "Copy canceled.", cx);
                            }
                        })),
                )
            })
            .when(self.expanded, |s| {
                s.child(
                    uniform_list(
                        "tree",
                        self.workspace.rows().len() + usize::from(inserted),
                        cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|ix| {
                                    if let Some((row_ix, depth, folder, _)) = edit
                                        && ix == row_ix
                                    {
                                        return row()
                                            .id("explorer-edit")
                                            .h(px(22.))
                                            .w_full()
                                            .gap(px(5.))
                                            .pr(px(6.))
                                            .pl(px(10. + 12. * depth as f32))
                                            .child(div().ml(px(12.)).child(icon(
                                                if folder {
                                                    this.product_icons
                                                        .get("folder-opened", icons::FOLDER_OPENED)
                                                } else {
                                                    this.product_icons.get("file", icons::FILE)
                                                },
                                                16.,
                                                colors.dim,
                                            )))
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .h(px(22.))
                                                    .px(px(3.))
                                                    .overflow_hidden()
                                                    .bg(rgb(colors.editor))
                                                    .border_1()
                                                    .border_color(rgb(colors.accent))
                                                    .child(
                                                        Input::new(&this.explorer.input)
                                                            .appearance(false)
                                                            .bordered(false)
                                                            .size_full(),
                                                    ),
                                            );
                                    }
                                    let actual = ix
                                        - usize::from(edit.is_some_and(|(index, _, _, insert)| {
                                            insert && ix > index
                                        }));
                                    let entry = &this.workspace.rows()[actual];
                                    let path = entry.path.clone();
                                    let dir = entry.is_dir;
                                    let resource = path.clone();
                                    let selected = this.explorer.selection.contains(&path);
                                    let cursor =
                                        this.explorer.selection.cursor.as_ref() == Some(&path);
                                    let cut = this
                                        .explorer
                                        .clipboard
                                        .as_ref()
                                        .is_some_and(|clip| clip.cut(&path));
                                    let status = this
                                        .git
                                        .changes
                                        .iter()
                                        .rev()
                                        .find(|change| change.path == path)
                                        .map(|change| change.status.as_str());
                                    let color = match status {
                                        Some("U" | "A") => 0x73c991,
                                        Some(_) => colors.modified,
                                        _ => colors.sidebar_text,
                                    };
                                    list_row(ix, selected, colors)
                                        .when(cut, |s| s.opacity(0.55))
                                        .when(
                                            cursor
                                                && (!selected
                                                    || this.explorer.selection.multiple()),
                                            |s| s.border_1().border_color(rgb(colors.accent)),
                                        )
                                        .when(dir, |s| {
                                            file_drop::folder_target(s, path.clone(), cx)
                                        })
                                        .when(!this.workspace.project.is_root(&path), |s| {
                                            file_drop::source(s, path.clone(), cx)
                                        })
                                        .pl(px(10. + 12. * entry.depth as f32))
                                        .text_color(rgb(color))
                                        .when(dir, |s| {
                                            s.child(icon(
                                                if entry.expanded {
                                                    this.product_icons
                                                        .get("chevron-down", icons::CHEVRON_DOWN)
                                                } else {
                                                    this.product_icons
                                                        .get("chevron-right", icons::CHEVRON_RIGHT)
                                                },
                                                16.,
                                                colors.sidebar_text,
                                            ))
                                            .children(
                                                this.file_icons.folder(
                                                    &path,
                                                    this.workspace.project.is_root(&path),
                                                    entry.expanded,
                                                    cx,
                                                ),
                                            )
                                        })
                                        .when(!dir, |s| {
                                            s.child(div().ml(px(12.)).child(this.file_icons.file(
                                                &path,
                                                document::language(&path),
                                                cx,
                                            )))
                                        })
                                        .child(div().truncate().flex_1().child(
                                            if entry.depth == 0 && this.workspace.project.multi() {
                                                this.workspace
                                                    .project
                                                    .relative(&path)
                                                    .to_string_lossy()
                                                    .into_owned()
                                            } else {
                                                name(&path)
                                            },
                                        ))
                                        .map(|s| this.decorate_file_row(s, &path, false, cx))
                                        .when_some(status, |s, text| {
                                            s.child(label(text.to_string()).text_color(rgb(color)))
                                        })
                                        .on_mouse_down(
                                            MouseButton::Right,
                                            cx.listener(
                                                move |this, e: &gpui::MouseDownEvent, w, cx| {
                                                    this.explorer_menu(
                                                        resource.clone(),
                                                        dir,
                                                        e.position,
                                                        w,
                                                        cx,
                                                    )
                                                },
                                            ),
                                        )
                                        .on_click(cx.listener(
                                            move |this, event: &gpui::ClickEvent, window, cx| {
                                                let mods = event.modifiers();
                                                let toggle = mods.secondary(cx);
                                                if this
                                                    .workspace
                                                    .rows()
                                                    .get(actual)
                                                    .is_none_or(|r| r.path != path)
                                                {
                                                    return;
                                                }
                                                this.explorer.selection.select(
                                                    &this.workspace,
                                                    actual,
                                                    toggle,
                                                    mods.shift,
                                                );
                                                window.focus(&this.explorer.focus, cx);
                                                if toggle || mods.shift {
                                                    cx.notify();
                                                } else if dir {
                                                    this.workspace.toggle(&path);
                                                    cx.notify()
                                                } else if event.click_count() == 1 {
                                                    this.preview_file(&path, None, window, cx);
                                                } else {
                                                    this.open_file(&path, None, window, cx);
                                                }
                                            },
                                        ))
                                })
                                .collect()
                        }),
                    )
                    .track_scroll(&self.tree_scroll)
                    .flex_1()
                    .min_h_0(),
                )
            })
            .when(!self.expanded, |s| s.child(spacer()))
            .children(self.timeline_view(cx))
    }
}

impl Workbench {
    fn tab_icon(&self, tab: &Tab, cx: &gpui::App) -> gpui::AnyElement {
        let colors = theme::palette(cx);
        match tab {
            Tab::Diff(..) => icon(
                self.product_icons.get("diff", icons::DIFF),
                16.,
                colors.link,
            )
            .into_any_element(),
            Tab::Search(_) => icon(
                self.product_icons.get("search", icons::SEARCH),
                16.,
                colors.link,
            )
            .into_any_element(),
            Tab::Settings(_) | Tab::Shortcuts(_) => icon(
                self.product_icons
                    .get("settings-gear", icons::SETTINGS_GEAR),
                16.,
                colors.link,
            )
            .into_any_element(),
            Tab::Extension(_) => icon(
                self.product_icons.get("extensions", icons::EXTENSIONS),
                16.,
                colors.link,
            )
            .into_any_element(),
            Tab::Virtual(doc) if doc.debug_session.is_some() => icon(
                self.product_icons.get("debug-alt", debug::ICON),
                16.,
                0xcca700,
            )
            .into_any_element(),
            Tab::Virtual(_) => icon(
                self.product_icons.get("preview", icons::PREVIEW),
                16.,
                colors.link,
            )
            .into_any_element(),
            Tab::Notebook(_) => icon(
                self.product_icons.get("code", icons::CODE),
                16.,
                colors.added,
            )
            .into_any_element(),
            Tab::Terminal(_) => icon(
                self.product_icons.get("terminal", icons::TERMINAL),
                16.,
                colors.text,
            )
            .into_any_element(),
            Tab::Browser(_) => {
                static GLOBE: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
                    icons::codicon('\u{eb01}').unwrap_or_else(|| icons::PREVIEW.to_vec())
                });
                icon(self.product_icons.get("globe", &GLOBE), 16., colors.link).into_any_element()
            }
            Tab::Web(_) | Tab::Custom(_) => tab
                .pane()
                .and_then(|pane| pane.icon.art(&self.product_icons))
                .map(|art| toolbar_icon(art, cx))
                .unwrap_or_else(|| {
                    icon(
                        self.product_icons.get("preview", icons::PREVIEW),
                        16.,
                        colors.link,
                    )
                    .into_any_element()
                }),
            Tab::Linked(view) => self.file_icons.file(
                view.path.as_deref().unwrap_or(Path::new("")),
                &view.language,
                cx,
            ),
            Tab::Doc(doc) => self.file_icons.file(
                doc.path.as_deref().unwrap_or(Path::new("")),
                doc.language(),
                cx,
            ),
        }
    }

    fn tabs_view(
        &self,
        group: usize,
        width: f32,
        focus: u16,
        single: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let mut tabs = row()
            .id(("tabs", group))
            .on_drop(cx.listener(move |app, drag: &tab_drag::TabDrag, w, cx| {
                app.drop_tab(drag, group, app.groups.indices(group).len(), w, cx);
            }))
            .h_full()
            .flex_1()
            .min_w_0()
            .when(single, |s| s.overflow_hidden())
            .when(!single, |s| {
                s.track_scroll(self.groups.scroll(group))
                    .overflow_x_scroll()
            });
        let focused = self.groups.focused() == group;
        let mut counts = std::collections::HashMap::new();
        if !single {
            for &ix in self.groups.indices(group) {
                let tab = &self.tabs[ix];
                if tab.path().is_some() || matches!(tab, Tab::Virtual(_)) {
                    *counts.entry(tab.title()).or_insert(0) += 1;
                }
            }
        }
        for (slot, &ix) in self.groups.indices(group).iter().enumerate() {
            let active = self.groups.selected(group) == Some(ix);
            if single && !active {
                continue;
            }
            let tab = &self.tabs[ix];
            let pinned = slot < self.groups.pinned_count(group);
            let subtitle = if counts.get(tab.title()).is_some_and(|n| *n > 1) {
                match tab {
                    Tab::Virtual(doc) => doc.description.clone().filter(|s| !s.is_empty()),
                    _ => tab
                        .path()
                        .and_then(Path::parent)
                        .map(|path| self.workspace.project.relative(path))
                        .filter(|p| !p.as_os_str().is_empty())
                        .map(|path| path.to_string_lossy().into_owned()),
                }
            } else {
                None
            };
            let tooltip = match tab {
                Tab::Virtual(doc) if doc.debug_session.is_none() && doc.draft.is_none() => {
                    Some(doc.path_label().to_owned())
                }
                _ => None,
            };
            let locked = match tab {
                Tab::Virtual(doc) => !doc.writable && doc.draft.is_none(),
                _ => self
                    .model_index(ix)
                    .and_then(|ix| self.tabs[ix].doc())
                    .is_some_and(|doc| doc.readonly.is_some()),
            };
            let glyph = self.tab_icon(tab, cx);
            let dirty = tab.dirty();
            tabs = tabs.child(
                row()
                    .id(ix)
                    .group("editor-tab")
                    .relative()
                    .h_full()
                    .when(single, |s| s.flex_1().min_w_0().overflow_hidden())
                    .when(!single, |s| {
                        s.flex_shrink_0()
                            .border_r_1()
                            .border_color(rgb(colors.border))
                    })
                    .pl(px(10.))
                    .pr(px(5.))
                    .gap(px(6.))
                    .cursor_pointer()
                    .text_size(px(13.))
                    .text_color(rgb(if active && (!single || focused) {
                        colors.tab_text
                    } else {
                        colors.dim
                    }))
                    .bg(rgb(if active {
                        colors.tab
                    } else {
                        colors.inactive_tab
                    }))
                    .when(active && !single, |s| {
                        s.child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .h(px(1.))
                                .bg(rgb(if focused {
                                    colors.accent
                                } else {
                                    colors.border
                                })),
                        )
                    })
                    .when(!active, |s| s.hover(|s| s.bg(rgb(colors.hover))))
                    .when_some(tooltip, |s, label| {
                        s.tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx))
                    })
                    .child(glyph)
                    .child(
                        div()
                            .id(("tab-label", ix))
                            .when(!single, |s| s.max_w(px(240.)))
                            .when(single, |s| {
                                s.min_w_0().on_click(cx.listener(
                                    move |app, event: &gpui::ClickEvent, w, cx| {
                                        if event.click_count() == 1 {
                                            cx.stop_propagation();
                                            app.activate(ix, true, w, cx);
                                            app.quick_open("", w, cx);
                                        }
                                    },
                                ))
                            })
                            .when(self.groups.preview(group) == Some(ix), |s| s.italic())
                            .truncate()
                            .child(tab.title().to_owned()),
                    )
                    .when(locked, |s| {
                        s.child(icon(
                            self.product_icons.get("lock-small", icons::locked()),
                            13.,
                            colors.dim,
                        ))
                    })
                    .when_some(tab.decoration_path(), |s, path| {
                        self.decorate_file_row(s, path, true, cx)
                    })
                    .when_some(subtitle, |s, path| {
                        s.child(
                            div()
                                .max_w(px(180.))
                                .truncate()
                                .text_size(px(11.))
                                .text_color(rgb(colors.dim))
                                .child(path),
                        )
                    })
                    .when(single, |s| s.child(spacer()))
                    .child(
                        row()
                            .id(("close", ix))
                            .size(px(20.))
                            .flex_shrink_0()
                            .justify_center()
                            .rounded(px(4.))
                            .when(!active && !dirty && !pinned, |s| {
                                s.invisible().group_hover("editor-tab", |s| s.visible())
                            })
                            .when(pinned, |s| {
                                s.tooltip(|w, cx| Tooltip::new("Unpin Editor").build(w, cx))
                            })
                            .hover(|s| s.bg(rgb(colors.hover)))
                            .child(icon(
                                if pinned {
                                    icons::pinned(dirty)
                                } else if dirty {
                                    self.product_icons
                                        .get("circle-filled", icons::CIRCLE_FILLED)
                                } else {
                                    self.product_icons.get("close", icons::CLOSE)
                                },
                                if dirty && !pinned { 11. } else { 15. },
                                colors.tab_text,
                            ))
                            .on_click(cx.listener(move |this, _, w, cx| {
                                cx.stop_propagation();
                                if pinned {
                                    this.pin_tab(ix, false, cx);
                                } else {
                                    this.close(ix, w, cx);
                                }
                            })),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |app, e: &gpui::MouseDownEvent, w, cx| {
                            app.open_tab_menu(ix, e.position, w, cx);
                        }),
                    )
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, w, cx| {
                        if event.click_count() > 1 {
                            this.keep_preview(ix, cx);
                        }
                        this.activate(ix, true, w, cx)
                    }))
                    .map(|s| self.draggable_tab(s, ix, group, slot, cx)),
            );
        }
        let mut tools = row().px(px(7.)).gap(px(3.)).flex_shrink_0();
        if self.groups.maximized() {
            tools = tools.child(self.restore_group_button(cx));
        }
        if focused {
            for (index, action) in self
                .editor_title_actions(width, focus, cx)
                .into_iter()
                .enumerate()
            {
                tools = tools.child(
                    tool_button(("editor-title", index), action.tooltip, cx)
                        .child(toolbar_icon(action.art, cx))
                        .when(!action.enabled, |s| s.opacity(0.5).cursor_default())
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            if action.enabled {
                                app.run_editor_title(&action.command, w, cx);
                            }
                        })),
                );
            }
        }
        if !focused || self.menu_uri().is_none() {
            tools = tools.child(tool(
                "new",
                self.product_icons.get("add", icons::ADD),
                "New Text File",
                cx,
            ));
            tools = tools.child(tool(
                "split",
                self.product_icons.get("split-horizontal", icons::SPLIT),
                "Split Editor Right",
                cx,
            ));
        }
        row()
            .h(px(35.))
            .flex_shrink_0()
            .bg(rgb(if single { colors.tab } else { colors.chrome }))
            .child(tabs)
            .child(
                tools.child(
                    tool_button("more", "More Actions", cx)
                        .child(icon(
                            self.product_icons.get("ellipsis", icons::ELLIPSIS),
                            16.,
                            colors.text,
                        ))
                        .on_click(cx.listener(move |app, _, w, cx| {
                            let focus = app.binding_focus(w, cx);
                            app.editor_menu_at(true, width, focus, cx).show(
                                w.mouse_position(),
                                w,
                                cx,
                            );
                        })),
                ),
            )
    }
    fn restore_group_button(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        static RESTORE: std::sync::LazyLock<Vec<u8>> =
            std::sync::LazyLock::new(|| icons::codicon('\u{eb4d}').unwrap());
        tool(
            group_sizing::MAXIMIZE,
            self.product_icons.get("screen-normal", &RESTORE),
            "Unmaximize Editor Group",
            cx,
        )
    }

    pub(super) fn clamp_parts(&mut self, window: &Window) {
        let size = window.viewport_size();
        let activity_width = self.activity_width();
        let center_min = if self.bottom_visible && self.panel_position().vertical() {
            430. // one editor plus the narrow panel toolbar
        } else {
            315.
        };
        let available = f32::from(size.width) - activity_width;
        let right_min = if self.secondary.visible { 260. } else { 0. };
        self.sidebar_width = self
            .sidebar_width
            .min((available - center_min - right_min).max(155.));
        if self.secondary.visible {
            let left = if self.sidebar_visible {
                self.sidebar_width
            } else {
                0.
            };
            self.secondary.width = self
                .secondary
                .width
                .min((available - left - center_min).max(right_min));
        }
    }

    pub(super) fn editor_minimum(&self) -> [f32; 2] {
        if self.groups.maximized() {
            groups::Layout::Leaf.minimum()
        } else {
            self.groups.layout.minimum()
        }
    }

    pub(super) fn editor_area(&self, window: &Window) -> (f32, [f32; 2]) {
        let layout = self.panel_layout(window);
        (layout.origin[0], layout.editor)
    }

    fn editor_view(
        &self,
        window: &Window,
        layout: panel_position::Layout,
        cx: &mut Context<Self>,
    ) -> Div {
        let focus = self.binding_focus(window, cx);
        let [left, top] = layout.origin;
        let extent = layout.editor;
        let content = |x, width, cx: &mut Context<Self>| {
            if self.groups.maximized() || !self.groups.split() {
                self.group_view(self.groups.focused(), width, focus, cx)
            } else {
                self.layout_view(
                    &self.groups.layout,
                    0,
                    [x, top],
                    [width, extent[1]],
                    focus,
                    cx,
                )
            }
        };
        let Some(widths) = self.centered_widths(extent[0]) else {
            return content(left, extent[0], cx);
        };
        let colors = theme::palette(cx);
        let mut area = row()
            .relative()
            .items_stretch()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(colors.editor))
            .child(div().flex_shrink_0().w(px(widths.left)))
            .child(content(left + widths.left, widths.editor, cx))
            .child(div().flex_shrink_0().w(px(widths.right)));
        for (side, x) in [
            (centered::Side::Left, widths.left),
            (centered::Side::Right, widths.left + widths.editor),
        ] {
            area = area.child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(x - 2.))
                    .w(px(5.))
                    .cursor_col_resize()
                    .occlude()
                    .children(webview_cutout(cx))
                    .hover(|s| s.bg(rgb(colors.accent)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            if event.click_count == 2 {
                                this.centered.state = Default::default();
                                this.resizing = None;
                            } else {
                                this.resizing = Some(Resize::Center(centered::Drag::new(
                                    side,
                                    widths,
                                    f32::from(event.position.x),
                                    event.modifiers.alt,
                                )));
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    ),
            );
        }
        area
    }

    fn layout_view(
        &self,
        layout: &groups::Layout,
        group: usize,
        origin: [f32; 2],
        extent: [f32; 2],
        focus: u16,
        cx: &mut Context<Self>,
    ) -> Div {
        let groups::Layout::Split {
            stacked, children, ..
        } = layout
        else {
            return col().flex_1().min_h_0().min_w_0().child(
                col()
                    .id(("editor-group", group))
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .capture_any_mouse_down(cx.listener(move |this, _, w, cx| {
                        if this.groups.focused() != group
                            && !this
                                .groups
                                .selected(group)
                                .is_some_and(|ix| matches!(this.tabs[ix], Tab::Linked(_)))
                        {
                            this.focus_group_at(group, w, cx);
                        }
                    }))
                    .capture_any_mouse_up(cx.listener(move |this, _, w, cx| {
                        // Let the inactive editor finish hit testing and drag selection
                        // using its own layout before handing off the writable buffer.
                        if let Some(ix) = this.groups.selected(group)
                            && matches!(this.tabs[ix], Tab::Linked(_))
                        {
                            cx.defer_in(w, move |app, w, cx| {
                                if group < app.groups.len()
                                    && app.groups.selected(group) == Some(ix)
                                    && matches!(app.tabs.get(ix), Some(Tab::Linked(_)))
                                {
                                    app.focus_group_at(group, w, cx);
                                }
                            });
                        }
                    }))
                    .child(self.group_view(group, extent[0], focus, cx)),
            );
        };
        let colors = theme::palette(cx);
        let stacked = *stacked;
        let axis = usize::from(stacked);
        let length = extent[axis].max(1.);
        let offset = origin[axis];
        let gap = group + children[0].count();
        let fraction = layout.split_fraction(length);
        let mut a = extent;
        let mut b = extent;
        let mut start = origin;
        a[axis] = length * fraction;
        b[axis] = length - a[axis];
        start[axis] += a[axis];
        let first = col().min_h_0().min_w_0().flex_shrink_0().overflow_hidden();
        let second = col()
            .min_h_0()
            .min_w_0()
            .flex_1()
            .border_color(rgb(colors.border))
            .overflow_hidden();
        let divider = div().id(("editor-divider", gap)).absolute();
        let (container, first, second, divider) = if stacked {
            (
                col(),
                first.h(relative(fraction)),
                second.border_t_1(),
                divider
                    .left_0()
                    .right_0()
                    .top(relative(fraction))
                    .mt(px(-2.))
                    .h(px(5.))
                    .cursor_row_resize(),
            )
        } else {
            (
                row(),
                first.w(relative(fraction)),
                second.border_l_1(),
                divider
                    .top_0()
                    .bottom_0()
                    .left(relative(fraction))
                    .ml(px(-2.))
                    .w(px(5.))
                    .cursor_col_resize(),
            )
        };
        container
            .relative()
            .items_stretch()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(first.child(self.layout_view(&children[0], group, origin, a, focus, cx)))
            .child(second.child(self.layout_view(&children[1], gap, start, b, focus, cx)))
            .child(
                divider
                    .occlude()
                    .children(webview_cutout(cx))
                    .hover(|s| s.bg(rgb(colors.accent)))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            this.groups.cancel_expansion();
                            if event.click_count == 2 {
                                this.groups.layout.resize(gap, 0.5);
                                this.resizing = None;
                            } else {
                                this.resizing = Some(Resize::Divider {
                                    gap,
                                    stacked,
                                    offset,
                                    length,
                                });
                            }
                            cx.notify();
                        }),
                    ),
            )
    }

    fn group_view(&self, group: usize, width: f32, focus: u16, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let tabs = self.zen_tabs();
        let mut area = col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(colors.editor));
        let Some(tab) = self.groups.selected(group).and_then(|ix| self.tabs.get(ix)) else {
            if !self.groups.split() {
                return area.child(self.welcome(cx));
            }
            // A sparse extension placement reserves real, empty editor
            // groups. Give each one its own drop target and controls.
            return area.child(
                col()
                    .id(("empty-group", group))
                    .size_full()
                    .when(self.groups.focused() == group, |s| {
                        s.border_t_1().border_color(rgb(colors.accent))
                    })
                    .on_drop(cx.listener(move |app, drag: &tab_drag::TabDrag, w, cx| {
                        app.drop_tab(drag, group, 0, w, cx);
                    }))
                    .when(tabs != "none", |s| {
                        s.child(
                            row()
                                .h(px(35.))
                                .bg(rgb(colors.chrome))
                                .px(px(5.))
                                .child(spacer())
                                .when(self.groups.maximized(), |s| {
                                    s.child(self.restore_group_button(cx))
                                })
                                .child(
                                    tool_button(("empty-new", group), "New Text File", cx)
                                        .child(icon(
                                            self.product_icons.get("add", icons::ADD),
                                            16.,
                                            colors.text,
                                        ))
                                        .on_click(cx.listener(move |app, _, w, cx| {
                                            app.new_in_group(group, w, cx)
                                        })),
                                )
                                .child(
                                    tool_button(("empty-close", group), "Close Editor Group", cx)
                                        .child(icon(
                                            self.product_icons.get("close", icons::CLOSE),
                                            16.,
                                            colors.text,
                                        ))
                                        .on_click(cx.listener(move |app, _, w, cx| {
                                            app.close_empty_group(group, w, cx)
                                        })),
                                ),
                        )
                    }),
            );
        };
        if tabs != "none" {
            area = area.child(self.tabs_view(group, width, focus, tabs == "single", cx));
        }
        match tab {
            Tab::Diff(editor, id) => area.child(editor.render_with_insets(
                self.zen_option("hideLineNumbers"),
                Some((&self.insets, *id)),
                cx,
            )),
            Tab::Virtual(doc) => area
                .child(
                    row()
                        .h(px(23.))
                        .flex_shrink_0()
                        .px(px(14.))
                        .gap(px(8.))
                        .overflow_hidden()
                        .text_size(px(12.))
                        .text_color(rgb(colors.dim))
                        .child(if doc.saving() {
                            "Saving…"
                        } else if doc.writable {
                            "File"
                        } else {
                            "Read-only"
                        })
                        .child(
                            div().min_w_0().truncate().child(
                                if let Some(session) = doc
                                    .debug_session
                                    .as_ref()
                                    .and_then(|id| self.debug.sessions.iter().find(|s| &s.id == id))
                                {
                                    format!("{} · {} · {}", session.name, doc.title, doc.language)
                                } else {
                                    doc.path_label().to_owned()
                                },
                            ),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .pl(px(10.))
                        .overflow_hidden()
                        .key_context(self.editor_context(&doc.editor))
                        .when(doc.debug_session.is_some(), |el| {
                            el.capture_any_mouse_down(cx.listener(Self::gutter_down))
                        })
                        .child(self.source_editor(
                            &doc.editor,
                            None,
                            &doc.language,
                            None,
                            !doc.writable,
                            cx,
                        )),
                ),
            Tab::Search(page) => area.child(self.search_editor_view(page, width, cx)),
            Tab::Settings(page) => area.child(self.preferences_view(page, cx)),
            Tab::Shortcuts(page) => area.child(self.shortcuts_view(page, width, cx)),
            Tab::Extension(page) => area.child(self.extension_view(page, cx)),
            Tab::Custom(editor) => {
                let Some(nav) = editor.navigation.as_ref() else {
                    return area.child(editor.view(cx));
                };
                let panel = editor.pane.id.clone();
                let mut crumbs = row()
                    .id("custom-breadcrumbs")
                    .h(px(23.))
                    .flex_shrink_0()
                    .px(px(14.))
                    .gap(px(5.))
                    .overflow_hidden()
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim))
                    .cursor_pointer()
                    .hover(move |s| s.text_color(rgb(colors.text)))
                    .child(name(&editor.path))
                    .tooltip(|w, cx| Tooltip::new("Go to Symbol in Editor").build(w, cx))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        if let Some(ix) = app.panel_index(&panel) {
                            if app.active != ix {
                                app.activate(ix, true, w, cx);
                            }
                            app.document_symbols("@", w, cx);
                        }
                    }));
                if let Some(item) = nav.current_symbol() {
                    crumbs = crumbs
                        .child(icon(
                            self.product_icons
                                .get("chevron-right", icons::CHEVRON_RIGHT),
                            14.,
                            colors.dim,
                        ))
                        .children(
                            item.container
                                .clone()
                                .map(|text| div().truncate().child(format!("{text} ›"))),
                        )
                        .children(item.glyph().map(|svg| icon(svg, 14., colors.link)))
                        .child(div().truncate().child(item.name.clone()));
                }
                area.child(crumbs)
                    .child(div().flex_1().min_h_0().child(editor.view(cx)))
            }
            Tab::Notebook(book) => area.child(book.render(self, width, cx)),
            Tab::Terminal(page) => area.children(self.editor_terminal(page).cloned()),
            Tab::Browser(page) => {
                let mut bar = row()
                    .flex_shrink_0()
                    .h(px(40.))
                    .px(px(7.))
                    .gap(px(3.))
                    .border_b_1()
                    .border_color(rgb(colors.border));
                for (command, glyph, hint) in [
                    (browsers::BACK, icons::ARROW_LEFT, "Go Back"),
                    (browsers::FORWARD, icons::ARROW_RIGHT, "Go Forward"),
                    (browsers::RELOAD, icons::REFRESH, "Reload"),
                ] {
                    let id = page.id.clone();
                    bar = bar.child(
                        tool_button((command, page.address.entity_id().as_u64()), hint, cx)
                            .child(icon(glyph, 16., colors.text))
                            .on_click(cx.listener(move |app, _, w, cx| {
                                app.browser_action(&id, command, w, cx)
                            })),
                    );
                }
                area.key_context("IntegratedBrowser")
                    .child(
                        bar.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .ml(px(5.))
                                .child(Input::new(&page.address)),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .size_full()
                            .child(page.browser.element()),
                    )
            }
            Tab::Web(view) => area.child(
                div()
                    .flex_1()
                    .min_h_0()
                    .size_full()
                    .child(view.panel.element()),
            ),
            Tab::Doc(_) | Tab::Linked(_) => {
                let ix = self.groups.selected(group).unwrap();
                if self.detached_tab(ix) {
                    return area.child(
                        col()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .gap(px(12.))
                            .text_color(rgb(colors.dim))
                            .text_size(px(14.))
                            .child("This editor is open in another window.")
                            .child(
                                row()
                                    .gap(px(8.))
                                    .child(button(detached::FOCUS, "Focus Window", cx))
                                    .child(button(detached::RETURN, "Return Editor Here", cx)),
                            ),
                    );
                }
                let doc = self.tabs[self.model_index(ix).unwrap()].doc().unwrap();
                let editor = tab.editor().unwrap();
                let linked = matches!(tab, Tab::Linked(_));
                if !linked && let Some(merge) = self.merge_for(doc) {
                    area = area.child(merge.render(doc, self.zen_option("hideLineNumbers"), cx));
                }
                let target = editor.entity_id();
                let mut crumbs = row()
                    .h(px(23.))
                    .flex_shrink_0()
                    .px(px(14.))
                    .gap(px(4.))
                    .overflow_hidden()
                    .text_size(px(12.))
                    .text_color(rgb(colors.dim));
                if let Some(path) = &doc.path {
                    let relative = self.workspace.project.relative(path);
                    if let Some(dir) = relative.parent() {
                        for part in dir.iter() {
                            crumbs = crumbs
                                .child(part.to_string_lossy().into_owned())
                                .child(icon(
                                    self.product_icons
                                        .get("chevron-right", icons::CHEVRON_RIGHT),
                                    14.,
                                    colors.dim,
                                ));
                        }
                    }
                    crumbs = crumbs.child(self.file_icons.file(path, doc.language(), cx));
                }
                if !linked && self.coverage.editor_filter(doc) {
                    crumbs = crumbs.child(tool(
                        coverage::FILTER_EDITOR,
                        testing::FILTER,
                        "Filter Coverage by Test in This Editor",
                        cx,
                    ));
                    if let Some(test) = self.coverage.filtered_test() {
                        crumbs = crumbs.child(
                            div()
                                .max_w(px(150.))
                                .truncate()
                                .text_color(rgb(colors.link))
                                .child(test.label.clone()),
                        );
                    }
                }
                if !linked && let Some(hit) = self.coverage.label(doc, cx) {
                    crumbs = crumbs.child(div().text_color(rgb(colors.link)).child(hit));
                }
                area.child(crumbs.child(doc.title.clone())).child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .pl(px(10.))
                        .relative()
                        .key_context(self.editor_context(editor))
                        .capture_action(cx.listener(
                            move |app, _: &gpui_kit::component::input::Copy, window, cx| {
                                app.prepare_copy(target, false, window, cx);
                            },
                        ))
                        .capture_action(cx.listener(
                            move |app, _: &gpui_kit::component::input::Cut, window, cx| {
                                if app.extension_cut(target, window, cx) {
                                    cx.stop_propagation();
                                } else {
                                    app.prepare_copy(target, true, window, cx);
                                }
                            },
                        ))
                        .capture_action(cx.listener(
                            move |app, _: &gpui_kit::component::input::Paste, window, cx| {
                                if app.automatic_paste(target, window, cx)
                                    || app.take_paste(target, window, cx)
                                {
                                    cx.stop_propagation();
                                } else {
                                    cx.propagate();
                                }
                            },
                        ))
                        .on_drag_move(file_drop::external_move)
                        .on_drop(
                            cx.listener(move |app, drag: &file_drop::FileDrag, window, cx| {
                                if drag.owner == cx.entity_id()
                                    && file_drop::valid_paths(drag.paths())
                                    && drag.paths().iter().all(|path| !path.is_dir())
                                {
                                    app.file_drop(target, drag.paths(), window, cx);
                                }
                            }),
                        )
                        .on_drop(
                            cx.listener(move |app, drag: &gpui::ExternalPaths, window, cx| {
                                app.file_drop(target, drag.paths(), window, cx);
                            }),
                        )
                        .when(!linked, |el| {
                            el.capture_any_mouse_down(cx.listener(Self::editor_mouse_down))
                        })
                        .overflow_hidden()
                        .child(self.source_editor(
                            editor,
                            doc.path.as_deref(),
                            doc.language(),
                            Some(doc),
                            linked || doc.readonly.is_some(),
                            cx,
                        ))
                        .when(!linked, |el| el.children(self.lens_layer(doc, cx))),
                )
            }
        }
    }

    fn welcome(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        let mut start = col()
            .gap(px(5.))
            .w(px(260.))
            .child(div().text_size(px(18.)).mb(px(8.)).child("Start"));
        for (id, symbol, text) in [
            (
                "new",
                self.product_icons.get("new-file", icons::NEW_FILE),
                "New File…",
            ),
            (
                "open",
                self.product_icons.get("file", icons::FILE),
                "Open File…",
            ),
            (
                "folder",
                self.product_icons
                    .get("folder-opened", icons::FOLDER_OPENED),
                "Open Folder…",
            ),
            (
                "recent",
                self.product_icons.get("history", icons::HISTORY),
                "Open Recent…",
            ),
            (
                "quick",
                self.product_icons.get("go-to-file", icons::GO_TO_FILE),
                "Go to File…",
            ),
            (
                "extensions",
                self.product_icons.get("extensions", icons::EXTENSIONS),
                "Extensions…",
            ),
        ] {
            start = start.child(
                row()
                    .id(id)
                    .gap(px(8.))
                    .text_color(rgb(colors.link))
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .child(icon(symbol, 17., colors.link))
                    .child(text)
                    .on_click(cx.listener(move |this, _, w, cx| this.command(&Cmd(id), w, cx))),
            );
        }
        if let Some(recent) = cx.try_global::<recent::List>() {
            let current = recent::Entry::project(&self.workspace.project);
            let entries = recent
                .0
                .iter()
                .filter(|entry| **entry != current)
                .take(4)
                .cloned()
                .collect::<Vec<_>>();
            if !entries.is_empty() {
                start = start.child(
                    div()
                        .mt(px(17.))
                        .mb(px(3.))
                        .text_size(px(18.))
                        .child("Recent"),
                );
            }
            for (i, entry) in entries.into_iter().enumerate() {
                let tip = entry.detail();
                start = start.child(
                    row()
                        .id(("recent", i))
                        .gap(px(8.))
                        .cursor_pointer()
                        .text_color(rgb(colors.link))
                        .hover(|s| s.underline())
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                        .child(div().truncate().max_w(px(156.)).child(entry.label()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(12.))
                                .text_color(rgb(colors.dim))
                                .child(entry.parent()),
                        )
                        .on_click(
                            cx.listener(move |app, _, w, cx| app.open_recent(entry.clone(), w, cx)),
                        ),
                );
            }
        }
        let mut shortcuts = col()
            .gap(px(13.))
            .flex_1()
            .child(div().text_size(px(18.)).child("Keyboard Shortcuts"));
        for (id, text, mac, windows) in [
            ("commands", "Show All Commands", "⇧ ⌘ P", "Ctrl Shift P"),
            ("quick", "Go to File", "⌘ P", "Ctrl P"),
            ("search", "Find in Files", "⇧ ⌘ F", "Ctrl Shift F"),
            ("terminal", "Toggle Terminal", "⌃ \u{60}", "Ctrl \u{60}"),
        ] {
            let keys = if cfg!(target_os = "macos") {
                mac
            } else {
                windows
            };
            shortcuts = shortcuts.child(
                row()
                    .id(SharedString::from(format!("welcome-{id}")))
                    .gap(px(16.))
                    .cursor_pointer()
                    .hover(|s| s.text_color(rgb(colors.bright)))
                    .child(div().truncate().child(text))
                    .child(spacer())
                    .child(
                        row()
                            .gap(px(3.))
                            .children(keys.split_whitespace().map(|key| {
                                row()
                                    .h(px(21.))
                                    .min_w(px(21.))
                                    .px(px(3.))
                                    .justify_center()
                                    .rounded(px(3.))
                                    .bg(rgb(colors.input))
                                    .border_b_1()
                                    .border_color(rgb(colors.input_border))
                                    .child(key)
                            })),
                    )
                    .on_click(cx.listener(move |this, _, w, cx| this.command(&Cmd(id), w, cx))),
            );
        }
        col().id("welcome").size_full().overflow_y_scroll().child(
            col()
                .w_full()
                .min_h_full()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .px(px(24.))
                .child(
                    col()
                        .w_full()
                        .max_w(px(660.))
                        .pb(px(68.))
                        .child(
                            div()
                                .text_size(px(36.))
                                .line_height(px(49.))
                                .font_weight(FontWeight::LIGHT)
                                .child("Code GPUI"),
                        )
                        .child(
                            div()
                                .text_size(px(22.))
                                .line_height(px(32.))
                                .text_color(rgb(colors.dim))
                                .mb(px(36.))
                                .child(self.workspace.project.name()),
                        )
                        .child(
                            row()
                                .items_start()
                                .gap(px(34.))
                                .child(start)
                                .child(shortcuts),
                        ),
                ),
        )
    }

    fn bottom_view(&self, layout: panel_position::Layout, cx: &mut Context<Self>) -> Div {
        static CLEAR: std::sync::LazyLock<Vec<u8>> =
            std::sync::LazyLock::new(|| icons::codicon('\u{eabf}').unwrap());
        static COPY: std::sync::LazyLock<Vec<u8>> =
            std::sync::LazyLock::new(|| icons::codicon('\u{ebcc}').unwrap());
        let colors = theme::palette(cx);
        let actions = row()
            .gap(px(5.))
            .min_w_0()
            .when(self.bottom == Bottom::Tasks, |s| {
                s.when_some(self.tasks.label(), |s, label| {
                    s.child(
                        row()
                            .id("task-run-list")
                            .gap(px(5.))
                            .min_w_0()
                            .max_w(px(220.))
                            .px(px(6.))
                            .h(px(22.))
                            .cursor_pointer()
                            .bg(rgb(colors.input))
                            .border_1()
                            .border_color(rgb(colors.input_border))
                            .text_size(px(12.))
                            .child(div().min_w_0().truncate().child(label))
                            .child(icon(
                                self.product_icons.get("chevron-down", icons::CHEVRON_DOWN),
                                14.,
                                colors.text,
                            ))
                            .on_click(
                                cx.listener(|app, _, w, cx| app.command(&Cmd("switchTask"), w, cx)),
                            ),
                    )
                })
            })
            .when(self.bottom == Bottom::Debug, |s| {
                s.when_some(self.repl.label(), |s, label| {
                    s.child(
                        row()
                            .id("debug-console-list")
                            .gap(px(5.))
                            .min_w_0()
                            .max_w(px(220.))
                            .px(px(6.))
                            .h(px(22.))
                            .cursor_pointer()
                            .bg(rgb(colors.input))
                            .border_1()
                            .border_color(rgb(colors.input_border))
                            .text_size(px(12.))
                            .child(div().min_w_0().truncate().child(label))
                            .child(icon(
                                self.product_icons.get("chevron-down", icons::CHEVRON_DOWN),
                                14.,
                                colors.text,
                            ))
                            .on_click(cx.listener(|app, _, w, cx| {
                                app.command(&Cmd("debug.selectConsole"), w, cx)
                            })),
                    )
                })
                .child(tool(
                    "debug.copyConsole",
                    self.product_icons.get("copy", &COPY),
                    "Copy All",
                    cx,
                ))
                .child(tool(
                    "debug.clearConsole",
                    self.product_icons.get("clear-all", &CLEAR),
                    "Clear Console",
                    cx,
                ))
            })
            .when(self.bottom == Bottom::Output, |s| {
                static LOCK: std::sync::LazyLock<Vec<u8>> =
                    std::sync::LazyLock::new(|| icons::codicon('\u{ea75}').unwrap());
                static UNLOCK: std::sync::LazyLock<Vec<u8>> =
                    std::sync::LazyLock::new(|| icons::codicon('\u{eb74}').unwrap());
                s.child(
                    row()
                        .id("channel-list")
                        .gap(px(5.))
                        .min_w_0()
                        .max_w(px(220.))
                        .px(px(6.))
                        .h(px(22.))
                        .cursor_pointer()
                        .bg(rgb(colors.input))
                        .border_1()
                        .border_color(rgb(colors.input_border))
                        .text_size(px(12.))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .child(self.channels.label().to_owned()),
                        )
                        .child(icon(
                            self.product_icons.get("chevron-down", icons::CHEVRON_DOWN),
                            14.,
                            colors.text,
                        ))
                        .on_click(cx.listener(|app, _, w, cx| {
                            app.command(&Cmd("workbench.action.showOutputChannels"), w, cx)
                        })),
                )
                .when_some(
                    self.channels
                        .active()
                        .and_then(|c| c.level)
                        .and_then(|i| output::LEVELS.get(i)),
                    |s, level| {
                        s.child(
                            row()
                                .id("output.level")
                                .text_size(px(11.))
                                .cursor_pointer()
                                .child(*level)
                                .tooltip(|w, cx| Tooltip::new("Set Log Level").build(w, cx))
                                .on_click(cx.listener(|app, _, w, cx| {
                                    app.command(&Cmd("output.level"), w, cx)
                                })),
                        )
                    },
                )
                .child(tool(
                    "workbench.output.action.clearOutput",
                    self.product_icons.get("clear-all", &CLEAR),
                    "Clear Output",
                    cx,
                ))
                .child(if self.channels.locked {
                    tool(
                        "output.lock",
                        self.product_icons.get("lock", &LOCK),
                        "Enable Auto Scrolling",
                        cx,
                    )
                } else {
                    tool(
                        "output.lock",
                        self.product_icons.get("unlock", &UNLOCK),
                        "Disable Auto Scrolling",
                        cx,
                    )
                })
            })
            .when(self.bottom == Bottom::Terminal, |s| {
                s.child(self.terminal_tabs(cx))
                    .when(self.panel_has_fixes(), |s| {
                        s.child(tool(
                            "workbench.action.terminal.showQuickFixes",
                            self.product_icons.get("lightbulb", icons::lightbulb()),
                            "Show Terminal Quick Fixes",
                            cx,
                        ))
                    })
                    .child(tool(
                        "terminalNew",
                        self.product_icons.get("add", icons::ADD),
                        "Create New Terminal",
                        cx,
                    ))
                    .child(tool(
                        "terminalProfile",
                        self.product_icons.get("chevron-down", icons::CHEVRON_DOWN),
                        "Create New Terminal (With Profile)",
                        cx,
                    ))
                    .when(self.may_move_terminal(), |s| {
                        static UP: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| {
                            icons::codicon('\u{eaa1}')
                                .unwrap_or_else(|| icons::LAYOUT_PANEL.to_vec())
                        });
                        s.child(tool(
                            terminals::editor::TO_EDITOR,
                            self.product_icons.get("arrow-up", &UP),
                            "Move Terminal into Editor Area",
                            cx,
                        ))
                    })
                    .child(tool(
                        "terminalSplitPanel",
                        self.product_icons.get("split-horizontal", icons::SPLIT),
                        "Split Terminal",
                        cx,
                    ))
                    .child(
                        row()
                            .id("kill")
                            .cursor_pointer()
                            .tooltip(|w, cx| Tooltip::new("Kill Terminal").build(w, cx))
                            .child(icon(
                                self.product_icons.get("trash", icons::TRASH),
                                15.,
                                colors.text,
                            ))
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.close_terminal(w, cx);
                            })),
                    )
            });
        let strip = self.panel_header(layout.panel[0], actions, cx);
        let body = match self.bottom {
            Bottom::Terminal if self.active_terminal().is_none() => row()
                .size_full()
                .justify_center()
                .child(button("terminalNew", "Create New Terminal", cx))
                .into_any_element(),
            Bottom::Terminal => self.terminal_view(cx).into_any_element(),
            Bottom::Tasks => self.tasks_view(cx).into_any_element(),
            Bottom::Debug => self.debug_console(layout.panel[1], cx).into_any_element(),
            Bottom::Comments => self.comments_panel(cx).into_any_element(),
            Bottom::Output => div()
                .id("output-body")
                .px(px(18.))
                .size_full()
                .when_some(self.channels.editor.as_ref(), |s, editor| {
                    s.child(
                        Editor::new(editor)
                            .readonly(true)
                            .appearance(false)
                            .bordered(false)
                            .size_full()
                            .font_family("Menlo")
                            .text_color(rgb(colors.text))
                            .text_size(px(12.))
                            .line_height(px(18.)),
                    )
                })
                .into_any_element(),
            Bottom::Problems => self.problems_panel(cx).into_any_element(),
        };
        self.panel_frame(layout, strip, body, cx)
    }

    fn restricted_panel(&self, feature: &'static str, cx: &mut Context<Self>) -> Div {
        col()
            .mx(px(14.))
            .my(px(8.))
            .gap(px(10.))
            .text_size(px(12.))
            .child(format!("{feature} is disabled in Restricted Mode."))
            .child(button(
                "workbench.trust.manage",
                "Manage Workspace Trust…",
                cx,
            ))
    }

    fn status_palette(&self, cx: &gpui::App) -> theme::Palette {
        let mut p = theme::palette(cx);
        if self.debug.color_status() && self.settings.get("debug.enableStatusBarColor", "") != false
        {
            p.status = theme::named_color(cx, "statusBar.debuggingBackground", p.status)
                .unwrap_or(0xcc6633);
            p.status_text = theme::named_color(cx, "statusBar.debuggingForeground", p.status)
                .unwrap_or(p.status_text);
            p.border =
                theme::named_color(cx, "statusBar.debuggingBorder", p.status).unwrap_or(p.border);
        }
        p
    }

    fn status_bar(&self, cx: &mut Context<Self>) -> Div {
        let colors = self.status_palette(cx);
        let count = |s: &str| {
            self.problems
                .iter()
                .filter(|p| p.severity == s)
                .count()
                .to_string()
        };
        let mut status = row()
            .h(px(self.status_height()))
            .flex_shrink_0()
            .text_size(px(12.))
            .gap(px(13.))
            .pr(px(11.))
            .overflow_hidden()
            .bg(rgb(colors.status))
            .text_color(rgb(colors.status_text))
            .border_t_1()
            .border_color(rgb(colors.border))
            .child(
                row()
                    .id("quick-access")
                    .w(px(35.))
                    .h_full()
                    .bg(rgb(colors.accent))
                    .justify_center()
                    .cursor_pointer()
                    .child(icon(
                        self.product_icons.get("remote", icons::REMOTE),
                        15.,
                        colors.button_text,
                    ))
                    .on_click(cx.listener(|this, _, w, cx| this.command(&Cmd("commands"), w, cx))),
            )
            .when(!self.trust.trusted, |s| {
                s.child(
                    row()
                        .id("trust-status")
                        .cursor_pointer()
                        .gap(px(4.))
                        .child(icon(
                            self.product_icons.get("warning", icons::WARNING),
                            14.,
                            colors.status_text,
                        ))
                        .child("Restricted Mode")
                        .tooltip(|w, cx| Tooltip::new("Manage Workspace Trust").build(w, cx))
                        .on_click(cx.listener(|app, _, w, cx| app.manage_trust(w, cx))),
                )
            })
            .when(
                !self.git.branch.is_empty() && self.scm.active.is_none(),
                |s| {
                    let label = if self.workspace.project.folders.len() > 1 {
                        format!("{} • {}", self.git_folder_name(), self.git.branch)
                    } else {
                        self.git.branch.clone()
                    };
                    s.child(
                        row()
                            .id("branch")
                            .cursor_pointer()
                            .gap(px(4.))
                            .child(icon(
                                self.product_icons.get("git-branch", icons::GIT_BRANCH),
                                14.,
                                colors.status_text,
                            ))
                            .child(div().max_w(px(225.)).truncate().child(label))
                            .tooltip(|w, cx| Tooltip::new("Switch Branch").build(w, cx))
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.git_command("git.checkout", w, cx)
                            })),
                    )
                },
            )
            .map(|s| self.scm_status_bar(s, cx))
            .child(
                row()
                    .id("problem-count")
                    .gap(px(4.))
                    .cursor_pointer()
                    .child(icon(
                        self.product_icons.get("error", icons::ERROR),
                        14.,
                        colors.status_text,
                    ))
                    .child(count("error"))
                    .child(icon(
                        self.product_icons.get("warning", icons::WARNING),
                        14.,
                        colors.status_text,
                    ))
                    .child(count("warn"))
                    .on_click(
                        cx.listener(|this, _, w, cx| this.show_bottom(Bottom::Problems, w, cx)),
                    ),
            );
        if self.debug_status_item() {
            status = status.child(
                row()
                    .id("debug-status")
                    .cursor_pointer()
                    .gap(px(4.))
                    .min_w_0()
                    .max_w(px(170.))
                    .child(icon(
                        self.product_icons.get("debug-alt-small", debug::ICON),
                        15.,
                        colors.status_text,
                    ))
                    .child(
                        div()
                            .truncate()
                            .child(self.debug.last_launch.clone().unwrap_or_default()),
                    )
                    .tooltip(|w, cx| {
                        Tooltip::new("Select and Start Debug Configuration").build(w, cx)
                    })
                    .on_click(cx.listener(|app, _, w, cx| {
                        app.command(&Cmd("debug.selectAndStart"), w, cx)
                    })),
            );
        }
        for progress in self.progress.values().rev() {
            let id = progress.id;
            let mut label = progress.title.clone();
            if let Some(percent) = progress.percent {
                label.push_str(&format!("  {percent:.0}%"));
            }
            if !progress.message.is_empty() {
                label.push_str(" · ");
                label.push_str(&progress.message);
            }
            status = status.child(
                row()
                    .gap(px(5.))
                    .min_w_0()
                    .max_w(px(300.))
                    .child(icon(
                        self.product_icons.get("refresh", icons::REFRESH),
                        13.,
                        colors.status_text,
                    ))
                    .child(
                        div()
                            .id(("progress", id as usize))
                            .truncate()
                            .child(label.clone())
                            .tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx)),
                    )
                    .when(progress.cancellable, |s| {
                        s.child(
                            tool_button(("cancel-progress", id as usize), "Cancel", cx)
                                .size(px(16.))
                                .child(icon(
                                    self.product_icons.get("close", icons::CLOSE),
                                    13.,
                                    colors.status_text,
                                ))
                                .on_click(cx.listener(move |app, _, _, _| {
                                    app.send(json!({"type":"cancelProgress","id":id}))
                                })),
                        )
                    }),
            );
        }
        status = self.status_items(status, cx);
        status.child(
            row()
                .id("notifications")
                .cursor_pointer()
                .child(icon(
                    self.product_icons.get("bell", icons::BELL),
                    14.,
                    colors.status_text,
                ))
                .on_click(cx.listener(|this, _, w, cx| this.show_bottom(Bottom::Output, w, cx))),
        )
    }

    fn editor_choice_icon(&self, index: usize, cx: &gpui::App) -> Option<gpui::AnyElement> {
        let Picker::Editors(editors) = self.picker.as_ref()? else {
            return None;
        };
        let ix = editors.resolve(index, self)?;
        Some(self.tab_icon(&self.tabs[ix], cx))
    }

    fn quick_button(
        &self,
        button: &host::PickButton,
        item: Option<usize>,
        live: host::LiveInput,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let handle = button.handle;
        let glyph = button.icon.and_then(icons::codicon);
        let svg = self.product_icons.get(
            button.icon_id.as_deref().unwrap_or_default(),
            glyph.as_deref().unwrap_or(if handle == -1 {
                icons::ARROW_LEFT
            } else {
                icons::ELLIPSIS
            }),
        );
        tool_button(SharedString::from(format!("quick-{item:?}-{handle}")), button.tooltip.clone(), cx)
            .child(icon(svg, 15., colors.text))
            .when(button.checked == Some(true), |s| s.bg(rgb(colors.selected)))
            .on_click(cx.listener(move |app,_,_,cx| {
                cx.stop_propagation();
                if app.live_input() != Some(live) {return;}
                let mut message = json!({"type":"quickInput","session":live.session,"revision":live.revision,"action":"button","handle":handle});
                if let Some(id) = item {message["item"] = json!(id);}
                app.send(message);
            }))
    }

    fn overlay(&self, picker: &Picker, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let live = self.live_input();
        let tall = matches!(picker, Picker::Extension { items: Some(items), .. }
            if items.iter().any(|item| item.detail.is_some() || item.group.is_some()));
        let row_height = if tall { 43. } else { 25. };
        let height = self.choices.len().min(if tall { 8 } else { 12 }) as f32 * row_height;
        let mut picker_view = col()
            .id("picker")
            .w(relative(0.67))
            .max_w(px(600.))
            .p(px(6.))
            .bg(rgb(colors.picker))
            .rounded(px(6.))
            .border_1()
            .border_color(rgb(colors.input_border))
            .shadow_xl()
            .occlude()
            .children(webview_cutout(cx))
            .when(
                !picker
                    .input()
                    .is_some_and(|input| input.options.ignore_focus_out),
                |s| s.on_mouse_down_out(cx.listener(|this, _, w, cx| this.dismiss(w, cx))),
            );
        if let Picker::Debug(input) = picker {
            picker_view = picker_view.child(div().pb(px(6.)).truncate().child(input.title()));
        }
        if let Picker::Breakpoint(edit) = picker {
            picker_view = picker_view.child(div().pb(px(6.)).child(edit.title()));
        }
        if let Picker::Extension { title, input, .. } = picker
            && (title.is_some() || input.options.busy || !input.options.buttons.is_empty())
        {
            let mut header = row().pb(px(6.)).gap(px(4.));
            if let Some(live) = live {
                for back in input.options.buttons.iter().filter(|b| b.handle == -1) {
                    header = header.child(self.quick_button(back, None, live, cx));
                }
            }
            header = header.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(title.clone().unwrap_or_default()),
            );
            if let Some(session) = input.options.rename_session {
                let busy = input.options.busy;
                header = header.child(
                    button_base(
                        "rename-suggestions",
                        if busy { "Stop" } else { "Suggest Names" },
                        cx,
                    )
                    .tooltip(move |w, cx| {
                        Tooltip::new(if busy {
                            "Stop generating names"
                        } else {
                            "Request new names (Ctrl+Space)"
                        })
                        .build(w, cx)
                    })
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.request_rename_suggestions(session, busy, cx);
                        w.focus(&app.query.focus_handle(cx), cx);
                    })),
                );
            }
            if input.options.busy {
                header = header.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child("Working…"),
                );
            }
            if let Some(live) = live {
                for button in input.options.buttons.iter().filter(|b| b.handle != -1) {
                    header = header.child(self.quick_button(button, None, live, cx));
                }
            }
            picker_view = picker_view.child(header);
        }
        if picker.prompt().contains(['\n', '\r']) {
            picker_view = picker_view.child(
                div()
                    .id("picker-details")
                    .max_h(px(170.))
                    .overflow_y_scroll()
                    .pb(px(8.))
                    .text_color(rgb(colors.text))
                    .child(picker.prompt().to_owned()),
            );
        }
        picker_view = picker_view.child(
            row()
                .gap(px(3.))
                .bg(rgb(colors.input))
                .border_1()
                .border_color(rgb(colors.accent))
                .px(px(6.))
                .rounded(px(3.))
                .when(matches!(picker, Picker::Commands), |s| s.child(">"))
                .child(
                    Input::new(&self.query)
                        .disabled(picker.input().is_some_and(|input| input.options.disabled))
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .h(px(28.)),
                ),
        );
        if let Some(input) = picker.input() {
            if let Some(prompt) = &input.options.prompt {
                picker_view =
                    picker_view.child(div().pt(px(5.)).text_size(px(12.)).child(prompt.clone()));
            }
            if let Some(result) = &input.validation {
                let level = match result.severity {
                    3 => "error",
                    2 => "warn",
                    _ => "info",
                };
                picker_view = picker_view.child(
                    row().gap(px(6.)).pt(px(5.)).child(severity(level)).child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .child(result.message.clone()),
                    ),
                );
            }
        }
        if height > 0. {
            picker_view = picker_view.child(
                uniform_list(
                    "picker-list",
                    self.choices.len(),
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|ix| {
                                let choice = &this.choices[ix];
                                let active = ix == this.selected;
                                let rename =
                                    this.rename_session().map(|id| (id, choice.title.clone()));
                                let item = match &this.picker {
                                    Some(Picker::Extension {
                                        items: Some(items), ..
                                    }) => items.iter().find(|item| item.handle == choice.index),
                                    _ => None,
                                };
                                let subtitle = item
                                    .map(|item| {
                                        [item.group.as_deref(), item.detail.as_deref()]
                                            .into_iter()
                                            .flatten()
                                            .collect::<Vec<_>>()
                                            .join(" · ")
                                    })
                                    .unwrap_or_default();
                                row()
                                    .id(ix)
                                    .w_full()
                                    .h(px(row_height))
                                    .px(px(7.))
                                    .gap(px(9.))
                                    .rounded(px(3.))
                                    .cursor_pointer()
                                    .when(active, |s| {
                                        s.bg(rgb(colors.active)).text_color(rgb(colors.active_text))
                                    })
                                    .when(!active, |s| s.hover(|s| s.bg(rgb(colors.selected))))
                                    .when_some(
                                        this.picker.as_ref().and_then(Picker::checked),
                                        |s, checked| {
                                            let marked = checked.contains(&choice.index);
                                            s.child(
                                                row()
                                                    .size(px(15.))
                                                    .flex_shrink_0()
                                                    .justify_center()
                                                    .rounded(px(3.))
                                                    .border_1()
                                                    .border_color(rgb(if active {
                                                        colors.active_text
                                                    } else {
                                                        colors.dim
                                                    }))
                                                    .text_size(px(12.))
                                                    .when(marked, |s| {
                                                        s.bg(rgb(colors.button))
                                                            .text_color(rgb(colors.button_text))
                                                            .child("✓")
                                                    }),
                                            )
                                        },
                                    )
                                    .when_some(
                                        this.editor_choice_icon(choice.index, cx),
                                        |s, glyph| s.child(glyph),
                                    )
                                    .when_some(choice.glyph, |s, glyph| {
                                        s.child(icon(
                                            glyph,
                                            16.,
                                            if active {
                                                colors.active_text
                                            } else {
                                                colors.link
                                            },
                                        ))
                                    })
                                    .child(
                                        col()
                                            .min_w_0()
                                            .child(div().truncate().child(choice.title.clone()))
                                            .when(!subtitle.is_empty(), |s| {
                                                s.child(
                                                    div()
                                                        .truncate()
                                                        .text_size(px(11.))
                                                        .text_color(rgb(if active {
                                                            colors.active_text
                                                        } else {
                                                            colors.dim
                                                        }))
                                                        .child(subtitle),
                                                )
                                            }),
                                    )
                                    .child(spacer())
                                    .child(
                                        div()
                                            .id("choice-detail")
                                            .when(!choice.detail.is_empty(), |s| {
                                                let text = choice.detail.clone();
                                                s.tooltip(move |w, cx| {
                                                    Tooltip::new(text.clone()).build(w, cx)
                                                })
                                            })
                                            .max_w(relative(0.5))
                                            .text_size(px(11.))
                                            .truncate()
                                            .text_color(rgb(if active {
                                                colors.active_text
                                            } else {
                                                colors.dim
                                            }))
                                            .child(choice.detail.clone()),
                                    )
                                    .when_some(live.zip(item), |mut s, (live, item)| {
                                        for button in &item.buttons {
                                            s = s.child(this.quick_button(
                                                button,
                                                Some(item.handle),
                                                live,
                                                cx,
                                            ));
                                        }
                                        s
                                    })
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        if this.live_input() != live
                                            || rename.as_ref().is_some_and(|(id, name)| {
                                                this.rename_session() != Some(*id)
                                                    || this
                                                        .choices
                                                        .get(ix)
                                                        .is_none_or(|row| row.title != *name)
                                            })
                                        {
                                            return;
                                        }
                                        if !this.toggle_choice(ix, w, cx) {
                                            this.choose(ix, w, cx)
                                        }
                                    }))
                            })
                            .collect()
                    }),
                )
                .mt(px(5.))
                .h(px(height))
                .track_scroll(&self.choice_scroll),
            );
        } else if !matches!(
            picker,
            Picker::Line
                | Picker::NewBranch(_)
                | Picker::NewExtensionProfile(_)
                | Picker::Breakpoint(_)
                | Picker::Debug(_)
                | Picker::Extension { items: None, .. }
        ) && !matches!(picker, Picker::TaskConfig(menu) if menu.is_input())
        {
            let message = match picker {
                Picker::Branches { list: None, .. } => "Reading local branches…",
                Picker::WorkspaceSymbols {
                    state: symbols::Search::Loading { .. },
                    ..
                } => "Searching workspace symbols…",
                Picker::WorkspaceSymbols {
                    state: symbols::Search::Resolving,
                    ..
                } => "Opening symbol…",
                Picker::WorkspaceSymbols { .. } => "No matching workspace symbols",
                Picker::Versions(menu) if menu.loading() => {
                    "Loading compatible versions from Open VSX…"
                }
                Picker::Rollback(menu) if menu.loading() => "Checking offline versions…",
                Picker::DocumentSymbols { items: None, .. } => "Loading document symbols…",
                Picker::DocumentSymbols {
                    items: Some(items), ..
                } if items.is_empty() => "No symbols found in this editor",
                _ => "No matching results",
            };
            picker_view = picker_view.child(div().p(px(7.)).child(message));
        }
        if let Some(checked) = picker.checked() {
            picker_view =
                picker_view.child(
                    row()
                        .pt(px(6.))
                        .gap(px(8.))
                        .text_size(px(12.))
                        .text_color(rgb(colors.dim))
                        .child(format!("{} selected", checked.len()))
                        .child(div().flex_1().truncate().child("Space to toggle"))
                        .child(
                            tool_button("picker-cancel", "Cancel (Escape)", cx)
                                .child(icon(
                                    self.product_icons.get("close", icons::CLOSE),
                                    16.,
                                    colors.text,
                                ))
                                .on_click(cx.listener(|this, _, w, cx| this.dismiss(w, cx))),
                        )
                        .child(button_base("picker-accept", "OK", cx).on_click(
                            cx.listener(|this, _, w, cx| this.choose(this.selected, w, cx)),
                        )),
                );
        }
        row()
            .absolute()
            .top(px(8.))
            .left_0()
            .right_0()
            .justify_center()
            .child(picker_view)
    }
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        self.sync_linked(window, cx);
        self.sync_highlight_peers(cx);
        self.sync_output(window, cx);
        self.sync_gutters(cx);
        self.sync_folding(window, cx);
        self.sync_sticky(cx);
        self.sync_lenses(cx);
        self.sync_editor_spacers(cx);
        self.sync_document_links(cx);
        self.sync_blame(false, cx);
        self.sync_timeline(cx);
        self.sync_timeline_context(window);
        let size = window.viewport_size();
        self.sync_file_decorations(f32::from(size.height));
        self.clamp_parts(window);
        let panel = self.panel_layout(window);
        let activity_width = self.activity_width();
        let status_height = self.status_height();
        col()
            .id("workbench")
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .key_context("Workbench")
            .child(self.selection_input.end_gestures())
            .bg(rgb(colors.chrome))
            .text_size(px(13.))
            .text_color(rgb(colors.text))
            .line_height(px(19.))
            .on_action(cx.listener(Self::command))
            .on_action(cx.listener(Self::tab_action))
            .on_action(cx.listener(Self::edit_point))
            .on_action(cx.listener(Self::edit_function))
            .on_action(cx.listener(Self::edit_data))
            .on_action(cx.listener(Self::add_data))
            .on_action(cx.listener(Self::restart_debug_frame))
            .on_action(cx.listener(Self::run_debug_cursor))
            .on_action(cx.listener(Self::run_menu))
            .on_action(cx.listener(Self::run_editor_title))
            .on_action(cx.listener(Self::run_notebook_toolbar))
            .on_action(cx.listener(Self::run_scm_menu))
            .on_action(cx.listener(Self::run_tree_menu))
            .on_action(
                cx.listener(|app, tab: &panel::Activate, w, cx| app.show_bottom(tab.0, w, cx)),
            )
            .on_action(cx.listener(Self::run_timeline_menu))
            .on_action(cx.listener(Self::run_scm_compare))
            .on_action(
                cx.listener(|app, action: &secondary::ViewAction, _, _| app.execute(&action.0)),
            )
            .on_action(cx.listener(Self::explorer_action))
            .capture_any_mouse_down(cx.listener(|app, _, _, cx| app.note_activity(cx)))
            .capture_action(
                cx.listener(|app, _: &gpui_kit::component::input::Undo, window, cx| {
                    app.replay_eol(true, window, cx);
                }),
            )
            .capture_action(
                cx.listener(|app, _: &gpui_kit::component::input::Redo, window, cx| {
                    app.replay_eol(false, window, cx);
                }),
            )
            .capture_key_down(cx.listener(|app, event, window, cx| {
                app.note_activity(cx);
                app.readonly_key(event, window, cx);
                app.capture(event, window, cx);
            }))
            .on_modifiers_changed(
                cx.listener(|app, event: &gpui::ModifiersChangedEvent, w, cx| {
                    if !event.modifiers.control {
                        app.finish_editor_switch(w, cx);
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, window, cx| {
                let hovered = !e.dragging() && this.inline_toolbar_hovered(e.position, cx);
                this.inline.set_hovered(hovered, cx);
                if let Some(side) = this.resizing {
                    if !e.dragging() {
                        this.resizing = None;
                        return;
                    }
                    match side {
                        Resize::Minimap(drag) => minimap::drag(this, drag, e.position.y, cx),
                        Resize::Center(mut drag) => {
                            this.centered.state = drag.update(
                                f32::from(e.position.x),
                                this.editor_minimum()[0],
                                e.modifiers.alt,
                            );
                            this.resizing = Some(Resize::Center(drag));
                        }
                        Resize::Terminal {
                            left,
                            right,
                            start,
                            origin,
                        } => {
                            this.terminals.resize(
                                left,
                                right,
                                start,
                                f32::from(e.position.x) - origin,
                            );
                        }
                        Resize::DebugToolbar { offset_x, offset_y } => {
                            this.debug.toolbar_position = Some((
                                f32::from(e.position.x) - offset_x,
                                f32::from(e.position.y) - offset_y,
                            ));
                        }
                        Resize::Primary => {
                            this.sidebar_width =
                                (f32::from(e.position.x) - this.activity_width()).max(155.)
                        }
                        Resize::Panel(drag) => this.drag_panel(
                            drag,
                            [f32::from(e.position.x), f32::from(e.position.y)],
                            window,
                        ),
                        Resize::Divider {
                            gap,
                            stacked,
                            offset,
                            length,
                        } => {
                            let position = if stacked { e.position.y } else { e.position.x };
                            this.groups
                                .layout
                                .resize(gap, (f32::from(position) - offset) / length);
                        }
                        Resize::Secondary => {
                            this.secondary.width =
                                f32::from(window.viewport_size().width - e.position.x).max(260.)
                        }
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if matches!(
                        this.resizing.take(),
                        Some(Resize::Center(_) | Resize::Minimap(_))
                    ) {
                        cx.notify();
                    }
                }),
            )
            .child(self.titlebar(cx))
            .child(
                row()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .when(activity_width > 0., |s| s.child(self.activities(cx)))
                    .when(self.sidebar_visible, |s| s.child(self.sidebar(cx)))
                    .child(
                        col()
                            .map(|s| match panel.position {
                                panel_position::Position::Left => s.flex_row_reverse(),
                                panel_position::Position::Right => s.flex_row(),
                                panel_position::Position::Top => s.flex_col_reverse(),
                                panel_position::Position::Bottom => s,
                            })
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .child(self.editor_view(window, panel, cx))
                            .on_children_prepainted(cx.processor(
                                |app, _: Vec<gpui::Bounds<gpui::Pixels>>, window, cx| {
                                    app.observe_sticky(window, cx);
                                    app.sync_editor_viewports(cx);
                                },
                            ))
                            .when(self.bottom_visible, |s| {
                                s.child(self.bottom_view(panel, cx))
                            }),
                    )
                    .when(self.secondary.visible, |s| {
                        s.child(self.secondary_sidebar(cx))
                    }),
            )
            .when(status_height > 0., |s| s.child(self.status_bar(cx)))
            .when(self.debug_toolbar_location() == Toolbar::Floating, |s| {
                s.child(self.debug_toolbar(
                    Toolbar::Floating,
                    f32::from(size.width),
                    f32::from(size.height),
                    cx,
                ))
            })
            .when_some(self.search.review.as_deref(), |s, review| {
                s.child(self.replacement_review(review, cx))
            })
            .when_some(self.toast.as_ref(), |s, (level, text)| {
                s.child(
                    row()
                        .id("toast")
                        .absolute()
                        .bottom(px(status_height + 11.))
                        .right(px(12.))
                        .w(px(380.))
                        .gap(px(10.))
                        .p(px(12.))
                        .rounded(px(5.))
                        .bg(rgb(colors.picker))
                        .shadow_lg()
                        .occlude()
                        .children(webview_cutout(cx))
                        .border_1()
                        .border_color(rgb(colors.input_border))
                        .child(severity(level))
                        .child(div().flex_1().line_clamp(6).child(text.clone()))
                        .child(
                            row()
                                .id("dismiss")
                                .cursor_pointer()
                                .child(icon(
                                    self.product_icons.get("close", icons::CLOSE),
                                    16.,
                                    colors.text,
                                ))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.toast = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .when_some(self.language_status.anchor, |s, anchor| {
                s.child(self.language_status_popup(anchor, window, cx))
            })
            .when(self.inline.toolbar_visible(), |s| {
                s.children(self.inline_toolbar(cx))
            })
            .when_some(self.picker.as_ref(), |s, p| s.child(self.overlay(p, cx)))
            .when(
                self.completion.menu().is_some() || self.signatures.visible.is_some(),
                |s| {
                    s.when_some(self.tabs.get(self.active).and_then(Tab::doc), |s, doc| {
                        s.child(self.editor_overlays(doc.editor.clone(), cx))
                    })
                },
            )
    }
}
