//! Menus of a right click that the app draws itself, so that they look like
//! the rest of the window. `window.menuStyle` chooses between them and those
//! of the system.
use super::menu_bar::{Sheet, Trail, bound, line, selectable};
use super::*;
use gpui::{
    App, FocusHandle, Global, Keystroke, OwnedMenu, OwnedMenuItem, Pixels, Point, ScrollHandle,
    Subscription, WeakEntity, WindowId, deferred,
};
use std::{collections::HashMap, rc::Rc};

/// Above everything else in the window.
const TOP: usize = 40;

/// The windows that draw their menus, with the one that is open.
#[derive(Default)]
struct Drawn(HashMap<WindowId, Option<Entity<Popup>>>);

impl Global for Drawn {}

fn slot<'a>(w: &Window, cx: &'a App) -> Option<&'a Option<Entity<Popup>>> {
    let drawn = cx.try_global::<Drawn>()?;
    drawn.0.get(&w.window_handle().window_id())
}

/// Whether this window draws its menus.
pub(in crate::workbench) fn draws(w: &Window, cx: &App) -> bool {
    slot(w, cx).is_some()
}

/// A window says while it draws itself who draws its menus. This returns the
/// one that is open.
pub(in crate::workbench) fn sync(on: bool, w: &Window, cx: &mut App) -> Option<gpui::AnyElement> {
    let id = w.window_handle().window_id();
    if draws(w, cx) != on {
        // A closed window needs no place any more.
        let open: Vec<_> = cx.windows().iter().map(|w| w.window_id()).collect();
        let drawn = &mut cx.default_global::<Drawn>().0;
        drawn.retain(|id, _| open.contains(id));
        match on {
            true => drawn.insert(id, None),
            false => drawn.remove(&id),
        };
    }
    let popup = slot(w, cx)?.clone()?;
    Some(
        deferred(div().absolute().inset_0().child(popup))
            .with_priority(TOP)
            .into_any_element(),
    )
}

/// The workbench of which a window shows the whole or a part.
pub(in crate::workbench) fn workbench_of(w: &Window, cx: &App) -> Option<WeakEntity<Workbench>> {
    let root = w.root::<gpui_kit::base::Root>().flatten()?;
    match root.read(cx).view().clone().downcast::<Workbench>() {
        Ok(view) => Some(view.downgrade()),
        Err(view) => auxiliary::owner(view, cx),
    }
}

/// What the open menu shows, line by line.
#[cfg(feature = "smoke")]
pub(in crate::workbench) fn shown(w: &Window, cx: &App) -> Option<Vec<String>> {
    shown_in("", w, cx)
}

/// The same for the menu in it with this title.
#[cfg(feature = "smoke")]
pub(in crate::workbench) fn shown_in(title: &str, w: &Window, cx: &App) -> Option<Vec<String>> {
    let popup = slot(w, cx)?.as_ref()?.read(cx);
    let all = &popup.menus[0];
    let mut inner = all.items.iter().filter_map(|item| match item {
        OwnedMenuItem::Submenu(menu) if menu.name == title => Some(menu),
        _ => None,
    });
    let menu = if title.is_empty() { all } else { inner.next()? };
    let names = menu.items.iter().map(|item| match item {
        OwnedMenuItem::Separator => "-".to_owned(),
        item => menu_bar::label(item).to_owned(),
    });
    Some(names.collect())
}

/// The gray lines of the open menu, and those with a check mark.
#[cfg(feature = "smoke")]
pub(in crate::workbench) fn marks(w: &Window, cx: &App) -> Option<[Vec<String>; 2]> {
    let popup = slot(w, cx)?.as_ref()?.read(cx);
    let mut marks = [vec![], vec![]];
    for item in &popup.menus[0].items {
        if let OwnedMenuItem::Action {
            checked, disabled, ..
        } = item
        {
            let name = || menu_bar::label(item).to_owned();
            marks[0].extend(disabled.then(name));
            marks[1].extend(checked.then(name));
        }
    }
    Some(marks)
}

/// The selected item of the open menu, and where each level is.
#[cfg(feature = "smoke")]
pub(in crate::workbench) fn selected(
    w: &Window,
    cx: &App,
) -> Option<(String, Vec<gpui::Bounds<Pixels>>)> {
    let popup = slot(w, cx)?.as_ref()?.read(cx);
    let item = popup.trail.selected(&popup.menus);
    let name = item.map_or(String::new(), |item| menu_bar::label(item).to_owned());
    let places = popup.scrolls.iter().map(ScrollHandle::bounds);
    Some((name, places.collect()))
}

struct Popup {
    menus: Rc<[OwnedMenu]>,
    trail: Trail,
    at: Point<Pixels>,
    /// The keyboard stays in the text or the list that the menu is about, as
    /// with a menu of the system. Only a screen reader needs it here.
    focus: Option<FocusHandle>,
    back: Option<FocusHandle>,
    scrolls: Vec<ScrollHandle>,
    /// The window with the web pages that make room.
    owner: Option<WeakEntity<Workbench>>,
    _keys: Subscription,
    _away: Subscription,
}

/// What a key asks for.
enum Act {
    Stay,
    Close,
    Run(OwnedMenuItem),
}

pub(in crate::workbench) fn is_open(w: &Window, cx: &App) -> bool {
    slot(w, cx).is_some_and(Option::is_some)
}

pub(in crate::workbench) fn open(
    mut items: Vec<OwnedMenuItem>,
    at: Point<Pixels>,
    w: &mut Window,
    cx: &mut App,
) {
    while matches!(items.last(), Some(OwnedMenuItem::Separator)) {
        items.pop();
    }
    if items.is_empty() {
        return;
    }
    close(w, cx);
    let menu = OwnedMenu {
        name: translated("Context Menu"),
        items,
        disabled: false,
    };
    let id = w.window_handle().window_id();
    let back = w.focused(cx);
    let owner = workbench_of(w, cx);
    let focus = w.is_a11y_active().then(|| cx.focus_handle());
    let popup = cx.new(|cx| Popup {
        menus: Rc::new([menu]),
        trail: Trail {
            menu: 0,
            levels: vec![None],
        },
        at,
        focus: focus.clone(),
        back,
        scrolls: vec![],
        owner,
        // This comes before all shortcuts.
        _keys: cx.intercept_keystrokes(move |event, w, cx| {
            if w.window_handle().window_id() == id && key(&event.keystroke, w, cx) {
                w.prevent_default();
                cx.stop_propagation();
            }
        }),
        _away: cx.observe_window_activation(w, |_, w, cx| {
            if !w.is_window_active() {
                w.defer(cx, close);
            }
        }),
    });
    if let Some(focus) = &focus {
        w.focus(focus, cx);
    }
    cx.default_global::<Drawn>().0.insert(id, Some(popup));
    w.refresh();
}

/// If the keyboard was here, it goes back to where it was.
fn close(w: &mut Window, cx: &mut App) {
    let id = w.window_handle().window_id();
    let Some(popup) = slot(w, cx).cloned().flatten() else {
        return;
    };
    cx.global_mut::<Drawn>().0.insert(id, None);
    let popup = popup.read(cx);
    let had = (popup.focus.as_ref()).is_some_and(|focus| focus.is_focused(w));
    if let Some(back) = popup.back.clone().filter(|_| had) {
        w.focus(&back, cx);
    }
    w.refresh();
}

fn run(item: &OwnedMenuItem, w: &mut Window, cx: &mut App) {
    let OwnedMenuItem::Action { action, .. } = item else {
        return;
    };
    if !selectable(item) {
        return;
    }
    let action = action.boxed_clone();
    w.defer(cx, move |w, cx| {
        close(w, cx);
        // Dispatching needs the focus that comes back with the next frame.
        w.defer(cx, move |w, cx| w.dispatch_action(action, cx));
    });
}

/// A key while a menu is open. Returns whether nothing else may see it.
fn key(stroke: &Keystroke, w: &mut Window, cx: &mut App) -> bool {
    let Some(popup) = slot(w, cx).cloned().flatten() else {
        return false;
    };
    let act = match stroke.key.as_str() {
        // Alt goes on to the menu bar.
        "alt" => {
            close(w, cx);
            return false;
        }
        "shift" | "control" | "platform" | "function" => return false,
        _ if menu_key::opens(stroke) => Act::Close,
        _ if stroke.modifiers.control || stroke.modifiers.platform => Act::Stay,
        name => popup.update(cx, |popup, cx| popup.key(name, cx)),
    };
    // Whatever else looks at this key still finds the menu open.
    match act {
        Act::Stay => {}
        Act::Close => w.defer(cx, close),
        Act::Run(item) => run(&item, w, cx),
    }
    true
}

impl Popup {
    fn key(&mut self, key: &str, cx: &mut Context<Self>) -> Act {
        let menus = self.menus.clone();
        let trail = &mut self.trail;
        let nested = matches!(trail.selected(&menus), Some(OwnedMenuItem::Submenu(_)));
        let deep = trail.levels.len() > 1;
        let chosen = |trail: &Trail| match trail.selected(&menus) {
            Some(item) => Act::Run(item.clone()),
            None => Act::Stay,
        };
        match key {
            "escape" | "left" if deep => {
                trail.levels.pop();
            }
            "escape" | "tab" => return Act::Close,
            "right" | "enter" | "space" if nested => trail.enter(&menus),
            "enter" | "space" => return chosen(trail),
            "down" | "up" | "home" | "end" => trail.walk(&menus, key),
            key => {
                let mut letters = key.chars();
                let (Some(letter), None) = (letters.next(), letters.next()) else {
                    return Act::Stay;
                };
                if trail.jump(&menus, letter) {
                    return chosen(trail);
                }
            }
        }
        self.trail
            .reveal(&menus, |level| self.scrolls.get(level).cloned());
        cx.notify();
        Act::Stay
    }

    fn sheet(
        &self,
        menu: &OwnedMenu,
        level: usize,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let sheet = Sheet {
            menu,
            level,
            levels: &self.trail.levels,
            scroll: self.scrolls.get(level).cloned().unwrap_or_default(),
            cutout: self.owner.clone().and_then(cutout),
        };
        sheet.draw(
            w,
            cx,
            |item, ix, selected, cx| self.row(item, level, ix, selected, w, cx),
            |menu, cx| self.sheet(menu, level + 1, w, cx),
        )
    }

    fn row(
        &self,
        item: &OwnedMenuItem,
        level: usize,
        ix: usize,
        selected: bool,
        w: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let (keys, checked) = match item {
            OwnedMenuItem::Action {
                action, checked, ..
            } => {
                let owner = self.owner.as_ref().and_then(WeakEntity::upgrade);
                let (action, from) = (action.as_ref(), self.back.as_ref());
                let keys = match owner {
                    Some(owner) => owner.read(cx).menu_keys(action, from, w, cx),
                    None => bound(action, from, w, cx),
                };
                (keys, *checked)
            }
            _ => (String::new(), false),
        };
        let state = (selectable(item), checked);
        let clicked = item.clone();
        line(item, (level, ix), selected, state, keys, cx)
            .when(self.trail.row() == Some((level, ix)), |s| {
                s.aria_active_descendant()
            })
            .on_hover(cx.listener(move |popup, over: &bool, _, cx| {
                if *over && popup.trail.point(&popup.menus, level, ix) {
                    // Another submenu begins at its top.
                    popup.scrolls.truncate(level + 1);
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, |_, w, cx| {
                w.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_up(MouseButton::Left, move |_, w, cx| {
                cx.stop_propagation();
                run(&clicked, w, cx);
            })
            .into_any_element()
    }
}

impl Render for Popup {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.scrolls
            .resize_with(self.trail.levels.len(), Default::default);
        let menus = self.menus.clone();
        let menu = self.sheet(&menus[0], 0, w, cx);
        let here = gpui::Bounds::new(self.at, Default::default());
        div()
            .id("popup-menu")
            .absolute()
            .inset_0()
            .occlude()
            .role(Role::Group)
            .when_some(self.focus.as_ref(), |s, focus| s.track_focus(focus))
            // A press anywhere else closes the menu and does nothing more.
            .on_any_mouse_down(|_, w, cx| {
                w.prevent_default();
                cx.stop_propagation();
                w.defer(cx, close);
            })
            // Without room below or to the right it goes to the other side.
            .child(
                gpui::anchored()
                    .attach(here, gpui::Anchor::BottomRight)
                    .snap_to_window_with_margin(px(4.))
                    .child(menu),
            )
    }
}
