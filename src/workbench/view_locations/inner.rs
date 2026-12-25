//! What Explorer, Source Control and Run and Debug have besides their main
//! content. At home their own container draws these views. Anywhere else they
//! are views like those of extensions.
use super::*;
use explorer::sections::Section;
use gpui::App;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Inner {
    OpenEditors,
    Outline,
    Timeline,
    Variables,
    Watch,
    CallStack,
    Breakpoints,
    Repositories,
    Graph,
    /// What Run and Debug says before there is a configuration.
    Run,
}
use Inner::*;

impl Inner {
    pub const ALL: [Self; 10] = [
        OpenEditors,
        Outline,
        Timeline,
        Run,
        Variables,
        Watch,
        CallStack,
        Breakpoints,
        Repositories,
        Graph,
    ];

    pub fn view(self) -> &'static str {
        match self {
            OpenEditors => "workbench.explorer.openEditorsView",
            Outline => "outline",
            Timeline => "timeline",
            Variables => "workbench.debug.variablesView",
            Watch => "workbench.debug.watchExpressionsView",
            CallStack => "workbench.debug.callStackView",
            Breakpoints => "workbench.debug.breakPointsView",
            Repositories => "workbench.scm.repositories",
            Graph => "workbench.scm.history",
            Run => debug::welcome::VIEW,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            OpenEditors => "Open Editors",
            Outline => "Outline",
            Timeline => "Timeline",
            Variables => "Variables",
            Watch => "Watch",
            CallStack => "Call Stack",
            Breakpoints => "Breakpoints",
            Repositories => "Repositories",
            Graph => "Graph",
            Run => "Run",
        }
    }

    pub fn home(self) -> Builtin {
        match self {
            OpenEditors | Outline | Timeline => Builtin::Explorer,
            Run | Variables | Watch | CallStack | Breakpoints => Builtin::Debug,
            Repositories | Graph => Builtin::Git,
        }
    }

    /// Its place among the lists of Run and Debug that can be closed.
    pub fn list(self) -> Option<usize> {
        match self {
            Variables => Some(0),
            CallStack => Some(1),
            Breakpoints => Some(2),
            Watch => Some(3),
            Run => Some(debug::welcome::SECTION),
            _ => None,
        }
    }

    /// It stays in its container, as in VS Code.
    pub fn fixed(self) -> bool {
        self == Run
    }

    pub fn section(self) -> Option<Section> {
        (Section::ALL.into_iter()).find(|section| Self::from(*section) == self)
    }

    pub fn of_view(view: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|inner| inner.view() == view)
    }

    fn record(self) -> Record {
        let view = json!({"viewId": self.view(), "extensionId": NATIVE, "title": self.title(),
            "context": self.title(), "container": self.home().container()});
        let view = serde_json::from_value(view).expect("a complete view");
        Record {
            key: Key::new(&view),
            view,
            original: Side::Primary,
        }
    }
}

impl From<Section> for Inner {
    fn from(section: Section) -> Self {
        match section {
            Section::OpenEditors => OpenEditors,
            Section::Outline => Outline,
            Section::Timeline => Timeline,
        }
    }
}

impl Locations {
    pub(super) fn add_inner(&mut self) {
        let all = Inner::ALL.into_iter().filter(|inner| !inner.fixed());
        self.available.extend(all.map(Inner::record));
    }

    /// One of these views, if its own container draws it.
    pub fn at_home(&self, view: &str) -> Option<Inner> {
        let inner = Inner::of_view(view)?;
        (inner.fixed() || self.within(view) == Some(inner.home())).then_some(inner)
    }

    pub fn away(&self, inner: Inner) -> bool {
        self.record(inner.view()).is_some() && self.at_home(inner.view()).is_none()
    }

    /// The views that a container draws itself, shown or not.
    pub fn inside(&self, kind: Builtin) -> impl Iterator<Item = Inner> {
        let all = Inner::ALL.into_iter();
        all.filter(move |inner| inner.home() == kind && self.at_home(inner.view()).is_some())
    }
}

impl Workbench {
    /// Whether a view is hidden where it is now.
    pub(in crate::workbench) fn view_hidden(&self, view: &str) -> bool {
        match self.view_locations.at_home(view).and_then(Inner::section) {
            Some(section) => !self.sections.shown(section),
            None => self.view_locations.hidden(view),
        }
    }

    /// Whether the container of a view draws it now, open or closed.
    pub(in crate::workbench) fn inner_shown(&self, inner: Inner) -> bool {
        self.view_locations.at_home(inner.view()).is_some()
            && !self.view_hidden(inner.view())
            && (inner != Run || self.debug.shows_welcome())
    }

    /// Whether the rows of a view are on the screen, wherever it is.
    pub(in crate::workbench) fn inner_open(&self, inner: Inner) -> bool {
        if self.view_locations.away(inner) {
            return self.on_screen(inner.view());
        }
        let open = match (inner, inner.section(), inner.list()) {
            (_, Some(section), _) => self.sections.open(section),
            (_, _, Some(list)) => self.runs_programs() && !self.debug.collapsed[list],
            (Graph, ..) => self.shows_graph() && !self.graph.memory.closed,
            _ => self.trust.trusted && !self.listed_repositories().is_empty(),
        };
        open && self.side_visible(inner.home().sidebar()) && !self.view_hidden(inner.view())
    }

    /// Open a view that is closed, without showing its container.
    pub(in crate::workbench) fn unfold(&mut self, inner: Inner) {
        if self.view_locations.away(inner) {
            return self.view_locations.collapse(inner.view(), false);
        }
        match (inner.section(), inner.list()) {
            (Some(section), _) => self.sections.collapse(section, false),
            (_, Some(list)) => self.debug.collapsed[list] = false,
            _ if inner == Graph => self.graph.memory.closed = false,
            _ => {}
        }
    }

    /// Show a view with its rows, for a command that is about to add one.
    pub(in crate::workbench) fn bring_inner(
        &mut self,
        inner: Inner,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.view_locations.away(inner) {
            return self.present_view(inner.view(), true, w, cx);
        }
        if self.view_hidden(inner.view()) {
            self.hide_at_home(inner, false, cx);
        }
        self.show_side(inner.home().sidebar(), w, cx);
        self.unfold(inner);
    }

    pub(in crate::workbench) fn inner_width(&self, inner: Inner) -> f32 {
        self.view_width(inner.view())
    }

    /// How wide a view is.
    pub(in crate::workbench) fn view_width(&self, view: &str) -> f32 {
        let layout = &self.view_locations;
        match layout.side(view) {
            Side::Primary => self.sidebar_width,
            Side::Secondary => self.secondary.width,
            side => {
                let bounds = layout.panes.bounds.borrow();
                let shared = layout.shown(&self.stack_of(view)).len() > 1;
                let beside = shared && self.side_across(side);
                let own = bounds.get(view).filter(|_| beside);
                own.map_or(layout.panes.strip.panel_width(), |own| {
                    f32::from(own.size.width)
                })
            }
        }
    }

    pub(super) fn show_at_home(
        &mut self,
        inner: Inner,
        preserve: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = w.focused(cx).filter(|_| preserve);
        if self.view_hidden(inner.view()) {
            self.hide_at_home(inner, false, cx);
        }
        self.unfold(inner);
        self.show_side(inner.home().sidebar(), w, cx);
        match before {
            Some(before) => w.focus(&before, cx),
            None => self.focus_inner(inner, w, cx),
        }
        cx.notify();
    }

    fn hide_at_home(&mut self, inner: Inner, hidden: bool, cx: &mut Context<Self>) {
        match inner.section() {
            Some(section) => self.show_section(section, !hidden, cx),
            None => self.hide_view(inner.view(), hidden, cx),
        }
    }

    /// Hide a view at home, or show it again in its container.
    pub(in crate::workbench) fn toggle_at_home(
        &mut self,
        inner: Inner,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hidden = self.view_hidden(inner.view());
        let kind = inner.home();
        let focused = self.focused_inner(w, cx) == Some(inner);
        self.hide_at_home(inner, !hidden, cx);
        if hidden {
            self.show_side(kind.sidebar(), w, cx);
        } else if focused {
            let side = self.view_locations.builtin_side(kind);
            self.focus_view(kind.sidebar(), side, w, cx);
        }
    }

    fn inner_focus(&self, inner: Inner) -> Option<FocusHandle> {
        use debug::values::Pane;
        let debug = &self.debug;
        match inner {
            OpenEditors => Some(self.open_editors.focus.clone()),
            Outline => Some(self.outline.focus.clone()),
            Timeline => Some(self.timeline.focus.clone()),
            Variables => debug.tree(Pane::Variables).list.focus.clone(),
            Watch => debug.tree(Pane::Watch).list.focus.clone(),
            CallStack => debug.stack.focus.clone(),
            Breakpoints => debug.list.focus.clone(),
            Repositories => Some(self.repositories.focus.clone()),
            Graph => Some(self.graph.focus.clone()),
            // Its first link or button has the keyboard instead.
            Run => None,
        }
    }

    /// The view at home that has the keyboard.
    pub(super) fn focused_inner(&self, w: &Window, cx: &App) -> Option<Inner> {
        // Its header has its name, or one of the buttons in there.
        let links = &self.parts.links;
        let head = (links.focused(w)).map(|id| links.bars.bar_of(&id).unwrap_or(id));
        let head = head
            .as_ref()
            .map(|id| id.strip_prefix("pane-").unwrap_or(id));
        let has = |inner: &Inner| {
            let focus = self.inner_focus(*inner);
            head == Some(inner.view()) || focus.is_some_and(|focus| focus.contains_focused(w, cx))
        };
        let layout = &self.view_locations;
        let mut all = Inner::ALL.into_iter().filter(has);
        all.find(|inner| layout.at_home(inner.view()).is_some())
    }

    /// Give the rows of a view the keyboard.
    pub(super) fn focus_inner(&mut self, inner: Inner, w: &mut Window, cx: &mut Context<Self>) {
        let waits = match inner.home() {
            Builtin::Explorer => false,
            Builtin::Git => !self.trust.trusted,
            _ => !self.runs_programs(),
        };
        if waits {
            return;
        }
        if inner == Run {
            let first = self.first_link(Run.view(), &self.debug_welcome(cx), cx);
            if let Some(first) = first.filter(|_| self.inner_shown(Run)) {
                w.focus(&first, cx);
            }
            return cx.notify();
        }
        if let Some(list) = inner.list() {
            self.enter_debug_list(list);
        }
        if inner == Graph {
            if !self.shows_graph() {
                return;
            }
            if self.graph.position().is_none() {
                self.graph.select(0, gpui::ScrollStrategy::Nearest);
            }
        }
        if let Some(focus) = self.inner_focus(inner) {
            w.focus(&focus, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_belongs_to_its_container_until_it_is_moved() {
        let mut layout = Locations::default();
        // Without a place there is nothing to draw elsewhere.
        assert!(!layout.away(Outline));
        layout.add_tabs();
        layout.add_inner();
        let [explorer, debug] = [Builtin::Explorer, Builtin::Debug];
        let inside = |layout: &Locations, kind| layout.inside(kind).collect::<Vec<_>>();
        assert_eq!(inside(&layout, explorer), [OpenEditors, Outline, Timeline]);
        let lists = [Run, Variables, Watch, CallStack, Breakpoints];
        assert_eq!(inside(&layout, debug), lists);
        // Its container has them besides the views of extensions.
        assert!(layout.guests(explorer).views.is_empty());
        assert!(layout.stacks(Side::Primary).is_empty());

        let (outline, home) = (Outline.view(), explorer.container());
        let panel = layout.places.make(Side::Panel);
        layout.places.move_view(outline, &panel, home);
        assert!(layout.away(Outline) && layout.at_home(outline).is_none());
        assert_eq!(inside(&layout, explorer), [OpenEditors, Timeline]);
        assert_eq!(layout.stack(&panel).views, [outline]);
        assert_eq!(layout.side(outline), Side::Panel);
        // Another built-in container has it as a guest.
        layout.places.move_view(outline, debug.container(), home);
        assert_eq!(layout.guests(debug).views, [outline]);
        assert!(layout.away(Outline));
        assert_eq!(inside(&layout, debug), lists);

        layout.places.move_view(outline, home, home);
        assert_eq!(layout.at_home(outline), Some(Outline));
        // One view of Run and Debug can't go anywhere.
        assert!(layout.record(Run.view()).is_none() && !layout.away(Run));
        // The container takes it along.
        (layout.places).move_container(home, Side::Secondary, Side::Primary);
        assert!(!layout.away(Outline) && layout.side(outline) == Side::Secondary);
    }

    #[test]
    fn the_host_knows_every_view_and_container() {
        let source = include_str!("../../../host/src/view-commands.mjs");
        let names = |list: &str| {
            let list = source.split_once(&format!("const {list} = [")).unwrap().1;
            let list = list.split_once("];").unwrap().0;
            let names = list.split('\'').skip(1).step_by(2);
            names.map(str::to_owned).collect::<BTreeSet<_>>()
        };
        let tabs = Bottom::TABS.into_iter();
        let views = (tabs.clone().map(Bottom::view)).chain(Inner::ALL.map(Inner::view));
        assert_eq!(names("views"), views.map(str::to_owned).collect());
        let places = (tabs.map(Bottom::container)).chain(Builtin::ALL.map(Builtin::container));
        assert_eq!(names("containers"), places.map(str::to_owned).collect());
    }

    #[test]
    fn every_view_has_one_name() {
        for inner in Inner::ALL {
            assert_eq!(Inner::of_view(inner.view()), Some(inner));
            assert!(inner.home().takes_views() && Bottom::of_view(inner.view()).is_none());
        }
        for section in Section::ALL {
            assert_eq!(Inner::from(section).section(), Some(section));
        }
        let lists = Inner::ALL.into_iter().filter_map(Inner::list);
        assert_eq!(
            lists.collect::<BTreeSet<_>>(),
            BTreeSet::from([0, 1, 2, 3, 6])
        );
        assert_eq!(Inner::of_view(""), None);
    }
}
