//! The row of tabs above a group and the buttons beside it.
use super::tab_style::{Actions, Folder, Sizing, Style};
use super::terminal_drag::TerminalDrag;
use super::title_scroll::Row;
use super::*;
use gpui::{ScrollDelta, ScrollEvent};
use menus::items::Items;
use std::time::{Duration, Instant};

/// Where a tab is drawn, apart from what it shows.
struct Place {
    group: usize,
    slot: usize,
    ix: usize,
    single: bool,
    pinned: bool,
    folder: Option<String>,
}

const TEXT_TOOLS: [(&str, &str); 2] = [("new", "New Text File"), ("split", "Split Editor Right")];

/// Whether a click in a list keeps the editor that it opens.
pub(in crate::workbench) const KEEP: &str = "workbench.action.toggleKeepEditors";
const PREVIEW: &str = "workbench.editor.enablePreview";
const TABS: &str = "workbench.editor.showTabs";
const ACTIONS: &str = "workbench.editor.editorActionsLocation";
const PINNED_ROW: &str = "workbench.editor.pinnedTabsOnSeparateRow";
const HIDE: &str = "workbench.action.hideEditorTabs";
const SINGLE: &str = "workbench.action.showEditorTab";
const MULTIPLE: &str = "workbench.action.showMultipleEditorTabs";
const IN_TITLE: &str = "workbench.action.editorActionsTitleBar";
const IN_TABS: &str = "workbench.action.editorActionsDefault";
const HIDE_ACTIONS: &str = "workbench.action.hideEditorActions";
const SHOW_ACTIONS: &str = "workbench.action.showEditorActions";
const SEPARATE: &str = "workbench.action.toggleSeparatePinnedEditorTabs";

/// The setting that a command changes, and its new value.
pub(in crate::workbench) fn command(id: &str) -> Option<(&'static str, Option<&'static str>)> {
    Some(match id {
        HIDE => (TABS, Some("none")),
        SINGLE => (TABS, Some("single")),
        MULTIPLE => (TABS, Some("multiple")),
        IN_TITLE => (ACTIONS, Some("titleBar")),
        IN_TABS | SHOW_ACTIONS => (ACTIONS, Some("default")),
        HIDE_ACTIONS => (ACTIONS, Some("hidden")),
        SEPARATE => (PINNED_ROW, None),
        KEEP => (PREVIEW, None),
        _ => return None,
    })
}

/// One notch of a wheel opens one tab. A touchpad sends many small events, so
/// larger movements may follow each other sooner.
fn wheel_step(delta: f32, since: Option<Duration>) -> Option<bool> {
    let wait = Duration::from_millis((150. - 2. * delta.abs()).max(0.) as u64);
    (delta.abs() > 2. && since.is_none_or(|since| since >= wait)).then_some(delta < 0.)
}

impl Workbench {
    pub(super) fn tab_style(&self) -> Style {
        Style::read(|key| self.settings.get(key, "").clone())
    }

    pub(super) fn tabs_view(
        &self,
        group: usize,
        width: f32,
        focus: u16,
        single: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        self.reveal_reached_tab(group);
        let style = self.tab_style();
        let focused = self.groups.focused() == group;
        let slots = self.groups.indices(group);
        let pinned = self.groups.pinned_count(group);
        let notes = match single && style.folder == Folder::Ambiguous {
            true => vec![None; slots.len()],
            false => self.tab_notes(slots, style.folder),
        };
        let place = |slot: usize| {
            let ix = slots[slot];
            Place {
                group,
                slot,
                ix,
                single,
                pinned: slot < pinned,
                folder: notes[slot].clone(),
            }
        };
        let strip = |id: &'static str, slots: std::ops::Range<usize>, cx: &mut Context<Self>| {
            let end = slots.end;
            let mut tabs = row()
                .id((id, group))
                .named(Role::TabList, roles::group_words(group))
                .on_drop(cx.listener(move |app, drag: &tab_drag::TabDrag, w, cx| {
                    app.drop_tab(drag, group, end, w, cx);
                }))
                .on_drop(cx.listener(move |app, drag: &TerminalDrag, w, cx| {
                    app.terminals_on_group(drag, group, None, Some(end), w, cx);
                }))
                .map(|s| self.takes_at(s, group, end, cx))
                .on_scroll(cx.listener(move |app, event, w, cx| {
                    app.wheel_tabs(group, event, w, cx);
                }))
                .flex_1()
                .min_w_0();
            let selected = self.groups.selected(group);
            let places: Vec<_> = slots
                .map(|slot| (slot, self.groups.indices(group)[slot]))
                .filter(|(_, ix)| !self.passing(*ix) && (!single || selected == Some(*ix)))
                .map(|(slot, _)| place(slot))
                .collect();
            let known = self.groups.known_tabs(group);
            let is_long = !single && !style.wrap && places.len() >= far_tabs::MANY;
            if id != "tabs" || !is_long {
                if id == "tabs" {
                    known.borrow_mut().forget();
                }
                return tabs
                    .children((places.into_iter()).map(|place| self.tab_view(place, &style, cx)));
            }
            let scroll = self.groups.scroll(group);
            let keys = places.iter().map(|place| self.room_key(place, &style));
            let chosen = places.iter().position(|place| selected == Some(place.ix));
            let widths = (known.borrow_mut()).plan(keys.collect(), &style, scroll, chosen);
            for (place, width) in places.into_iter().zip(widths) {
                tabs = tabs.child(match width {
                    Some(width) => self.far_tab(&place, width),
                    None => self.tab_view(place, &style, cx),
                });
            }
            tabs.child(far_tabs::watch(known.clone(), scroll.clone()))
        };
        let first = if single {
            0
        } else {
            self.groups.first_loose(group)
        };
        let separate = first > 0;
        let bars = self.title_bars();
        let tabs = strip("tabs", first..slots.len(), cx)
            .map(|s| {
                if single {
                    s.h_full().overflow_hidden()
                } else if style.wrap {
                    // More than a few rows would leave no room for the text.
                    s.flex_wrap()
                        .max_h(px(style.height * 5.))
                        .track_scroll(self.groups.scroll(group))
                        .overflow_y_scroll()
                } else {
                    s.h_full()
                        .track_scroll(self.groups.scroll(group))
                        .overflow_x_scroll()
                }
            })
            .when(!single, |s| {
                s.children(self.new_tab_button(group, style.height, cx))
                    .child(
                        div()
                            .id(("tab-space", group))
                            .h(px(style.height))
                            .flex_1()
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |app, _, w, cx| {
                                    app.focus_group_at(group, w, cx);
                                    app.table_menu("EditorTabsBarContext", w, cx)
                                }),
                            )
                            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                                if event.click_count() == 2 {
                                    app.new_in_group(group, w, cx);
                                }
                            }))
                            .map(|s| self.tabs_end(s, group, cx)),
                    )
                    .child(drag_scroll::Pull(self.groups.scroll(group).clone()))
                    .when(!style.wrap, |s| {
                        s.children(bars.bar(Row::Tabs, group, self.groups.scroll(group), cx))
                    })
            });
        let shape = self.editor_tabs();
        let back = match single {
            true => "editorGroupHeader.noTabsBackground",
            false => tab_shape::strip(shape),
        };
        let back = theme::color(cx, back, colors.editor, colors.editor);
        let below = tab_shape::line(shape, cx);
        let mut bar = row()
            .flex_shrink_0()
            .items_end()
            .min_h(px(style.height))
            .when(!style.wrap || single, |s| s.h(px(style.height)))
            // The tabs have the same line, or another one, on top of it.
            .when(!single, |s| s.relative().child(line_below(below)))
            .child(tabs);
        let tools = self.tool_row(format!("editor-{group}"), "Editor", cx, |cx| {
            let tools = row()
                .h(px(style.height))
                .px(px(7.))
                .gap(px(3.))
                .flex_shrink_0()
                .when(self.groups.maximized(), |s| {
                    s.child(self.restore_group_button(cx))
                })
                .children(self.lock_button(group, cx));
            let tools = match focused {
                _ if self.editor_actions() != Actions::Tabs || self.groups.is_above(group) => tools,
                true => self.editor_tools(tools, width, focus, cx),
                false => self.other_tools(tools, group, width, cx),
            };
            tools.children(self.window_tools(group, cx))
        });
        bar = bar.child(tools);
        col()
            .flex_shrink_0()
            .bg(rgb(back))
            .when(separate, |s| {
                s.child(
                    row()
                        .h(px(style.height + 1.))
                        .flex_shrink_0()
                        .border_b_1()
                        .border_color(below)
                        .child(
                            strip("pinned-tabs", 0..pinned, cx)
                                .h_full()
                                .track_scroll(self.groups.pinned_scroll(group))
                                .overflow_x_scroll()
                                .children(bars.bar(
                                    Row::Pinned,
                                    group,
                                    self.groups.pinned_scroll(group),
                                    cx,
                                )),
                        ),
                )
            })
            .child(bar)
    }

    fn room_key(&self, place: &Place, style: &Style) -> u64 {
        far_tabs::key((
            self.tab_name(place.ix),
            &place.folder,
            place.pinned,
            self.has_changes(place.ix),
            style.index.then_some(place.slot),
        ))
    }

    /// The room of a tab outside of the window, for screen readers too.
    fn far_tab(&self, place: &Place, width: f32) -> Stateful<Div> {
        let chosen = self.groups.is_chosen(place.group, place.ix);
        div()
            .id(place.ix)
            .tab(self.editor_words(place.group, place.ix), chosen)
            .aria_position_in_set(place.slot)
            .flex_none()
            .w(px(width))
    }

    fn tab_view(&self, place: Place, style: &Style, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let Place {
            group,
            slot,
            ix,
            single,
            pinned,
            folder,
        } = place;
        let tab = &self.tabs[ix];
        let active = self.groups.selected(group) == Some(ix);
        let chosen = !single && self.groups.is_chosen(group, ix);
        let focused = self.groups.focused() == group;
        let dirty = self.has_changes(ix);
        let size = if single {
            Sizing::Fit
        } else {
            style.size(pinned)
        };
        let compact = size == Sizing::Compact;
        let floats = style.close && !style.reserve && !(active || dirty || pinned || single);
        let locked = match tab {
            Tab::Virtual(doc) => !doc.writable && doc.draft.is_none(),
            _ => self
                .model_index(ix)
                .and_then(|ix| self.tabs[ix].doc())
                .is_some_and(|doc| doc.readonly.is_some()),
        };
        let mut name = self.tab_name(ix);
        // An icon alone says too little, so its tooltip carries the name.
        let tooltip = match tab {
            _ if compact => Some(name.clone()),
            Tab::Browser(page) => Some(page.tooltip()),
            Tab::Virtual(doc) if doc.debug_session.is_none() && doc.draft.is_none() => {
                let label = doc.path_label().into_owned();
                Some(self.tip_with_marks(label, Path::new(&doc.uri)))
            }
            Tab::Virtual(_) => None,
            _ => (tab.marked()).map(|path| self.path_tip(&path)),
        };
        if style.index && !single {
            name = format!("{}: {name}", slot + 1);
        }
        let initial = name.chars().next().map(String::from).unwrap_or_default();
        let glyph = style.icons.then(|| self.tab_icon(tab, cx));
        let button = if compact {
            dirty.then(|| {
                icon(
                    self.product_icons
                        .get("circle-filled", icons::CIRCLE_FILLED),
                    7.,
                    colors.tab_text,
                )
                .absolute()
                .top(px(5.))
                .right(px(4.))
                .into_any_element()
            })
        } else {
            let button = self.tab_button(ix, active, pinned, dirty, style, cx);
            match button {
                Some(button) if floats => Some(
                    row()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .map(|s| {
                            if style.button_first {
                                s.left_0()
                            } else {
                                s.right_0()
                            }
                        })
                        .px(px(3.))
                        .invisible()
                        .group_hover("editor-tab", move |s| s.visible().bg(rgb(colors.hover)))
                        .child(button)
                        .into_any_element(),
                ),
                button => button,
            }
        };
        let last_pinned = pinned
            && slot + 1 == self.groups.pinned_count(group)
            && slot + 1 < self.groups.indices(group).len();
        let marked = style.highlight && dirty;
        let plain = self.editor_tabs() == cards::Tabs::Plain;
        let before = slot
            .checked_sub(1)
            .map(|slot| self.groups.indices(group)[slot]);
        let shape = tab_shape::Shape {
            tabs: self.editor_tabs(),
            active,
            chosen,
            first: slot == 0,
            after_shape: before.is_some_and(|ix| {
                self.groups.selected(group) == Some(ix) || self.groups.is_chosen(group, ix)
            }),
            wraps: style.wrap,
        };
        let look = theme::Tab::new(
            cx,
            theme::TabState {
                active,
                chosen,
                focused,
                marked,
                last_pinned,
            },
        );
        let keyed = active && !single;
        let frame = self.tab_frame(group, cx).filter(|_| keyed);
        row()
            .id(ix)
            .tab(self.editor_words(group, ix), active || chosen)
            .aria_position_in_set(slot)
            .group("editor-tab")
            .relative()
            .when(keyed, |s| self.keyed_tab(s, group, ix, cx))
            .h(px(style.height))
            .when(single, |s| s.flex_1().min_w_0().overflow_hidden())
            .when(!single && plain, |s| s.border_r_1().border_color(look.side))
            .map(|s| match size {
                Sizing::Fit => s.when(!single, |s| s.flex_shrink_0()),
                Sizing::Shrink => s.min_w(px(80.)),
                Sizing::Fixed(low, high) => s.flex_1().min_w(px(low)).max_w(px(high)),
                Sizing::Short => s.flex_shrink_0().w(px(80.)),
                Sizing::Compact => s.flex_shrink_0().w(px(38.)).justify_center(),
            })
            .when(!compact, |s| {
                if floats {
                    s.px(px(10.))
                } else if style.button_first {
                    s.pl(px(5.)).pr(px(10.))
                } else {
                    s.pl(px(10.)).pr(px(5.))
                }
            })
            .gap(px(6.))
            .cursor_pointer()
            .text_size(px(13.))
            .text_color(rgb(look.text))
            .when(!single && !plain, |s| tab_shape::draw(s, shape, &look, cx))
            .when(!single && plain, |s| {
                s.bg(rgb(look.back))
                    .hover(|s| s.bg(rgb(look.hover_back)).text_color(rgb(look.hover_text)))
                    .child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .h(px(if look.marked { 2. } else { 1. }))
                            // The frame has a line there, too.
                            .when(frame.is_none(), |s| s.bg(look.top)),
                    )
                    .child(
                        line_below(look.bottom)
                            .group_hover("editor-tab", |s| s.bg(look.hover_bottom)),
                    )
            })
            .when(!single, |s| {
                s.children(match chosen && !active {
                    true => theme::dashes(colors, 5.),
                    false => theme::frame(colors, 4., active, "editor-tab"),
                })
            })
            .when_some(tooltip, |s, label| {
                s.tooltip(move |w, cx| Tooltip::new(label.clone()).build(w, cx))
                    .tooltip_show_delay(tip_delay::delay())
            })
            .map(|s| {
                if compact {
                    return s.children(glyph).when(!style.icons, |s| s.child(initial));
                }
                let (before, after) = if style.button_first {
                    (button, None)
                } else {
                    (None, button)
                };
                s.children(before)
                    .children(glyph)
                    .child(
                        div()
                            .id(("tab-label", ix))
                            .min_w_0()
                            .when(size == Sizing::Fit && !single, |s| {
                                s.flex_shrink_0().max_w(px(240.))
                            })
                            .when(single, |s| {
                                s.on_click(cx.listener(
                                    move |app, event: &gpui::ClickEvent, w, cx| {
                                        if event.click_count() == 1 {
                                            cx.stop_propagation();
                                            app.activate(ix, w, cx);
                                            app.show_quick("", w, cx);
                                        }
                                    },
                                ))
                            })
                            .when(self.groups.preview(group) == Some(ix), |s| s.italic())
                            .truncate()
                            .child(name),
                    )
                    .when(locked, |s| {
                        s.child(icon(
                            self.product_icons.get("lock-small", icons::locked()),
                            13.,
                            colors.dim,
                        ))
                    })
                    .when_some(tab.marked(), |s, path| {
                        self.mark_file(s, &path, (In::Tabs, false), cx)
                    })
                    .when_some(folder, |s, path| {
                        let mut folder = div();
                        // The name keeps its room for as long as possible.
                        folder.style().flex_shrink = Some(1000.);
                        s.child(
                            folder
                                .min_w_0()
                                .max_w(px(180.))
                                .truncate()
                                .text_size(px(11.))
                                .text_color(rgb(colors.dim))
                                .child(path),
                        )
                    })
                    .when(
                        single || matches!(size, Sizing::Fixed(..) | Sizing::Short),
                        |s| s.child(spacer()),
                    )
                    .children(after)
            })
            .children(frame)
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, e: &gpui::MouseDownEvent, w, cx| {
                    app.open_tab_menu(ix, e.position, w, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    if !app.keeps_pinned(ix, closing::By::Mouse) {
                        app.close_together(ix, w, cx);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, e: &gpui::MouseDownEvent, w, cx| {
                    // The button in the tab did that already.
                    if !w.default_prevented() {
                        app.press_tab(ix, e.modifiers, w, cx);
                        w.prevent_default();
                    }
                }),
            )
            .on_click(cx.listener(move |app, event, w, cx| app.click_tab(ix, event, w, cx)))
            .map(|s| match single {
                // The only title stands for its group.
                true => self.drag_group(s, group, cx),
                false => self.draggable_tab(s, ix, group, slot, cx),
            })
            .when(!single, |s| self.tab_takes(s, ix, group, slot, cx))
    }

    /// Close or unpin a tab. Without the button, an unsaved file still shows
    /// its mark.
    fn tab_button(
        &self,
        ix: usize,
        active: bool,
        pinned: bool,
        dirty: bool,
        style: &Style,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let colors = theme::palette(cx);
        let button = if pinned { style.unpin } else { style.close };
        if !button && !dirty {
            return None;
        }
        let art = if pinned && button {
            icons::pinned(dirty)
        } else if dirty {
            self.product_icons
                .get("circle-filled", icons::CIRCLE_FILLED)
        } else {
            self.product_icons.get("close", icons::CLOSE)
        };
        let size = if dirty && !(pinned && button) {
            11.
        } else {
            15.
        };
        let mark = row()
            .id(("close", ix))
            .size(px(20.))
            .flex_shrink_0()
            .justify_center()
            .child(icon(art, size, colors.tab_text));
        if !button {
            return Some(mark.into_any_element());
        }
        Some(
            mark.rounded(px(4.))
                .named(Role::Button, if pinned { "Unpin Editor" } else { "Close" })
                .when(!active && !dirty && !pinned, |s| {
                    s.invisible().group_hover("editor-tab", |s| s.visible())
                })
                .when(pinned, |s| {
                    s.tooltip(|w, cx| Tooltip::new("Unpin Editor").build(w, cx))
                        .tooltip_show_delay(tip_delay::delay())
                })
                .hover(|s| s.hovered(colors))
                .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                    cx.stop_propagation();
                    if pinned {
                        app.pin_tabs(&app.together(ix), false, cx);
                    } else if event.modifiers().alt {
                        app.close_beside(ix, w, cx);
                    } else {
                        app.close_together(ix, w, cx);
                    }
                }))
                .when(active, |s| self.keyed_tab_button(s, ix, cx))
                .into_any_element(),
        )
    }

    pub(in crate::workbench) fn tab_command(
        &mut self,
        id: &str,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let Some((key, value)) = command(id) else {
            anyhow::bail!("Unknown tab command.");
        };
        let value = match value {
            Some(value) => json!(value),
            // Previews are on unless a setting turns them off.
            None if key == PREVIEW => json!(self.settings.get(key, "") == false),
            None => json!(self.settings.get(key, "") != true),
        };
        let workspace = self.settings.workspace.get(key).is_some();
        self.write_preference(workspace, key, value, cx)
    }

    /// The menu of a place without tabs, for the group that has the focus.
    pub(in crate::workbench) fn table_menu(
        &self,
        menu: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.table_menu_at(menu, w.mouse_position(), w, cx);
    }

    pub(in crate::workbench) fn table_menu_at(
        &self,
        menu: &'static str,
        at: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let facts = self.facts(0, w, cx);
        let items = Items::of(menu, &facts, &|id| Some(Box::new(Cmd(id))));
        self.open_menu_at(menu, items.build(), at, w, cx);
    }

    pub(super) fn editor_actions(&self) -> Actions {
        Actions::read(self.settings.get(ACTIONS, ""), self.tab_mode())
    }

    /// The toolbar above the editors of a group.
    fn group_bar(&self, group: usize, cx: &gpui::App) -> Bar {
        let bar = self.toolbar(toolbars::EDITOR, cx);
        bar.at(&format!("group-{group}"))
    }

    /// A button above the editors of a group that nobody can hide.
    pub(super) fn group_tool(
        &self,
        group: usize,
        mut button: Stateful<Div>,
        cx: &gpui::App,
    ) -> Stateful<Div> {
        let id = self.group_bar(group, cx).id_of(&mut button);
        self.in_header_as(id, button, cx)
    }

    /// Unlocks a group. Outside of the main window, the button also locks one.
    pub(super) fn lock_button(
        &self,
        group: usize,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let locked = self.groups.locked(group);
        if !locked && self.groups.window_of(group) == groups::MAIN {
            return None;
        }
        let (id, title, name, glyph) = match locked {
            true => ("unlock", "Unlock Editor Group", "lock", icons::locked()),
            false => ("lock", "Lock Editor Group", "unlock", icons::unlocked()),
        };
        let button = tool_button((id, group), title, cx)
            .child(icon(
                self.product_icons.get(name, glyph),
                16.,
                theme::palette(cx).icon,
            ))
            .on_click(cx.listener(move |app, _, _, cx| {
                cx.stop_propagation();
                app.lock_group(group, !locked, cx);
            }));
        Some(self.group_tool(group, button, cx))
    }

    /// The buttons that don't come from an extension, and their titles.
    pub(in crate::workbench) fn own_title_tools(&self) -> Vec<(&'static str, &'static str)> {
        let switch = self.image_switch().map(|command| match command {
            media::AS_TEXT => (command, "Reopen as Source Text"),
            _ => (command, "Reopen as Image Preview"),
        });
        let mut tools = Vec::from_iter(switch);
        tools.extend(self.file_switch());
        if self.edits_message() {
            tools.push((crate::workbench::source_control::helper::ACCEPT, "Commit"));
        }
        if self.shown_page_file().is_some() {
            tools.push((OPEN_FILE, "Open in Integrated Browser"));
        }
        tools.extend(self.text_tools(self.active));
        if self.tab_terminal(self.active).is_some() {
            tools.extend(Self::terminal_title_names());
        }
        tools
    }

    /// Add the buttons for the active editor to a toolbar.
    pub(super) fn editor_tools(
        &self,
        mut tools: Div,
        width: f32,
        focus: u16,
        cx: &mut Context<Self>,
    ) -> Div {
        let colors = theme::palette(cx);
        let group = self.groups.focused();
        let bar = self.group_bar(group, cx);
        if let Some(command) = self.image_switch() {
            static TEXT: std::sync::LazyLock<Vec<u8>> =
                std::sync::LazyLock::new(|| icons::codicon('\u{ea94}').unwrap());
            let (name, glyph, title) = match command {
                media::AS_TEXT => ("go-to-file", TEXT.as_slice(), "Reopen as Source Text"),
                _ => ("preview", icons::PREVIEW, "Reopen as Image Preview"),
            };
            let glyph = self.product_icons.get(name, glyph);
            let button = tool(command, glyph, title, cx);
            tools = tools.children(self.on_bar(&bar, command, title, button, cx));
        }
        if let Some((id, title)) = self.file_switch() {
            let glyph = icons::drawn('\u{ea94}');
            let button = tool(id, self.product_icons.get("go-to-file", glyph), title, cx);
            tools = tools.children(self.on_bar(&bar, id, title, button, cx));
        }
        if self.edits_message() {
            let id = crate::workbench::source_control::helper::ACCEPT;
            // VS Code writes the name of this one, because it has no picture.
            let button = (tool(id, &[], "Commit", cx).w_auto())
                .px(px(6.))
                .text_size(px(12.))
                .child(say("Commit"));
            tools = tools.children(self.on_bar(&bar, id, "Commit", button, cx));
        }
        let customize = self.customize_button(cx);
        tools = tools.children(customize.map(|button| self.group_tool(group, button, cx)));
        tools = self.terminal_title_tools(tools, &bar, cx);
        for (index, action) in self
            .editor_title_actions(width, focus, cx)
            .into_iter()
            .enumerate()
        {
            let arrow = action.arrow.map(|command| {
                self.run_arrow(("editor-title-list", index), cx)
                    .on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.run_editor_title(&command, w, cx);
                    }))
            });
            let button = tool_button(("editor-title", index), action.tooltip, cx)
                .child(toolbar_icon(action.art, cx))
                .when(!action.enabled, |s| s.opacity(0.5).cursor_default())
                .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                    cx.stop_propagation();
                    if let Some(command) = action.command.pick(event.modifiers()) {
                        app.run_editor_title(command, w, cx);
                    }
                }));
            let (name, title) = (&action.name, action.title);
            let button = self.on_bar_as(&bar, name, title, None, button, cx);
            tools = tools.children(button).children(arrow);
        }
        self.note_hidden_title(&bar, width, focus, cx);
        if let Some(button) = self.page_file_button(cx) {
            let title = "Open in Integrated Browser";
            tools = tools.children(self.on_bar(&bar, OPEN_FILE, title, button, cx));
        }
        for (id, title) in self.text_tools(self.active) {
            let glyph = self.text_tool_glyph(id);
            let button = tool(id, glyph, title, cx);
            tools = tools.children(self.on_bar(&bar, id, title, button, cx));
        }
        let more = tool_button("more", "More Actions", cx)
            .child(icon(
                self.product_icons.get("ellipsis", icons::ELLIPSIS),
                16.,
                colors.icon,
            ))
            .on_click(cx.listener(move |app, _, w, cx| {
                let focus = app.binding_focus(w, cx);
                let menu = app.title_items(width, focus, w, cx);
                app.open_menu("editor", menu, w, cx);
            }));
        tools.child(self.group_tool(group, more, cx))
    }

    /// The button after the last tab takes the place of the one for new files,
    /// and a terminal has a plus of its own.
    fn text_tools(&self, ix: usize) -> impl Iterator<Item = (&'static str, &'static str)> + use<> {
        let instead = self.has_new_tab_button() || self.tab_terminal(ix).is_some();
        let any = ix != self.active || self.has_split_tools();
        (TEXT_TOOLS.into_iter()).filter(move |(id, _)| any && (*id != "new" || !instead))
    }

    fn new_tab_button(
        &self,
        group: usize,
        height: f32,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let glyph = self.product_icons.get("add", icons::ADD);
        let button = self.has_new_tab_button().then(|| {
            tool_button(("new-tab", group), "Add Tab", cx)
                .child(icon(glyph, 16., theme::palette(cx).icon))
                .on_click(cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.new_tab_menu(group, w, cx);
                }))
        })?;
        #[cfg(feature = "smoke")]
        let button =
            (button.relative()).child(self.parts.links.watch("new-tab", &group.to_string()));
        // A right click on it isn't for the empty part of the bar.
        let button = button.on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation());
        let button = self.group_tool(group, button, cx);
        Some(button.mx(px(4.)).my(px((height - 23.) / 2.)))
    }

    fn text_tool_glyph(&self, id: &str) -> &[u8] {
        match id {
            "new" => self.product_icons.get("add", icons::ADD),
            _ => (self.product_icons).get("split-horizontal", icons::SPLIT),
        }
    }

    /// The buttons above a group without the keyboard. Those that change
    /// something first make it the active one.
    fn other_tools(&self, mut tools: Div, group: usize, width: f32, cx: &mut Context<Self>) -> Div {
        let colors = theme::palette(cx);
        if self.shows_all_actions() {
            let bar = self.group_bar(group, cx);
            let actions = self.title_buttons(group, width, &bar).into_iter();
            for (index, action) in actions.enumerate() {
                let action = std::rc::Rc::new(action);
                let arrow = action.arrow.then(|| {
                    let action = action.clone();
                    self.run_arrow(("group-title-list", index), cx)
                        .on_click(cx.listener(move |app, _, w, cx| {
                            cx.stop_propagation();
                            app.open_group_list(group, &action, w, cx);
                        }))
                });
                let (name, title) = (action.name.clone(), action.title.clone());
                let button = tool_button(("group-title", index), action.tooltip.clone(), cx)
                    .child(toolbar_icon(action.art.clone(), cx))
                    .when(!action.enabled, |s| s.opacity(0.5).cursor_default())
                    .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                        cx.stop_propagation();
                        app.press_group_button(group, &action, event.modifiers(), w, cx);
                    }));
                let button = self.on_bar_as(&bar, &name, title, None, button, cx);
                tools = tools.children(button).children(arrow);
            }
            let shown = self.groups.selected(group).unwrap_or(self.active);
            for (id, title) in self.text_tools(shown) {
                let button = tool_button(id, title, cx)
                    .child(icon(self.text_tool_glyph(id), 16., colors.text))
                    .on_click(cx.listener(move |app, _, w, cx| {
                        app.focus_group_at(group, w, cx);
                        app.command(&Cmd(id), w, cx);
                    }));
                tools = tools.children(self.on_bar(&bar, id, title, button, cx));
            }
        }
        let more = (self.product_icons).get("ellipsis", icons::ELLIPSIS);
        let more = tool_button("more", "More Actions", cx)
            .child(icon(more, 16., colors.text))
            .on_click(cx.listener(move |app, event: &gpui::ClickEvent, w, cx| {
                app.group_menu(group, width, event.position(), w, cx)
            }));
        tools.child(self.group_tool(group, more, cx))
    }

    /// Open the next tab with the mouse wheel. Shift turns this on or off,
    /// whichever the setting does not.
    fn wheel_tabs(
        &mut self,
        group: usize,
        event: &ScrollEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let always = self.settings.get("workbench.editor.scrollToSwitchTabs", "") == true;
        if always == event.modifiers.shift {
            return;
        }
        let delta = match event.delta {
            ScrollDelta::Lines(delta) => (delta.x + delta.y) * 40.,
            ScrollDelta::Pixels(delta) => f32::from(delta.x + delta.y),
        };
        let since = self.tab_wheel.map(|at| at.elapsed());
        let Some(forward) = wheel_step(delta, since) else {
            return;
        };
        let strip = self.groups.indices(group);
        let at = strip
            .iter()
            .position(|&ix| Some(ix) == self.groups.selected(group));
        let next = at.and_then(|at| {
            if forward {
                strip.get(at + 1)
            } else {
                strip[..at].last()
            }
        });
        cx.stop_propagation();
        if let Some(&ix) = next {
            self.tab_wheel = Some(Instant::now());
            self.activate(ix, w, cx);
        }
    }

    pub(in crate::workbench) fn resize_from_tab(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let key = "workbench.editor.doubleClickTabToToggleEditorGroupSizes";
        let id = match self.settings.get(key, "").as_str() {
            Some("off") => return,
            Some("maximize") => group_sizing::MAXIMIZE,
            _ => group_sizing::TOGGLE,
        };
        if self.groups.split() {
            self.size_command(id, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wheel_notch_opens_one_tab_and_a_touchpad_stays_slow() {
        let ms = |n| Some(Duration::from_millis(n));
        assert_eq!(wheel_step(-40., None), Some(true));
        assert_eq!(wheel_step(40., ms(1000)), Some(false));
        assert_eq!(wheel_step(-1., None), None);
        assert_eq!(wheel_step(-10., ms(20)), None);
        assert_eq!(wheel_step(-10., ms(140)), Some(true));
        assert_eq!(wheel_step(-120., ms(1)), Some(true));
    }
}
