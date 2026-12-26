//! Views that share a place in a side bar or in the panel. An extension names
//! the container of each view, and the user can move it to another one.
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
    /// Around the buttons of the header, which show while one has the keyboard.
    pub tools: FocusHandle,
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
    /// What someone drags to another place.
    pub carried: Option<Subject>,
    /// The container under it, which opens after a moment.
    pub(in crate::workbench) hover: Option<(String, gpui::Task<()>)>,
    /// The end of the editors that it is near to.
    pub near: view::late_parts::Near,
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
            tools: cx.focus_handle(),
            // The lists of Code are reached themselves.
            body: cx.focus_handle().tab_stop(Inner::of_view(view).is_none()),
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
    /// Whether a container comes from Code or an extension that is here.
    pub(super) fn known(&self, container: &str) -> bool {
        Builtin::named(container).is_some()
            || Bottom::named(container).is_some()
            || self.container(container).is_some()
    }

    /// Whether a view can go into a container.
    pub(super) fn takes_views(&self, container: &str) -> bool {
        match Builtin::named(container) {
            Some(kind) => kind.takes_views(),
            None => self.known(container) || self.places.is_made(container),
        }
    }

    /// The container that a view comes from. A view without one stands alone,
    /// in a place with its own name.
    pub(super) fn home<'a>(&self, record: &'a Record) -> &'a str {
        let container = record.view.container.as_deref();
        (container.filter(|id| self.known(id))).unwrap_or(&record.key.id)
    }

    /// The container of a view now.
    pub fn place(&self, id: &str) -> String {
        let Some(record) = self.record(id) else {
            return id.to_owned();
        };
        let moved = self.places.container(id).map(String::as_str);
        (moved.filter(|to| self.takes_views(to)))
            .unwrap_or_else(|| self.home(record))
            .to_owned()
    }

    pub fn container(&self, stack: &str) -> Option<&host::ViewContainer> {
        (self.containers.iter()).find(|container| container.id == stack)
    }

    /// Where a container is that nobody moved.
    pub(super) fn usual_side(&self, container: &str) -> Side {
        if Builtin::named(container).is_some() {
            return Side::Primary;
        }
        let named = (self.container(container)).and_then(|it| match it.location.as_deref()? {
            "panel" => Some(Side::Panel),
            "secondarySidebar" => Some(Side::Secondary),
            _ => Some(Side::Primary),
        });
        let mut views = self.available.iter();
        named
            .or_else(|| {
                Some(
                    views
                        .find(|record| self.home(record) == container)?
                        .original,
                )
            })
            .unwrap_or(Side::Primary)
    }

    pub(in crate::workbench) fn container_side(&self, id: &str) -> Side {
        (self.places.side(id)).unwrap_or_else(|| self.usual_side(id))
    }

    /// The container that a moved view came from.
    pub fn origin(&self, view: &str) -> Option<&host::ViewContainer> {
        self.container(self.record(view)?.view.container.as_deref()?)
    }

    pub fn moved_away(&self, view: &str) -> bool {
        let home = self.record(view).map(|record| self.home(record));
        home.is_some_and(|home| self.place(view) != home)
    }

    /// The views of a container. Its own come first. Those that it draws
    /// itself are not among them.
    pub(super) fn stack(&self, id: &str) -> Stack {
        let here = |record: &&Record| {
            self.place(&record.key.id) == id && self.at_home(&record.key.id).is_none()
        };
        let used = |record: &&Record| !self.idle.contains(&record.key.id.as_str());
        let mut views: Vec<_> = (self.available.iter().filter(used).filter(here)).collect();
        views.sort_by_key(|record| self.home(record) != id);
        let usual = views.iter().map(|record| record.key.id.clone()).collect();
        Stack {
            id: id.to_owned(),
            views: self.places.in_stack(id, usual),
        }
    }

    /// The containers that show nothing but views.
    pub(super) fn all_places(&self) -> Vec<&str> {
        let mut all: Vec<&str> = Bottom::TABS.map(Bottom::container).to_vec();
        let others = self.containers.iter().map(|container| &container.id);
        all.extend(others.chain(self.places.made()).map(String::as_str));
        all
    }

    pub fn stacks(&self, side: Side) -> Vec<Stack> {
        let mut stacks: Vec<_> = (self.all_places().into_iter())
            .filter(|id| self.container_side(id) == side)
            .map(|id| self.stack(id))
            .filter(|stack| !stack.views.is_empty())
            .collect();
        let alone = (self.available.iter().map(|record| &record.key.id))
            .filter(|id| self.place(id) == **id && !self.known(id))
            .filter(|id| self.container_side(id) == side)
            .map(|id| Stack::alone(id));
        stacks.extend(alone);
        stacks
    }

    /// The view that gives a container its name and picture. None if the
    /// container has its own.
    pub fn face<'a>(&self, stack: &'a Stack) -> Option<&'a String> {
        let mut shown = stack.views.iter().filter(|view| !self.hidden(view));
        let own =
            |view: &String| (self.record(view)).is_some_and(|record| self.home(record) == stack.id);
        if self.known(&stack.id) && (shown.clone().any(own) || stack.views.is_empty()) {
            return None;
        }
        shown.next().or(stack.views.first())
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

    /// The only view of a container, if the head of the container stands for
    /// both.
    pub fn lone(&self, stack: &Stack) -> Option<String> {
        let mut shown = self.shown(stack);
        (shown.len() == 1 && stack.id != REMOTE).then(|| shown.remove(0))
    }

    /// Whether a view can't go to another container.
    pub fn fixed(&self, view: &str) -> bool {
        self.contribution(view).is_some_and(|view| view.fixed)
    }

    /// Views with content. One view alone has no header that could close it.
    pub fn open(&self, stack: &Stack) -> Vec<String> {
        let mut views = self.shown(stack);
        if self.lone(stack).is_none() || Builtin::named(&stack.id).is_some() {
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

    pub(super) fn choose_view(&mut self, side: Side, view: Option<String>) {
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
            // A view without a container appears once it was opened.
            stacks.retain(|stack| {
                layout.takes_views(&stack.id)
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
        if let Some(kind) = Builtin::with_content(view) {
            return layout.guests(kind);
        }
        let stack = layout.stack(&layout.place(view));
        if stack.views.is_empty() {
            return Stack::alone(view);
        }
        stack
    }

    pub(in crate::workbench) fn shown_stack(&self, side: Side) -> Option<Stack> {
        self.side_view(side).map(|view| self.stack_of(view))
    }

    /// The views whose content is on the screen, without those that a
    /// built-in container draws itself.
    pub(in crate::workbench) fn open_views(&self, side: Side) -> Vec<String> {
        let guests = || Some(self.view_locations.guests(self.shown_builtin(side)?));
        (self.shown_stack(side).or_else(guests))
            .filter(|_| self.side_open(side))
            .map(|stack| self.view_locations.open(&stack))
            .unwrap_or_default()
    }

    pub(in crate::workbench) fn on_screen(&self, view: &str) -> bool {
        if let Some(inner) = self.view_locations.at_home(view) {
            return self.inner_open(inner);
        }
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
        let own = own.or_else(|| Inner::of_view(view).map(Inner::title));
        (loaded.filter(|title| !title.is_empty()))
            .or_else(|| Some(&self.view_locations.contribution(view)?.title))
            .cloned()
            .unwrap_or_else(|| own.unwrap_or(view).to_owned())
    }

    /// The name of a container. One without its own views is called like the
    /// place that its first view came from.
    pub(in crate::workbench) fn stack_name(&self, stack: &Stack) -> Option<String> {
        let layout = &self.view_locations;
        let Some(view) = layout.face(stack) else {
            let native = (Builtin::named(&stack.id).map(Builtin::title))
                .or_else(|| Bottom::named(&stack.id).map(Bottom::title));
            let own = || layout.container(&stack.id).map(|own| own.title.clone());
            return native.map(str::to_owned).or_else(own);
        };
        let context = (layout.contribution(view)).and_then(|view| view.context.clone());
        context.or_else(|| match layout.came_from(view) {
            Some(kind) => Some(kind.title().to_owned()),
            None => Some(layout.origin(view)?.title.clone()),
        })
    }

    /// The name of a container wherever it is listed.
    pub(in crate::workbench) fn place_name(&self, id: &str) -> String {
        if let Some(kind) = Builtin::named(id) {
            return kind.title().to_owned();
        }
        let stack = self.stack_named(id).unwrap_or_else(|| Stack::alone(id));
        (self.stack_name(&stack))
            .unwrap_or_else(|| self.view_title(stack.views.first().map_or(id, |view| view)))
    }

    /// The name of the place, with that of its view if there is just one.
    pub(in crate::workbench) fn stack_heading(&self, stack: &Stack) -> String {
        let view = self.view_locations.lone(stack);
        let view = view.map(|view| self.view_title(&view));
        match (self.stack_name(stack), view) {
            (Some(place), Some(view)) if place != view => format!("{place}: {view}"),
            (Some(place), _) => place,
            (None, Some(view)) => view,
            (None, None) => self.place_name(&stack.id),
        }
    }

    pub(in crate::workbench) fn stack_badge(&self, stack: &Stack) -> u64 {
        (stack.views.iter())
            .map(|view| self.view_count(view))
            .fold(0, u64::saturating_add)
    }

    /// The number beside the title of a view.
    pub(in crate::workbench) fn view_count(&self, view: &str) -> u64 {
        match Bottom::of_view(view) {
            Some(tab) => self.tab_badge(tab),
            None => self.view_badge(view).map_or(0, |badge| badge.value),
        }
    }

    pub(in crate::workbench) fn view_badge(&self, view: &str) -> Option<&host::ViewBadge> {
        match self.loaded_view(view)? {
            Loaded::Tree(ix) => self.trees[ix].0.badge.as_ref(),
            Loaded::Page(ix) => self.views[ix].badge.as_ref(),
        }
    }

    pub(in crate::workbench) fn view_description(&self, view: &str) -> Option<String> {
        if let Some(inner) = Inner::of_view(view) {
            return self.inner_note(inner);
        }
        match self.loaded_view(view)? {
            Loaded::Tree(ix) => self.trees[ix].0.description.clone(),
            Loaded::Page(ix) => self.views[ix].description.clone(),
        }
    }

    /// What the icon of a stack shows: a container has its own picture. A view
    /// that was moved brings its own or that of its container.
    pub(in crate::workbench) fn stack_art(&self, stack: &Stack) -> Option<&host::ViewArt> {
        let layout = &self.view_locations;
        match layout.face(stack) {
            Some(view) => (layout.contribution(view)?.art.as_ref())
                .or_else(|| layout.origin(view)?.art.as_ref()),
            None => layout.container(&stack.id)?.art.as_ref(),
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
        if self.host.is_none() {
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
        if let Some(record) = (layout.contribution(view)).filter(|it| it.extension_id != NATIVE) {
            let message = json!({
                "type": "showContributedView", "viewId": view,
                "extensionId": record.extension_id, "tree": record.tree,
            });
            layout.pending.insert(view.to_owned(), preserve);
            self.send(message);
        }
    }

    pub(in crate::workbench) fn retry_view(&mut self, view: &str, cx: &mut Context<Self>) {
        if self.may_use_extensions(cx) {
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
        if let Some(inner) = Inner::of_view(id).filter(|inner| inner.fixed()) {
            return self.show_at_home(inner, preserve, w, cx);
        }
        let known = self.view_locations.record(id).is_some() || self.loaded_view(id).is_some();
        if !known || !self.view_locations.available(id) || !self.may_show(id, cx) {
            return;
        }
        if let Some(inner) = self.view_locations.at_home(id) {
            return self.show_at_home(inner, preserve, w, cx);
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
        if let Some(tab) = Bottom::named(id).filter(|tab| self.view_locations.plain(*tab)) {
            return self.show_bottom(tab, w, cx);
        }
        let stack = self
            .stack_named(id)
            .or_else(|| self.loaded_view(id).map(|_| Stack::alone(id)));
        if let Some(view) = stack.and_then(|stack| self.view_locations.entry(&stack))
            && self.may_show(&view, cx)
        {
            self.show_view(&view, false, w, cx);
        }
    }

    /// Views of extensions need trust in the folder, or an extension that can do without.
    pub(in crate::workbench) fn may_show(&mut self, view: &str, cx: &mut Context<Self>) -> bool {
        Bottom::of_view(view).is_some()
            || Inner::of_view(view).is_some()
            || self.may_use_extensions(cx)
    }

    pub(in crate::workbench) fn stack_named(&self, id: &str) -> Option<Stack> {
        Some(self.view_locations.stack(id)).filter(|stack| !stack.views.is_empty())
    }

    /// The command of a container opens it. With the keyboard already there,
    /// it closes the panel or goes back to the editor.
    pub(in crate::workbench) fn toggle_stack(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let side = self.view_locations.container_side(id);
        let shown = self.side_open(side)
            && self.shown_place(side).is_some_and(|shown| shown == id)
            && self.side_focus(side).contains_focused(w, cx);
        match shown {
            true if side == Side::Panel => self.command(&Cmd("panel"), w, cx),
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
        if let Some(tab) = Bottom::of_view(id) {
            match preserve {
                true => self.raise_tab(tab),
                false => self.show_bottom(tab, w, cx),
            }
            self.sync_panels();
            return cx.notify();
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
                self.view_locations.select_panel(None);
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
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.on_screen(id);
        if let Some(tab) = Bottom::of_view(id).filter(|_| open) {
            return self.focus_tab(tab, w, cx);
        }
        if let Some(inner) = Inner::of_view(id).filter(|_| open) {
            return self.focus_inner(inner, w, cx);
        }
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
        (layout.within(id).is_some() || layout.at_home(id).is_some())
            || layout.hidden(id)
            || layout.shown(&self.stack_of(id)).len() > 1
    }

    pub(in crate::workbench) fn hide_view(
        &mut self,
        id: &str,
        hidden: bool,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = self.keep_hidden(id, hidden) {
            let title = self.view_title(id);
            self.message("error", format!("{title} was not saved: {error:#}"), cx);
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

    fn keep_hidden(&mut self, id: &str, hidden: bool) -> Result<()> {
        self.view_locations.hidden.insert(id.to_owned(), hidden);
        self.view_locations.hidden = store(&settings::profile()?, id, hidden)?;
        Ok(())
    }

    /// Put a view on the screen, also if it was hidden or closed.
    pub(super) fn raise_view(&mut self, id: &str) {
        if self.view_locations.hidden(id) {
            // It comes back in this window even if the profile can't change.
            let _ = self.keep_hidden(id, false);
        }
        self.view_locations.collapse(id, false);
        let place = self.view_locations.place(id);
        let side = self.view_locations.container_side(&place);
        (self.view_locations.recent).insert(place.clone(), id.to_owned());
        self.choose_container(side, Some(&place));
        self.open_side(side, true);
    }

    pub(in crate::workbench) fn sync_panes(&mut self, w: &Window, cx: &App) {
        let focused = (self.view_locations.panes.focus.iter())
            .find(|(id, focus)| {
                if let Some(Loaded::Page(ix)) = self.loaded_view(id)
                    && self.views[ix].panel.focus_handle(cx).is_focused(w)
                {
                    return true;
                }
                let parts = [&focus.head, &focus.tools, &focus.body];
                parts.iter().any(|part| part.contains_focused(w, cx))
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
        } else if self.parts.panel.contains_focused(w, cx) && self.bottom != Bottom::Views {
            self.note_view_focus(Side::Panel);
        }
        let head = (focused.as_deref())
            .and_then(|id| self.view_locations.panes.focus(id))
            .is_some_and(|focus| focus.head.is_focused(w));
        self.view_locations.panes.head = focused.clone().filter(|_| head);
        let inner = || Some(self.focused_inner(w, cx)?.view().to_owned());
        self.view_locations.panes.focused = focused.or_else(inner);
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

    /// Give two views the same size.
    pub(in crate::workbench) fn even_panes(&mut self, views: [String; 2], across: bool) {
        let layout = &mut self.view_locations;
        layout.start_drag(views, across, Point::default());
        if let Some(drag) = &layout.panes.drag {
            let half = gpui::px((drag.sizes[1] - drag.sizes[0]) / 2.);
            layout.move_drag(gpui::point(half, half));
        }
        layout.panes.drag = None;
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
}

const FILE: &str = "extension-views.json";

/// Views that someone hid or showed. They stay that way in every folder.
pub(super) fn load(dir: &Path) -> Result<BTreeMap<String, bool>> {
    match fs::File::open(dir.join(FILE)) {
        Ok(file) => Ok(crate::small_file::read(file)?),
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
    crate::small_file::write(file.as_file_mut(), &views)?;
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
                location: None,
                choices: vec![],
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
    fn views_move_alone_or_with_their_container() {
        let mut layout = layout();
        let before = "box: one two three, solo: solo";
        assert_eq!(places(&layout, Side::Primary), before);
        assert_eq!(places(&layout, Side::Secondary), "far: four");
        let own = layout.places.make(Side::Secondary);
        layout.places.move_view("two", &own, "box");
        assert_eq!(places(&layout, Side::Primary), "box: one three, solo: solo");
        let far = format!("far: four, {own}: two");
        assert_eq!(places(&layout, Side::Secondary), far);
        assert_eq!(layout.origin("two").unwrap().title, "BOX");
        assert!(layout.moved_away("two") && !layout.moved_away("one"));
        layout.places.move_view("two", "box", "box");
        assert_eq!(layout.place("two"), "box");
        assert_eq!(places(&layout, Side::Primary), before);
        assert_eq!(places(&layout, Side::Panel), "low: five");
        // A container keeps its own views in front of those that join them.
        layout.places.move_view("one", "low", "box");
        (layout.places).move_container("low", Side::Primary, Side::Panel);
        assert_eq!(layout.side("five"), Side::Primary);
        assert_eq!(places(&layout, Side::Panel), "");
        let after = "box: two three, low: five one, solo: solo";
        assert_eq!(places(&layout, Side::Primary), after);
        (layout.places).move_container("solo", Side::Panel, Side::Primary);
        assert_eq!(places(&layout, Side::Panel), "solo: solo");
    }

    #[test]
    fn a_container_without_its_own_views_looks_like_the_first_one_in_it() {
        let mut layout = layout();
        let face = |layout: &Locations, id: &str| {
            let stack = layout.stack(id);
            layout.face(&stack).cloned().unwrap_or_default()
        };
        assert_eq!(
            (face(&layout, "box"), face(&layout, "solo")),
            ("".into(), "solo".into())
        );
        layout.places.move_view("four", "low", "far");
        assert_eq!(face(&layout, "low"), "");
        layout.hidden.insert("five".into(), true);
        assert_eq!(face(&layout, "low"), "four");
        layout.hidden.insert("four".into(), true);
        assert_eq!(face(&layout, "low"), "five");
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
