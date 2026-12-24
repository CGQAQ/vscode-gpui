mod accessible_view;
mod action_list_view;
mod activity_bar;
mod app_icon;
mod bars;
mod carry;
mod change_marks;
mod color_picker;
pub(super) mod comment_gutter;
mod comment_list;
mod comment_threads_view;
pub(super) mod control_layer;
mod coverage_view;
mod crumbs;
pub(super) mod cursor_layer;
mod debug;
pub(super) mod dialog;
pub(super) mod drop_area;
mod empty_hint_layer;
mod empty_view;
mod explorer_row;
mod extension;
mod file_drop;
mod find_row;
pub(super) mod find_widget;
mod gallery;
pub(super) mod grips;
mod guests;
pub(super) mod guide_layer;
mod halves_view;
mod hierarchy_view;
mod hints;
pub(super) mod hover_card;
mod inline_toolbar;
mod inner;
pub(super) mod language_status;
mod layout_controls;
pub(super) mod letter_banner;
mod lightbulb;
pub(super) mod lines;
mod looks;
pub(super) mod menu_bar;
mod modal_view;
mod notice_view;
mod open_editors_view;
mod outline_view;
mod output_view;
mod panel;
mod paste_button;
mod path_dialog;
mod peek_view;
mod pinned_rows;
mod playground_view;
pub(super) mod pointer;
pub(super) mod popup_menu;
pub(super) mod preferences;
mod problem_list;
mod problem_status;
mod processes;
mod profile_page;
mod quick_diff;
mod quick_rows;
mod refactor_view;
pub(super) mod release_notes;
mod repl;
mod replace_review;
mod report;
pub(in crate::workbench) mod roles;
mod row_files;
mod running;
pub(super) mod sash;
mod search;
mod search_results_editor;
mod secondary;
mod section;
pub(super) mod selection_layer;
mod source_control;
mod source_editor;
mod stack;
pub(super) mod status;
mod sticky_scroll;
pub(super) mod strip;
pub(crate) mod suggestions;
pub(super) mod tab_drag;
pub(super) mod tab_strip;
mod tab_style;
mod test_results;
mod testing;
mod text_area;
mod timeline_actions;
mod timeline_view;
pub(super) mod tip_delay;
mod title_scroll;
mod tree_actions;
mod tree_drag;
pub(super) mod tree_lines;
mod tree_row;
mod trust_view;
mod unopened_view;
pub(super) mod update_button;
pub(super) mod viewport;
mod walkthroughs_view;
mod webview_find;
mod window_banner;
mod window_tabs;
#[cfg(feature = "smoke")]
pub(super) use search::Link as SearchLink;
#[cfg(feature = "smoke")]
pub(super) use source_control::commit_card::CommitCard;
pub(super) use source_control::pointing::Pointing;

use super::*;
use crate::workbench::debug::Toolbar;
use crate::workbench::empty_view::Item;
use crate::workbench::locale::{Input, Tooltip, text_menu};
use arrangement::ActivityBar;
use browsers::OPEN_FILE;
use gpui::{
    Div, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, NavigationDirection, Role,
    Stateful, WindowControlArea, div, px, relative, rgb, uniform_list,
};
use gpui_kit::component::input::{Editor, GutterStyle, Redo, Undo};
pub(super) use looks::floating_button;
use looks::*;
use roles::Spoken;
use toolbars::Bar;
use view_locations::{Builtin, Inner, Side};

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
pub(super) fn webview_cutout(cx: &Context<Workbench>) -> Option<gpui::AnyElement> {
    cutout(cx.weak_entity())
}

/// For an overlay that another entity draws.
pub(super) fn cutout(_workbench: gpui::WeakEntity<Workbench>) -> Option<gpui::AnyElement> {
    #[cfg(windows)]
    {
        Some(
            gpui::canvas(
                move |bounds, _, cx| {
                    if let Some(workbench) = _workbench.upgrade() {
                        let app = workbench.read(cx);
                        app.insets.exclude_overlay(bounds);
                        for tab in &app.tabs {
                            if let Tab::Notebook(book) = tab {
                                book.exclude_overlay(bounds);
                            } else if let Tab::Browser(page) = tab {
                                page.browser.exclude_overlay(bounds);
                            } else if let Some(player) = tab.player(cx) {
                                player.read(cx).exclude_overlay(bounds);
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

pub(super) fn icon(glyph: &[u8], size: f32, tint: u32) -> gpui::Svg {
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
        menus::TitleArt::Glyph(svg) => icon(&svg, 16., theme::palette(cx).icon).into_any_element(),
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
        let tool = tool.child(toolbar_icon(art, cx));
        tool.when(button.named, |tool| {
            let label = div().min_w_0().truncate().child(button.label.clone());
            tool.w(px(button.width)).px(px(5.)).gap(px(4.)).child(label)
        })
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

/// A text that names keys, for macOS and for the other systems.
pub(super) fn with_keys(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") {
        mac
    } else {
        other
    }
}

pub(super) fn tool_button(
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
    cx: &gpui::App,
) -> Stateful<Div> {
    let colors = theme::palette(cx);
    tool_base(id, title, colors).hover(|s| s.touched(colors).text_color(rgb(colors.bright)))
}

fn tool_base(
    id: impl Into<gpui::ElementId>,
    title: impl Into<SharedString>,
    colors: theme::Palette,
) -> Stateful<Div> {
    let title = title.into();
    row()
        .id(id)
        .named(Role::Button, title.clone())
        .size(px(23.))
        .flex_shrink_0()
        .justify_center()
        .rounded(px(4.))
        .cursor_pointer()
        .text_color(rgb(colors.text))
        .active(|s| s.bg(gpui::rgba(colors.tool_down)))
        .tooltip(move |w, cx| Tooltip::new(title.clone()).build(w, cx))
        .tooltip_show_delay(tip_delay::delay())
}
fn tool(
    id: &'static str,
    glyph: &[u8],
    title: &'static str,
    cx: &mut Context<Workbench>,
) -> Stateful<Div> {
    tool_button(id, title, cx)
        .child(icon(glyph, 16., theme::palette(cx).icon))
        .on_click(cx.listener(move |this, _, w, cx| this.command(&Cmd(id), w, cx)))
}
impl Workbench {
    /// A `tool` in the header of a view, which Tab reaches.
    fn head_tool(
        &self,
        bar: &Bar,
        id: &'static str,
        glyph: &[u8],
        title: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let button = self.in_header(tool(id, glyph, title, cx), cx);
        self.on_bar(bar, id, title, button, cx)
    }

    /// The button of a toolbar for what is hidden, if it has no other menu.
    fn hidden_button(
        &self,
        bar: &Bar,
        id: &'static str,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        self.hidden_rest(bar)?;
        let bar = bar.clone();
        let glyph = self.product_icons.get("ellipsis", icons::ELLIPSIS);
        let button = tool_button(id, "More Actions...", cx)
            .child(icon(glyph, 16., theme::palette(cx).icon))
            .on_click(cx.listener(move |app, _, w, cx| {
                cx.stop_propagation();
                if let Some(menu) = app.hidden_rest(&bar) {
                    app.open_menu(id, menu, w, cx);
                }
            }));
        Some(self.in_header(button, cx))
    }
}

fn label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .truncate()
        .child(translated(text))
}
fn button(id: &'static str, text: &'static str, cx: &mut Context<Workbench>) -> Stateful<Div> {
    button_base(id, text, cx)
        .on_click(cx.listener(move |this, _, w, cx| this.command(&Cmd(id), w, cx)))
}
fn button_base(id: &'static str, text: &'static str, cx: &gpui::App) -> Stateful<Div> {
    let colors = theme::palette(cx);
    row()
        .id(id)
        .named(Role::Button, text)
        .h(px(26.))
        .px(px(10.))
        .text_size(px(12.))
        .justify_center()
        .filled(colors)
        .rounded(px(2.))
        .hover(|s| s.bg(rgb(colors.button_hover)))
        .cursor_pointer()
        .child(say(text))
}
/// Give it a name with `says`, or a screen reader has nothing to read.
fn list_row(ix: usize, selected: bool, colors: theme::Palette) -> Stateful<Div> {
    row()
        .id(ix)
        .role(Role::TreeItem)
        .aria_position_in_set(ix)
        .aria_selected(selected)
        .w_full()
        .h(px(22.))
        .gap(px(5.))
        .pr(px(8.))
        .cursor_pointer()
        .overflow_hidden()
        .when(selected, |s| s.chosen(colors))
        .when(!selected, |s| s.hover(|s| s.hovered(colors)))
}

/// What is wrong with the text in the field above.
fn remark(level: &str, text: String, cx: &gpui::App) -> Div {
    let p = theme::palette(cx);
    let kind = match level {
        "error" => "error",
        "warn" => "warning",
        _ => "info",
    };
    let [back, front, edge] = theme::validation(cx, kind, p.picker);
    row()
        .gap(px(6.))
        .mt(px(5.))
        .px(px(6.))
        .py(px(4.))
        .bg(rgb(back))
        .text_color(rgb(front))
        .border_1()
        .border_color(rgb(edge))
        .child(severity(level, cx))
        .child(div().flex_1().min_w_0().text_size(px(12.)).child(text))
}

impl Workbench {
    fn titlebar(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let actions = self.editor_actions() == tab_style::Actions::Title;
        if !self.sync_title_bar(actions, window) {
            return None;
        }
        let title = title_color("Background", window, cx);
        let mut menus = self.menu_bar(window, cx);
        // Without a bar at the edge the menu button has no place there.
        if menus.is_none() && self.activity_bar() != ActivityBar::Side {
            menus = self.compact_menu(window, cx);
        }
        // Windows takes the first area under the pointer, so the buttons
        // must not be inside the one that drags the window.
        Some(
            row()
                .h(px(frame::bar::HEIGHT))
                .flex_shrink_0()
                .border_b_1()
                .border_color(theme::line(cx, "titleBar.border"))
                .bg(rgb(title))
                .children(self.app_icon(window, cx))
                .child(self.title_content(menus, window, cx))
                .children(self.window_buttons(window, cx)),
        )
    }

    fn title_content(
        &self,
        menus: Option<Stateful<Div>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let text = title_color("Foreground", window, cx);
        row()
            .h_full()
            .flex_1()
            .min_w_0()
            .text_color(rgb(text))
            // The system moves a window by its own title bar.
            .when(!self.frame.native, |s| {
                s.window_control_area(WindowControlArea::Drag)
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|app, _, w, cx| app.title_bar_menu(w, cx)),
            )
            .when_some(menus, |s, menus| s.pl(px(6.)).child(menus))
            .child(spacer())
            .when(self.frame.navigation, |s| {
                s.child(
                    row()
                        .gap(px(1.))
                        .child(
                            tool(
                                "back",
                                self.product_icons.get("arrow-left", icons::ARROW_LEFT),
                                "Go Back",
                                cx,
                            )
                            .when(!self.can_navigate("back"), |s| s.opacity(0.35)),
                        )
                        .child(
                            tool(
                                "forward",
                                self.product_icons.get("arrow-right", icons::ARROW_RIGHT),
                                "Go Forward",
                                cx,
                            )
                            .when(!self.can_navigate("forward"), |s| s.opacity(0.35)),
                        ),
                )
            })
            .when(self.frame.command_center, |s| {
                let name = |on: &str, off: &str| {
                    let part = if window.is_window_active() { on } else { off };
                    format!("commandCenter.{part}")
                };
                let color = |name: &str, usual| theme::color(cx, name, colors.title, usual);
                let text = color(&name("foreground", "inactiveForeground"), text);
                let lit = color("commandCenter.activeForeground", colors.bright);
                let lit_back = color("commandCenter.activeBackground", colors.command);
                let lit_line = theme::line(cx, "commandCenter.activeBorder");
                s.child(
                    row()
                        .id("center-command")
                        .named(
                            Role::Button,
                            roles::words(["Search", &self.workspace.project.name()]),
                        )
                        .w(relative(0.39))
                        .max_w(px(610.))
                        .mx(px(10.))
                        .gap(px(7.))
                        .h(px(23.))
                        .justify_center()
                        .bg(rgb(colors.command))
                        .border_1()
                        .border_color(theme::line(cx, &name("border", "inactiveBorder")))
                        .rounded(px(6.))
                        .text_size(px(12.))
                        .text_color(rgb(text))
                        .cursor_pointer()
                        .hover(|s| {
                            s.bg(rgb(lit_back))
                                .text_color(rgb(lit))
                                .border_color(lit_line)
                        })
                        .child(icon(
                            self.product_icons.get("search", icons::SEARCH),
                            14.,
                            text,
                        ))
                        .child(div().truncate().child(
                            if self.workspace.project.name().is_empty() {
                                "Search".to_owned()
                            } else {
                                self.workspace.project.name()
                            },
                        ))
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.command(&Cmd("workbench.action.quickOpenWithModes"), w, cx)
                        })),
                )
            })
            .when(!self.frame.command_center, |s| {
                s.child(div().truncate().px(px(10.)).child(self.window_title(
                    self.active,
                    window,
                    cx,
                )))
            })
            .when(
                self.debug_toolbar_location() == Toolbar::CommandCenter,
                |s| s.child(self.debug_toolbar(Toolbar::CommandCenter, 0., 0., cx)),
            )
            .child(spacer())
            .when(
                !self.tabs.is_empty() && self.editor_actions() == tab_style::Actions::Title,
                |s| {
                    let focus = self.binding_focus(window, cx);
                    let tools = row().gap(px(3.)).mr(px(6.));
                    s.child(self.editor_tools(tools, 400., focus, cx))
                },
            )
            .when(frame::on_top::now(window), |s| {
                let pin = self.product_icons.get("pinned", icons::pinned(false));
                let pin = tool(frame::on_top::OFF, pin, "Turn Off Always on Top", cx);
                s.child(pin.mr(px(3.)))
            })
            .children(self.browser_button(cx))
            .children(self.update_indicator(window, cx))
            .when(self.frame.layout, |s| s.child(self.layout_buttons(cx)))
            .when(self.bell_in_title() == Some(true), |s| {
                s.child(self.title_bell(cx).mr(px(3.)))
            })
            .when(self.activity_bar().inside(), |s| {
                s.children(self.account_buttons(cx))
            })
    }

    fn side_body(&self, side: Sidebar, cx: &mut Context<Self>) -> (&str, Div) {
        let (title, body) = self.side_content(side, cx);
        let body = match side.builtin() {
            Some(kind) => self.with_guests(kind, body, cx),
            None => body,
        };
        (title, body)
    }

    fn side_content(&self, side: Sidebar, cx: &mut Context<Self>) -> (&str, Div) {
        match side {
            // `stack_body` draws them for every place.
            Sidebar::Views => ("", div()),
            Sidebar::Empty => (
                "PRIMARY SIDE BAR",
                self.empty_part(Side::Primary, cx)
                    .items_start()
                    .gap(px(8.))
                    .child({
                        let button = button(view_locations::RESET, "Reset View Locations", cx);
                        self.reachable("reset-views", button, cx)
                    }),
            ),
            Sidebar::Explorer => ("EXPLORER", self.tree(cx)),
            Sidebar::Hierarchy => self.hierarchy_view(cx),
            Sidebar::Search => ("SEARCH", self.search_view(cx)),
            Sidebar::Git => ("SOURCE CONTROL", self.changes(cx)),
            Sidebar::Debug => ("RUN AND DEBUG", self.debug_view(cx)),
            Sidebar::Testing => ("TESTING", self.testing_view(cx)),
            Sidebar::Extensions => ("EXTENSIONS", self.extensions_view(cx)),
        }
    }

    fn sidebar_actions(&self, side: Sidebar, place: Side, cx: &mut Context<Self>) -> Div {
        let has_folder = !self.workspace.project.is_empty();
        let colors = theme::palette(cx);
        let menu = match side {
            Sidebar::Git => toolbars::CHANGES,
            _ => toolbars::VIEW,
        };
        let bar = self.toolbar(menu, cx);
        let tool = |id, glyph: &[u8], title, cx: &mut _| self.head_tool(&bar, id, glyph, title, cx);
        row()
            .gap(px(2.))
            .flex_shrink_0()
            .when_some(side.builtin(), |s, kind| {
                s.children(self.move_view_button(kind.container(), place, cx))
            })
            .when(side == Sidebar::Hierarchy, |s| {
                let page = &self.hierarchy.as_ref().unwrap().page;
                let close = if page.calls {
                    "editor.closeCallHierarchy"
                } else {
                    "editor.closeTypeHierarchy"
                };
                let own = |id, glyph: &[u8], title, cx: &mut _| {
                    self.in_header(view::tool(id, glyph, title, cx), cx)
                };
                s.when(page.back, |s| {
                    s.child(own(
                        "hierarchy.back",
                        self.product_icons.get("arrow-left", icons::ARROW_LEFT),
                        "Go Back",
                        cx,
                    ))
                })
                .child(own(
                    close,
                    self.product_icons.get("close", icons::CLOSE),
                    "Close Hierarchy",
                    cx,
                ))
            })
            .when(side == Sidebar::Search, |s| {
                s.children(self.search_buttons(&bar, cx))
            })
            .when(side == Sidebar::Debug, |s| s.children(self.launcher(cx)))
            .when(side == Sidebar::Testing, |s| {
                let s = s.when(self.testing.history_size > 0, |s| {
                    s.children(tool(
                        "testing.showHistory",
                        self.product_icons.get("history", icons::HISTORY),
                        "Test Run History",
                        cx,
                    ))
                });
                let s = s.when(self.testing.watching || self.testing.can_watch, |s| {
                    s.children(self.continuous_control(&bar, cx))
                });
                if self.testing.running {
                    s.children(tool(
                        "testing.cancelRun",
                        testing::STOP,
                        "Cancel Test Run",
                        cx,
                    ))
                } else {
                    s.children(tool(
                        "testing.refreshTests",
                        self.product_icons.get("refresh", icons::REFRESH),
                        "Refresh Tests",
                        cx,
                    ))
                    .children(tool(
                        "testing.runAll",
                        testing::RUN,
                        "Run All Tests",
                        cx,
                    ))
                }
            })
            .when(side == Sidebar::Explorer && has_folder, |s| {
                s.children(tool(
                    "explorer.file",
                    self.product_icons.get("new-file", icons::NEW_FILE),
                    "New File…",
                    cx,
                ))
                .children(tool(
                    "explorer.folder",
                    self.product_icons.get("new-folder", icons::NEW_FOLDER),
                    "New Folder…",
                    cx,
                ))
            })
            .when(side == Sidebar::Git, |s| {
                if self.trust.trusted && (has_folder || self.scm.active.is_some()) {
                    s.child(self.git_actions_button(&bar, cx))
                } else {
                    s.children(self.guests_button(Builtin::Git, &bar, cx))
                }
            })
            .when(
                match side {
                    Sidebar::Explorer => has_folder,
                    Sidebar::Git => has_folder || self.scm.active.is_some(),
                    _ => false,
                },
                |s| {
                    let refresh = tool_button(("refresh", place as usize), "Refresh", cx)
                        .child(icon(
                            self.product_icons.get("refresh", icons::REFRESH),
                            16.,
                            colors.icon,
                        ))
                        .on_click(cx.listener(move |app, _, _, cx| app.refresh_side(side, cx)));
                    let refresh = self.in_header(refresh, cx);
                    let (id, title) = match side {
                        Sidebar::Git => ("git.refresh", "Refresh"),
                        _ => ("refresh", "Refresh Explorer"),
                    };
                    s.children(self.on_bar(&bar, id, title, refresh, cx))
                },
            )
            .when(side == Sidebar::Git, |s| {
                s.children(self.fold_button(&bar, cx))
            })
            .when(side == Sidebar::Explorer && has_folder, |s| {
                s.children(tool(
                    "explorer.collapse",
                    self.product_icons.get("collapse-all", icons::COLLAPSE),
                    "Collapse Folders in Explorer",
                    cx,
                ))
            })
            .when(side == Sidebar::Explorer, |s| {
                let more = tool_button("explorer-more", "Views and More Actions…", cx)
                    .child(icon(
                        self.product_icons.get("ellipsis", icons::ELLIPSIS),
                        16.,
                        colors.icon,
                    ))
                    .on_click(cx.listener({
                        let bar = bar.clone();
                        move |app, event: &gpui::ClickEvent, w, cx| {
                            app.sections_menu(&bar, event.position(), w, cx)
                        }
                    }));
                s.child(self.in_header(more, cx))
            })
            .when(
                matches!(side, Sidebar::Debug | Sidebar::Testing | Sidebar::Search),
                |s| {
                    let kind = side.builtin();
                    s.children(kind.and_then(|kind| self.guests_button(kind, &bar, cx)))
                },
            )
            .when(
                side == Sidebar::Extensions && !self.disable_extensions,
                |s| s.child(self.extensions_more(cx)),
            )
    }

    /// `icons` is the activity bar, if it is at the top or at the bottom.
    fn sidebar(&self, icons: Option<Stateful<Div>>, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let right = self.side_right();
        let (above, below) = match self.activity_bar() {
            ActivityBar::Bottom => (None, icons),
            _ => (icons, None),
        };
        let stack = self.shown_stack(Side::Primary);
        let (title, description, actions, body) = match &stack {
            Some(stack) => {
                let shown = self.view_locations.shown(stack);
                let description = match shown.as_slice() {
                    [view] => self.view_description(view),
                    _ => None,
                };
                let actions = self.stack_actions(stack, Side::Primary, cx);
                let title = self.stack_heading(stack).to_uppercase();
                (
                    title,
                    description,
                    actions,
                    self.stack_body(stack, Side::Primary, cx),
                )
            }
            None => {
                let actions = self.sidebar_actions(self.sidebar, Side::Primary, cx);
                let (title, body) = self.side_body(self.sidebar, cx);
                let title = match self.sidebar.builtin() {
                    Some(kind) if locale::foreign() => kind.title().to_uppercase(),
                    _ => title.to_owned(),
                };
                (title, None, actions, body)
            }
        };
        col()
            .id("side-bar")
            .named(Role::Region, format!("Side Bar, {}", self.shown_title(cx)))
            .track_focus(&self.parts.primary)
            .capture_any_mouse_down(cx.listener(|app, _, _, _| {
                app.note_view_focus(Side::Primary);
            }))
            .w(px(self.sidebar_width))
            .flex_shrink_0()
            .min_h_0()
            .overflow_hidden()
            .relative()
            .bg(rgb(colors.sidebar))
            .text_color(rgb(colors.sidebar_text))
            .map(|s| {
                if right {
                    s.border_l_1()
                } else {
                    s.border_r_1()
                }
            })
            .border_color(theme::line(cx, "sideBar.border"))
            .children(above)
            .child(
                row()
                    .h(px(35.))
                    .flex_shrink_0()
                    .pl(px(20.))
                    .pr(px(8.))
                    .gap(px(2.))
                    .bg(theme::line(cx, "sideBarTitle.background"))
                    .border_b_1()
                    .border_color(theme::line(cx, "sideBarTitle.border"))
                    .text_color(rgb(theme::color(
                        cx,
                        "sideBarTitle.foreground",
                        colors.sidebar,
                        colors.sidebar_text,
                    )))
                    .child({
                        let title = div()
                            .id("side-title")
                            .text_size(px(11.))
                            .truncate()
                            .child(title);
                        match self.shown_place(Side::Primary) {
                            Some(id) => self.carried_title(title, &id, cx),
                            None => title,
                        }
                    })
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
                    .child(actions),
            )
            .child(body)
            .children(below)
            .child(
                self.sash("sidebar-edge", true, cx)
                    .absolute()
                    .map(|s| if right { s.left_0() } else { s.right_0() })
                    .top_0()
                    .bottom_0()
                    .children(webview_cutout(cx))
                    .children(self.grip("sidebar-edge", true, cx))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, _| this.resizing = Some(Resize::Primary)),
                    ),
            )
    }

    fn extension_tree(&self, ix: usize, cx: &mut Context<Self>) -> Div {
        let (tree, scroll) = &self.trees[ix];
        if tree.empty
            && tree.message.is_none()
            && let Some(text) = self.empty_view(&tree.id, &[], cx)
        {
            return col().flex_1().min_h_0().child(text);
        }
        let rows = uniform_list(
            ("extension-tree", ix),
            tree.rows.len(),
            cx.processor(move |this, range: std::ops::Range<usize>, w, cx| {
                let marks = this.tree_marks(ix, w);
                range
                    .map(|row| this.tree_item(ix, row, marks, cx))
                    .collect()
            }),
        )
        .track_scroll(scroll)
        .flex_1()
        .min_h_0();
        col()
            .flex_1()
            .min_h_0()
            .map(|s| tree_drag::target(s, tree, None, cx))
            .when_some(tree.message.clone(), |s, message| {
                s.child(
                    div()
                        .px(px(16.))
                        .py(px(6.))
                        .text_size(px(12.))
                        .child(message),
                )
            })
            .child(self.dress(list_commands::List::Tree(ix), rows, cx))
    }

    fn decorate_file_row(
        &self,
        mut row: Stateful<Div>,
        path: &Path,
        place: &str,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let Some(item) = self.file_decorations.entries.get(path) else {
            return row;
        };
        let palette = theme::palette(cx);
        let surface = match place {
            "workbench.editor" => palette.tab,
            _ => palette.sidebar,
        };
        let [badges, colors] =
            ["badges", "colors"].map(|kind| format!("{place}.decorations.{kind}"));
        if self.settings.at(Some(path), &colors, "") != false
            && let Some(color) = item
                .color
                .as_deref()
                .and_then(|id| theme::named_color(cx, id, surface))
        {
            row = row.text_color(rgb(color));
        }
        if self.settings.at(Some(path), &badges, "") != false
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
        row
    }

    /// The path of a file, and what a decoration says about it.
    fn path_tip(&self, path: &Path) -> String {
        let more = self.file_decorations.entries.get(path);
        match more.and_then(|item| item.tooltip.as_deref()) {
            Some(text) => format!("{} • {text}", path.display()),
            None => path.display().to_string(),
        }
    }

    /// Explorer: the files, with the other views around them.
    fn tree(&self, cx: &mut Context<Self>) -> Div {
        let files = if self.workspace.project.is_empty() {
            self.no_folder("workbench.explorer.emptyView", "No folder is open.", cx)
        } else {
            self.files(cx)
        };
        col()
            .flex_1()
            .min_h_0()
            .children(self.open_editors_view(cx))
            .child(files.map(|s| {
                if self.files_open() {
                    s.flex_1().min_h(px(90.))
                } else {
                    s.flex_shrink_0()
                }
            }))
            .children(self.outline_view(cx))
            .children(self.timeline_view(cx))
    }

    fn files(&self, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let edit = self.explorer.edit.as_ref().and_then(|edit| {
            let (index, depth) = edit.row(&self.workspace)?;
            Some((index, depth, edit.folder, !edit.rename))
        });
        let inserted = edit.is_some_and(|(_, _, _, insert)| insert);
        let rows = uniform_list(
            "tree",
            self.workspace.rows().len() + usize::from(inserted),
            cx.processor(move |app, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|ix| {
                        let Some((edited, depth, folder, insert)) = edit else {
                            let entry = &app.workspace.rows()[ix];
                            return app.explorer_row(ix, entry, cx);
                        };
                        if ix == edited {
                            return app.explorer_edit_row(depth, folder, cx);
                        }
                        let row = ix - usize::from(insert && ix > edited);
                        let entry = &app.workspace.rows()[row];
                        app.explorer_row(ix, entry, cx)
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.tree_scroll)
        .flex_1()
        .min_h_0();
        // The row with the field is not one of the tree.
        let rows = match edit {
            Some(_) => rows,
            None => self.dress(list_commands::List::Files, rows, cx),
        };
        let side = self.explorer_side();
        let line = header_line(side, false, cx);
        col()
            .child(
                header_colors(row(), side, cx)
                    .id("root")
                    .border_t_1()
                    .border_color(line)
                    .when(!self.workspace.project.multi(), |s| {
                        file_drop::folder_target(s, self.workspace.root.clone(), cx)
                    })
                    .track_focus(&self.explorer.focus)
                    .rows("Files Explorer", self.workspace.rows().len())
                    .reads(self.explorer_current().filter(|_| self.expanded))
                    .key_context("Explorer")
                    .on_action(cx.listener(|app, _: &Undo, w, cx| app.undo_files(false, w, cx)))
                    .on_action(cx.listener(|app, _: &Redo, w, cx| app.undo_files(true, w, cx)))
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
                        let root = &self.workspace.root;
                        let tip = self.path_tip(root);
                        self.decorate_file_row(s, root, "explorer", cx)
                            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                            .tooltip_show_delay(tip_delay::delay())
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
                        .named(Role::Button, "Copying files, Cancel")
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
                s.children(self.file_find(cx))
                    .child(self.explorer_space(col().flex_1().min_h_0().child(rows), cx))
            })
    }
}

impl Workbench {
    fn tab_icon(&self, tab: &Tab, cx: &gpui::App) -> gpui::AnyElement {
        let colors = theme::palette(cx);
        match tab {
            Tab::Diff(..) | Tab::Images(_) => icon(
                self.product_icons.get("diff", icons::DIFF),
                16.,
                colors.link,
            )
            .into_any_element(),
            Tab::Changes(_) => icon(
                (self.product_icons).get("diff-multiple", icons::drawn('\u{ec23}')),
                16.,
                colors.link,
            )
            .into_any_element(),
            Tab::Carousel(_) => icon(
                (self.product_icons).get("file-media", icons::drawn('\u{eaea}')),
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
            Tab::Profiles(_) => icon(
                self.product_icons.get("settings", icons::drawn('\u{eb52}')),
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
            Tab::Tool(page) => {
                let (name, glyph) = page.kind.icon();
                icon(self.product_icons.get(name, glyph), 16., colors.link).into_any_element()
            }
            Tab::Virtual(doc) if doc.debug_session.is_some() => icon(
                self.product_icons.get("debug-alt", debug::ICON),
                16.,
                colors.link,
            )
            .into_any_element(),
            Tab::Virtual(_) => icon(
                self.product_icons.get("preview", icons::PREVIEW),
                16.,
                colors.link,
            )
            .into_any_element(),
            Tab::Notebook(book) if book.is_repl() => icon(
                (self.product_icons).get("debug-line-by-line", icons::drawn('\u{ebd0}')),
                16.,
                colors.link,
            )
            .into_any_element(),
            Tab::Notebook(_) => icon(
                self.product_icons.get("code", icons::CODE),
                16.,
                colors.link,
            )
            .into_any_element(),
            Tab::Terminal(page) => self
                .terminal_icon(page.terminal_id(), 16., colors.text, cx)
                .into_any_element(),
            Tab::Browser(page) => self.browser_icon(page, colors.link),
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
            Tab::Unopened(_) | Tab::Image(_) => {
                let path = tab.path().unwrap_or(Path::new(""));
                self.file_icons.file(path, document::language(path), cx)
            }
        }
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
                let group = self.group_view(self.groups.main(), width, focus, cx);
                col().flex_1().min_h_0().min_w_0().child(group)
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
        let sides = theme::color(cx, "editorPane.background", colors.editor, colors.editor);
        let mut area = row()
            .relative()
            .items_stretch()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(sides))
            .child(div().flex_shrink_0().w(px(widths.left)))
            .child(content(left + widths.left, widths.editor, cx))
            .child(div().flex_shrink_0().w(px(widths.right)));
        for (side, x) in [
            (centered::Side::Left, widths.left),
            (centered::Side::Right, widths.left + widths.editor),
        ] {
            area = area.child(
                self.sash(("center-edge", side as usize), true, cx)
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(x - self.sash_size() / 2.))
                    .occlude()
                    .children(webview_cutout(cx))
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
                    .capture_any_mouse_down(cx.listener(move |this, e: &MouseDownEvent, w, cx| {
                        if this.groups.focused() != group
                            && !this.on_title_buttons(group, e.position)
                            && !this
                                .groups
                                .showing(group)
                                .is_some_and(|ix| matches!(this.tabs[ix], Tab::Linked(_)))
                        {
                            this.focus_group_at(group, w, cx);
                        }
                    }))
                    .capture_any_mouse_up(cx.listener(move |this, _, w, cx| {
                        // Let the inactive editor finish hit testing and drag selection
                        // using its own layout before handing off the writable buffer.
                        if let Some(ix) = this.groups.showing(group)
                            && matches!(this.tabs[ix], Tab::Linked(_))
                            && this.groups.selected(group) != Some(this.active)
                        {
                            cx.defer_here(w, move |app, w, cx| {
                                if group < app.groups.len()
                                    && app.groups.showing(group) == Some(ix)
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
            .border_color(theme::line(cx, "editorGroup.border"))
            .overflow_hidden();
        let divider = self.sash(("editor-divider", gap), !stacked, cx).absolute();
        let middle = px(-self.sash_size() / 2.);
        let (container, first, second, divider) = if stacked {
            (
                col(),
                first.h(relative(fraction)),
                second.border_t_1(),
                divider
                    .left_0()
                    .right_0()
                    .top(relative(fraction))
                    .mt(middle),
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
                    .ml(middle),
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

    fn group_view(
        &self,
        group: usize,
        width: f32,
        focus: u16,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let tabs = self.tab_mode();
        let mut area = col()
            .id(("editor-group", group))
            .named(Role::Region, roles::group_words(group))
            .flex_1()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(colors.editor));
        let shown = (self.groups.selected(group)).filter(|ix| !self.passing(*ix));
        let Some(tab) = shown.and_then(|ix| self.tabs.get(ix)) else {
            if !self.groups.split() {
                return area.child(self.welcome(false, width, cx));
            }
            // A sparse extension placement reserves real, empty editor
            // groups. Give each one its own drop target and controls.
            let edge = theme::ink(cx, "editorGroup.focusedEmptyBorder", 0, 0);
            return area.child(
                col()
                    .id(("empty-group", group))
                    .size_full()
                    .bg(theme::line(cx, "editorGroup.emptyBackground"))
                    .when(self.groups.focused() == group, |s| s.lined(edge))
                    .on_drop(cx.listener(move |app, drag: &tab_drag::TabDrag, w, cx| {
                        app.drop_tab(drag, group, 0, w, cx);
                    }))
                    .when(tabs != "none", |s| {
                        s.child(
                            row()
                                .h(px(self.tab_style().height))
                                .bg(theme::line(cx, "editorGroupHeader.tabsBackground"))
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
                                            colors.icon,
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
                                            colors.icon,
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
        let content = self.group_content(group, tab, width, cx);
        let faded = self.editor_opacity(group, tab);
        area.child(
            (content.relative())
                .when_some(faded, |s, left| s.opacity(left))
                .children(self.drop_area(group, cx)),
        )
    }

    fn group_content(&self, group: usize, tab: &Tab, width: f32, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        let area = col().flex_1().min_h_0().min_w_0().overflow_hidden();
        match tab {
            Tab::Diff(editor, _) if let Some(cells) = &editor.cells => {
                area.child(self.compared_view(editor, cells, width, cx))
            }
            Tab::Diff(editor, id) => area.child(editor.render_in_tab(
                diff::Place {
                    options: self.diff_options(&editor.modified),
                    hide_line_numbers: self.zen_option("hideLineNumbers"),
                    width,
                    insets: &self.insets,
                    tab: *id,
                    group: self.groups.id(group),
                    focused: self.groups.focused() == group,
                    workbench: self,
                },
                cx,
            )),
            Tab::Changes(page) => area.child(self.multi_diff_view(page, group, width, cx)),
            Tab::Search(page) => area.child(self.search_editor_view(page, width, cx)),
            Tab::Settings(page) => area.child(self.preferences_view(page, width, cx)),
            Tab::Shortcuts(page) => area.child(self.shortcuts_view(page, width, cx)),
            Tab::Profiles(page) => area.child(self.profiles_view(page, width, cx)),
            Tab::Tool(page) => area.child(self.tool_view(page, width, cx)),
            Tab::Extension(page) => area.child(self.extension_view(page, cx)),
            Tab::Unopened(page) => area.child(self.unopened_view(page, cx)),
            Tab::Image(_) if self.is_large_video(tab) => area,
            Tab::Image(page) => area
                .children(self.page_kind(group, &page.path, cx))
                .child(col().flex_1().min_h_0().child(page.element())),
            Tab::Images(pair) => area.child(pair.sides.clone()),
            Tab::Carousel(page) => area.child(page.carousel.clone()),
            Tab::Custom(editor) => {
                let Some(nav) = editor.navigation.as_ref() else {
                    let page = editor.view(self.web_page(&editor.pane, cx), cx);
                    return area
                        .children(self.page_kind(group, &editor.path, cx))
                        .child(div().flex_1().min_h_0().child(page));
                };
                let panel = editor.pane.id.clone();
                let mut crumbs = row()
                    .id("custom-breadcrumbs")
                    .named(
                        Role::Button,
                        format!("{}, Go to Symbol in Editor", name(&editor.path)),
                    )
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
                    .tooltip_show_delay(tip_delay::delay())
                    .on_click(cx.listener(move |app, _, w, cx| {
                        if let Some(ix) = app.panel_index(&panel) {
                            if app.active != ix {
                                app.activate(ix, w, cx);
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
                let page = self.web_page(&editor.pane, cx);
                area.child(
                    row()
                        .child(crumbs.flex_1().min_w_0())
                        .children(self.editor_kind(group, cx)),
                )
                .child(div().flex_1().min_h_0().child(editor.view(page, cx)))
            }
            Tab::Notebook(book) => area
                .children(self.crumbs_view(group, &book.title, vec![], cx))
                .child(book.render(self, width, cx)),
            Tab::Terminal(page) => area
                .children(self.editor_terminal(page).cloned())
                .children(self.terminal_wheel(cx).into_iter().flatten()),
            Tab::Browser(page) => self.browser_view(page, area, cx),
            Tab::Web(view) => area.child(self.web_page(view, cx)),
            Tab::Doc(_) | Tab::Linked(_) | Tab::Virtual(_) => {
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
                let doc = self.text_of(ix).unwrap();
                let editor = tab.editor().unwrap();
                let linked = matches!(tab, Tab::Linked(_));
                let provider = match tab {
                    Tab::Virtual(doc) => Some(doc),
                    _ => None,
                };
                let area = area.children(provider.and_then(|doc| {
                    let key = editor.entity_id().as_u64() as usize;
                    Some(local_history::bar(doc.history.as_ref()?, key, colors, cx))
                }));
                let title = match provider {
                    Some(doc) => self.provider_label(doc),
                    None => doc.title.clone(),
                };
                let state = provider.and_then(|doc| doc.state_label());
                let readonly = match provider {
                    Some(doc) => !doc.writable,
                    None => linked || doc.readonly.is_some(),
                };
                let mut tests: Vec<_> = state.map(|text| div().child(text)).into_iter().collect();
                let mut covered = None;
                if !linked && provider.is_none() {
                    tests.extend(self.coverage_buttons(doc, cx));
                    covered = self.coverage_toolbar(doc, cx);
                }
                if !linked && let Some(hit) = self.coverage.label(doc, cx) {
                    tests.push(div().text_color(rgb(colors.link)).child(hit));
                }
                let merge = self.merge_for(doc).filter(|_| !linked);
                let page = provider.and_then(|doc| Some((doc, doc.page.as_deref()?)));
                let area = match merge {
                    _ if page.is_some() => area,
                    Some(_) => area,
                    None => area
                        .children(self.crumbs_view(group, &title, tests, cx))
                        .children(covered),
                };
                let text = self
                    .source_editor(
                        editor,
                        doc.path.as_deref(),
                        doc.language(),
                        Some(doc),
                        readonly,
                        cx,
                    )
                    .into_any_element();
                let text = self
                    .text_area(editor, doc, linked, text, cx)
                    .pl(px(10.))
                    .when(!linked, |el| el.children(self.workspace_button(doc, cx)));
                let path = doc.path.as_deref();
                let room = width;
                let width = self.half_width(ix, room);
                let aside = if merge.is_some() || page.is_some() {
                    0.
                } else {
                    self.minimap_room(path, doc.language(), Some(doc), width)
                };
                // The result of a merge can be one of three columns.
                let width = if merge.is_some_and(|merge| merge.columns()) {
                    width / 3.
                } else {
                    width
                };
                let text = self.with_finder(editor, (width, aside), text, cx);
                if let Some((doc, page)) = page {
                    return area.child(self.playground_view(doc, page, text, cx));
                }
                let text = match merge {
                    Some(_) => text,
                    None => self.with_half(ix, text, room, cx),
                };
                self.with_merge(merge, area, text, cx)
            }
        }
    }

    /// The start page. Its tab always has all of it.
    fn welcome(&self, tab: bool, width: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let shown = match tab {
            true => startup::Start::FULL,
            false => self.start_page(),
        };
        let mut start = col()
            .gap(px(5.))
            .w(px(260.))
            .child(roles::title("Start").text_size(px(18.)).mb(px(8.)));
        for (id, symbol, text) in [
            (
                new_file::LIST,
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
            let line = row()
                .id(id)
                .gap(px(8.))
                .text_color(rgb(colors.link))
                .cursor_pointer()
                .link(text, cx)
                .child(icon(symbol, 17., colors.link))
                .child(say(text))
                .on_click(cx.listener(move |this, _, w, cx| this.command(&Cmd(id), w, cx)));
            start = start.child(self.reachable(format!("start-{id}"), line, cx));
        }
        if let Some(recent) = cx.try_global::<recent::List>() {
            let current = recent::Entry::project(&self.workspace.project);
            let entries = recent
                .0
                .iter()
                .filter(|entry| Some(*entry) != current.as_ref())
                .take(4)
                .cloned()
                .collect::<Vec<_>>();
            if !entries.is_empty() {
                start = start.child(
                    roles::title("Recent")
                        .mt(px(17.))
                        .mb(px(3.))
                        .text_size(px(18.)),
                );
            }
            for (i, entry) in entries.into_iter().enumerate() {
                let tip = entry.detail();
                let line = row()
                    .id(("recent", i))
                    .gap(px(8.))
                    .cursor_pointer()
                    .text_color(rgb(colors.link))
                    .link(roles::words([entry.label(), entry.parent()]), cx)
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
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
                    .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                        let place = windows::place(event.modifiers(), cx);
                        app.open_recent(entry.clone(), place, w, cx)
                    }));
                start = start.child(self.reachable(format!("start-recent-{i}"), line, cx));
            }
        }
        let mut shortcuts = col()
            .gap(px(13.))
            .flex_1()
            .child(roles::title("Keyboard Shortcuts").text_size(px(18.)));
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
            let line = row()
                .id(SharedString::from(format!("welcome-{id}")))
                .named(Role::Button, roles::words([say(text), keys]))
                .gap(px(16.))
                .cursor_pointer()
                .hover(|s| s.text_color(rgb(colors.bright)))
                .child(div().truncate().child(say(text)))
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
                                .key_cap(cx)
                                .child(key)
                        })),
                )
                .on_click(cx.listener(move |this, _, w, cx| this.command(&Cmd(id), w, cx)));
            shortcuts = shortcuts.child(self.reachable(format!("start-key-{id}"), line, cx));
        }
        let guides = shown.page.then(|| self.guide_list(cx)).flatten();
        let others = col()
            .min_w_0()
            .children(guides)
            .when(shown.tips, |s| s.child(shortcuts));
        let columns = match width < 640. {
            true => col()
                .gap(px(34.))
                .when(shown.page, |s| s.child(start))
                .child(others.w_full()),
            false => row()
                .items_start()
                .gap(px(34.))
                .when(shown.page, |s| s.child(start))
                .child(others.flex_1()),
        };
        let back = theme::line(cx, "welcomePage.background");
        let page = col()
            .id("welcome")
            .size_full()
            .when(shown.page, |s| s.bg(back));
        page.overflow_y_scroll().child(
            col()
                .w_full()
                .min_h_full()
                .flex_shrink_0()
                .items_center()
                .justify_center()
                .px(px(24.))
                .when(tab, |s| s.pt(px(24.)))
                .child(
                    col()
                        .w_full()
                        .max_w(px(if shown.page { 660. } else { 330. }))
                        .pb(px(68.))
                        .when(shown.page, |s| {
                            s.child(
                                roles::title("Code GPUI")
                                    .text_size(px(36.))
                                    .line_height(px(49.))
                                    .font_weight(FontWeight::LIGHT),
                            )
                            .child(
                                div()
                                    .id("start-project")
                                    .named(Role::Paragraph, self.workspace.project.name())
                                    .text_size(px(22.))
                                    .line_height(px(32.))
                                    .text_color(rgb(colors.dim))
                                    .mb(px(36.))
                                    .child(self.workspace.project.name()),
                            )
                        })
                        .child(columns)
                        .when(shown.page, |s| s.child(self.startup_box(cx))),
                ),
        )
    }

    /// The buttons and lists of a tab.
    fn tab_actions(&self, tab: Bottom, cx: &mut Context<Self>) -> Div {
        let bar = self.toolbar(toolbars::VIEW, cx);
        let tool = |id, glyph: &[u8], title, cx: &mut Context<Self>| {
            self.on_bar(&bar, id, title, view::tool(id, glyph, title, cx), cx)
        };
        static CLEAR: std::sync::LazyLock<Vec<u8>> =
            std::sync::LazyLock::new(|| icons::codicon('\u{eabf}').unwrap());
        static COPY: std::sync::LazyLock<Vec<u8>> =
            std::sync::LazyLock::new(|| icons::codicon('\u{ebcc}').unwrap());
        let colors = theme::palette(cx);
        row()
            .gap(px(5.))
            .min_w_0()
            .when(tab == Bottom::Tasks, |s| {
                s.when_some(self.tasks.label(), |s, label| {
                    s.child(
                        row()
                            .id("task-run-list")
                            .named(Role::Button, roles::words(["Task", &label]))
                            .gap(px(5.))
                            .min_w_0()
                            .max_w(px(220.))
                            .px(px(6.))
                            .h(px(22.))
                            .cursor_pointer()
                            .dropdown(cx)
                            .text_size(px(12.))
                            .child(div().min_w_0().truncate().child(label))
                            .child(icon(
                                self.product_icons.get("chevron-down", icons::CHEVRON_DOWN),
                                14.,
                                colors.icon,
                            ))
                            .on_click(
                                cx.listener(|app, _, w, cx| app.command(&Cmd("switchTask"), w, cx)),
                            ),
                    )
                })
            })
            .when(tab == Bottom::Debug, |s| {
                s.children(self.console_filter(cx))
                    .when_some(self.repl.label(), |s, label| {
                        s.child(
                            row()
                                .id("debug-console-list")
                                .named(Role::Button, roles::words(["Debug Console", &label]))
                                .gap(px(5.))
                                .min_w_0()
                                .max_w(px(220.))
                                .px(px(6.))
                                .h(px(22.))
                                .cursor_pointer()
                                .dropdown(cx)
                                .text_size(px(12.))
                                .child(div().min_w_0().truncate().child(label))
                                .child(icon(
                                    self.product_icons.get("chevron-down", icons::CHEVRON_DOWN),
                                    14.,
                                    colors.icon,
                                ))
                                .on_click(cx.listener(|app, _, w, cx| {
                                    app.command(&Cmd("debug.selectConsole"), w, cx)
                                })),
                        )
                    })
                    .children(tool(
                        "debug.copyConsole",
                        self.product_icons.get("copy", &COPY),
                        "Copy All",
                        cx,
                    ))
                    .children(tool(
                        "debug.clearConsole",
                        self.product_icons.get("clear-all", &CLEAR),
                        "Clear Console",
                        cx,
                    ))
            })
            .when(tab == Bottom::Output, |s| {
                static LOCK: std::sync::LazyLock<Vec<u8>> =
                    std::sync::LazyLock::new(|| icons::codicon('\u{ea75}').unwrap());
                static UNLOCK: std::sync::LazyLock<Vec<u8>> =
                    std::sync::LazyLock::new(|| icons::codicon('\u{eb74}').unwrap());
                s.child(
                    row()
                        .id("channel-list")
                        .named(
                            Role::Button,
                            roles::words(["Output Channel", self.channels.label()]),
                        )
                        .gap(px(5.))
                        .min_w_0()
                        .max_w(px(220.))
                        .px(px(6.))
                        .h(px(22.))
                        .cursor_pointer()
                        .dropdown(cx)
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
                            colors.icon,
                        ))
                        .on_click(cx.listener(|app, _, w, cx| {
                            app.command(&Cmd("workbench.action.showOutputChannels"), w, cx)
                        })),
                )
                .when_some(
                    (self.channels.level()).and_then(|level| output::LEVELS.get(level)),
                    |s, level| {
                        s.child(
                            row()
                                .id("output.level")
                                .named(Role::Button, format!("{level}, Set Log Level"))
                                .text_size(px(11.))
                                .cursor_pointer()
                                .child(*level)
                                .tooltip(|w, cx| Tooltip::new("Set Log Level").build(w, cx))
                                .tooltip_show_delay(tip_delay::delay())
                                .on_click(cx.listener(|app, _, w, cx| {
                                    app.command(&Cmd("output.level"), w, cx)
                                })),
                        )
                    },
                )
                .children(tool(
                    "workbench.output.action.clearOutput",
                    self.product_icons.get("clear-all", &CLEAR),
                    "Clear Output",
                    cx,
                ))
                .children(if self.channels.locked {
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
            .when(tab == Bottom::TestResults, |s| {
                self.results_tools(s, &bar, cx)
            })
            .when(tab == Bottom::RefactorPreview, |s| {
                self.refactor_tools(s, &bar, cx)
            })
            .when(tab == Bottom::Terminal, |s| {
                s.child(self.terminal_tabs(cx))
                    .when(self.panel_has_fixes(), |s| {
                        s.children(tool(
                            "workbench.action.terminal.showQuickFixes",
                            self.product_icons.get("lightbulb", icons::lightbulb()),
                            "Show Terminal Quick Fixes",
                            cx,
                        ))
                    })
                    .children(tool(
                        "terminalNew",
                        self.product_icons.get("add", icons::ADD),
                        "Create New Terminal",
                        cx,
                    ))
                    .children(tool(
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
                        s.children(tool(
                            terminals::editor::TO_EDITOR,
                            self.product_icons.get("arrow-up", &UP),
                            "Move Terminal into Editor Area",
                            cx,
                        ))
                    })
                    .when(self.header_has_terminal_actions(), |s| {
                        let split = tool(
                            "terminalSplitPanel",
                            self.product_icons.get("split-horizontal", icons::SPLIT),
                            "Split Terminal",
                            cx,
                        );
                        let kill = row()
                            .id("kill")
                            .named(Role::Button, "Kill Terminal")
                            .cursor_pointer()
                            .tooltip(|w, cx| Tooltip::new("Kill Terminal").build(w, cx))
                            .tooltip_show_delay(tip_delay::delay())
                            .child(icon(
                                self.product_icons.get("trash", icons::TRASH),
                                15.,
                                colors.icon,
                            ))
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.close_terminal(w, cx);
                            }));
                        let id = "workbench.action.terminal.kill";
                        let kill = self.on_bar(&bar, id, "Kill Terminal", kill, cx);
                        s.children(split).children(kill)
                    })
            })
            .children(self.hidden_button(&bar, "tab-hidden", cx))
    }

    fn tab_body(&self, tab: Bottom, height: f32, cx: &mut Context<Self>) -> gpui::AnyElement {
        match tab {
            Bottom::Terminal if self.active_terminal().is_none() => row()
                .id("no-terminal")
                .size_full()
                .justify_center()
                .child({
                    let button = button("terminalNew", "Create New Terminal", cx);
                    self.reachable("terminalNew", button, cx)
                })
                .into_any_element(),
            Bottom::Terminal => self.terminal_view(cx).into_any_element(),
            Bottom::Tasks => self.tasks_view(cx).into_any_element(),
            Bottom::Debug => self.debug_console(height, cx).into_any_element(),
            Bottom::Comments => self.comments_panel(cx).into_any_element(),
            Bottom::Output => self.output_panel(cx).into_any_element(),
            Bottom::Problems => self.problems_panel(cx).into_any_element(),
            Bottom::RefactorPreview => self.refactor_panel(cx).into_any_element(),
            Bottom::TestResults => self
                .results_view(crate::workbench::test_results::Spot::Panel, cx)
                .into_any_element(),
            Bottom::Views => self.panel_stack(cx).into_any_element(),
        }
    }

    fn bottom_view(
        &self,
        layout: panel_position::Layout,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let actions = match (self.header_tab(), self.shown_builtin(Side::Panel)) {
            (Some(tab), _) => self.tab_actions(tab, cx),
            (None, Some(kind)) => self.sidebar_actions(kind.sidebar(), Side::Panel, cx),
            (None, None) => match self.shown_stack(Side::Panel) {
                Some(stack) => self.stack_actions(&stack, Side::Panel, cx),
                None => row(),
            },
        };
        let strip = self.panel_header(layout.panel[0], actions, w, cx);
        let body = self.tab_body(self.bottom, layout.panel[1], cx);
        self.panel_frame(layout, strip, body, cx)
    }

    /// Shown where a view has nothing to work on.
    fn no_folder(&self, view: &str, text: &str, cx: &mut Context<Self>) -> Div {
        // A saved workspace may have lost its folders.
        let saved = self.workspace.project.file.is_some();
        let lines = if saved {
            &[(text, ""), ("Add Folder", "addFolder")][..]
        } else {
            &[
                (text, ""),
                ("Open Folder", "folder"),
                ("Open Recent", "recent"),
            ]
        };
        let mut own = vec![Item::own("2_open", 1., lines)];
        if self.git_enabled(self.git_root()) {
            let lines = [
                ("You can clone a repository locally.", ""),
                ("Clone Repository", "git.clone"),
            ];
            own.push(Item::own("5_scm", 1., &lines));
        }
        col()
            .flex_1()
            .min_h_0()
            .children(self.empty_view(view, &own, cx))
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
        if self.workspace.project.is_empty() {
            p.status = theme::color(cx, "statusBar.noFolderBackground", p.chrome, p.status);
            let text = "statusBar.noFolderForeground";
            p.status_text = theme::color(cx, text, p.status, p.status_text);
        } else if self.behind {
            p.status = theme::color(cx, "statusBar.inactiveBackground", p.chrome, p.status);
        }
        if self.debug.color_status() && self.settings.get("debug.enableStatusBarColor", "") != false
        {
            p.status = theme::named_color(cx, "statusBar.debuggingBackground", p.status)
                .unwrap_or(0xcc6633);
            p.status_text = theme::named_color(cx, "statusBar.debuggingForeground", p.status)
                .unwrap_or(p.status_text);
        }
        p
    }

    /// The line above the status bar.
    fn status_line(&self, cx: &gpui::App) -> gpui::Rgba {
        let debugs = self.debug.color_status()
            && self.settings.get("debug.enableStatusBarColor", "") != false;
        theme::line(
            cx,
            match self.workspace.project.is_empty() {
                _ if debugs => "statusBar.debuggingBorder",
                true => "statusBar.noFolderBorder",
                false => "statusBar.border",
            },
        )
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
            .child(icon(svg, 15., colors.icon))
            .when(button.checked == Some(true), |s| s.toggled(cx))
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
        let tall = matches!(picker, Picker::Extension { items: Some(items), input, .. }
            if items.iter().any(|item| item.detail.is_some()
                || item.group.is_some() && input.answer.is_none()));
        let row_height = if tall { 43. } else { 25. };
        let height = self.choices.len().min(if tall { 8 } else { 12 }) as f32 * row_height;
        let mut picker_view = col()
            .id("picker")
            .w(relative(0.67))
            .max_w(px(600.))
            .p(px(6.))
            .bg(rgb(colors.picker))
            .text_color(rgb(theme::color(
                cx,
                "quickInput.foreground",
                colors.picker,
                colors.text,
            )))
            .rounded(px(6.))
            .border_1()
            .border_color(theme::line(cx, "widget.border"))
            .raised(colors)
            .occlude()
            .children(webview_cutout(cx))
            .when(
                !matches!(picker, Picker::Layout(_) | Picker::Path(_))
                    && !picker
                        .input()
                        .is_some_and(|input| input.options.ignore_focus_out),
                |s| s.on_mouse_down_out(cx.listener(|this, _, w, cx| this.click_beside(w, cx))),
            );
        if let Picker::Debug(input) = picker {
            picker_view = picker_view.child(div().pb(px(6.)).truncate().child(input.title()));
        }
        if matches!(picker, Picker::Layout(_)) {
            picker_view = picker_view.child(self.customize_header(cx));
        }
        if let Picker::LocalHistory(menu) = picker
            && let Some(title) = menu.title()
        {
            picker_view = picker_view.child(div().pb(px(6.)).child(title));
        }
        if let Picker::NewFile(_) = picker {
            picker_view = picker_view.child(div().pb(px(6.)).child("New File..."));
        }
        if let Picker::Browser(menu) = picker {
            picker_view = picker_view.child(self.pages_header(menu, cx));
        }
        let paths = match picker {
            Picker::Path(dialog) => Some(dialog),
            _ => None,
        };
        if let Some(dialog) = paths {
            picker_view = picker_view.child(self.path_header(dialog, cx));
        }
        if let Picker::Extension { title, input, .. } = picker
            && (title.is_some() || input.options.busy || !input.options.buttons.is_empty())
        {
            let back = theme::line(cx, "quickInputTitle.background");
            let mut header = row().mb(px(6.)).gap(px(4.)).bg(back);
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
                    .tooltip_show_delay(tip_delay::delay())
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
                    .child(translated(picker.prompt().to_owned())),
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
                .child(
                    Input::new(&self.query)
                        .disabled(picker.input().is_some_and(|input| input.options.disabled))
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .h(px(28.)),
                )
                .children(paths.map(|dialog| self.path_accept(dialog, cx)))
                .when(matches!(picker, Picker::Themes), |s| {
                    s.child(self.theme_button(cx))
                }),
        );
        if let Some(note) = paths.and_then(|dialog| self.path_note(dialog, cx)) {
            picker_view = picker_view.child(note);
        }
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
                picker_view = picker_view.child(remark(level, result.message.clone(), cx));
            }
        }
        if let Picker::SnippetFiles(menu) = picker
            && let Some(mistake) = menu.shown_mistake(&self.query.read(cx).value())
        {
            picker_view = picker_view.child(remark("error", mistake, cx));
        }
        if let Picker::Layouts(menu) = picker
            && let Some(note) = menu.note()
        {
            let mistake = menu.shown_mistake(&self.query.read(cx).value());
            picker_view = picker_view
                .child((div().pt(px(5.)).text_size(px(12.))).child(note.to_owned()))
                .children(mistake.map(|mistake| remark("error", mistake, cx)));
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
                                        // Rows of the app name a group only once.
                                        let own = this.picker.as_ref().and_then(Picker::input);
                                        let own = own.is_some_and(|input| input.answer.is_some());
                                        let group = item.group.as_deref().filter(|_| !own);
                                        [group, item.detail.as_deref()]
                                            .into_iter()
                                            .flatten()
                                            .collect::<Vec<_>>()
                                            .join(" · ")
                                    })
                                    .unwrap_or_default();
                                row()
                                    .id(ix)
                                    .named(Role::ListBoxOption, choice.title.clone())
                                    .aria_position_in_set(ix)
                                    .aria_selected(active)
                                    .group("choice")
                                    .w_full()
                                    .h(px(row_height))
                                    .px(px(7.))
                                    .gap(px(9.))
                                    .rounded(px(3.))
                                    .when(ix > 0 && choice.group.is_some(), |s| {
                                        s.border_t_1()
                                            .border_color(theme::line(cx, "pickerGroup.border"))
                                    })
                                    .when(!choice.header, |s| s.cursor_pointer())
                                    .when(active, |s| {
                                        s.bg(rgb(colors.active))
                                            .outlined(colors)
                                            .text_color(rgb(colors.active_text))
                                    })
                                    .when(!active && !choice.header, |s| {
                                        s.hover(|s| s.hovered(colors))
                                    })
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
                                                    .check_box(cx)
                                                    .text_size(px(12.))
                                                    .when(marked, |s| s.child("✓")),
                                            )
                                        },
                                    )
                                    .when_some(this.choice_icon(choice, cx), |s, glyph| {
                                        s.child(glyph)
                                    })
                                    .when_some(choice.glyph, |s, glyph| {
                                        s.child(icon(
                                            glyph,
                                            16.,
                                            match choice.tint {
                                                Some(tint) => tint,
                                                None if active => theme::color(
                                                    cx,
                                                    "quickInputList.focusIconForeground",
                                                    colors.active,
                                                    colors.active_text,
                                                ),
                                                None => colors.link,
                                            },
                                        ))
                                    })
                                    .child(
                                        col()
                                            .flex_1()
                                            .min_w_0()
                                            .child(this.choice_texts(choice, active, cx))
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
                                    .child(this.choice_tail(ix, choice, active, cx))
                                    .children(this.choice_mark(choice, active, cx))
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
                                    .on_click(cx.listener(
                                        move |this, event: &gpui::ClickEvent, w, cx| {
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
                                                let how = quick_access::How::pressed(
                                                    event.modifiers(),
                                                    cx,
                                                );
                                                this.choose_with(ix, how, w, cx)
                                            }
                                        },
                                    ))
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
            Picker::NewExtensionProfile(_)
                | Picker::Debug(_)
                | Picker::Extension { items: None, .. }
        ) && !matches!(picker, Picker::TaskConfig(menu) if menu.is_input())
            && !matches!(picker, Picker::Browser(menu) if menu.is_input())
            && !matches!(picker, Picker::LocalHistory(menu) if menu.is_input())
            && !matches!(picker, Picker::SnippetFiles(menu) if menu.is_input())
            && !matches!(picker, Picker::Layouts(menu) if menu.is_input())
        {
            let message = match picker {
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
                Picker::Pdf(menu) => menu.message(cx),
                Picker::Text if self.quick.text.searching => "Searching…",
                Picker::Text if self.quick.text.asked.is_empty() => {
                    "Type text to search for in all files"
                }
                Picker::Files if self.query.read(cx).value().is_empty() => {
                    "No recently opened editors"
                }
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
                                    colors.icon,
                                ))
                                .on_click(cx.listener(|this, _, w, cx| this.dismiss(w, cx))),
                        )
                        .child(button_base("picker-accept", "OK", cx).on_click(
                            cx.listener(|this, _, w, cx| this.choose(this.selected, w, cx)),
                        )),
                );
        }
        let top = match self.quick.stored.centered {
            true => relative(0.25).into(),
            false => gpui::Length::from(px(8.)),
        };
        row()
            .absolute()
            .top(top)
            .left_0()
            .right_0()
            .justify_center()
            .child(picker_view)
    }
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme::palette(cx);
        self.smooth_letters(window, cx);
        self.sync_zoom(window, cx);
        self.sync_page_zoom(window);
        self.sync_title(window, cx);
        self.sync_linked(window, cx);
        self.sync_right_sides(window, cx);
        self.sync_finders(cx);
        self.sync_highlight_peers(cx);
        self.sync_brackets(window, cx);
        self.sync_lookalikes(cx);
        self.sync_control_letters(cx);
        self.sync_line_ends(window, cx);
        self.sync_book_outlines(cx);
        self.sync_crumbs(window, cx);
        self.sync_search_marks(cx);
        self.sync_walked_problem(cx);
        self.sync_output(window, cx);
        self.sync_gutters(cx);
        self.sync_quick_diff(window, cx);
        self.sync_point_widget(window, cx);
        self.sync_commit_box(window, cx);
        self.sync_folding(window, cx);
        self.sync_compared_texts(window, cx);
        self.sync_diff_viewer(window, cx);
        self.sync_sticky(cx);
        self.sync_lenses(cx);
        self.sync_symbols(cx);
        self.sync_peek(window, cx);
        self.sync_editor_spacers(cx);
        self.sync_right_spaces(cx);
        self.sync_document_links(cx);
        self.sync_blame(false, cx);
        self.sync_sections(window, cx);
        self.sync_shelves(window);
        self.sync_extension_icons(window, cx);
        self.sync_idle();
        self.sync_panes(window, cx);
        self.sync_open_editors();
        self.sync_outline(cx);
        self.sync_repositories(window, cx);
        self.sync_artifacts(cx);
        self.sync_changes(cx);
        self.sync_graph(cx);
        self.sync_working_sets(window, cx);
        self.sync_timeline(cx);
        self.sync_variables(cx);
        self.sync_test_filter(cx);
        self.sync_timeline_context(window);
        self.sync_hover(window, cx);
        self.sync_color_picker(window, cx);
        self.sync_actions(window, cx);
        self.sync_lightbulb(window, cx);
        self.sync_developer(cx);
        self.sync_signals(window, cx);
        self.sync_accessible_view(window, cx);
        self.sync_notices(window, cx);
        self.focused = window.focused(cx);
        self.behind = !window.is_window_active();
        let size = window.viewport_size();
        self.sync_file_decorations(f32::from(size.height));
        self.clamp_parts(window);
        self.sync_customize(window);
        self.sync_secondary(window, cx);
        self.sync_panel(window, cx);
        self.sync_panel_views();
        self.sync_strip(window, cx);
        self.sync_bars(window);
        self.sync_links(window, cx);
        self.sync_group_titles(cx);
        self.follow_scrolling(cx);
        self.sync_choices(cx);
        self.sync_detection(cx);
        self.sync_reading(window, cx);
        let panel = self.panel_layout(window);
        let activity_width = self.activity_width();
        let status_height = self.status_height();
        let title = self.titlebar(window, cx);
        let top = self.frame.top;
        col()
            .id("workbench")
            .size_full()
            .relative()
            .track_focus(&self.focus)
            .key_context({
                let debug = match self.debug.active_session() {
                    Some(_) if self.debug.status == host::debug::Status::Running => {
                        "Workbench Debugging Running"
                    }
                    Some(_) => "Workbench Debugging",
                    None => "Workbench",
                };
                let mut context = gpui::KeyContext::parse(debug).unwrap_or_default();
                if self.active_multi_diff().is_some() {
                    context.add("MultiDiff");
                } else if let Some(diff) = self.visible_comparison() {
                    context.add(match diff.cells {
                        Some(_) => "NotebookComparison",
                        None => "Comparison",
                    });
                }
                if self.compares_in_front() {
                    context.add("DiffEditor");
                }
                if self.results.peek.is_some() {
                    context.add("TestPeek");
                }
                if self.comment_in_view(cx) {
                    context.add("CommentWidget");
                }
                if self.has_recent_repl() {
                    context.add("Repls");
                }
                if matches!(self.tabs.get(self.active), Some(Tab::Extension(_))) {
                    context.add("ExtensionEditor");
                }
                if self.modal_trail().is_some() {
                    context.add("ModalNavigation");
                }
                if self.offers_halves(halves::JOIN) {
                    context.add("SplitInGroup");
                }
                if self.reader_optimized() {
                    context.add(crate::workbench::reading::CONTEXT);
                }
                // Elsewhere the key stays with Save As.
                if self.report_open() && crate::window_picture::HERE {
                    context.add("IssueReporter");
                }
                if self.on_welcome_page() && self.picker.is_none() {
                    context.add("WelcomePage");
                }
                context
            })
            .map(|s| self.watch_dragged_tab(s, cx))
            .child(self.selection_input.end_gestures())
            .child(self.motion.start(self.settings.list_wheel()))
            .bg(rgb(colors.chrome))
            .text_size(px(13.))
            .text_color(rgb(colors.text))
            .line_height(px(19.))
            .on_action(cx.listener(Self::command))
            .on_key_down(cx.listener(Self::comparison_key))
            .on_action(
                cx.listener(|app, _: &gpui_kit::component::input::Copy, w, cx| {
                    app.comparison_action(true, w, cx);
                }),
            )
            .on_action(
                cx.listener(|app, _: &gpui_kit::component::input::SelectAll, w, cx| {
                    app.comparison_action(false, w, cx);
                }),
            )
            .on_action(cx.listener(Self::page_key))
            .on_action(cx.listener(Self::find_by_action))
            .on_action(cx.listener(Self::tab_action))
            .on_action(cx.listener(Self::group_action))
            .on_action(cx.listener(Self::section_action))
            .on_action(cx.listener(Self::terminal_tab_action))
            .on_action(cx.listener(Self::sign_action))
            .on_action(cx.listener(Self::edit_point))
            .on_action(cx.listener(Self::choose_in_widget))
            .on_action(cx.listener(Self::point_action))
            .on_action(cx.listener(Self::choose_editor_type))
            .on_action(cx.listener(Self::edit_function))
            .on_action(cx.listener(Self::edit_data))
            .on_action(cx.listener(Self::memory_action))
            .on_action(cx.listener(Self::add_data))
            .on_action(cx.listener(Self::search_category))
            .on_action(cx.listener(Self::extension_row_action))
            .on_action(cx.listener(Self::running_row_action))
            .on_action(cx.listener(Self::process_action))
            .on_action(cx.listener(Self::restart_debug_frame))
            .on_action(cx.listener(Self::session_command))
            .on_action(cx.listener(Self::run_debug_cursor))
            .on_action(cx.listener(Self::run_menu))
            .on_action(cx.listener(Self::run_editor_title))
            .on_action(cx.listener(Self::run_group_command))
            .on_action(cx.listener(Self::run_notebook_toolbar))
            .on_action(cx.listener(Self::run_scm_menu))
            .on_action(cx.listener(Self::commit_then))
            .on_action(cx.listener(Self::run_tree_menu))
            .on_action(
                cx.listener(|app, tab: &panel::Activate, w, cx| app.show_panel_tab(&tab.0, w, cx)),
            )
            .on_action(cx.listener(
                |app, action: &crate::workbench::test_results::RowAction, w, cx| {
                    app.act_on_result(action, w, cx)
                },
            ))
            .on_action(
                cx.listener(|app, term: &crate::workbench::test_filter::Toggle, w, cx| {
                    app.toggle_test_filter(term.0, w, cx)
                }),
            )
            .on_action(cx.listener(Self::run_test_choice))
            .on_action(cx.listener(Self::run_timeline_menu))
            .on_action(cx.listener(Self::run_git_row))
            .on_action(cx.listener(Self::run_history_menu))
            .on_action(cx.listener(Self::run_on_commit))
            .on_action(cx.listener(Self::run_scm_compare))
            .on_action(
                cx.listener(|app, action: &secondary::ViewAction, _, _| app.execute(&action.0)),
            )
            .on_action(cx.listener(Self::pane_action))
            .on_action(cx.listener(Self::explorer_action))
            .on_action(cx.listener(Self::run_page_menu))
            .on_action(cx.listener(Self::notice_action))
            .on_action(cx.listener(Self::account_action))
            .on_action(cx.listener(Self::button_action))
            .capture_any_mouse_down(cx.listener(|app, event: &MouseDownEvent, _, cx| {
                app.hover_pressed(event.position, cx);
                app.menu_alt_used();
                app.note_activity(cx);
            }))
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Back),
                cx.listener(|app, _, w, cx| app.navigate_by_mouse("back", w, cx)),
            )
            .on_mouse_down(
                MouseButton::Navigate(NavigationDirection::Forward),
                cx.listener(|app, _, w, cx| app.navigate_by_mouse("forward", w, cx)),
            )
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
                if popup_menu::is_open(window, cx) {
                    return;
                }
                if app.menu_letter(event, window, cx) {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                app.readonly_key(event, window, cx);
                app.capture(event, window, cx);
            }))
            .capture_key_up(cx.listener(|app, _, _, cx| app.release_scrolling(None, cx)))
            .on_modifiers_changed(
                cx.listener(|app, event: &gpui::ModifiersChangedEvent, w, cx| {
                    app.menu_modifiers(event.modifiers, w, cx);
                    app.hover_modifiers(event.modifiers, cx);
                    if !event.modifiers.control {
                        app.finish_editor_switch(w, cx);
                    }
                    app.finish_held(event.modifiers, w, cx);
                    app.release_scrolling(Some(event.modifiers), cx);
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
                        Resize::Halves(tab) => this.drag_halves(tab, e.position),
                        Resize::Sides(drag) => this.drag_comparison(drag, e.position.x),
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
                        Resize::TerminalList { start, origin } => {
                            this.drag_terminal_list(start, f32::from(e.position.x) - origin);
                        }
                        Resize::DebugToolbar { offset_x, offset_y } => {
                            this.debug.toolbar_position = Some((
                                f32::from(e.position.x) - offset_x,
                                f32::from(e.position.y) - offset_y,
                            ));
                        }
                        Resize::Results => {
                            let area = this.results.area.get();
                            let left =
                                this.settings.get("testing.resultsView.layout", "") == "treeLeft";
                            let at = f32::from(e.position.x - area.left())
                                / f32::from(area.size.width).max(1.);
                            let at = if left { 1. - at } else { at };
                            this.results.memory.split = at.clamp(0.1, 0.9);
                        }
                        Resize::Primary => {
                            this.drag_side_bar(Side::Primary, f32::from(e.position.x), window);
                        }
                        Resize::Pane => this.drag_pane(e.position),
                        Resize::Extensions => this.drag_shelf(f32::from(e.position.y)),
                        Resize::Section(drag) => this.drag_section(
                            drag,
                            f32::from(e.position.y),
                            f32::from(window.viewport_size().height),
                        ),
                        Resize::Graph(drag) => this.drag_graph(
                            drag,
                            f32::from(e.position.y),
                            f32::from(window.viewport_size().height),
                        ),
                        Resize::Panel(drag) => this.drag_panel(
                            drag,
                            [f32::from(e.position.x), f32::from(e.position.y)],
                            window,
                        ),
                        Resize::Device(drag) => this.pull_device(drag, e.position, window, cx),
                        Resize::Peek(drag) => {
                            this.drag_peek(drag, e.position);
                        }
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
                            this.drag_side_bar(Side::Secondary, f32::from(e.position.x), window);
                        }
                    }
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| match this.resizing.take() {
                    Some(Resize::Center(_) | Resize::Minimap(_)) => cx.notify(),
                    Some(Resize::Peek(_)) => this.keep_peek_layout(cx),
                    _ => {}
                }),
            )
            .children(title)
            .children(self.window_banner(window, cx))
            .child({
                let columns = self.columns();
                let mut rail = (activity_width > 0.).then(|| self.activities(window, cx));
                let icons = (self.sidebar_visible).then(|| self.activity_row(window, cx));
                let primary = icons.map(|icons| self.sidebar(icons, cx));
                let secondary =
                    (self.secondary.visible).then(|| self.secondary_sidebar(window, cx));
                let full = self.secondary_maximized();
                let mut bars = match self.side_right() {
                    true => [secondary, primary],
                    false => [primary, secondary],
                };
                // These are only beside the editors, not beside the panel.
                let inner = [0, 1].map(|at| bars[at].take_if(|_| columns.under[at]));
                let [left, right] = bars;
                row()
                    .items_stretch()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .when(columns.rail[0] > 0., |s| s.children(rail.take()))
                    .children(left)
                    .children((!full).then(|| {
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
                            .when(!panel.maximized, |s| {
                                let editors = self.editor_view(window, panel, cx);
                                s.child(layout_controls::beside(inner, editors))
                            })
                            .on_children_prepainted(cx.processor(
                                |app, _: Vec<gpui::Bounds<gpui::Pixels>>, window, cx| {
                                    app.observe_sticky(window, cx);
                                    app.sync_editor_viewports(cx);
                                },
                            ))
                            .when(self.bottom_visible, |s| {
                                s.child(self.bottom_view(panel, window, cx))
                            })
                    }))
                    .children(right)
                    .children(rail)
            })
            .when(status_height > 0., |s| s.child(self.status_bar(window, cx)))
            .children(self.modal_view(top, window, cx))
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
            .children(self.notices_view(status_height, window, cx))
            .when_some(self.language_status.anchor, |s, anchor| {
                s.child(self.language_status_popup(anchor, window, cx))
            })
            .children(self.update_cards(window, cx))
            .when(self.inline.toolbar_visible(), |s| {
                s.children(self.inline_toolbar(cx))
            })
            .children(self.accessible_panel(window, cx))
            .child(self.grips_watch(cx))
            .when_some(self.picker.as_ref(), |s, p| s.child(self.overlay(p, cx)))
            .children(self.menu_backdrop(cx))
            .when(
                self.completion.menu().is_some() || self.signatures.visible.is_some(),
                |s| {
                    s.when_some(self.tabs.get(self.active).and_then(Tab::text), |s, doc| {
                        s.child(self.editor_overlays(doc.editor.clone(), cx))
                    })
                },
            )
            .when(!self.accessible.reads_hover(), |s| {
                s.children(self.hover_overlay(cx))
            })
            .children(self.color_overlay(cx))
            .children(self.action_overlay(cx))
            .children(self.linked_editors(window, cx))
            .children(self.developer_overlays(window, cx))
            .children(popup_menu::sync(self.frame.menus, window, cx))
            .child(self.announcements())
            .child(self.motion.finish())
    }
}
