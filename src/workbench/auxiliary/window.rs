//! The native window around groups of the workbench.
use super::*;
use gpui::{
    AnyElement, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels,
    div, prelude::*, rgb,
};

/// The root of the window.
pub(super) struct Frame {
    owner: WeakEntity<Workbench>,
    id: u64,
    fit: frame::Fit,
    edge: frame::border::Edge,
}

/// The workbench of which a window shows a part.
pub(in crate::workbench) fn owner(view: gpui::AnyView, cx: &App) -> Option<WeakEntity<Workbench>> {
    let frame = view.downcast::<Frame>().ok()?;
    Some(frame.read(cx).owner.clone())
}

/// Remember where a window is after a change.
pub(super) fn follow(
    owner: WeakEntity<Workbench>,
    id: u64,
) -> impl Fn(&mut Window, &mut App) + 'static {
    move |w, cx| {
        let placement = Placement::capture(w, cx);
        let _ = owner.update(cx, |app, cx| {
            if let Some(peer) = app.auxiliary.peer_mut(id) {
                peer.placement = placement;
                cx.notify();
            }
        });
    }
}

impl Frame {
    pub fn new(
        owner: WeakEntity<Workbench>,
        id: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        sites::settle(owner.clone(), w, cx);
        let app = owner.clone();
        w.on_window_should_close(cx, move |w, cx| {
            // The workbench closes the window itself.
            app.update(cx, |app, cx| app.leave_window(id, false, w, cx))
                .is_err()
        });
        let moved = follow(owner.clone(), id);
        cx.observe_window_bounds(w, move |_, w, cx| moved(w, cx))
            .detach();
        cx.observe_window_activation(w, |view, w, cx| {
            let _ = (view.owner).update(cx, |app, cx| app.window_activated(view.id, w, cx));
        })
        .detach();
        cx.observe_global::<theme::Active>(|_, cx| cx.notify())
            .detach();
        // The system can close it without a question.
        let app = owner.clone();
        cx.on_release(move |_, cx| {
            cx.defer(move |cx| {
                let _ = app.update_here(cx, |app, w, cx| {
                    if app.auxiliary.peer(id).is_some() {
                        app.leave_window(id, false, w, cx);
                    }
                });
            });
        })
        .detach();
        w.set_window_title(frame::APP);
        Self {
            owner,
            id,
            fit: Default::default(),
            edge: Default::default(),
        }
    }
}

impl Render for Frame {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        bound::draws(w, cx);
        let id = self.id;
        let shown = self.owner.update(cx, |app, cx| {
            let view = app.window_view(id, w, cx);
            (view, app.frame.zoom(), app.frame.border)
        });
        let Ok((view, zoom, border)) = shown else {
            return div();
        };
        self.fit.sync(zoom, w, cx, |view| &mut view.fit);
        self.edge.sync(border, w, cx);
        let colors = theme::palette(cx);
        div().size_full().bg(rgb(colors.editor)).children(view)
    }
}

/// Lists and scroll areas ask for their rows after the view was built. They
/// get the same picture of the workbench then.
pub(in crate::workbench) struct Seen {
    owner: WeakEntity<Workbench>,
    window: u64,
    child: AnyElement,
}

impl Seen {
    pub fn new(owner: WeakEntity<Workbench>, window: u64, child: impl IntoElement) -> Self {
        Self {
            owner,
            window,
            child: child.into_any_element(),
        }
    }

    fn within<R>(&mut self, cx: &mut App, run: impl FnOnce(&mut AnyElement, &mut App) -> R) -> R {
        let look = self.owner.update(cx, |app, _| app.look_at(self.window));
        let outcome = run(&mut self.child, cx);
        if let Ok(look) = look {
            let _ = self.owner.update(cx, |app, _| app.look_back(look));
        }
        outcome
    }
}

impl Element for Seen {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.within(cx, |child, cx| child.request_layout(w, cx)), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        self.within(cx, |child, cx| {
            child.prepaint(w, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        self.within(cx, |child, cx| child.paint(w, cx));
    }
}

impl Workbench {
    /// Name a window after its active editor.
    pub(in crate::workbench) fn name_window(&mut self, id: u64, w: &mut Window, cx: &App) {
        let title = self.window_title(self.active, w, cx);
        let Some(peer) = self.auxiliary.peer_mut(id).filter(|p| p.title != title) else {
            return;
        };
        w.set_window_title(&title);
        peer.title = title;
    }

    fn window_activated(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        let active = w.is_window_active();
        let windows = &mut self.auxiliary.windows;
        let Some(at) = windows.iter().position(|peer| peer.id == id) else {
            return;
        };
        windows[at].active = active;
        windows[at].placement.focused = active;
        if active {
            windows[at..].rotate_left(1);
            self.close_list(|asked| asked != id, w, cx);
            if self.groups.front_window() != id && !self.groups.groups_in(id).is_empty() {
                self.focus_group_at(self.groups.chosen_in(id), w, cx);
            }
        } else {
            self.leave_shortcuts(w, cx);
            self.save_when_left(cx);
        }
        self.report_focus(w);
        cx.notify();
    }

    /// A list or question closes when its window goes or loses the keyboard.
    pub(super) fn close_list(
        &mut self,
        ends: impl FnOnce(u64) -> bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picker.is_some() && ends(self.auxiliary.asked) {
            // What had the keyboard before is in the other window.
            self.parts.previous = None;
            self.click_beside(w, cx);
        }
    }

    /// The main window has the keyboard again, and its groups are the active
    /// ones. A list or a question there still asks about the other window.
    pub(in crate::workbench) fn main_window_activated(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_list(|asked| asked != MAIN, w, cx);
        if self.groups.front_window() == MAIN || self.picker.is_some() {
            return;
        }
        let group = self.groups.chosen_in(MAIN);
        let parts = &self.parts;
        let parts = [&parts.primary, &parts.secondary, &parts.panel];
        if !parts.iter().any(|part| part.contains_focused(w, cx)) {
            return self.focus_group_at(group, w, cx);
        }
        // The view keeps the keyboard, and what it shows stays where it is.
        self.groups.select_group(group);
        self.active = self.groups.selected(group).unwrap_or(NO_EDITOR);
        self.promote_linked(self.active, w, cx);
        self.sync_panels();
        self.request_custom_outline();
        self.tell_active();
        self.refresh_highlights(true, cx);
        cx.notify();
    }
}
