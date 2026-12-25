//! Buttons and links that Tab reaches, and where their menus open.
use super::*;
use crate::workbench::locale::NativeMenu;
use gpui::{Div, InteractiveElement, Pixels, Point, ScrollHandle, Stateful};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

/// The name that a button in a header has in `Links`.
pub(in crate::workbench) fn header_id(id: &gpui::ElementId) -> SharedString {
    format!("header-{id}").into()
}

#[cfg(feature = "smoke")]
type ButtonPlace = std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<Pixels>>>>;

#[derive(Default)]
pub(in crate::workbench) struct Links {
    all: RefCell<HashMap<SharedString, FocusHandle>>,
    /// The toolbars of the buttons, for the menu key.
    menus: RefCell<HashMap<SharedString, (toolbars::Bar, String)>>,
    #[cfg(feature = "smoke")]
    places: RefCell<HashMap<(&'static str, String), ButtonPlace>>,
    /// The one with the keyboard. A click with the mouse needs no frame.
    at: Option<FocusHandle>,
    /// The one that just got the keyboard. It may be out of sight.
    reached: Option<SharedString>,
    scrolls: RefCell<HashMap<String, ScrollHandle>>,
    /// The bar with the keyboard. The others still know what was chosen there.
    pub bar: Option<Side>,
    pub bars: toolbar::Bars,
    /// The lower left corner of what has the keyboard. Menus open there.
    corner: Rc<Cell<Point<Pixels>>>,
    /// What happens in each window when the one with the keyboard goes.
    lost: HashMap<gpui::WindowId, gpui::Subscription>,
    /// The buttons in the title bar of each window.
    titles: RefCell<HashMap<gpui::WindowId, Vec<SharedString>>>,
    /// Those of the title bar that is being drawn.
    title: RefCell<Option<Vec<SharedString>>>,
}

impl Links {
    pub fn focus(&self, id: SharedString, cx: &App) -> FocusHandle {
        let mut all = self.all.borrow_mut();
        let focus = all.entry(id);
        focus
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    pub fn has_menu(&self, id: SharedString, bar: &toolbars::Bar, name: &str) {
        let mut menus = self.menus.borrow_mut();
        menus.insert(id, (bar.clone(), name.to_owned()));
    }

    #[cfg(feature = "smoke")]
    fn place_for(&self, menu: &'static str, name: &str) -> ButtonPlace {
        let mut places = self.places.borrow_mut();
        places.entry((menu, name.to_owned())).or_default().clone()
    }

    /// Put this in a button, so that a workflow can find it.
    #[cfg(feature = "smoke")]
    pub fn watch(&self, menu: &'static str, name: &str) -> gpui::AnyElement {
        let place = self.place_for(menu, name);
        gpui::canvas(move |bounds, _, _| place.set(Some(bounds)), |_, _, _, _| {})
            .absolute()
            .inset_0()
            .into_any_element()
    }

    #[cfg(feature = "smoke")]
    pub fn forget_places(&self) {
        self.places.borrow_mut().clear();
    }

    /// Where a button was drawn last.
    #[cfg(feature = "smoke")]
    pub fn button_at(&self, menu: &'static str, name: &str) -> Option<gpui::Bounds<Pixels>> {
        self.place_for(menu, name).get()
    }

    /// The menu of the button with the keyboard, and where it goes.
    pub fn menu(&self, w: &Window) -> Option<(toolbars::Bar, String, Point<Pixels>)> {
        let all = self.all.borrow();
        let (id, _) = all.iter().find(|(_, focus)| focus.is_focused(w))?;
        let (bar, name) = self.menus.borrow().get(id)?.clone();
        Some((bar, name, self.corner.get()))
    }

    /// The one that has the keyboard now.
    pub fn focused(&self, w: &Window) -> Option<SharedString> {
        let all = self.all.borrow();
        let mut all = all.iter().filter(|(_, focus)| focus.is_focused(w));
        all.next().map(|(id, _)| id.clone())
    }

    /// The buttons that `build` makes are the ones in the title bar.
    pub fn titled<T>(&self, w: &Window, build: impl FnOnce() -> T) -> T {
        self.title.replace(Some(vec![]));
        let made = build();
        let ids = self.title.take().unwrap_or_default();
        let id = w.window_handle().window_id();
        self.titles.borrow_mut().insert(id, ids);
        made
    }

    fn first_in_title(&self, w: &Window) -> Option<SharedString> {
        let titles = self.titles.borrow();
        let ids = titles.get(&w.window_handle().window_id())?;
        ids.first().cloned()
    }

    /// The button in the title bar that has the keyboard.
    pub fn in_title(&self, w: &Window) -> Option<SharedString> {
        let titles = self.titles.borrow();
        let ids = titles.get(&w.window_handle().window_id())?;
        self.focused(w).filter(|id| ids.contains(id))
    }

    /// The lower left corner of what has the keyboard.
    pub fn corner(&self) -> Point<Pixels> {
        self.corner.get()
    }

    /// Where the lines of an empty view are.
    pub fn scroll(&self, view: &str) -> ScrollHandle {
        let mut scrolls = self.scrolls.borrow_mut();
        scrolls.entry(view.to_owned()).or_default().clone()
    }

    /// Whether the keyboard has just come to this line, or to a link in it.
    pub fn enters(&self, line: &str) -> bool {
        let rest = self.reached.as_ref().and_then(|id| id.strip_prefix(line));
        rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
    }

    /// Where the keyboard has just come to, if the name of that begins so.
    pub fn came_to(&self, start: &str) -> Option<Point<Pixels>> {
        let came = self
            .reached
            .as_ref()
            .is_some_and(|id| id.starts_with(start));
        came.then(|| self.corner.get())
    }

    /// Put this in what has the keyboard.
    pub fn mark(&self) -> gpui::AnyElement {
        let corner = self.corner.clone();
        gpui::canvas(
            move |bounds, _, _| corner.set(bounds.bottom_left()),
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0()
        .into_any_element()
    }
}

/// The line around what has the keyboard, this far inside.
pub(in crate::workbench) fn ring(gap: f32, cx: &App) -> Div {
    let color = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
    bar::outline(color).inset(gpui::px(gap))
}

pub(in crate::workbench) trait ByKey: Sized {
    /// Tab reaches this button, and Enter and Space press it. It has its click
    /// by then. In a toolbar the arrow keys reach it.
    fn by_key(self, app: &Workbench, cx: &App) -> Self;

    /// The same for what is also drawn where no keyboard goes, for example
    /// inside of a cell.
    fn by_key_in(self, app: Option<&Workbench>, cx: &App) -> Self {
        match app {
            Some(app) => self.by_key(app, cx),
            None => self,
        }
    }
}

impl ByKey for Stateful<Div> {
    fn by_key(self, app: &Workbench, cx: &App) -> Self {
        app.in_header(self, cx)
    }
}

impl Workbench {
    pub(in crate::workbench) fn sync_links(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // The other windows keep their focus, but no keys go there.
        if !self.leads(w, cx) {
            return;
        }
        self.parts.headings.clear();
        let links = &mut self.parts.links;
        links.bars.hold(links.focused(w));
        let at = w.focused(cx).filter(|_| w.last_input_was_keyboard());
        let new = at.as_ref().filter(|at| links.at.as_ref() != Some(at));
        let all = links.all.get_mut().iter();
        links.reached = new.and_then(|at| {
            let mut all = all.filter(|(_, focus)| *focus == at);
            all.next().map(|(id, _)| id.clone())
        });
        if new.is_some() {
            let button = links.reached.as_ref().filter(|id| links.bars.has(id));
            links.bars.tip = button.cloned();
        }
        let came = new.is_some();
        links.at = at;
        let empty = links.reached.as_deref().and_then(view::reached_group);
        if let Some(group) = empty.and_then(|id| self.groups.with_id(id)) {
            // It is the active one now, and has the menus and commands.
            cx.defer_here(w, move |app, w, cx| app.focus_group_at(group, w, cx));
        }
        if came {
            self.enter_notices(w);
        }
        let id = w.window_handle().window_id();
        if self.parts.links.lost.contains_key(&id) {
            return;
        }
        let lost = cx.on_focus_lost(w, |app, w, cx| {
            // A button is gone after someone used it, for example because its
            // view has content now. The view keeps the keyboard.
            let links = &app.parts.links;
            let Some(id) = links.focused(w) else {
                return;
            };
            let list = links.bars.list_of(&id);
            if let Some(focus) = list.or_else(|| w.focus_lost_restore_target(cx)) {
                w.focus(&focus, cx);
            }
        });
        self.parts.links.lost.insert(id, lost);
    }

    /// The menus, or the first button without them.
    pub(in crate::workbench) fn focus_title_bar(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.number_of(w).is_none() && self.focus_menus(w, cx) {
            return;
        }
        if let Some(id) = self.parts.links.first_in_title(w) {
            let focus = self.parts.links.focus(id, cx);
            w.focus(&focus, cx);
        }
    }

    /// Let Tab reach something that already reacts to a click. Enter and Space
    /// then do the same.
    pub(in crate::workbench) fn reachable(
        &self,
        id: impl Into<SharedString>,
        item: Stateful<Div>,
        cx: &App,
    ) -> Stateful<Div> {
        self.reach(id.into(), item, true, cx)
    }

    /// A button that can't be pressed now. It only keeps the keyboard.
    pub(in crate::workbench) fn resting(
        &self,
        id: impl Into<SharedString>,
        item: Stateful<Div>,
        cx: &App,
    ) -> Stateful<Div> {
        self.reach(id.into(), item, false, cx)
    }

    /// The same for one that is as wide as its view.
    pub(in crate::workbench) fn whole_line(
        &self,
        id: SharedString,
        item: Stateful<Div>,
        cx: &App,
    ) -> Stateful<Div> {
        let item = item.capture_any_mouse_down(|_, w, _| w.prevent_default());
        self.reach_with(id, item, (true, 0.), cx)
    }

    fn reach(&self, id: SharedString, item: Stateful<Div>, stop: bool, cx: &App) -> Stateful<Div> {
        // Around it, because many buttons have the same color. A row of a
        // list has no room for that.
        let gap = match self.parts.links.bars.row() {
            Some(_) => 0.,
            None => -3.,
        };
        self.reach_with(id, item, (stop, gap), cx)
    }

    fn reach_with(
        &self,
        id: SharedString,
        item: Stateful<Div>,
        (stop, gap): (bool, f32),
        cx: &App,
    ) -> Stateful<Div> {
        #[cfg(feature = "smoke")]
        view::roles::check_name(&id, &item);
        if let Some(title) = &mut *self.parts.links.title.borrow_mut() {
            title.push(id.clone());
        }
        let focus = self.parts.links.focus(id, cx).tab_stop(stop);
        let shown = self.parts.links.at.as_ref() == Some(&focus);
        item.track_focus(&focus).when(shown, |item| {
            (item.relative())
                .child(ring(gap, cx))
                .child(self.parts.links.mark())
        })
    }

    /// A button in the header of a view. A click leaves the keyboard where it
    /// is, as in Code OSS.
    pub(in crate::workbench) fn in_header(
        &self,
        mut item: Stateful<Div>,
        cx: &App,
    ) -> Stateful<Div> {
        let id = item.interactivity().element_id.as_ref();
        let id = id.map(header_id).unwrap_or_default();
        self.in_header_as(id, item, cx)
    }

    /// The same for one whose own id is not the only one like it.
    pub(in crate::workbench) fn in_header_as(
        &self,
        id: impl Into<SharedString>,
        item: Stateful<Div>,
        cx: &App,
    ) -> Stateful<Div> {
        let item = item.capture_any_mouse_down(|_, w, _| w.prevent_default());
        self.join_row(id.into(), item, cx)
    }

    /// A button of the toolbar that is being drawn, if there is one.
    pub(super) fn join_row(
        &self,
        id: SharedString,
        item: Stateful<Div>,
        cx: &App,
    ) -> Stateful<Div> {
        let tip = self.button_tip(&id, &item, cx);
        let stop = self.parts.links.bars.add(&id);
        self.reach(id, item, stop, cx).children(tip)
    }

    /// Whether a link has the keyboard. It may be longer than one row.
    pub(in crate::workbench) fn reached(&self, id: &SharedString) -> bool {
        let all = self.parts.links.all.borrow();
        self.parts.links.at.is_some() && all.get(id) == self.parts.links.at.as_ref()
    }

    /// Open a menu at the pointer, or below what has the keyboard.
    pub(in crate::workbench) fn open_menu(
        &self,
        about: &str,
        menu: NativeMenu,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = match w.last_input_was_keyboard() {
            true => self.parts.links.corner.get(),
            false => w.mouse_position(),
        };
        self.open_menu_at(about, menu, at, w, cx);
    }

    /// The same for a menu that a command can open from anywhere.
    pub(in crate::workbench) fn open_menu_of(
        &self,
        about: &str,
        menu: NativeMenu,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.parts.links.focused(w) {
            Some(_) => self.open_menu(about, menu, w, cx),
            None => self.open_menu_at(about, menu, w.mouse_position(), w, cx),
        }
    }

    pub(in crate::workbench) fn open_menu_at(
        &self,
        _about: &str,
        menu: NativeMenu,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(feature = "smoke")]
        if smoke::keeps_menu(_about, at) {
            return smoke::keep_items(&menu);
        }
        menu.show(at, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_knows_its_links() {
        let reached = Some("empty-view-box-1-3".into());
        let links = Links {
            reached,
            ..Default::default()
        };
        assert!(links.enters("empty-view-box-1") && links.enters("empty-view-box-1-3"));
        assert!(!links.enters("empty-view-box-2") && !links.enters("empty-view-box-1-"));
        assert!(!Links::default().enters("empty-view-box-1"));
    }
}
