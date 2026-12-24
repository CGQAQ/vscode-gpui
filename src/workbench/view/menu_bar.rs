//! The menu bar, the menu button and the window buttons on systems that do
//! not draw them. The keys are the ones VS Code uses: Alt shows and selects
//! the bar, Alt with a letter opens a menu and arrows move through it.
use super::*;
use crate::workbench::{frame::bar::Controls, menus::Added, settings::Settings};
use gpui::{
    App, ElementId, FocusHandle, KeyDownEvent, Modifiers, OwnedMenu, OwnedMenuItem, ScrollHandle,
    deferred,
};
use gpui_kit::component::scroll::ScrollableElement as _;
use std::{cell::RefCell, rc::Rc};

pub(in crate::workbench) const VISIBILITY: &str = "window.menuBarVisibility";
const ROW: f32 = 24.;
const LINE: f32 = 9.;
const PAD: f32 = 4.;
const WIDTH: f32 = 230.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::workbench) enum Mode {
    /// Shown, but not in full screen.
    #[default]
    Classic,
    Visible,
    /// Shown only while Alt has selected it.
    Toggle,
    Hidden,
    /// A button in the activity bar.
    Compact,
}

impl Mode {
    pub(in crate::workbench) fn read(settings: &Settings) -> Self {
        match settings.get(VISIBILITY, "").as_str() {
            Some("visible") => Self::Visible,
            Some("toggle") => Self::Toggle,
            Some("hidden") => Self::Hidden,
            Some("compact") => Self::Compact,
            _ => Self::Classic,
        }
    }
}

/// Which menu and which item in each open level is selected.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Trail {
    pub menu: usize,
    pub levels: Vec<Option<usize>>,
}

pub(super) fn selectable(item: &OwnedMenuItem) -> bool {
    match item {
        OwnedMenuItem::Action { disabled, .. } => !disabled,
        OwnedMenuItem::Submenu(menu) => !menu.disabled && !menu.items.is_empty(),
        _ => false,
    }
}

pub(super) fn label(item: &OwnedMenuItem) -> &str {
    match item {
        OwnedMenuItem::Action { name, .. } => name,
        OwnedMenuItem::Submenu(menu) => &menu.name,
        _ => "",
    }
}

/// The letter that opens a menu: the first one, or the one in brackets.
fn letter_at(label: &str) -> usize {
    let mut last = label.char_indices().rev();
    match (last.next(), last.next(), last.next()) {
        (Some((_, ')')), Some((at, _)), Some((_, '('))) => at,
        _ => 0,
    }
}

fn row_words(item: &OwnedMenuItem, enabled: bool, checked: bool) -> String {
    roles::words([
        label(item),
        if checked { "checked" } else { "" },
        if enabled { "" } else { "unavailable" },
    ])
}

fn starts(label: &str, letter: char) -> bool {
    label[letter_at(label)..]
        .chars()
        .next()
        .is_some_and(|first| first.to_lowercase().eq(letter.to_lowercase()))
}

/// The next item that can run, going around at the ends.
fn step(
    items: &[OwnedMenuItem],
    at: Option<usize>,
    back: bool,
    wanted: impl Fn(&OwnedMenuItem) -> bool,
) -> Option<usize> {
    let count = items.len();
    let from = at.unwrap_or(if back { 0 } else { count.wrapping_sub(1) });
    (1..=count)
        .map(|n| {
            if back {
                (from + count - n) % count
            } else {
                (from.wrapping_add(n)) % count
            }
        })
        .find(|&ix| selectable(&items[ix]) && wanted(&items[ix]))
}

impl Trail {
    fn items<'a>(&self, menus: &'a [OwnedMenu], level: usize) -> &'a [OwnedMenuItem] {
        let Some(menu) = menus.get(self.menu) else {
            return &[];
        };
        let mut items = &menu.items[..];
        for at in &self.levels[..level.min(self.levels.len())] {
            match at.and_then(|at| items.get(at)) {
                Some(OwnedMenuItem::Submenu(menu)) => items = &menu.items,
                _ => return &[],
            }
        }
        items
    }

    fn deepest<'a>(&self, menus: &'a [OwnedMenu]) -> &'a [OwnedMenuItem] {
        self.items(menus, self.levels.len().saturating_sub(1))
    }

    pub fn selected<'a>(&self, menus: &'a [OwnedMenu]) -> Option<&'a OwnedMenuItem> {
        self.deepest(menus).get((*self.levels.last()?)?)
    }

    /// Open the menu, or the submenu that is selected in it.
    pub fn enter(&mut self, menus: &[OwnedMenu]) {
        self.levels.push(None);
        let first = step(self.deepest(menus), None, false, |_| true);
        *self.levels.last_mut().expect("open level") = first;
    }

    /// The level and the row that the keys have reached. There is none while
    /// only a title is selected.
    pub fn row(&self) -> Option<(usize, usize)> {
        let mut rows = self.levels.iter().enumerate().rev();
        rows.find_map(|(level, row)| Some((level, (*row)?)))
    }

    /// Move inside of the open menu.
    pub fn walk(&mut self, menus: &[OwnedMenu], key: &str) {
        let back = matches!(key, "up" | "end");
        let items = self.deepest(menus);
        let Some(level) = self.levels.last_mut() else {
            return;
        };
        let from = level.filter(|_| !matches!(key, "home" | "end"));
        *level = step(items, from, back, |_| true);
    }

    /// Bring what the keys have selected into view, with the edge of the menu
    /// beside its first and last item.
    pub fn reveal(&self, menus: &[OwnedMenu], scroll: impl Fn(usize) -> Option<ScrollHandle>) {
        for (level, at) in self.levels.iter().enumerate() {
            let (Some(at), Some(scroll)) = (at, scroll(level)) else {
                continue;
            };
            if *at == 0 {
                scroll.set_offset(Default::default());
            } else if at + 1 == self.items(menus, level).len() {
                scroll.scroll_to_bottom();
            } else {
                scroll.scroll_to_item(*at);
            }
        }
    }

    /// Go to the next item with this letter. If it is the only one, a submenu
    /// opens, and this returns whether another item has to run.
    pub fn jump(&mut self, menus: &[OwnedMenu], letter: char) -> bool {
        let items = self.deepest(menus);
        let named = |item: &OwnedMenuItem| starts(label(item), letter);
        let Some(level) = self.levels.last_mut() else {
            return false;
        };
        let Some(next) = step(items, *level, false, named) else {
            return false;
        };
        *level = Some(next);
        let mut all = items.iter().filter(|item| selectable(item) && named(item));
        if all.nth(1).is_some() {
            return false;
        }
        let nested = matches!(items[next], OwnedMenuItem::Submenu(_));
        if nested {
            self.enter(menus);
        }
        !nested
    }

    /// The pointer is over a row, so its submenu opens.
    pub fn point(&mut self, menus: &[OwnedMenu], level: usize, ix: usize) -> bool {
        if self.levels.get(level) == Some(&Some(ix)) && self.levels.len() > level + 1 {
            return false;
        }
        self.levels.truncate(level);
        self.levels.push(Some(ix));
        if matches!(self.selected(menus), Some(OwnedMenuItem::Submenu(_))) {
            self.levels.push(None);
        }
        true
    }

    fn sideways(&mut self, menus: &[OwnedMenu], back: bool) {
        let count = menus.len().max(1);
        self.menu = (self.menu + if back { count - 1 } else { 1 }) % count;
        if !self.levels.is_empty() {
            self.levels.clear();
            self.enter(menus);
        }
    }
}

#[derive(Default)]
enum Alt {
    #[default]
    Up,
    /// Nothing else has happened since Alt went down, at this time.
    Alone(Option<i32>),
    /// Alt took part in a shortcut, or has just left the bar.
    Used,
}

/// When Windows got the key that is handled now, in milliseconds.
fn key_time() -> Option<i32> {
    #[cfg(windows)]
    // SAFETY: This only reads a number of this thread.
    return Some(unsafe { ::windows::Win32::UI::WindowsAndMessaging::GetMessageTime() });
    #[cfg(not(windows))]
    None
}

/// To bring a window to the front, GPUI lets Windows press and release Alt at
/// once. That key is not for the menus. The clock of Windows goes in steps of
/// 16 milliseconds.
fn is_from_person(down: Option<i32>, up: Option<i32>) -> bool {
    let times = down.zip(up);
    times.is_none_or(|(down, up)| up.wrapping_sub(down) > 16)
}

pub(in crate::workbench) struct MenuBar {
    menus: Rc<[OwnedMenu]>,
    /// What extensions have in some of them.
    added: Added,
    /// The menus with the last ones moved into one more menu.
    shown: Rc<[OwnedMenu]>,
    /// How many menus have a place of their own.
    fit: usize,
    pub(in crate::workbench) mode: Mode,
    /// The title bar is hidden, so the activity bar has one button for them.
    pub(in crate::workbench) aside: bool,
    trail: Option<Trail>,
    alt: Alt,
    /// The user reached the bar by key, so show the letters.
    letters: bool,
    focus: FocusHandle,
    back: Option<FocusHandle>,
    /// How far each open menu has scrolled.
    scrolls: RefCell<BTreeMap<Vec<usize>, ScrollHandle>>,
}

fn drawn_menus(added: &Added) -> Rc<[OwnedMenu]> {
    // macOS shows the same menus at the top of the screen.
    if cfg!(target_os = "macos") {
        return Rc::default();
    }
    let menus = main_menu::menus(false, added).into_iter();
    menus.map(gpui::Menu::owned).collect()
}

impl MenuBar {
    pub(in crate::workbench) fn new(cx: &mut Context<Workbench>) -> Self {
        let added = Added::default();
        let menus = drawn_menus(&added);
        Self {
            fit: menus.len(),
            shown: menus.clone(),
            menus,
            added,
            mode: Default::default(),
            aside: false,
            trail: None,
            alt: Default::default(),
            letters: false,
            focus: cx.focus_handle(),
            back: None,
            scrolls: Default::default(),
        }
    }

    /// Make the menus again, with other texts or other items.
    fn reload(&mut self) {
        self.menus = drawn_menus(&self.added);
        self.shown = self.menus.clone();
        self.fit = self.menus.len();
        self.trail = None;
    }

    /// Extensions have something else in them now. Open menus stay as they are.
    pub(in crate::workbench) fn add(&mut self, added: Added) {
        if self.added != added && self.trail.is_none() {
            self.added = added;
            self.reload();
        }
    }

    /// Give the first menus a place and put the rest into the last one.
    fn arrange(&mut self, fit: usize) {
        let fit = fit.min(self.menus.len());
        if self.fit == fit {
            return;
        }
        self.fit = fit;
        self.trail = None;
        self.shown = if fit == self.menus.len() {
            self.menus.clone()
        } else {
            let rest = OwnedMenu {
                name: "".into(),
                items: self.menus[fit..]
                    .iter()
                    .cloned()
                    .map(OwnedMenuItem::Submenu)
                    .collect(),
                disabled: false,
            };
            self.menus[..fit].iter().cloned().chain([rest]).collect()
        };
    }

    fn scroll(&self, level: usize) -> ScrollHandle {
        let trail = self.trail.iter().flat_map(|trail| {
            let levels = trail.levels.iter().take(level);
            std::iter::once(trail.menu).chain(levels.flatten().copied())
        });
        self.scrolls
            .borrow_mut()
            .entry(trail.collect())
            .or_default()
            .clone()
    }

    fn reveal(&self) {
        if let Some(trail) = &self.trail {
            trail.reveal(&self.shown, |level| Some(self.scroll(level)));
        }
    }

    fn lettered(&self, letter: char) -> Option<Trail> {
        let at = self
            .menus
            .iter()
            .position(|menu| starts(&menu.name, letter))?;
        let mut trail = Trail {
            menu: at.min(self.fit),
            levels: vec![],
        };
        if at >= self.fit {
            trail.levels.push(Some(at - self.fit));
        }
        trail.enter(&self.shown);
        Some(trail)
    }

    /// Alt alone is not yet down for long enough to count.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn alt_is_short(&self) -> bool {
        matches!(self.alt, Alt::Alone(down) if !is_from_person(down, key_time()))
    }

    /// The names of the open menus and of the selected item.
    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn path(&self) -> String {
        let Some(trail) = &self.trail else {
            return String::new();
        };
        let mut names = vec![self.shown[trail.menu].name.to_string()];
        for (level, at) in trail.levels.iter().enumerate() {
            let item = at.and_then(|at| trail.items(&self.shown, level).get(at));
            names.extend(item.map(|item| label(item).to_owned()));
        }
        names.join(" > ")
    }

    /// Whether all menus are in one button.
    fn compact(&self) -> bool {
        self.mode == Mode::Compact || (self.aside && self.mode != Mode::Hidden)
    }

    /// Whether the title bar has the menus, or the button if it has no other
    /// place.
    pub(in crate::workbench) fn is_in_title(&self, full_screen: bool, button: bool) -> bool {
        !self.menus.is_empty()
            && match self.mode {
                Mode::Visible => true,
                Mode::Classic => !full_screen || self.active(),
                Mode::Toggle => self.active(),
                Mode::Hidden => false,
                Mode::Compact => button,
            }
    }

    pub(in crate::workbench) fn active(&self) -> bool {
        self.trail.is_some()
    }
}

/// How many menus fit in the space beside the command box.
fn fitting(menus: &[OwnedMenu], width: f32) -> usize {
    let room = (width * 0.5 - 120. - app_icon::WIDTH).max(100.);
    let mut used = 0.;
    let fit = menus
        .iter()
        .take_while(|menu| {
            let letters = menu.name.chars();
            let wide = |letter: char| if letter < '\u{1100}' { 7. } else { 13. };
            used += letters.map(wide).sum::<f32>() + 16.;
            used <= room
        })
        .count();
    fit.max(1)
}

impl Workbench {
    /// The menus have other texts in another language.
    pub(in crate::workbench) fn reload_menus(&mut self) {
        self.menu_bar.reload();
    }

    fn select_menu(&mut self, trail: Trail, w: &mut Window, cx: &mut Context<Self>) {
        if self.menu_bar.trail.is_none() {
            self.menu_bar.back = w.focused(cx);
        }
        self.menu_bar.trail = Some(trail);
        self.menu_bar.reveal();
        w.focus(&self.menu_bar.focus, cx);
        cx.notify();
    }

    /// Select the first menu, as pressing Alt does.
    pub(in crate::workbench) fn focus_menus(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.menu_bar.menus.is_empty() && self.menu_bar.mode != Mode::Hidden {
            self.menu_bar.letters = true;
            self.select_menu(Trail::default(), w, cx);
        }
    }

    pub(in crate::workbench) fn leave_menus(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.menu_bar.trail.take().is_none() {
            return;
        }
        self.menu_bar.letters = false;
        self.menu_bar.scrolls.take();
        // A command or a click may have moved the focus already.
        if self.menu_bar.focus.is_focused(w)
            && let Some(back) = self.menu_bar.back.take()
        {
            w.focus(&back, cx);
        }
        cx.notify();
    }

    /// Pressing and releasing Alt alone selects the bar or leaves it.
    pub(in crate::workbench) fn menu_modifiers(
        &mut self,
        modifiers: Modifiers,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let only = Modifiers {
            alt: true,
            ..Default::default()
        };
        // Only the main window has a menu bar.
        if self.menu_bar.menus.is_empty() || self.auxiliary.has(w) {
            return;
        }
        if modifiers == only {
            self.menu_bar.alt = if matches!(self.menu_bar.alt, Alt::Used) {
                Alt::Used
            } else if self.menu_bar.active() {
                self.leave_menus(w, cx);
                Alt::Used
            } else {
                Alt::Alone(key_time())
            };
        } else if modifiers.alt {
            self.menu_bar.alt = Alt::Used;
        } else {
            let alone = match self.menu_bar.alt {
                Alt::Alone(down) => !modifiers.modified() && is_from_person(down, key_time()),
                _ => false,
            };
            self.menu_bar.alt = Alt::Up;
            let mode = self.menu_bar.mode;
            let wanted = mode == Mode::Toggle
                || (mode != Mode::Hidden
                    && self.settings.get("window.customMenuBarAltFocus", "") != false);
            if alone && wanted {
                self.menu_bar.letters = true;
                self.select_menu(Trail::default(), w, cx);
            }
        }
    }

    /// Something other than Alt happened while Alt was down.
    pub(in crate::workbench) fn menu_alt_used(&mut self) {
        if matches!(self.menu_bar.alt, Alt::Alone(_)) {
            self.menu_bar.alt = Alt::Used;
        }
    }

    /// Alt with a letter opens a menu, unless a shortcut has used the key.
    pub(in crate::workbench) fn menu_letter(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.menu_alt_used();
        let stroke = &event.keystroke;
        let only = Modifiers {
            alt: true,
            ..Default::default()
        };
        let mut letters = stroke.key.chars();
        let (Some(letter), None) = (letters.next(), letters.next()) else {
            return false;
        };
        let in_terminal = |app: &Self, w: &Window, cx: &App| {
            app.focused_terminal(w, cx)
                .is_some_and(|terminal| terminal.focus_handle(cx).is_focused(w))
        };
        if stroke.modifiers != only
            || self.menu_bar.mode == Mode::Hidden
            || self.auxiliary.has(w)
            || self.settings.get("window.enableMenuBarMnemonics", "") == false
            || (in_terminal(self, w, cx)
                && self.settings.get("terminal.integrated.allowMnemonics", "") != true)
        {
            return false;
        }
        let Some(trail) = self.menu_bar.lettered(letter) else {
            return false;
        };
        self.menu_bar.letters = true;
        self.select_menu(trail, w, cx);
        true
    }

    fn menu_key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let menus = self.menu_bar.shown.clone();
        let Some(mut trail) = self.menu_bar.trail.clone() else {
            return;
        };
        let stroke = &event.keystroke;
        if stroke.modifiers.control || stroke.modifiers.platform {
            return;
        }
        // Other keys do nothing here, but they must not reach an editor.
        cx.stop_propagation();
        let open = !trail.levels.is_empty();
        let nested = matches!(trail.selected(&menus), Some(OwnedMenuItem::Submenu(_)));
        match stroke.key.as_str() {
            "escape" if trail.levels.is_empty() => return self.leave_menus(w, cx),
            "escape" => {
                trail.levels.pop();
            }
            "left" if trail.levels.len() > 1 => {
                trail.levels.pop();
            }
            "left" => trail.sideways(&menus, true),
            "right" if nested => trail.enter(&menus),
            "right" => trail.sideways(&menus, false),
            "down" | "up" | "enter" | "space" if !open => trail.enter(&menus),
            "down" | "up" | "home" | "end" if open => trail.walk(&menus, &stroke.key),
            "enter" | "space" if nested => trail.enter(&menus),
            "enter" | "space" => {
                if let Some(item) = trail.selected(&menus) {
                    self.run_item(item, w, cx);
                }
                return;
            }
            key => {
                let mut letters = key.chars();
                let (Some(letter), None) = (letters.next(), letters.next()) else {
                    return;
                };
                if !open {
                    if let Some(trail) = self.menu_bar.lettered(letter) {
                        self.select_menu(trail, w, cx);
                    }
                    return;
                }
                if trail.jump(&menus, letter)
                    && let Some(item) = trail.selected(&menus)
                {
                    return self.run_item(item, w, cx);
                }
            }
        }
        self.menu_bar.trail = Some(trail);
        self.menu_bar.reveal();
        cx.notify();
    }

    fn run_item(&mut self, item: &OwnedMenuItem, w: &mut Window, cx: &mut Context<Self>) {
        let OwnedMenuItem::Action { action, .. } = item else {
            return;
        };
        if !self.menu_state(action.as_ref(), w).0 {
            return;
        }
        let action = action.boxed_clone();
        self.leave_menus(w, cx);
        // Dispatching needs the focus that comes back with the next frame.
        w.defer(cx, move |w, cx| w.dispatch_action(action, cx));
    }

    /// Whether a command can run now, and whether a check mark goes with it.
    fn menu_state(&self, action: &dyn gpui::Action, w: &Window) -> (bool, bool) {
        let tab = self.tabs.get(self.active);
        let Some(Cmd(id)) = action.as_any().downcast_ref() else {
            return (tab.is_some() || self.keys_in_bar(action).is_some(), false);
        };
        let set = |key: &str, value: &str| self.settings.get(key, "") == value;
        let debugging = self.debug.active_session().is_some();
        let checked = match *id {
            "sidebar" => self.sidebar_visible,
            "secondary" => self.secondary.visible,
            "panel" => self.bottom_visible,
            "autoSave" => !matches!(
                self.settings.get("files.autoSave", "").as_str(),
                None | Some("off")
            ),
            word_wrap::COMMAND => self.active_wraps() == Some(true),
            selecting::MODIFIER => self.adds_with_secondary(),
            selecting::COLUMNS => self.settings.selects_columns(None, ""),
            zen::TOGGLE => self.zen_active(),
            centered::TOGGLE => self.centered.enabled,
            minimap::TOGGLE => self.settings.get("editor.minimap.enabled", "") != false,
            crate::workbench::crumbs::TOGGLE => {
                self.settings.get("breadcrumbs.enabled", "") != false
            }
            sticky::TOGGLE => self.settings.get("editor.stickyScroll.enabled", "") != false,
            control_letters::TOGGLE => self.settings.get(control_letters::KEY, "") != false,
            frame::FULL_SCREEN => frame::screen::full(w),
            frame::MENU_BAR => matches!(self.menu_bar.mode, Mode::Classic | Mode::Visible),
            frame::bar::TOGGLE => self.frame.top > 0.,
            id if arrangement::handles(id) => self.layout_checked(id),
            id => id
                .strip_prefix("editor.action.renderWhitespace.")
                .is_some_and(|kind| {
                    set("editor.renderWhitespace", kind)
                        || (kind == "selection"
                            && self.settings.get("editor.renderWhitespace", "").is_null())
                }),
        };
        let enabled = match *id {
            id if navigation::handles(id) => self.can_navigate(id),
            "save"
            | "saveAs"
            | "saveAll"
            | "revert"
            | "close"
            | "openWith"
            | "compareSaved"
            | "line"
            | "gotoSymbol"
            | "split"
            | "split.down"
            | "format"
            | "renameSymbol"
            | "codeAction"
            | "definition"
            | "declaration"
            | "typeDefinition"
            | "implementation"
            | "references"
            | "editor.action.peekDefinition"
            | "editor.action.peekDeclaration"
            | "editor.action.peekTypeDefinition"
            | "editor.action.peekImplementation"
            | "editor.action.referenceSearch.trigger"
            | "editor.showCallHierarchy"
            | "editor.showTypeHierarchy"
            | "expandSelection"
            | "shrinkSelection"
            | detached::MOVE
            | detached::COPY
            | detached::MOVE_GROUP
            | detached::COPY_GROUP => tab.is_some(),
            detached::RESTORE => !self.window_command_hidden(id),
            id if halves::handles(id) => self.offers_halves(id),
            frame::bar::TOGGLE => self.frame.native || frame::screen::full(w),
            "reopenClosed" => self.can_reopen(),
            "debug.stop"
            | "debug.pause"
            | "debug.next"
            | "debug.stepIn"
            | "debug.stepOut"
            | "debug.stopAll"
            | "debug.selectSession"
            | "debug.evaluate" => debugging,
            _ => true,
        };
        (enabled, checked)
    }

    pub(super) fn menu_bar(&mut self, w: &Window, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let width = f32::from(w.viewport_size().width);
        if !self.menu_bar.compact() {
            self.menu_bar.arrange(fitting(&self.menu_bar.menus, width));
        }
        if self.menu_bar.compact() || !self.menu_bar.is_in_title(frame::screen::full(w), false) {
            return None;
        }
        let menus = self.menu_bar.shown.clone();
        let tops = menus
            .iter()
            .enumerate()
            .map(|(ix, menu)| self.menu_top(ix, menu, w, cx))
            .collect::<Vec<_>>();
        Some(
            row()
                .id("menu-bar")
                .named(gpui::Role::MenuBar, "Menu Bar")
                .reads(self.menu_current(w))
                .flex_shrink_0()
                .track_focus(&self.menu_bar.focus)
                .key_context("MenuBar")
                .on_key_down(cx.listener(Self::menu_key))
                .children(tops),
        )
    }

    /// One button for all menus, at the top of the activity bar.
    pub(super) fn compact_menu(
        &mut self,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        if self.menu_bar.menus.is_empty() || !self.menu_bar.compact() {
            return None;
        }
        self.menu_bar.arrange(0);
        let menus = self.menu_bar.shown.clone();
        Some(
            row()
                .id("menu-bar")
                .named(gpui::Role::MenuBar, "Menu Bar")
                .reads(self.menu_current(w))
                .h(px(35.))
                .justify_center()
                .track_focus(&self.menu_bar.focus)
                .key_context("MenuBar")
                .on_key_down(cx.listener(Self::menu_key))
                .child(self.menu_top(0, menus.first()?, w, cx)),
        )
    }

    /// The row that the keys have reached. The rows are drawn above everything
    /// else, so a screen reader finds them outside of the bar.
    fn menu_current(&self, w: &Window) -> Option<roles::Current> {
        if !self.reading.asked() {
            return None;
        }
        let trail = self.menu_bar.trail.as_ref()?;
        let (level, index) = trail.row()?;
        let item = trail.items(&self.menu_bar.shown, level).get(index)?;
        let (enabled, checked) = self.row_state(item, w);
        Some(roles::Current {
            role: gpui::Role::MenuItem,
            name: row_words(item, enabled, checked),
            index,
            depth: level,
            open: matches!(item, OwnedMenuItem::Submenu(_)).then_some(false),
        })
    }

    fn menu_top(
        &self,
        ix: usize,
        menu: &OwnedMenu,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let compact = self.menu_bar.compact();
        let trail = self.menu_bar.trail.as_ref();
        let selected = trail.is_some_and(|trail| trail.menu == ix);
        let open = selected && trail.is_some_and(|trail| !trail.levels.is_empty());
        let surface = if compact {
            colors.activity
        } else {
            colors.title
        };
        let back =
            theme::named_color(cx, "menubar.selectionBackground", surface).unwrap_or(colors.hover);
        let ink = theme::named_color(cx, "menubar.selectionForeground", back)
            .unwrap_or(colors.title_text);
        let name = menu.name.clone();
        let spoken = if name.is_empty() {
            translated("Application Menu")
        } else {
            name.clone()
        };
        row()
            .id(("menu", ix))
            .relative()
            .h(px(24.))
            .px(px(8.))
            .rounded(px(5.))
            .text_size(px(13.))
            .role(gpui::Role::MenuItem)
            .aria_label(spoken)
            .aria_expanded(open)
            .follows(
                trail.is_some_and(|trail| trail.menu == ix && trail.row().is_none()),
                self,
            )
            .when(selected, |s| {
                s.bg(rgb(back)).text_color(rgb(ink)).outlined(colors)
            })
            .hover(|s| s.bg(rgb(back)).text_color(rgb(ink)))
            .map(|s| match (name.is_empty(), self.menu_bar.letters) {
                (true, _) => s.child(icon(
                    if compact {
                        &icons::MENU
                    } else {
                        icons::ELLIPSIS
                    },
                    16.,
                    if compact {
                        colors.activity_text
                    } else {
                        colors.title_text
                    },
                )),
                (_, true) => s.child(underlined(&name)),
                _ => s.child(name),
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |app, _, w, cx| {
                    // Keep the press from dragging the window.
                    w.prevent_default();
                    cx.stop_propagation();
                    if open {
                        app.leave_menus(w, cx);
                    } else {
                        app.menu_bar.letters = false;
                        app.select_menu(
                            Trail {
                                menu: ix,
                                levels: vec![None],
                            },
                            w,
                            cx,
                        );
                    }
                }),
            )
            .on_hover(cx.listener(move |app, over: &bool, _, cx| {
                if *over
                    && let Some(trail) = &mut app.menu_bar.trail
                    && trail.menu != ix
                    && !trail.levels.is_empty()
                {
                    trail.menu = ix;
                    trail.levels = vec![None];
                    cx.notify();
                }
            }))
            .when(open, |s| {
                s.child(
                    div().absolute().left_0().top(relative(1.)).child(
                        deferred(
                            gpui::anchored()
                                .snap_to_window_with_margin(px(4.))
                                .child(self.menu_level(menu, 0, w, cx)),
                        )
                        .with_priority(2),
                    ),
                )
            })
    }

    fn menu_level(
        &self,
        menu: &OwnedMenu,
        level: usize,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let trail = self.menu_bar.trail.as_ref();
        let sheet = Sheet {
            menu,
            level,
            levels: trail.map_or(&[], |trail| &trail.levels[..]),
            scroll: self.menu_bar.scroll(level),
            cutout: webview_cutout(cx),
        };
        sheet.draw(
            w,
            cx,
            |item, ix, selected, cx| self.menu_row(item, level, ix, selected, w, cx),
            |menu, cx| self.menu_level(menu, level + 1, w, cx),
        )
    }

    /// Whether an item can run, and whether it has a check mark.
    fn row_state(&self, item: &OwnedMenuItem, w: &Window) -> (bool, bool) {
        match item {
            OwnedMenuItem::Action {
                action, disabled, ..
            } => {
                let (enabled, checked) = self.menu_state(action.as_ref(), w);
                (enabled && !disabled, checked)
            }
            _ => (selectable(item), false),
        }
    }

    fn menu_row(
        &self,
        item: &OwnedMenuItem,
        level: usize,
        ix: usize,
        selected: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let state = self.row_state(item, w);
        let keys = match item {
            OwnedMenuItem::Action { action, .. } => {
                self.menu_keys(action.as_ref(), self.menu_bar.back.as_ref(), w, cx)
            }
            _ => String::new(),
        };
        let clicked = item.clone();
        line(item, (level, ix), selected, state, keys, cx)
            .on_hover(cx.listener(move |app, over: &bool, _, cx| {
                if !*over {
                    return;
                }
                let menus = app.menu_bar.shown.clone();
                let Some(trail) = &mut app.menu_bar.trail else {
                    return;
                };
                if trail.point(&menus, level, ix) {
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |app, _, w, cx| {
                    cx.stop_propagation();
                    app.run_item(&clicked, w, cx);
                }),
            )
            .into_any_element()
    }

    /// The keys that run an item, including the ones the user has chosen.
    pub(super) fn menu_keys(
        &self,
        action: &dyn gpui::Action,
        from: Option<&FocusHandle>,
        w: &Window,
        cx: &App,
    ) -> String {
        if let Some(Cmd(id)) = action.as_any().downcast_ref() {
            return COMMANDS
                .iter()
                .find(|command| command.0 == *id)
                .map(|(_, _, keys)| self.palette_shortcut(id, keys, cx))
                .unwrap_or_default();
        }
        self.keys_in_bar(action)
            .unwrap_or_else(|| bound(action, from, w, cx))
    }

    /// Closes the menus on a click anywhere else in the window.
    pub(super) fn menu_backdrop(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let trail = self.menu_bar.trail.as_ref()?;
        if trail.levels.is_empty() {
            return None;
        }
        Some(
            deferred(
                div()
                    .id("menu-backdrop")
                    .absolute()
                    .top(px(self.frame.top))
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .occlude()
                    .on_any_mouse_down(cx.listener(|app, _, w, cx| {
                        cx.stop_propagation();
                        app.leave_menus(w, cx);
                    })),
            )
            .with_priority(1)
            .into_any_element(),
        )
    }

    /// Minimize, maximize and close, where the system leaves them to the app.
    pub(super) fn window_buttons(&self, w: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let drawn = cfg!(windows)
            || (cfg!(target_os = "linux")
                && matches!(w.window_decorations(), gpui::Decorations::Client { .. }));
        let controls = self.frame.controls;
        if !drawn || frame::screen::full(w) || self.frame.native || controls == Controls::Hidden {
            return None;
        }
        let colors = theme::palette(cx);
        let large = w.is_maximized();
        let button =
            |id: &'static str, glyph: &'static [u8], name, area, cx: &mut Context<Self>| {
                let close = area == WindowControlArea::Close;
                let back = if close { 0xc42b1c } else { colors.hover };
                row()
                    .id(id)
                    .h_full()
                    .w(px(46.))
                    .justify_center()
                    .role(gpui::Role::Button)
                    .aria_label(SharedString::from(name))
                    .hover(|s| s.bg(rgb(back)))
                    .child(icon(glyph, 16., colors.title_text))
                    .map(|s| {
                        // Windows offers its layouts for these.
                        if cfg!(windows) && controls == Controls::Native {
                            return s.window_control_area(area);
                        }
                        s.on_click(cx.listener(move |app, _, w, cx| match area {
                            WindowControlArea::Min => w.minimize_window(),
                            WindowControlArea::Max => w.zoom_window(),
                            _ => app.request_close(w, cx),
                        }))
                    })
            };
        Some(
            row()
                .h_full()
                .flex_shrink_0()
                .child(button(
                    "minimize",
                    &icons::MINIMIZE,
                    "Minimize",
                    WindowControlArea::Min,
                    cx,
                ))
                .child(button(
                    "maximize",
                    if large {
                        &icons::RESTORE
                    } else {
                        &icons::MAXIMIZE
                    },
                    if large { "Restore" } else { "Maximize" },
                    WindowControlArea::Max,
                    cx,
                ))
                .child(button(
                    "close-window",
                    &icons::CHROME_CLOSE,
                    "Close",
                    WindowControlArea::Close,
                    cx,
                )),
        )
    }
}

/// The keys that GPUI knows for an action.
pub(super) fn bound(
    action: &dyn gpui::Action,
    from: Option<&FocusHandle>,
    w: &Window,
    cx: &App,
) -> String {
    let binding = match from {
        Some(focus) => w.highest_precedence_binding_for_action_in(action, focus),
        None => None,
    }
    .or_else(|| w.highest_precedence_binding_for_action(action));
    binding.map_or_else(String::new, |binding| {
        menus::key_label(binding.keystrokes(), cx.platform_info().os)
    })
}

/// One open menu, with the one beside it.
pub(super) struct Sheet<'a> {
    pub menu: &'a OwnedMenu,
    pub level: usize,
    /// What is selected in each open menu.
    pub levels: &'a [Option<usize>],
    pub scroll: ScrollHandle,
    pub cutout: Option<gpui::AnyElement>,
}

impl Sheet<'_> {
    pub fn draw<T: 'static>(
        self,
        w: &Window,
        cx: &mut Context<T>,
        mut line: impl FnMut(&OwnedMenuItem, usize, bool, &mut Context<T>) -> gpui::AnyElement,
        open: impl FnOnce(&OwnedMenu, &mut Context<T>) -> gpui::AnyElement,
    ) -> gpui::AnyElement {
        let colors = theme::palette(cx);
        let border = theme::named_color(cx, "menu.border", colors.picker);
        let rule = theme::named_color(cx, "menu.separatorBackground", colors.picker);
        let back = theme::named_color(cx, "menu.background", colors.picker);
        let back = back.unwrap_or(colors.picker);
        let ink = theme::named_color(cx, "menu.foreground", back).unwrap_or(colors.text);
        let selected = self.levels.get(self.level).copied().flatten();
        let nested = self.levels.len() > self.level + 1;
        let mut offset = PAD;
        let mut opened = None;
        let mut rows = vec![];
        for (ix, item) in self.menu.items.iter().enumerate() {
            if matches!(item, OwnedMenuItem::Separator) {
                rows.push(
                    row()
                        .h(px(LINE))
                        .flex_shrink_0()
                        .child(
                            div()
                                .w_full()
                                .h(px(1.))
                                .bg(rgb(rule.unwrap_or(colors.input_border))),
                        )
                        .into_any_element(),
                );
                offset += LINE;
                continue;
            }
            if let (OwnedMenuItem::Submenu(menu), true, true) = (item, nested, selected == Some(ix))
            {
                opened = Some((offset, menu));
            }
            rows.push(line(item, ix, selected == Some(ix), cx));
            offset += ROW;
        }
        // Long menus scroll. A submenu stays beside its row.
        let window = w.viewport_size();
        let room = f32::from(window.height) - 8.;
        let (whole, height) = (offset + PAD, (offset + PAD).min(room));
        let scrolled = f32::from(self.scroll.offset().y);
        let place = self.scroll.bounds();
        let beside = opened.map(|(top, menu)| {
            let top = (top - PAD + scrolled).clamp(0., (height - ROW).max(0.));
            let menu = gpui::anchored().child(open(menu, cx));
            // It goes to the left if there is more room. The first frame does
            // not know yet where this menu is.
            let menu = if place.size.width > px(0.) {
                let row = gpui::Bounds::new(
                    place.origin + gpui::point(px(0.), px(top)),
                    gpui::size(place.size.width, px(ROW)),
                );
                menu.attach(row, gpui::Anchor::TopRight)
            } else {
                menu.snap_to_window_with_margin(px(4.))
            };
            (top, menu)
        });
        col()
            .relative()
            .min_w(px(WIDTH))
            .max_w(window.width - px(8.))
            // This is no child of the list, whose rows are counted.
            .children(self.cutout)
            .child(
                col()
                    .id(ElementId::NamedInteger(
                        "menu-panel".into(),
                        self.level as u64,
                    ))
                    .h(px(height))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .occlude()
                    .p(px(PAD))
                    .named(Role::Menu, self.menu.name.clone())
                    .bg(rgb(back))
                    .border_1()
                    .border_color(rgb(border.unwrap_or(colors.input_border)))
                    .rounded(px(5.))
                    .raised(colors)
                    .text_size(px(13.))
                    .text_color(rgb(ink))
                    .children(rows),
            )
            .when(whole > height, |s| s.vertical_scrollbar(&self.scroll))
            .when_some(beside, |s, (top, menu)| {
                s.child(div().absolute().left(relative(1.)).top(px(top)).child(menu))
            })
            .into_any_element()
    }
}

/// One item with its check mark and its keys.
pub(super) fn line(
    item: &OwnedMenuItem,
    (level, ix): (usize, usize),
    selected: bool,
    (enabled, checked): (bool, bool),
    keys: String,
    cx: &App,
) -> Stateful<Div> {
    let colors = theme::palette(cx);
    let nested = matches!(item, OwnedMenuItem::Submenu(_));
    let lit = selected && enabled;
    let back = theme::named_color(cx, "menu.background", colors.picker).unwrap_or(colors.picker);
    let ink = theme::named_color(cx, "menu.foreground", back).unwrap_or(colors.text);
    let back =
        theme::named_color(cx, "menu.selectionBackground", colors.picker).unwrap_or(colors.active);
    let front =
        theme::named_color(cx, "menu.selectionForeground", back).unwrap_or(colors.active_text);
    let color = if lit { front } else { ink };
    row()
        .id(ElementId::NamedInteger(
            "menu-row".into(),
            (level * 1000 + ix) as u64,
        ))
        .h(px(ROW))
        .flex_shrink_0()
        .pr(px(8.))
        .rounded(px(3.))
        .whitespace_nowrap()
        .role(gpui::Role::MenuItem)
        .aria_label(row_words(item, enabled, checked))
        .when(!keys.is_empty(), |s| s.aria_keyshortcuts(keys.clone()))
        .when(nested, |s| s.aria_expanded(selected))
        .text_color(rgb(color))
        .when(!enabled, |s| s.opacity(0.45))
        .when(lit, |s| {
            s.bg(rgb(back))
                .lined(theme::ink(cx, "menu.selectionBorder", 0, 0))
        })
        .child(
            row()
                .w(px(26.))
                .justify_center()
                .when(checked, |s| s.child(icon(&icons::CHECK, 14., color))),
        )
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(SharedString::from(label(item).to_owned())),
        )
        .child(spacer().min_w(px(24.)))
        .when(!keys.is_empty(), |s| {
            s.child(div().opacity(0.7).child(keys))
        })
        .when(nested, |s| {
            s.child(icon(icons::CHEVRON_RIGHT, 14., color).mr(px(-4.)))
        })
}

/// The name with a line under its first letter, which opens it.
fn underlined(name: &str) -> gpui::StyledText {
    let at = letter_at(name);
    let size = name[at..].chars().next().map_or(0, char::len_utf8);
    gpui::StyledText::new(SharedString::from(name.to_owned())).with_highlights([(
        at..at + size,
        gpui::HighlightStyle {
            underline: Some(gpui::UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            ..Default::default()
        },
    )])
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Menu, MenuItem};

    fn menus() -> Vec<OwnedMenu> {
        let item = |name: &'static str| MenuItem::action(name, Cmd("save"));
        [
            Menu::new("File").items([
                item("New"),
                MenuItem::separator(),
                MenuItem::submenu(Menu::new("Preferences").items([item("Theme"), item("Keys")])),
                item("Next").disabled(true),
            ]),
            Menu::new("Edit").items([item("Undo")]),
        ]
        .into_iter()
        .map(Menu::owned)
        .collect()
    }

    #[test]
    fn alt_that_is_released_at_once_is_not_from_a_person() {
        assert!(!is_from_person(Some(1000), Some(1000)));
        assert!(!is_from_person(Some(1000), Some(1016)));
        assert!(is_from_person(Some(1000), Some(1047)));
        // The time starts again after some weeks.
        assert!(!is_from_person(Some(i32::MAX), Some(i32::MIN)));
        assert!(is_from_person(None, None));
    }

    #[test]
    fn steps_skip_lines_and_disabled_items_and_go_around() {
        let menus = menus();
        let items = &menus[0].items;
        let next = |at, back| step(items, at, back, |_| true);
        assert_eq!(next(None, false), Some(0));
        assert_eq!(next(Some(0), false), Some(2));
        assert_eq!(next(Some(2), false), Some(0));
        assert_eq!(next(Some(0), true), Some(2));
        assert_eq!(next(None, true), Some(2));
        assert_eq!(
            step(items, None, false, |item| starts(label(item), 'n')),
            Some(0)
        );
        assert_eq!(
            step(items, Some(0), false, |item| starts(label(item), 'x')),
            None
        );
        assert_eq!(step(&[], None, false, |_| true), None);
    }

    #[test]
    fn a_trail_opens_submenus_and_moves_between_menus() {
        let menus = menus();
        let mut trail = Trail::default();
        trail.sideways(&menus, false);
        assert_eq!((trail.menu, trail.levels.len()), (1, 0));
        trail.sideways(&menus, false);
        assert_eq!(trail.row(), None);
        trail.enter(&menus);
        assert_eq!(trail.levels, [Some(0)]);
        assert_eq!(trail.row(), Some((0, 0)));
        trail.levels = vec![Some(2)];
        trail.enter(&menus);
        assert_eq!(trail.levels, [Some(2), Some(0)]);
        assert_eq!(trail.row(), Some((1, 0)));
        assert_eq!(label(trail.selected(&menus).unwrap()), "Theme");
        trail.sideways(&menus, true);
        assert_eq!((trail.menu, &trail.levels[..]), (1, &[Some(0)][..]));
        assert_eq!(label(trail.selected(&menus).unwrap()), "Undo");
    }

    #[test]
    fn a_letter_selects_and_only_a_single_match_opens_or_runs() {
        let mut menus = menus();
        let mut trail = Trail {
            menu: 0,
            levels: vec![None],
        };
        // The disabled "Next" does not count.
        assert!(trail.jump(&menus, 'n'));
        assert_eq!(trail.levels, [Some(0)]);
        assert!(!trail.jump(&menus, 'x'));
        assert!(!trail.jump(&menus, 'p'));
        assert_eq!(trail.levels, [Some(2), Some(0)]);
        trail.walk(&menus, "end");
        assert_eq!(trail.levels, [Some(2), Some(1)]);
        trail.walk(&menus, "down");
        assert_eq!(trail.levels, [Some(2), Some(0)]);
        if let OwnedMenuItem::Action { disabled, .. } = &mut menus[0].items[3] {
            *disabled = false;
        }
        trail.levels = vec![Some(0)];
        assert!(!trail.jump(&menus, 'n'));
        assert_eq!(trail.levels, [Some(3)]);
    }

    #[test]
    fn the_pointer_opens_the_submenu_of_its_row_once() {
        let menus = menus();
        let mut trail = Trail {
            menu: 0,
            levels: vec![None],
        };
        assert!(trail.point(&menus, 0, 2));
        assert_eq!(trail.levels, [Some(2), None]);
        assert!(!trail.point(&menus, 0, 2));
        assert!(trail.point(&menus, 1, 1));
        assert_eq!(trail.levels, [Some(2), Some(1)]);
        assert!(trail.point(&menus, 0, 0));
        assert_eq!(trail.levels, [Some(0)]);
    }

    #[test]
    fn narrow_windows_keep_the_first_menus() {
        let menus = menus();
        assert_eq!(fitting(&menus, 1260.), 2);
        assert_eq!(fitting(&menus, 300.), 2);
        let many = vec![menus[0].clone(); 20];
        assert!((1..20).contains(&fitting(&many, 700.)));
    }
}
