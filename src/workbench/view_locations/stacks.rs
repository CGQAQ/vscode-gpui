//! Views of extensions that share a place in a side bar or in the panel. An extension names
//! the container of each view. A view that was moved away has its own place.
use super::*;
use anyhow::Result;
use gpui::{App, Bounds, Pixels, Point};
use std::{cell::RefCell, collections::HashMap, fs, path::Path, rc::Rc};

/// The least height of a view with its header, next to other views.
const LEAST: f32 = 80.;
/// The least width of a view beside others.
pub(in crate::workbench) const LEAST_WIDTH: f32 = 222.;

/// What the user changed about a view. The folder keeps it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Shape {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    collapsed: Option<bool>,
    /// Its share of the room that the open views have.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    share: Option<f32>,
}

/// The views behind one icon of the activity bar, or one tab.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Stack {
    pub id: String,
    pub views: Vec<String>,
}

pub(in crate::workbench) struct Focus {
    pub head: FocusHandle,
    pub body: FocusHandle,
}

/// The edge between two open views follows the pointer.
struct Drag {
    views: [String; 2],
    shares: [f32; 2],
    sizes: [f32; 2],
    /// Views in a wide panel stand side by side.
    across: bool,
    from: f32,
}

#[derive(Default)]
pub(in crate::workbench) struct Panes {
    pub(super) focus: HashMap<String, Focus>,
    /// The view under the pointer and the one with the keyboard.
    pub pointed: Option<String>,
    pub focused: Option<String>,
    /// The view whose header has the keyboard.
    pub head: Option<String>,
    /// Where each view was last drawn.
    pub bounds: Rc<RefCell<HashMap<String, Bounds<Pixels>>>>,
    drag: Option<Drag>,
    pub strip: view::strip::Strip,
}

impl Panes {
    pub fn point(&mut self, view: &str, hovered: bool) {
        if hovered {
            self.pointed = Some(view.to_owned());
        } else if self.pointed.as_deref() == Some(view) {
            self.pointed = None;
        }
    }

    pub fn focus(&self, view: &str) -> Option<&Focus> {
        self.focus.get(view)
    }

    pub(super) fn add(&mut self, view: &str, cx: &App) {
        self.focus.entry(view.to_owned()).or_insert_with(|| Focus {
            head: cx.focus_handle().tab_stop(true),
            body: cx.focus_handle().tab_stop(true),
        });
    }
}

/// Both views keep the room they have together.
fn divide(shares: [f32; 2], sizes: [f32; 2], least: f32, moved: f32) -> [f32; 2] {
    let room = sizes[0] + sizes[1];
    if room < 2. * least {
        return shares;
    }
    let first = (sizes[0] + moved).clamp(least, room - least);
    let sum = shares[0] + shares[1];
    [sum * first / room, sum * (room - first) / room]
}

impl Locations {
    fn container_of(&self, record: &Record) -> Option<&host::ViewContainer> {
        let id = record.view.container.as_deref()?;
        self.container(id)
    }

    /// The container of a view that is still where its extension put it.
    fn home(&self, record: &Record) -> Option<&host::ViewContainer> {
        (!self.away(record))
            .then(|| self.container_of(record))
            .flatten()
    }

    /// The place of a view: a container, or itself.
    pub fn place(&self, id: &str) -> String {
        if let Some(container) = self.within(id).and_then(Builtin::container) {
            return container.to_owned();
        }
        let home = self.record(id).and_then(|record| self.home(record));
        home.map_or(id, |container| &container.id).to_owned()
    }

    pub fn container(&self, stack: &str) -> Option<&host::ViewContainer> {
        (self.containers.iter()).find(|container| container.id == stack)
    }

    /// The container that a moved view came from.
    pub fn origin(&self, view: &str) -> Option<&host::ViewContainer> {
        self.container_of(self.record(view)?)
    }

    pub fn moved_away(&self, view: &str) -> bool {
        self.record(view).is_some_and(|record| self.away(record))
    }

    pub fn stacks(&self, side: Side) -> Vec<Stack> {
        let here = |record: &&Record| self.current(record) == side;
        let mut stacks: Vec<_> = (self.containers.iter())
            .map(|container| Stack {
                id: container.id.clone(),
                views: (self.available.iter().filter(here))
                    .filter(|record| self.place(&record.key.id) == container.id)
                    .map(|record| record.key.id.clone())
                    .collect(),
            })
            .filter(|stack| !stack.views.is_empty())
            .collect();
        let alone = (self.available.iter().filter(here))
            .filter(|record| self.home(record).is_none())
            .filter(|record| self.within(&record.key.id).is_none())
            .map(|record| Stack::alone(&record.key.id));
        stacks.extend(alone);
        stacks
    }

    pub fn hidden(&self, view: &str) -> bool {
        let usual = || self.record(view).is_some_and(|record| record.view.hidden);
        self.hidden.get(view).copied().unwrap_or_else(usual)
    }

    pub fn shown(&self, stack: &Stack) -> Vec<String> {
        (stack.views.iter().filter(|view| !self.hidden(view)))
            .cloned()
            .collect()
    }

    pub fn collapsed(&self, view: &str) -> bool {
        let usual = self
            .record(view)
            .is_some_and(|record| record.view.collapsed);
        let shape = self.shapes.get(view);
        shape.and_then(|shape| shape.collapsed).unwrap_or(usual)
    }

    pub fn collapse(&mut self, view: &str, collapsed: bool) {
        let shape = self.shapes.entry(view.to_owned()).or_default();
        shape.collapsed = Some(collapsed);
    }

    pub fn share(&self, view: &str) -> f32 {
        let usual = self.record(view).and_then(|record| record.view.size);
        let shape = self.shapes.get(view);
        (shape.and_then(|shape| shape.share).or(usual))
            .filter(|share| share.is_finite() && *share > 0.)
            .unwrap_or_else(|| Builtin::with_content(view).map_or(1., Builtin::share))
    }

    /// Views with content. One view alone has no header that could close it.
    pub fn open(&self, stack: &Stack) -> Vec<String> {
        let mut views = self.shown(stack);
        if views.len() > 1 || Builtin::named(&stack.id).is_some() {
            views.retain(|view| !self.collapsed(view));
        }
        views
    }

    /// The view that gets the keyboard when someone opens the stack.
    pub fn entry(&self, stack: &Stack) -> Option<String> {
        let open = self.open(stack);
        let last = self.recent.get(&stack.id);
        (last.filter(|view| open.contains(view)).or(open.first()))
            .cloned()
            .or_else(|| self.shown(stack).into_iter().next())
            .or_else(|| stack.views.first().cloned())
    }

    fn start_drag(&mut self, views: [String; 2], across: bool, from: Point<Pixels>) {
        let shares = [0, 1].map(|ix| self.share(&views[ix]));
        let bounds = self.panes.bounds.borrow();
        let size = |bounds: &Bounds<Pixels>| match across {
            true => f32::from(bounds.size.width),
            false => f32::from(bounds.size.height),
        };
        let sizes = [0, 1].map(|ix| bounds.get(&views[ix]).map_or(0., size));
        self.panes.drag = Some(Drag {
            views,
            shares,
            sizes,
            across,
            from: f32::from(if across { from.x } else { from.y }),
        });
    }

    fn move_drag(&mut self, to: Point<Pixels>) {
        let Some(drag) = &self.panes.drag else {
            return;
        };
        let (to, least) = match drag.across {
            true => (to.x, LEAST_WIDTH),
            false => (to.y, LEAST),
        };
        let moved = f32::from(to) - drag.from;
        let shares = divide(drag.shares, drag.sizes, least, moved);
        for (view, share) in drag.views.iter().zip(shares) {
            self.shapes.entry(view.clone()).or_default().share = Some(share);
        }
    }
}

impl Stack {
    pub fn alone(view: &str) -> Self {
        Self {
            id: view.to_owned(),
            views: vec![view.to_owned()],
        }
    }

    fn has(&self, view: &str) -> bool {
        self.views.iter().any(|other| other == view)
    }
}

impl Workbench {
    /// The extension view that a side bar or the panel shows, or comes back to.
    pub(in crate::workbench) fn side_view(&self, side: Side) -> Option<&str> {
        match side {
            Side::Primary => {
                (self.view_locations.primary.as_deref()).filter(|_| self.sidebar == Sidebar::Views)
            }
            Side::Secondary => self.secondary.selected.as_deref(),
            Side::Panel => {
                (self.view_locations.panel.as_deref()).filter(|_| self.bottom == Bottom::Views)
            }
        }
    }

    fn choose_view(&mut self, side: Side, view: Option<String>) {
        match side {
            Side::Primary => self.view_locations.primary = view,
            Side::Secondary => self.secondary.selected = view,
            Side::Panel => self.view_locations.panel = view,
        }
    }

    pub(in crate::workbench) fn side_open(&self, side: Side) -> bool {
        match side {
            Side::Primary => self.sidebar_visible,
            Side::Secondary => self.secondary.visible,
            Side::Panel => self.bottom_visible,
        }
    }

    pub(in crate::workbench) fn side_focus(&self, side: Side) -> &FocusHandle {
        match side {
            Side::Primary => &self.parts.primary,
            Side::Secondary => &self.parts.secondary,
            Side::Panel => &self.parts.panel,
        }
    }

    /// Whether the views of a place stand side by side.
    pub(in crate::workbench) fn side_across(&self, side: Side) -> bool {
        side == Side::Panel && !self.panel_position().vertical()
    }

    /// Every icon in the activity bar, or tab, that belongs to extensions.
    pub(in crate::workbench) fn stacks(&self, side: Side) -> Vec<Stack> {
        let layout = &self.view_locations;
        let mut stacks = layout.stacks(side);
        if side == Side::Primary {
            // A view in a container of Code itself appears once it was opened.
            stacks.retain(|stack| {
                layout.container(&stack.id).is_some()
                    || layout.moved_away(&stack.id)
                    || self.loaded_view(&stack.id).is_some()
                    || self.side_view(side) == Some(&stack.id)
            });
            // Some providers never named their view in the manifest.
            let others = (self.trees.iter().map(|(tree, _)| &tree.id))
                .filter(|id| layout.record(id).is_none() && layout.available(id));
            stacks.extend(others.map(|id| Stack::alone(id)));
        }
        stacks
    }

    pub(in crate::workbench) fn stack_of(&self, view: &str) -> Stack {
        let layout = &self.view_locations;
        if let Some(kind) = (layout.within(view)).or_else(|| Builtin::with_content(view)) {
            return layout.guests(kind);
        }
        (layout.stacks(layout.side(view)).into_iter())
            .find(|stack| stack.has(view))
            .unwrap_or_else(|| Stack::alone(view))
    }

    pub(in crate::workbench) fn shown_stack(&self, side: Side) -> Option<Stack> {
        self.side_view(side).map(|view| self.stack_of(view))
    }

    /// The views of extensions whose content is on the screen.
    pub(in crate::workbench) fn open_views(&self, side: Side) -> Vec<String> {
        let guests = || Some(self.view_locations.guests(self.shown_builtin(side)?));
        (self.shown_stack(side).or_else(guests))
            .filter(|_| self.side_open(side))
            .map(|stack| self.view_locations.open(&stack))
            .unwrap_or_default()
    }

    pub(in crate::workbench) fn on_screen(&self, view: &str) -> bool {
        Side::ALL
            .into_iter()
            .any(|side| self.open_views(side).iter().any(|id| id == view))
    }

    pub(in crate::workbench) fn view_title(&self, view: &str) -> String {
        let loaded = match self.loaded_view(view) {
            Some(Loaded::Tree(ix)) => Some(&self.trees[ix].0.title),
            Some(Loaded::Page(ix)) => Some(&self.views[ix].title),
            None => None,
        };
        let own = Builtin::with_content(view).and_then(Builtin::heading);
        (loaded.filter(|title| !title.is_empty()))
            .or_else(|| Some(&self.view_locations.contribution(view)?.title))
            .cloned()
            .unwrap_or_else(|| own.unwrap_or(view).to_owned())
    }

    /// The name of a container, or of the one that a moved view came from.
    pub(in crate::workbench) fn stack_name(&self, stack: &Stack) -> Option<String> {
        let layout = &self.view_locations;
        let context = (layout.contribution(&stack.id)).and_then(|view| view.context.clone());
        context.or_else(|| {
            if let Some(kind) = layout.came_from(&stack.id) {
                return Some(kind.title().to_owned());
            }
            let container = layout
                .container(&stack.id)
                .or_else(|| layout.origin(&stack.id));
            Some(container?.title.clone())
        })
    }

    /// The name of the place, with that of its view if there is just one.
    pub(in crate::workbench) fn stack_heading(&self, stack: &Stack) -> String {
        let shown = self.view_locations.shown(stack);
        let view = match shown.as_slice() {
            [view] => Some(self.view_title(view)),
            _ => None,
        };
        match (self.stack_name(stack), view) {
            (Some(place), Some(view)) if place != view => format!("{place}: {view}"),
            (Some(place), _) => place,
            (None, Some(view)) => view,
            (None, None) => self.view_title(&stack.id),
        }
    }

    pub(in crate::workbench) fn stack_badge(&self, stack: &Stack) -> u64 {
        (stack.views.iter())
            .filter_map(|view| self.view_badge(view))
            .map(|badge| badge.value)
            .fold(0, u64::saturating_add)
    }

    pub(in crate::workbench) fn view_badge(&self, view: &str) -> Option<&host::ViewBadge> {
        match self.loaded_view(view)? {
            Loaded::Tree(ix) => self.trees[ix].0.badge.as_ref(),
            Loaded::Page(ix) => self.views[ix].badge.as_ref(),
        }
    }

    pub(in crate::workbench) fn view_description(&self, view: &str) -> Option<&String> {
        match self.loaded_view(view)? {
            Loaded::Tree(ix) => self.trees[ix].0.description.as_ref(),
            Loaded::Page(ix) => self.views[ix].description.as_ref(),
        }
    }

    /// What the icon of a stack shows: a container has its own picture. A view
    /// that was moved brings its own or that of its container.
    pub(in crate::workbench) fn stack_art(&self, stack: &str) -> Option<&host::ViewArt> {
        let layout = &self.view_locations;
        let own = || layout.contribution(stack)?.art.as_ref();
        match layout.container(stack) {
            Some(container) => container.art.as_ref(),
            None => own().or_else(|| layout.origin(stack)?.art.as_ref()),
        }
    }

    pub(super) fn picture_file(&self, art: &host::ViewArt) -> Option<(PathBuf, String)> {
        let root = self.host.as_ref()?.extension_roots.get(art.root?)?;
        Some((root.clone(), art.path.clone()?))
    }

    pub(in crate::workbench) fn picture(&self, art: &host::ViewArt) -> Option<&menus::TitleArt> {
        let file = self.picture_file(art)?;
        self.view_locations.pictures.get(&file)?.as_ref()
    }

    /// Ask the extensions for the views on the screen that have no content yet.
    pub(in crate::workbench) fn load_views(&mut self) {
        if self.host.is_none() || !self.trust.trusted {
            return;
        }
        for view in Side::ALL.map(|side| self.open_views(side)).concat() {
            self.request_view(&view, true);
        }
    }

    /// `preserve` leaves the keyboard where it is when the content arrives.
    pub(super) fn request_view(&mut self, view: &str, preserve: bool) {
        let layout = &mut self.view_locations;
        if layout.failed.contains(view) {
            return;
        }
        if let Some(quiet) = layout.pending.get_mut(view) {
            *quiet &= preserve;
            return;
        }
        if self.loaded_view(view).is_some() {
            return;
        }
        let layout = &mut self.view_locations;
        if let Some(record) = layout.contribution(view) {
            let message = json!({
                "type": "showContributedView", "viewId": view,
                "extensionId": record.extension_id, "tree": record.tree,
            });
            layout.pending.insert(view.to_owned(), preserve);
            self.send(message);
        }
    }

    pub(in crate::workbench) fn retry_view(&mut self, view: &str, cx: &mut Context<Self>) {
        if self.require_trust(cx) {
            self.view_locations.failed.remove(view);
            self.request_view(view, false);
            cx.notify();
        }
    }

    /// Go to a view, also if it was hidden or closed.
    pub(in crate::workbench) fn present_view(
        &mut self,
        id: &str,
        preserve: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let known = self.view_locations.record(id).is_some() || self.loaded_view(id).is_some();
        if !known || !self.view_locations.available(id) || !self.require_trust(cx) {
            return;
        }
        if self.view_locations.hidden(id) {
            self.hide_view(id, false, cx);
        }
        if self.view_locations.collapsed(id) {
            self.view_locations.collapse(id, false);
        }
        self.view_locations.failed.remove(id);
        self.show_view(id, preserve, w, cx);
    }

    /// Open a container with the view that was used last.
    pub(in crate::workbench) fn show_stack(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(kind) = Builtin::named(id) {
            return self.show_side(kind.sidebar(), w, cx);
        }
        let stack = self
            .stack_named(id)
            .or_else(|| self.loaded_view(id).map(|_| Stack::alone(id)));
        if let Some(view) = stack.and_then(|stack| self.view_locations.entry(&stack))
            && self.require_trust(cx)
        {
            self.show_view(&view, false, w, cx);
        }
    }

    fn stack_named(&self, id: &str) -> Option<Stack> {
        (Side::ALL.into_iter())
            .flat_map(|side| self.view_locations.stacks(side))
            .find(|stack| stack.id == id)
    }

    /// The command of a container opens it. With the keyboard already there,
    /// it closes the panel or goes back to the editor.
    pub(in crate::workbench) fn toggle_stack(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let side = match Builtin::named(id) {
            Some(kind) => Some(self.view_locations.native.side(kind)),
            None => (self.stack_named(id))
                .and_then(|stack| Some(self.view_locations.side(stack.views.first()?))),
        };
        let shown = side.is_some_and(|side| {
            let guests = || Some(self.view_locations.guests(self.shown_builtin(side)?));
            let stack = self.shown_stack(side).or_else(guests);
            self.side_open(side)
                && stack.is_some_and(|stack| stack.id == id)
                && self.side_focus(side).contains_focused(w, cx)
        });
        match shown {
            true if side == Some(Side::Panel) => self.command(&Cmd("panel"), w, cx),
            true => self.focus_editor(w, cx),
            false => self.show_stack(id, w, cx),
        }
    }

    pub(in crate::workbench) fn show_view(
        &mut self,
        id: &str,
        preserve: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let side = self.view_locations.side(id);
        let place = self.view_locations.place(id);
        self.view_locations.recent.insert(place, id.to_owned());
        self.view_locations.panes.add(id, cx);
        if let Some(kind) = self.view_locations.within(id) {
            return self.show_guest(kind, id, preserve, w, cx);
        }
        match side {
            Side::Secondary => {
                self.view_locations.select_secondary(None);
                self.secondary.selected = Some(id.to_owned());
                self.secondary.visible = true;
                self.reveal_secondary_tab();
            }
            Side::Primary => {
                self.view_locations.select_primary();
                let view = self.view_locations.primary.replace(id.to_owned());
                let before = std::mem::replace(&mut self.sidebar, Sidebar::Views);
                let shown = std::mem::replace(&mut self.sidebar_visible, true);
                if before != Sidebar::Views || view.as_deref() != Some(id) || !shown {
                    self.leave_view(before, w, cx);
                }
            }
            Side::Panel => {
                self.view_locations.select_panel();
                self.view_locations.panel = Some(id.to_owned());
                self.bottom = Bottom::Views;
                self.bottom_visible = true;
                self.sync_terminal_selection();
            }
        }
        if self.on_screen(id) {
            self.request_view(id, preserve);
        }
        self.load_views();
        if !preserve {
            self.note_view_focus(side);
            self.focus_extension_view(id, w, cx);
        }
        self.sync_panels();
        cx.notify();
    }

    pub(in crate::workbench) fn focus_extension_view(
        &self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.on_screen(id);
        #[cfg(any(target_os = "macos", windows))]
        if open && let Some(Loaded::Page(ix)) = self.loaded_view(id) {
            w.focus(&self.views[ix].panel.focus_handle(cx), cx);
            return;
        }
        if let Some(focus) = self.view_locations.panes.focus(id) {
            w.focus(if open { &focus.body } else { &focus.head }, cx);
        }
    }

    /// Content came from an extension, on request or on its own account.
    pub(in crate::workbench) fn view_arrived(
        &mut self,
        id: &str,
        preserve: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.view_locations.failed.remove(id);
        self.view_locations.panes.add(id, cx);
        match self.view_locations.pending.remove(id) {
            // Someone may have gone elsewhere since, or closed the bar.
            Some(quiet) => {
                let side = self.view_locations.side(id);
                // The place that waits for the content may not be drawn yet.
                let focus = self.view_locations.panes.focus(id);
                let waits = focus.is_some_and(|focus| focus.body.is_focused(w))
                    || self.side_focus(side).contains_focused(w, cx);
                let used = match self.view_locations.within(id) {
                    Some(kind) => self.last_guest(kind),
                    None => self.side_view(side),
                };
                let here = used == Some(id) && self.on_screen(id);
                if !quiet && !preserve && here && waits {
                    self.focus_extension_view(id, w, cx);
                }
                self.sync_panels();
                cx.notify();
            }
            None if self.view_locations.available(id) => self.present_view(id, preserve, w, cx),
            None => self.sync_panels(),
        }
    }

    pub(in crate::workbench) fn view_failed(&mut self, id: String, cx: &mut Context<Self>) {
        self.view_locations.pending.remove(&id);
        self.view_locations.failed.insert(id);
        cx.notify();
    }

    /// An extension registered the provider that a view was missing.
    pub(in crate::workbench) fn view_provided(&mut self, id: &str) {
        if self.view_locations.failed.remove(id) {
            self.load_views();
        }
    }

    pub(in crate::workbench) fn toggle_pane(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let collapsed = !self.view_locations.collapsed(id);
        self.view_locations.collapse(id, collapsed);
        if !collapsed {
            let place = self.view_locations.place(id);
            self.view_locations.recent.insert(place, id.to_owned());
        }
        if let Some(focus) = self.view_locations.panes.focus(id) {
            w.focus(&focus.head, cx);
        }
        self.load_views();
        self.sync_panels();
        cx.notify();
    }

    /// The last view of a stack stays, unless it is below built-in content.
    pub(in crate::workbench) fn can_hide(&self, id: &str) -> bool {
        let layout = &self.view_locations;
        layout.within(id).is_some()
            || layout.hidden(id)
            || layout.shown(&self.stack_of(id)).len() > 1
    }

    pub(in crate::workbench) fn hide_view(
        &mut self,
        id: &str,
        hidden: bool,
        cx: &mut Context<Self>,
    ) {
        self.view_locations.hidden.insert(id.to_owned(), hidden);
        match super::super::settings::profile().and_then(|dir| store(&dir, id, hidden)) {
            Ok(views) => self.view_locations.hidden = views,
            Err(error) => {
                let title = self.view_title(id);
                self.message("error", format!("{title} was not saved: {error:#}"), cx);
            }
        }
        // The bar goes on with another view of the same container.
        for side in Side::ALL {
            if hidden && self.side_view(side) == Some(id) {
                let next = self.view_locations.entry(&self.stack_of(id));
                self.choose_view(side, next);
            }
        }
        self.load_views();
        self.sync_panels();
        cx.notify();
    }

    pub(in crate::workbench) fn sync_panes(&mut self, w: &Window, cx: &App) {
        let focused = (self.view_locations.panes.focus.iter())
            .find(|(id, focus)| {
                #[cfg(any(target_os = "macos", windows))]
                if let Some(Loaded::Page(ix)) = self.loaded_view(id)
                    && self.views[ix].panel.focus_handle(cx).is_focused(w)
                {
                    return true;
                }
                focus.head.contains_focused(w, cx) || focus.body.contains_focused(w, cx)
            })
            .map(|(id, _)| id.clone());
        if let Some(id) = &focused {
            let place = self.view_locations.place(id);
            self.view_locations.recent.insert(place, id.clone());
            self.note_guest_focus(id);
            for side in Side::ALL {
                let other = self.side_view(side).is_some_and(|view| view != id);
                if other && self.shown_stack(side).is_some_and(|stack| stack.has(id)) {
                    self.choose_view(side, Some(id.clone()));
                }
            }
        }
        let head = (focused.as_deref())
            .and_then(|id| self.view_locations.panes.focus(id))
            .is_some_and(|focus| focus.head.is_focused(w));
        self.view_locations.panes.head = focused.clone().filter(|_| head);
        self.view_locations.panes.focused = focused;
    }

    pub(in crate::workbench) fn start_pane_drag(
        &mut self,
        views: [String; 2],
        across: bool,
        from: Point<Pixels>,
    ) {
        self.view_locations.start_drag(views, across, from);
        self.resizing = Some(Resize::Pane);
    }

    pub(in crate::workbench) fn drag_pane(&mut self, to: Point<Pixels>) {
        self.view_locations.move_drag(to);
    }

    /// The buttons of a view show while someone uses it.
    pub(in crate::workbench) fn pane_tools(&self, view: &str) -> bool {
        let panes = &self.view_locations.panes;
        let used = [&panes.pointed, &panes.focused]
            .into_iter()
            .any(|used| used.as_deref() == Some(view));
        let always = "workbench.view.alwaysShowHeaderActions";
        used || *self.settings.get(always, "") == true
    }

    /// What the bars go on with after views came, went or moved.
    pub(super) fn keep_stacks(&mut self, before: [Option<Stack>; 3]) {
        for (side, stack) in Side::ALL.into_iter().zip(before) {
            let Some(stack) = stack else { continue };
            let gone = self.side_view(side).is_none_or(|view| {
                !self.view_locations.available(view)
                    || self.view_locations.within(view).is_some()
                    || self.view_locations.side(view) != side
            });
            if !gone {
                continue;
            }
            let next = (self.view_locations.stacks(side).into_iter())
                .find(|other| other.id == stack.id)
                .and_then(|stack| self.view_locations.entry(&stack));
            match side {
                Side::Primary if next.is_none() => {
                    self.sidebar = self.view_locations.primary_or_fallback(Sidebar::Explorer);
                }
                Side::Panel if next.is_none() => self.leave_panel_views(),
                _ => {}
            }
            self.choose_view(side, next);
        }
    }
}

const FILE: &str = "extension-views.json";

/// Views that someone hid or showed. They stay that way in every folder.
pub(super) fn load(dir: &Path) -> Result<BTreeMap<String, bool>> {
    match fs::File::open(dir.join(FILE)) {
        Ok(file) => Ok(serde_json::from_reader(file)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(error) => Err(error.into()),
    }
}

fn store(dir: &Path, view: &str, hidden: bool) -> Result<BTreeMap<String, bool>> {
    fs::create_dir_all(dir)?;
    let _lock = crate::profile_lock::ProfileLock::acquire(
        dir.join("extension-views.lock"),
        "Extension views are busy",
    )?;
    // Another window may have changed a different one.
    let mut views = load(dir)?;
    views.insert(view.to_owned(), hidden);
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer(file.as_file_mut(), &views)?;
    crate::document::replace(file, &dir.join(FILE))?;
    Ok(views)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout() -> Locations {
        let view = |id: &str, container: Option<&str>, more: Value| {
            let mut view = json!({"viewId":id, "extensionId":"a.b", "title":id, "tree":true});
            view["container"] = json!(container);
            for (key, value) in more.as_object().unwrap() {
                view[key] = value.clone();
            }
            serde_json::from_value(view).unwrap()
        };
        let mut layout = Locations::default();
        let containers = ["box", "empty", "far", "low"];
        layout.containers = (containers.iter())
            .map(|id| host::ViewContainer {
                id: id.to_string(),
                title: id.to_uppercase(),
                art: None,
            })
            .collect();
        let primary = vec![
            view("one", Some("box"), json!({"size":3})),
            view("solo", None, json!({"collapsed":true})),
            view("two", Some("box"), json!({"collapsed":true})),
            view("three", Some("box"), json!({"hidden":true})),
        ];
        let panel = vec![view("five", Some("low"), json!({}))];
        layout.replace([primary, vec![view("four", Some("far"), json!({}))], panel]);
        layout
    }

    fn places(layout: &Locations, side: Side) -> String {
        let stacks = layout.stacks(side).into_iter();
        let lines = stacks.map(|stack| format!("{}: {}", stack.id, stack.views.join(" ")));
        lines.collect::<Vec<_>>().join(", ")
    }

    #[test]
    fn containers_come_first_and_moved_views_stand_alone() {
        let mut layout = layout();
        let before = "box: one two three, solo: solo";
        assert_eq!(places(&layout, Side::Primary), before);
        assert_eq!(places(&layout, Side::Secondary), "far: four");
        let key = layout.record("two").unwrap().key.clone();
        layout.assign(key.clone(), Side::Secondary);
        assert_eq!(places(&layout, Side::Primary), "box: one three, solo: solo");
        assert_eq!(places(&layout, Side::Secondary), "far: four, two: two");
        assert_eq!(layout.place("two"), "two");
        assert_eq!(layout.origin("two").unwrap().title, "BOX");
        layout.assign(key, Side::Primary);
        assert_eq!(layout.place("two"), "box");
        assert_eq!(places(&layout, Side::Primary), before);
        assert_eq!(places(&layout, Side::Panel), "low: five");
        layout.assign(layout.record("five").unwrap().key.clone(), Side::Primary);
        assert_eq!(layout.side("five"), Side::Primary);
        assert_eq!(places(&layout, Side::Panel), "");
        assert_eq!(
            places(&layout, Side::Primary),
            format!("{before}, five: five")
        );
    }

    #[test]
    fn a_view_alone_is_open_and_others_follow_the_manifest_until_changed() {
        let mut layout = layout();
        let stack = layout.stacks(Side::Primary).remove(0);
        assert_eq!(layout.shown(&stack), ["one", "two"]);
        assert_eq!(layout.open(&stack), ["one"]);
        assert_eq!(layout.open(&Stack::alone("solo")), ["solo"]);
        layout.collapse("one", true);
        assert!(layout.open(&stack).is_empty());
        assert_eq!(layout.entry(&stack).as_deref(), Some("one"));
        layout.collapse("two", false);
        layout.recent.insert("box".into(), "three".into());
        assert_eq!(layout.entry(&stack).as_deref(), Some("two"));
        layout.hidden.insert("three".into(), false);
        assert_eq!(layout.entry(&stack).as_deref(), Some("three"));
        layout.hidden.insert("one".into(), true);
        layout.hidden.insert("three".into(), true);
        layout.collapse("two", true);
        assert_eq!(layout.open(&stack), ["two"]);
    }

    #[test]
    fn an_edge_moves_room_between_two_views_and_leaves_some_for_each() {
        let mut layout = layout();
        assert_eq!((layout.share("one"), layout.share("two")), (3., 1.));
        for (view, height) in [("one", 300.), ("two", 100.)] {
            let bounds = Bounds::new(
                Default::default(),
                gpui::size(gpui::px(200.), gpui::px(height)),
            );
            (layout.panes.bounds.borrow_mut()).insert(view.into(), bounds);
        }
        let at = |x: f32, y: f32| gpui::point(gpui::px(x), gpui::px(y));
        let views = ["one".to_owned(), "two".to_owned()];
        layout.start_drag(views.clone(), false, at(0., 500.));
        layout.move_drag(at(90., 400.));
        assert_eq!((layout.share("one"), layout.share("two")), (2., 2.));
        layout.move_drag(at(0., 900.));
        assert_eq!((layout.share("one"), layout.share("two")), (3.2, 0.8));
        assert_eq!(divide([1., 1.], [60., 60.], LEAST, 30.), [1., 1.]);
        // Side by side, the widths count. There is no room to give away.
        layout.start_drag(views, true, at(200., 0.));
        layout.move_drag(at(100., 300.));
        assert_eq!((layout.share("one"), layout.share("two")), (3.2, 0.8));
        assert_eq!(
            divide([1., 1.], [400., 400.], LEAST_WIDTH, 100.),
            [1.25, 0.75]
        );
    }

    #[test]
    fn hidden_views_belong_to_the_profile() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(load(dir.path())?.is_empty());
        store(dir.path(), "one", true)?;
        store(dir.path(), "three", false)?;
        let mut layout = layout();
        layout.hidden = load(dir.path())?;
        assert!(layout.hidden("one") && !layout.hidden("two") && !layout.hidden("three"));
        fs::write(dir.path().join(FILE), "[]")?;
        assert!(load(dir.path()).is_err());
        Ok(())
    }
}
