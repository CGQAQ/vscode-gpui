//! Toolbars: buttons beside each other are one stop for Tab, and the arrow
//! keys go from one to the next. The chosen row of a list has one too.
use super::*;
use crate::workbench::{
    locale::phrase,
    view::roles::{Spoken as _, name_of},
};
use gpui::{
    Div, InteractiveElement, Keystroke, Role, Stateful, Styled, anchored, deferred, div, px,
    relative,
};
use gpui_kit::component::ActiveTheme as _;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

pub(crate) const CONTEXT: &str = "Toolbar";

#[derive(Default)]
struct Bar {
    /// Its buttons, as they were drawn last.
    ids: Vec<SharedString>,
    /// The one that Tab goes to: the first, or the one that was used last.
    stop: Option<SharedString>,
    /// The one that was used last. It can be off or away for a moment.
    used: Option<SharedString>,
    /// The list, if these are the buttons of a row, and what names the row.
    list: Option<FocusHandle>,
    row: String,
    /// A view that moved leaves its buttons in an older one.
    turn: usize,
}

impl Bar {
    /// Whether the button that was used last is there again.
    fn returns(&self) -> bool {
        self.stop != self.used && self.used.as_ref().is_some_and(|id| self.ids.contains(id))
    }

    fn next(&self, at: usize, key: &str) -> Option<usize> {
        let last = self.ids.len().checked_sub(1).filter(|last| *last > 0)?;
        Some(match key {
            "left" => at.checked_sub(1).unwrap_or(last),
            "right" if at == last => 0,
            "right" => at + 1,
            "home" => 0,
            "end" => last,
            _ => return None,
        })
    }
}

#[derive(Default)]
pub(in crate::workbench) struct Bars {
    all: RefCell<HashMap<SharedString, Bar>>,
    /// Those that are being drawn, the inner one last.
    drawn: RefCell<Vec<SharedString>>,
    turns: Cell<usize>,
    /// The button that Tab would go to is gone. The next frame has another.
    gone: Cell<bool>,
    /// The button that says its name without the pointer.
    pub tip: Option<SharedString>,
    /// The button with the keyboard, and the row that it was in at first.
    held: Option<(SharedString, String)>,
    /// The list of that row.
    used: Option<FocusHandle>,
}

/// While it is there, new buttons belong to its toolbar.
pub(in crate::workbench) struct Drawing<'a>(Option<&'a Bars>);

impl Drop for Drawing<'_> {
    fn drop(&mut self) {
        if let Some(bars) = self.0 {
            bars.end();
        }
    }
}

impl Drawing<'_> {
    /// `item` holds the buttons. What is around it gets no Enter and no Space
    /// from them.
    pub fn close<E: InteractiveElement>(self, item: E, cx: &mut Context<Workbench>) -> E {
        let Some(bars) = self.0 else {
            return item;
        };
        drop(self);
        if bars.gone.take() {
            let app = cx.entity();
            cx.defer(move |cx| app.update(cx, |_, cx| cx.notify()));
        }
        holds_presses(item.key_context(CONTEXT))
    }
}

/// What is around `item` gets no Enter and no Space from its buttons.
pub(in crate::workbench) fn holds_presses<E: InteractiveElement>(item: E) -> E {
    item.on_key_down(|event, _, cx| {
        let key = &event.keystroke;
        if !key.modifiers.modified() && matches!(&*key.key, "enter" | "space") {
            cx.stop_propagation();
        }
    })
}

/// A toolbar in what is also drawn where no keyboard goes.
pub(in crate::workbench) fn tool_row_in(
    app: Option<&Workbench>,
    name: String,
    about: &str,
    cx: &mut Context<Workbench>,
    build: impl FnOnce(&mut Context<Workbench>) -> Div,
) -> Stateful<Div> {
    match app {
        Some(app) => app.tool_row(name, about, cx, build),
        None => build(cx).id(name),
    }
}

impl Bars {
    fn draw(&self, name: SharedString, list: Option<FocusHandle>, row: String) -> Drawing<'_> {
        let mut all = self.all.borrow_mut();
        let bar = all.entry(name.clone()).or_default();
        bar.stop.take_if(|stop| !bar.ids.contains(stop));
        if bar.returns() {
            bar.stop = bar.used.clone();
        }
        bar.ids.clear();
        (bar.list, bar.row) = (list, row);
        self.turns.set(self.turns.get() + 1);
        bar.turn = self.turns.get();
        self.drawn.borrow_mut().push(name);
        Drawing(Some(self))
    }

    fn end(&self) {
        let name = self.drawn.borrow_mut().pop();
        let all = self.all.borrow();
        let bar = name.and_then(|name| all.get(&name));
        let is_gone = |bar: &Bar| bar.stop.as_ref().is_some_and(|at| !bar.ids.contains(at));
        if bar.is_some_and(|bar| is_gone(bar) || bar.returns()) {
            self.gone.set(true);
        }
    }

    /// The name and the list of the row that is being drawn.
    pub fn row(&self) -> Option<(SharedString, FocusHandle)> {
        let name = self.drawn.borrow().last()?.clone();
        let list = self.all.borrow().get(&name)?.list.clone()?;
        Some((name, list))
    }

    /// Whether Tab stops at this button. Outside of toolbars it always does.
    pub fn add(&self, id: &SharedString) -> bool {
        let drawn = self.drawn.borrow();
        let Some(name) = drawn.last() else {
            return true;
        };
        let mut all = self.all.borrow_mut();
        let bar = all.entry(name.clone()).or_default();
        bar.ids.push(id.clone());
        match &bar.stop {
            Some(stop) => stop == id,
            None => bar.ids.len() == 1,
        }
    }

    /// Before a new frame: `id` has the keyboard.
    pub fn hold(&mut self, id: Option<SharedString>) {
        if self.held.as_ref().map(|(held, _)| held) == id.as_ref() {
            return;
        }
        self.used = id.as_ref().and_then(|id| self.list_of(id));
        self.held = id.map(|id| {
            let all = self.all.borrow();
            let bars = all.values().filter(|bar| bar.ids.contains(&id));
            let row = bars.max_by_key(|bar| bar.turn).map(|bar| bar.row.clone());
            (id, row.unwrap_or_default())
        });
    }

    /// Whether the button with the keyboard is about to be one of another row.
    fn moves(&self, id: &SharedString) -> bool {
        let held = self.held.as_ref().filter(|(held, _)| held == id);
        let (drawn, all) = (self.drawn.borrow(), self.all.borrow());
        let bar = drawn.last().and_then(|name| all.get(name));
        held.zip(bar).is_some_and(|((_, row), bar)| bar.row != *row)
    }

    /// Whether a button in a row of this list has the keyboard.
    pub fn uses(&self, list: &FocusHandle) -> bool {
        self.used.as_ref() == Some(list)
    }

    pub fn has(&self, id: &SharedString) -> bool {
        self.all.borrow().values().any(|bar| bar.ids.contains(id))
    }

    /// The toolbar that a button is in.
    pub fn bar_of(&self, id: &SharedString) -> Option<SharedString> {
        let all = self.all.borrow();
        let bars = all.iter().filter(|(_, bar)| bar.ids.contains(id));
        let (name, _) = bars.max_by_key(|(_, bar)| bar.turn)?;
        Some(name.clone())
    }

    /// The list of a button that is in a row.
    pub fn list_of(&self, id: &SharedString) -> Option<FocusHandle> {
        let all = self.all.borrow();
        let bars = all.values().filter(|bar| bar.ids.contains(id));
        bars.max_by_key(|bar| bar.turn)?.list.clone()
    }

    /// The button that a key goes to. Tab comes back to it from then on.
    fn go(&self, id: &SharedString, key: &str) -> Option<SharedString> {
        let mut all = self.all.borrow_mut();
        let bars = all.values_mut().filter(|bar| bar.ids.contains(id));
        let bar = bars.max_by_key(|bar| bar.turn)?;
        let at = bar.ids.iter().position(|one| one == id)?;
        let next = bar.ids[bar.next(at, key)?].clone();
        bar.stop = Some(next.clone());
        bar.used = bar.stop.clone();
        Some(next)
    }
}

#[cfg(feature = "smoke")]
impl Bars {
    /// The toolbar whose name begins like this, and its buttons.
    pub fn like(&self, start: &str) -> Vec<(String, Vec<String>)> {
        let all = self.all.borrow();
        let bars = all.iter().filter(|(name, bar)| {
            // Those that are not drawn any more have an older turn.
            name.starts_with(start) && !bar.ids.is_empty()
        });
        let newest = bars.max_by_key(|(_, bar)| bar.turn);
        let ids = |bar: &Bar| bar.ids.iter().map(ToString::to_string).collect();
        (newest.into_iter())
            .map(|(name, bar)| (name.to_string(), ids(bar)))
            .collect()
    }

    pub fn ids(&self, name: &str) -> Vec<String> {
        let all = self.all.borrow();
        let ids = all.get(name).into_iter().flat_map(|bar| &bar.ids);
        ids.map(ToString::to_string).collect()
    }
}

/// What happens to a key while a button has the keyboard.
pub(in crate::workbench) enum Pressed {
    /// The toolbar used it.
    Done,
    /// It is only for the button.
    Button,
    /// It goes its usual way.
    Other,
}

impl Workbench {
    /// The buttons that `in_header` and `on_bar` make in `build` are one stop
    /// for Tab. `about` is the view that they belong to.
    pub(in crate::workbench) fn tool_row(
        &self,
        name: impl Into<SharedString>,
        about: &str,
        cx: &mut Context<Self>,
        build: impl FnOnce(&mut Context<Self>) -> Div,
    ) -> Stateful<Div> {
        let name = name.into();
        let title = phrase(&format!("{about} actions")).into_owned();
        let id = SharedString::from(format!("toolbar-{name}"));
        let drawing = self.parts.links.bars.draw(name, None, String::new());
        let bar = build(cx);
        drawing.close(bar, cx).id(id).named(Role::Toolbar, title)
    }

    /// The buttons that `in_row` makes until this is closed. They only get the
    /// keyboard in the chosen row, where `list` is what has it now. Tab goes
    /// from the list to them. `row` names the row while others come and go.
    pub(in crate::workbench) fn row_buttons(
        &self,
        name: impl Into<SharedString>,
        list: Option<&FocusHandle>,
        row: &impl std::fmt::Debug,
    ) -> Drawing<'_> {
        let Some(list) = list else {
            return Drawing(None);
        };
        let (bars, row) = (&self.parts.links.bars, format!("{row:?}"));
        bars.draw(name.into(), Some(list.clone()), row)
    }

    /// `id` is the same in every row. So Tab goes to the button that was used
    /// last, also in another row.
    pub(in crate::workbench) fn in_row(
        &self,
        id: impl std::fmt::Display,
        button: Stateful<Div>,
        cx: &App,
    ) -> Stateful<Div> {
        let Some((_, list)) = self.parts.links.bars.row() else {
            return button;
        };
        // A click leaves the keyboard in the list.
        let button = button.capture_any_mouse_down(move |_, w, cx| {
            w.prevent_default();
            w.focus(&list, cx);
        });
        self.in_this_row(id, button, cx)
    }

    /// The same for a row with a text. A click leaves the keyboard there.
    pub(in crate::workbench) fn beside_text(
        &self,
        id: impl std::fmt::Display,
        button: Stateful<Div>,
        cx: &App,
    ) -> Stateful<Div> {
        let button = button.capture_any_mouse_down(|_, w, _| w.prevent_default());
        self.in_this_row(id, button, cx)
    }

    fn in_this_row(
        &self,
        id: impl std::fmt::Display,
        button: Stateful<Div>,
        cx: &App,
    ) -> Stateful<Div> {
        let Some((bar, _)) = self.parts.links.bars.row() else {
            return button;
        };
        let id = SharedString::from(format!("{bar}-{id}"));
        if self.parts.links.bars.moves(&id) {
            // The list chose another row by itself. Without its button the
            // keyboard goes back to the list, so that a second Enter does
            // nothing to a row that nobody asked for.
            self.parts.links.bars.add(&id);
            return button;
        }
        self.join_row(id, button, cx)
    }

    /// Whether a list or a button in one of its rows has the keyboard.
    pub(in crate::workbench) fn list_has_keys(&self, list: &FocusHandle, w: &Window) -> bool {
        let links = &self.parts.links;
        let button = || links.focused(w).and_then(|id| links.bars.list_of(&id));
        list.is_focused(w) || button().as_ref() == Some(list)
    }

    /// The name of a button that the keyboard came to. Many have only an icon.
    pub(super) fn button_tip(
        &self,
        id: &SharedString,
        button: &Stateful<Div>,
        cx: &App,
    ) -> Option<Div> {
        (self.parts.links.bars.tip.as_ref() == Some(id)).then(|| {
            // It looks like the tooltip that the mouse gets.
            let theme = cx.theme();
            let tip = (div().px_2().py_0p5().border_1().shadow_md().text_sm())
                .whitespace_nowrap()
                .rounded(theme.radius)
                .bg(theme.popover)
                .border_color(theme.border)
                .text_color(theme.popover_foreground)
                .child(name_of(button));
            let place = div().absolute().left_0().top(relative(1.)).mt(px(6.));
            let tip = anchored().snap_to_window_with_margin(px(4.)).child(tip);
            place.child(deferred(tip).with_priority(2))
        })
    }

    pub(in crate::workbench) fn toolbar_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Pressed {
        let links = &mut self.parts.links;
        if links.bars.tip.take().is_some() {
            cx.notify();
        }
        let Some(id) = links.focused(w).filter(|id| links.bars.has(id)) else {
            return Pressed::Other;
        };
        let held = key.modifiers.modified();
        match &*key.key {
            "enter" | "space" if !held => return Pressed::Button,
            "tab" | "shift" | "control" | "alt" | "platform" | "function" => {
                return Pressed::Other;
            }
            _ => {}
        }
        if !held && let Some(next) = links.bars.go(&id, &key.key) {
            let focus = links.focus(next, cx);
            w.focus(&focus, cx);
            cx.notify();
            return Pressed::Done;
        }
        // Everything else is for the list.
        let Some(list) = links.bars.list_of(&id) else {
            return Pressed::Other;
        };
        cx.notify();
        if key.key == "escape" && !held {
            // Later, or the list would take this key as well.
            w.defer(cx, move |w, cx| w.focus(&list, cx));
            return Pressed::Done;
        }
        w.focus(&list, cx);
        Pressed::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where Tab stops, and whether the last stop is gone.
    fn drawn(bars: &Bars, ids: &[&'static str]) -> (Vec<bool>, bool) {
        let drawing = bars.draw("bar".into(), None, String::new());
        let stops = ids.iter().map(|id| bars.add(&SharedString::from(*id)));
        let stops = stops.collect();
        drop(drawing);
        (stops, bars.gone.take())
    }

    #[test]
    fn tab_stops_once_and_the_arrows_go_round() {
        let bars = Bars::default();
        let three = ["a", "b", "c"];
        assert_eq!(drawn(&bars, &three), (vec![true, false, false], false));
        for (from, key, to) in [
            ("a", "left", Some("c")),
            ("c", "right", Some("a")),
            ("a", "right", Some("b")),
            ("b", "end", Some("c")),
            ("c", "home", Some("a")),
            ("a", "down", None),
            ("d", "right", None),
        ] {
            let next = bars.go(&from.into(), key);
            assert_eq!(next, to.map(SharedString::from), "{from} {key}");
        }
        bars.go(&"a".into(), "right");
        assert_eq!(drawn(&bars, &three), (vec![false, true, false], false));
        assert_eq!(drawn(&bars, &["a", "c"]), (vec![false, false], true));
        assert_eq!(drawn(&bars, &["a", "c"]), (vec![true, false], false));
    }

    #[test]
    fn a_view_that_moved_has_the_buttons_of_its_new_place() {
        let bars = Bars::default();
        for (name, ids) in [("side", vec!["a", "b"]), ("panel", vec!["a", "c"])] {
            let drawing = bars.draw(name.into(), None, String::new());
            for id in ids {
                bars.add(&id.into());
            }
            drop(drawing);
        }
        assert_eq!(bars.go(&"a".into(), "right"), Some("c".into()));
    }

    #[test]
    fn a_button_that_comes_to_another_row_moves() {
        let mut bars = Bars::default();
        let id = SharedString::from("a");
        let frame = |bars: &Bars, row: &str| {
            let _drawing = bars.draw("bar".into(), None, row.into());
            bars.add(&id);
            bars.moves(&id)
        };
        assert!(!frame(&bars, "one"));
        bars.hold(Some(id.clone()));
        // A frame can draw a row twice.
        for (row, moves) in [("one", false), ("two", true), ("two", true)] {
            assert_eq!(frame(&bars, row), moves, "{row}");
            bars.hold(Some(id.clone()));
        }
        // The list had the keyboard, and Tab went to the button again.
        bars.hold(None);
        bars.hold(Some(id.clone()));
        assert!(!frame(&bars, "two"));
    }

    #[test]
    fn a_single_button_leaves_the_arrows_to_others() {
        let bars = Bars::default();
        drawn(&bars, &["a"]);
        assert_eq!(bars.go(&"a".into(), "right"), None);
        // Outside of a toolbar every button is a stop.
        assert!(bars.add(&"b".into()) && !bars.has(&"b".into()));
    }
}
