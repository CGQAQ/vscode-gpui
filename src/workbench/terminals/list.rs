//! The list of terminals beside them, and the active terminal in the header
//! of the panel while there is no list or no room for names in it.
use super::{chosen::Chosen, *};
use crate::{
    theme::{self, Palette},
    workbench::{
        type_ahead::TypeAhead,
        view::{
            self,
            roles::{Spoken, words},
        },
    },
};
use gpui::{
    ClickEvent, FocusHandle, KeyDownEvent, Role, ScrollStrategy, SharedString, Stateful, TextRun,
    UniformListScrollHandle, uniform_list,
};
use gpui_kit::component::ActiveTheme;
use std::ops::Range;

#[cfg(feature = "smoke")]
#[path = "../smoke/terminal_tabs.rs"]
pub(in crate::workbench) mod probe;

pub(super) const ROW: f32 = 22.;
/// Icons alone.
const NARROW: f32 = 46.;
/// Up to here a drag ends with icons alone.
const MIDDLE: f32 = 63.;
/// Room for names.
const WIDE: f32 = 80.;
/// Room for buttons.
const BUTTONS: f32 = 105.;
const MOST: f32 = 500.;
/// What the terminals keep for themselves.
const REST: f32 = 120.;

/// The width of the list in a panel below or above the editors, and in one at
/// their side.
pub(in crate::workbench) type Widths = [f32; 2];
const USUAL: Widths = [120., NARROW];

/// A command for one terminal, from its row or its menu.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct ListAction(pub Id, pub &'static str);

/// A setting for the list, after `terminal.integrated.tabs`.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct ListSetting(pub(super) &'static str, pub(super) Value);

pub(super) struct List {
    pub focus: FocusHandle,
    scroll: UniformListScrollHandle,
    typed: TypeAhead,
    /// The row that keys mean. The terminal beside it can be another one.
    pub at: Option<Id>,
    pub chosen: Chosen,
    widths: Widths,
    /// The width of the terminals and the list together.
    space: f32,
}

impl List {
    pub fn new(cx: &gpui::App) -> Self {
        Self {
            focus: cx.focus_handle().tab_stop(true),
            scroll: UniformListScrollHandle::new(),
            typed: Default::default(),
            at: None,
            chosen: Default::default(),
            widths: USUAL,
            space: 0.,
        }
    }
}

/// The row of a terminal goes away, so go to the one that takes its place.
pub(super) fn leave(at: &mut Option<Id>, id: Id, all: &[Id]) {
    if *at == Some(id) {
        let ix = all.iter().position(|other| *other == id);
        let before = |ix: usize| all.get(ix.checked_sub(1)?);
        let next = ix.and_then(|ix| all.get(ix + 1).or_else(|| before(ix)));
        *at = next.copied();
    }
}

/// The width after someone dragged the border to here.
fn snap(width: f32) -> f32 {
    match width {
        width if width < MIDDLE => NARROW,
        width => width.clamp(WIDE, MOST),
    }
}

/// The width in a panel that can be too narrow for the usual one.
fn fit(width: f32, space: f32) -> f32 {
    match space - REST {
        _ if space <= 0. => width,
        rest if width <= rest => width,
        rest if rest < WIDE => NARROW,
        rest => rest,
    }
}

/// The terminals from top to bottom, with a line in front of those that are
/// beside each other.
fn rows(layout: &Layout) -> Vec<(Id, &'static str)> {
    let groups = layout.groups.iter();
    let rows = groups.flat_map(|group| {
        let last = group.len() - 1;
        group.iter().enumerate().map(move |(ix, slot)| {
            let line = match ix {
                _ if last == 0 => "",
                0 => "┌",
                ix if ix == last => "└",
                _ => "├",
            };
            (slot.id, line)
        })
    });
    rows.collect()
}

fn button(name: &'static str, tip: &'static str, id: Id, colors: Palette) -> Stateful<Div> {
    let id = match id {
        Id::Shell(id) | Id::Debug(id) | Id::Extension(id) => id,
    };
    div()
        .id((name, id))
        .size(px(20.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(3.))
        .named(Role::Button, tip)
        .hover(|s| s.hovered(colors))
        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
        .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
}

impl Terminals {
    pub(in crate::workbench) fn has_list_keys(&self, w: &Window) -> bool {
        self.list.focus.is_focused(w)
    }

    /// The list, how many rows it has, and the one that a key is about.
    pub(in crate::workbench) fn focused_row(
        &self,
        w: &Window,
    ) -> Option<(UniformListScrollHandle, usize, Option<usize>)> {
        if !self.list.focus.is_focused(w) {
            return None;
        }
        let ids: Vec<_> = self.layout.ids().collect();
        let at = self.list.at.or(self.layout.selected);
        let at = at.and_then(|id| ids.iter().position(|other| *other == id));
        Some((self.list.scroll.clone(), ids.len(), at))
    }
}

impl Workbench {
    pub(super) fn tab_setting(&self, name: &str) -> &Value {
        self.terminal_setting(&format!("tabs.{name}"))
    }

    fn has_terminal_tabs(&self) -> bool {
        self.tab_setting("enabled") != false
    }

    pub(super) fn lists_terminals(&self) -> bool {
        let layout = &self.terminals.layout;
        self.has_terminal_tabs()
            && match self.tab_setting("hideCondition").as_str() {
                Some("never") => layout.selected.is_some(),
                Some("singleGroup") => layout.groups.len() > 1,
                _ => layout.ids().nth(1).is_some(),
            }
    }

    fn list_place(&self) -> usize {
        usize::from(self.panel_position().vertical())
    }

    fn list_width(&self) -> f32 {
        let list = &self.terminals.list;
        fit(list.widths[self.list_place()], list.space)
    }

    /// The list shows icons alone.
    pub(super) fn narrow_terminal_list(&self) -> bool {
        self.list_width() < WIDE
    }

    /// Whether the header of the panel has something about the active
    /// terminal, which depends on what the list shows.
    fn header_has(&self, setting: &str) -> bool {
        let one = self.terminals.layout.groups.len() == 1;
        match self.tab_setting(setting).as_str() {
            Some("always") => true,
            Some("singleTerminal") => one,
            Some("never") => false,
            _ => one || self.narrow_terminal_list(),
        }
    }

    /// The buttons to split and kill the active terminal.
    pub(in crate::workbench) fn header_has_terminal_actions(&self) -> bool {
        !self.has_terminal_tabs()
            || self.tab_setting("hideCondition") != "never" && self.header_has("showActions")
    }

    pub(in crate::workbench) fn terminal_list_widths(&self) -> Option<Widths> {
        let widths = self.terminals.list.widths;
        (widths != USUAL).then_some(widths)
    }

    pub(in crate::workbench) fn restore_terminal_list(&mut self, widths: Option<Widths>) {
        self.terminals.list.widths = widths.map_or(USUAL, |widths| widths.map(snap));
    }

    pub(in crate::workbench) fn drag_terminal_list(&mut self, start: f32, moved: f32) {
        let left = self.tab_setting("location") == "left";
        let width = snap(start + if left { moved } else { -moved });
        let place = self.list_place();
        self.terminals.list.widths[place] = width;
    }

    /// Room for the longest name, or for icons alone if there is that room.
    fn fit_terminal_list(&mut self, w: &Window, cx: &mut Context<Self>) {
        let font = gpui::font(cx.theme().font_family.clone());
        let widest = rows(&self.terminals.layout).into_iter().map(|(id, line)| {
            let pane = &self.terminals.panes[&id];
            let text = pane.face.label.whole("");
            let run = TextRun {
                len: text.len(),
                font: font.clone(),
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let system = w.text_system();
            let text = system.shape_line(text.into(), px(12.), &[run], None);
            let extra = 48. + if line.is_empty() { 0. } else { 14. };
            let sign = if pane.has_sign() { 20. } else { 0. };
            f32::from(text.width) + extra + sign
        });
        let ideal = widest.fold(WIDE, f32::max).ceil().min(MOST);
        let place = self.list_place();
        let width = &mut self.terminals.list.widths[place];
        *width = if *width == ideal { NARROW } else { ideal };
        cx.notify();
    }

    /// Run a command for one terminal, which need not be the active one.
    pub(in crate::workbench) fn terminal_tab_action(
        &mut self,
        action: &ListAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ListAction(id, name) = *action;
        let anywhere = ["rename", "changeIcon", "changeColor", "sizeToContentWidth"];
        let known = match anywhere.contains(&name) {
            true => self.terminals.panes.contains_key(&id),
            false => self.terminals.layout.contains(id),
        };
        if !known {
            return;
        }
        let ids = self.terminals_with(id);
        if ids.len() > 1
            && matches!(
                name,
                "split" | "editor" | "window" | "unsplit" | "sizeToContentWidth"
            )
        {
            self.terminals.list.chosen.only(id);
            for id in ids {
                self.terminal_tab_action(&ListAction(id, name), w, cx);
            }
            return;
        }
        match name {
            "group" => {
                self.terminals.layout.show(id);
                self.show_bottom(Bottom::Terminal, w, cx);
            }
            "open" | "unsplit" => {
                self.terminals.layout.selected = Some(id);
                if name == "unsplit" {
                    self.terminals.layout.unsplit();
                }
                self.show_bottom(Bottom::Terminal, w, cx);
            }
            "split" => self.split_shell(id, Destination::Panel(Some(id)), w, cx),
            "editor" => {
                self.terminals.layout.selected = Some(id);
                self.terminal_to_editor(w, cx);
            }
            "window" => self.terminal_to_new_window(id, false, w, cx),
            "kill" => self.kill_terminals(ids, w, cx),
            "join" => self.gather_terminals(&ids, w, cx),
            "rerunTask" => self.rerun_task(self.task_of(id), cx),
            "sizeToContentWidth" => {
                let term = self.terminals.panes[&id].terminal.clone();
                term.update(cx, |term, cx| term.toggle_content_width(cx));
            }
            "relaunch" => {
                if let Some(pane) = self.terminals.panes.get(&id) {
                    let term = pane.terminal.clone();
                    term.update(cx, |term, cx| term.relaunch(cx));
                }
            }
            "rename" if self.names_in_rows(id) => self.name_in_row(id, ids, w, cx),
            name => {
                self.ask_about_terminal(id, name, w, cx);
                if let Some(Picker::Terminal(menu)) = &mut self.picker {
                    menu.others = ids;
                }
            }
        }
    }

    /// The menu of a terminal in the list or in the header.
    pub(super) fn terminal_tab_menu(&self, id: Id, cx: &gpui::App) -> NativeMenu {
        let run = |name| Box::new(ListAction(id, name));
        let alone = self.terminals.layout.alone().any(|other| other == id);
        let fixed = self
            .terminals
            .panes
            .get(&id)
            .is_none_or(|pane| pane.panel_only);
        let pane = self.terminals.panes.get(&id);
        let stale = pane.is_some_and(|pane| pane.added.stale.is_some());
        let several = self.terminals_with(id).len() > 1;
        let menu = NativeMenu::new()
            .menu("Split Terminal", run("split"))
            .menu_with_disabled("Move Terminal into Editor Area", fixed, run("editor"))
            .menu_with_disabled("Move Terminal into New Window", fixed, run("window"))
            .separator()
            .menu("Change Color...", run("changeColor"))
            .menu("Change Icon...", run("changeIcon"))
            .menu_with_disabled("Rename...", several, run("rename"))
            .menu_with_check(
                "Toggle Size to Content Width",
                self.fits_content(id, cx),
                run("sizeToContentWidth"),
            )
            .separator();
        let menu = match (several, alone) {
            (true, _) => menu.menu("Join Terminals", run("join")).separator(),
            (_, false) => menu.menu("Unsplit Terminal", run("unsplit")).separator(),
            _ => menu,
        };
        let menu = match stale {
            true => menu.menu("Relaunch Terminal", run("relaunch")),
            false => menu,
        };
        menu.menu("Kill Terminal", run("kill"))
    }

    /// The menu of the space below the rows.
    fn terminal_list_menu(&self) -> NativeMenu {
        let set = |key, value: Value| Box::new(ListSetting(key, value));
        let menu = NativeMenu::new()
            .menu("New Terminal", Box::new(Cmd("terminalNew")))
            .menu(
                "New Terminal With Profile...",
                Box::new(Cmd("terminalProfile")),
            )
            .separator();
        let menu = match self.tab_setting("location") == "left" {
            true => menu.menu("Move Tabs Right", set("location", json!("right"))),
            false => menu.menu("Move Tabs Left", set("location", json!("left"))),
        };
        menu.menu("Hide Tabs", set("enabled", json!(false)))
    }

    pub(in crate::workbench) fn set_terminal_list(
        &mut self,
        ListSetting(key, value): &ListSetting,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = format!("terminal.integrated.tabs.{key}");
        if let Err(error) = self.write_preference(false, &key, value.clone(), cx) {
            self.message("warn", format!("Could not save the choice. {error:#}"), cx);
        }
    }

    /// Show another terminal while the list keeps the keyboard.
    fn choose_terminal(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) {
        self.terminals.list.at = Some(id);
        self.terminals.list.chosen.only(id);
        self.terminals.layout.selected = Some(id);
        self.terminals.panel_focused = true;
        self.sync_terminal_selection();
        w.focus(&self.terminals.list.focus, cx);
        cx.notify();
    }

    pub(super) fn focus_terminal_list(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.terminals.layout.selected else {
            return;
        };
        self.show_bottom(Bottom::Terminal, w, cx);
        if self.lists_terminals() {
            self.choose_terminal(id, w, cx);
        }
    }

    pub(in crate::workbench) fn terminal_list_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.naming_key(event, w, cx) {
            return true;
        }
        if self.picker.is_some() || !self.terminals.list.focus.is_focused(w) {
            return false;
        }
        if self.choose_terminals_by_key(event, cx) {
            return true;
        }
        const PAGE: usize = 9;
        let ids: Vec<Id> = self.terminals.layout.ids().collect();
        let list = &mut self.terminals.list;
        let at = list.at.or(self.terminals.layout.selected);
        let current = at.and_then(|id| ids.iter().position(|other| *other == id));
        let row = current.unwrap_or(0);
        let mac = cfg!(target_os = "macos");
        let mods = event.keystroke.modifiers;
        let only_command = mods.platform && !mods.shift && !mods.alt && !mods.control;
        let action = match event.keystroke.key.as_str() {
            "down" if mac && only_command => "open",
            _ if mods.modified() => return false,
            "enter" if mac => "rename",
            "enter" => "open",
            "space" if !list.typed.started() => {
                if let Some(id) = ids.get(row) {
                    self.choose_terminal(*id, w, cx);
                }
                return true;
            }
            _ => "",
        };
        if !action.is_empty() {
            if let Some(id) = ids.get(row) {
                self.terminal_tab_action(&ListAction(*id, action), w, cx);
            }
            return true;
        }
        let last = ids.len().saturating_sub(1);
        let next = match event.keystroke.key.as_str() {
            "home" => 0,
            "end" => last,
            "up" => row.saturating_sub(1),
            "down" => (row + 1).min(last),
            "pageup" => row.saturating_sub(PAGE),
            "pagedown" => (row + PAGE).min(last),
            _ => {
                let title = |id: &Id| self.terminals.panes[id].face.label.title.clone();
                let names: Vec<_> = ids.iter().map(title).collect();
                let freely = self.types_freely();
                let typed = &mut self.terminals.list.typed;
                match typed.go(event, &names, current, freely) {
                    Some(Some(row)) => row,
                    Some(None) => return true,
                    None => return false,
                }
            }
        };
        self.terminals.list.at = ids.get(next).copied();
        if let Some(id) = ids.get(next) {
            self.terminals.list.chosen.only(*id);
        }
        let scroll = &self.terminals.list.scroll;
        scroll.scroll_to_item(next, ScrollStrategy::Nearest);
        cx.notify();
        true
    }

    /// All that the panel shows of its terminals.
    pub(in crate::workbench) fn terminal_view(&self, cx: &mut Context<Self>) -> Div {
        let panes = self.terminal_panes(cx);
        if !self.lists_terminals() {
            let hover = self
                .terminals
                .hover
                .and_then(|id| self.terminal_hover(id, cx));
            return panes.children(hover);
        }
        let list = self.terminal_list(cx);
        let panes = panes.flex_1().min_w_0();
        let view = div()
            .flex()
            .size_full()
            .on_children_prepainted(cx.processor(
                |app, bounds: Vec<gpui::Bounds<gpui::Pixels>>, _, cx| {
                    let space = bounds.iter().map(|part| f32::from(part.size.width)).sum();
                    let before = app.list_width();
                    app.terminals.list.space = space;
                    if app.list_width() != before {
                        cx.notify();
                    }
                },
            ));
        if self.tab_setting("location") == "left" {
            view.child(list).child(panes)
        } else {
            view.child(panes).child(list)
        }
    }

    fn terminal_list(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let list = &self.terminals.list;
        let left = self.tab_setting("location") == "left";
        let width = self.list_width();
        let count = self.terminals.layout.ids().count();
        let border = self
            .sash("terminal-list-edge", true, cx)
            .absolute()
            .top_0()
            .bottom_0()
            .map(|s| if left { s.right_0() } else { s.left_0() })
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        app.resizing = None;
                        return app.fit_terminal_list(w, cx);
                    }
                    app.resizing = Some(Resize::TerminalList {
                        start: width,
                        origin: f32::from(event.position.x),
                    });
                }),
            );
        div()
            .id("terminal-list")
            .rows("Terminals", count)
            // The keys of the rows mean nothing while a name is typed.
            .key_context(match self.terminals.naming {
                Some(_) => "TerminalName",
                None => "TerminalTabs",
            })
            .track_focus(&list.focus)
            .relative()
            .flex_shrink_0()
            .w(px(width))
            .h_full()
            .border_color(rgb(colors.border))
            .map(|s| if left { s.border_r_1() } else { s.border_l_1() })
            .text_size(px(12.))
            .on_click(cx.listener(|app, event: &ClickEvent, w, cx| {
                if event.click_count() == 2 {
                    app.new_panel_shell(w, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|app, event: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    let menu = app.terminal_list_menu();
                    app.open_menu_at("terminal-list", menu, event.position, w, cx);
                }),
            )
            .child(
                uniform_list(
                    "terminal-rows",
                    count,
                    cx.processor(move |app, range: Range<usize>, w: &mut Window, cx| {
                        let focused = app.list_has_keys(&app.terminals.list.focus, w);
                        let rows = rows(&app.terminals.layout);
                        let first = range.start;
                        let rows = rows.get(range).unwrap_or_default().iter();
                        rows.enumerate()
                            .map(|(ix, (id, line))| {
                                app.naming_row(*id, line, cx)
                                    .unwrap_or_else(|| app.terminal_row(*id, line, focused, cx))
                                    .aria_position_in_set(first + ix)
                            })
                            .collect()
                    }),
                )
                .size_full()
                .track_scroll(&list.scroll)
                .with_decoration(self.bars(&list.scroll)),
            )
            .children(self.terminal_end_target(ROW * count as f32, cx))
            .child(border)
    }

    /// "PowerShell, src, bell"
    pub(super) fn terminal_words(&self, id: Id, line: &str) -> String {
        let pane = &self.terminals.panes[&id];
        let label = &pane.face.label;
        let title = match &*label.title {
            // Its program is not known yet.
            name if name.trim().is_empty() => crate::workbench::locale::say("Terminal"),
            name => name,
        };
        words([
            title,
            &*label.detail,
            if line.is_empty() { "" } else { "split" },
            if pane.bell.is_some() { "bell" } else { "" },
            pane.state_words(),
        ])
    }

    fn terminal_row(
        &self,
        id: Id,
        line: &'static str,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let pane = &self.terminals.panes[&id];
        let label = &pane.face.label;
        let width = self.list_width();
        let narrow = width < WIDE;
        let active = self.terminals.layout.selected == Some(id);
        let here = focused && self.terminals.list.at == Some(id);
        let marked = active || self.terminals.list.chosen.contains(id);
        let edge = theme::named_color(cx, "terminal.tab.activeBorder", colors.panel);
        let tip = pane.tip(label.whole(" - "), cx);
        let sign = self.terminal_sign(pane, colors, cx);
        let bar = self.row_buttons("terminal", here.then_some(&self.terminals.list.focus), &id);
        let row = div()
            .id(("terminal-row", pane.terminal.entity_id().as_u64()))
            .named(Role::TreeItem, self.terminal_words(id, line))
            .aria_selected(active)
            .follows(here, self)
            .group("terminal-row")
            .relative()
            .h(px(ROW))
            .w_full()
            .flex()
            .items_center()
            .gap(px(5.))
            .overflow_hidden()
            .cursor_pointer()
            .border_1()
            .border_color(gpui::transparent_black())
            .when(here, |s| s.border_color(rgb(colors.accent)))
            .when(marked, |s| s.chosen(colors))
            .when(!marked, |s| s.hover(|s| s.hovered(colors)))
            .map(|s| match narrow {
                true => s.justify_center(),
                false => s.pl(px(9.)).pr(px(view::list_bars::ROOM)),
            })
            .when(active, |s| {
                let edge = edge.unwrap_or(colors.accent);
                s.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(1.))
                        .bg(rgb(edge)),
                )
            })
            .when(!line.is_empty(), |s| {
                s.child(
                    div()
                        .flex_shrink_0()
                        .text_color(rgb(colors.dim))
                        .child(line),
                )
            })
            .map(|s| {
                match narrow
                    .then(|| self.terminal_sign(pane, colors, cx))
                    .flatten()
                {
                    Some(sign) => s.child(sign),
                    None => s.child(self.terminal_icon(id, 15., colors.text, cx)),
                }
            });
        let row = row.when(!narrow, |s| {
            s.child(div().truncate().child(label.title.clone()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(11.))
                        .text_color(rgb(colors.dim))
                        .child(label.detail.clone()),
                )
                .children(sign)
        });
        let row = row.children(self.terminal_hover(id, cx));
        let row =
            row.when(width > BUTTONS, |s| {
                let act = |button: Stateful<Div>, name: &'static str, cx: &mut Context<Self>| {
                    let button = button.on_click(cx.listener(move |app, _, w, cx| {
                        cx.stop_propagation();
                        app.terminals.list.chosen.only(id);
                        app.terminal_tab_action(&ListAction(id, name), w, cx);
                    }));
                    self.in_row(name, button, cx)
                };
                let split = self.product_icons.get("split-horizontal", icons::SPLIT);
                let trash = self.product_icons.get("trash", icons::TRASH);
                let again = self.product_icons.get("refresh", icons::REFRESH);
                s.child(
                    div()
                        .absolute()
                        .right_0()
                        .h_full()
                        .pr(px(view::list_bars::ROOM))
                        .flex()
                        .items_center()
                        .bg(rgb(if marked {
                            colors.selected
                        } else {
                            colors.hover
                        }))
                        .when(!here, |s| {
                            s.invisible().group_hover("terminal-row", |s| s.visible())
                        })
                        .child(act(
                            button("terminal-row-split", "Split Terminal", id, colors)
                                .child(view::icon(split, 14., colors.text)),
                            "split",
                            cx,
                        ))
                        .children(self.task_of(id).map(|_| {
                            act(
                                button("terminal-row-again", "Rerun Task", id, colors)
                                    .child(view::icon(again, 14., colors.text)),
                                "rerunTask",
                                cx,
                            )
                        }))
                        .child(act(
                            button("terminal-row-kill", "Kill Terminal", id, colors)
                                .child(view::icon(trash, 14., colors.text)),
                            "kill",
                            cx,
                        )),
                )
            });
        let row = self.drag_terminals(row, id, label.title.clone().into(), cx);
        let row = self.terminal_row_target(row, id, cx);
        bar.close(row, cx)
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
            .on_click(cx.listener(move |app, event: &ClickEvent, w, cx| {
                cx.stop_propagation();
                let single = app.tab_setting("focusMode") == "singleClick";
                let name = match event {
                    event if app.choose_more_terminals(id, event, cx) => {
                        return w.focus(&app.terminals.list.focus, cx);
                    }
                    event if event.modifiers().alt => "split",
                    _ if single || event.click_count() == 2 => "open",
                    _ => return app.choose_terminal(id, w, cx),
                };
                app.terminal_tab_action(&ListAction(id, name), w, cx);
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.terminals.list.chosen.only(id);
                    app.terminal_tab_action(&ListAction(id, "kill"), w, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.terminals.list.at = Some(id);
                    if !app.terminals.list.chosen.contains(id) {
                        app.terminals.list.chosen.only(id);
                    }
                    w.focus(&app.terminals.list.focus, cx);
                    cx.notify();
                    app.show_terminal_menu(id, true, event.position, w, cx);
                }),
            )
    }

    /// What the header of the panel shows about terminals.
    pub(in crate::workbench) fn terminal_tabs(&self, cx: &mut Context<Self>) -> Div {
        if !self.has_terminal_tabs() {
            return self.terminal_switch(cx);
        }
        let area = div().flex().min_w_0();
        match self.terminals.layout.selected {
            Some(id) if self.header_has("showActiveTerminal") => {
                area.child(self.active_terminal_tab(id, cx))
            }
            _ => area,
        }
    }

    fn active_terminal_tab(&self, id: Id, cx: &mut Context<Self>) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let pane = &self.terminals.panes[&id];
        let separator = self
            .tab_setting("separator")
            .as_str()
            .unwrap_or(label::SEPARATOR);
        let label: SharedString = pane.face.label.whole(separator).into();
        let tip = pane.tip(label.to_string(), cx);
        let tab = div()
            .id("terminal-active")
            .named(Role::Button, self.terminal_words(id, ""))
            .flex()
            .items_center()
            .gap(px(5.))
            .min_w_0()
            .max_w(px(260.))
            .px(px(5.))
            .py(px(3.))
            .rounded(px(3.))
            .cursor_pointer()
            .text_size(px(12.))
            .hover(|s| s.hovered(colors))
            .child(self.terminal_icon(id, 15., colors.text, cx))
            .child(div().truncate().child(label))
            .children(self.terminal_sign(pane, colors, cx));
        let tab = self
            .drag_terminals(tab, id, pane.face.label.title.clone().into(), cx)
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .tooltip_show_delay(crate::workbench::view::tip_delay::delay())
            .on_click(cx.listener(move |app, event: &ClickEvent, w, cx| {
                if event.modifiers().alt {
                    return app.terminal_tab_action(&ListAction(id, "split"), w, cx);
                }
                let menu = app.terminal_tab_menu(id, cx);
                app.open_menu("terminal-active", menu, w, cx);
            }))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |app, _, w, cx| {
                    app.terminal_tab_action(&ListAction(id, "kill"), w, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |app, event: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    app.show_terminal_menu(id, true, event.position, w, cx);
                }),
            );
        self.in_header(tab, cx)
    }
}

#[cfg(feature = "smoke")]
impl Workbench {
    pub(in crate::workbench) fn terminal_ids(&self) -> Vec<Id> {
        self.terminals.layout.ids().collect()
    }

    pub(in crate::workbench) fn terminal_list_area(&self) -> gpui::Bounds<gpui::Pixels> {
        self.terminals.list.scroll.0.borrow().base_handle.bounds()
    }

    pub(in crate::workbench) fn terminal_colors(&self) -> Vec<Option<String>> {
        let ids = self.terminals.layout.ids();
        ids.map(|id| self.terminals.panes[&id].face.color.clone())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_has_room_for_names_or_shows_icons_alone() {
        for (dragged, width) in [
            (-20., 46.),
            (62.9, 46.),
            (63., 80.),
            (79., 80.),
            (300.4, 300.4),
            (900., 500.),
        ] {
            assert_eq!(snap(dragged), width);
        }
        for (width, space, fits) in [
            (120., 0., 120.),
            (120., 900., 120.),
            (120., 230., 110.),
            (120., 190., 46.),
            (46., 100., 46.),
            (500., 400., 280.),
        ] {
            assert_eq!(fit(width, space), fits, "{width} in {space}");
        }
    }

    #[test]
    fn terminals_beside_each_other_have_a_line_in_front() {
        let mut layout = Layout::default();
        let [a, b, c, d] = [1, 2, 3, 4].map(Id::Shell);
        layout.open(a, None);
        layout.open(b, None);
        layout.open(d, Some(b));
        layout.open(c, Some(b));
        assert_eq!(rows(&layout), [(a, ""), (b, "┌"), (c, "├"), (d, "└")]);
    }

    #[test]
    fn the_next_row_takes_the_place_of_one_that_goes() {
        let ids = [1, 2, 3].map(Id::Shell);
        let after = |at: usize, gone: usize, count: usize| {
            let mut at = Some(ids[at]);
            leave(&mut at, ids[gone], &ids[..count]);
            at
        };
        assert_eq!(after(0, 0, 3), Some(ids[1]));
        assert_eq!(after(2, 2, 3), Some(ids[1]));
        assert_eq!(after(2, 0, 3), Some(ids[2]));
        assert_eq!(after(0, 0, 1), None);
    }
}
