//! Go Back and Go Forward, for every place, for edits and for jumps.
use super::locations::{Cause, List, Locations, Place, Step};
use super::settings::Settings;
use super::*;
use crate::disk;
use gpui::App;

const SCOPE: &str = "workbench.editor.navigationScope";
pub(super) const PREVIOUS: &str = "workbench.action.navigateLast";
pub(super) const LAST_EDIT: &str = "workbench.action.navigateToLastEditLocation";

/// Each command and the context key that tells whether it leads anywhere.
const COMMANDS: [(&str, List, Step, Option<&str>); 11] = [
    ("back", List::All, Step::Back, Some("canNavigateBack")),
    (
        "forward",
        List::All,
        Step::Forward,
        Some("canNavigateForward"),
    ),
    (PREVIOUS, List::All, Step::Previous, None),
    (
        "workbench.action.navigateBackInEditLocations",
        List::Edits,
        Step::Back,
        Some("canNavigateBackInEditLocations"),
    ),
    (
        "workbench.action.navigateForwardInEditLocations",
        List::Edits,
        Step::Forward,
        Some("canNavigateForwardInEditLocations"),
    ),
    (
        "workbench.action.navigatePreviousInEditLocations",
        List::Edits,
        Step::Previous,
        None,
    ),
    (
        LAST_EDIT,
        List::Edits,
        Step::Last,
        Some("canNavigateToLastEditLocation"),
    ),
    (
        "workbench.action.navigateBackInNavigationLocations",
        List::Jumps,
        Step::Back,
        Some("canNavigateBackInNavigationLocations"),
    ),
    (
        "workbench.action.navigateForwardInNavigationLocations",
        List::Jumps,
        Step::Forward,
        Some("canNavigateForwardInNavigationLocations"),
    ),
    (
        "workbench.action.navigatePreviousInNavigationLocations",
        List::Jumps,
        Step::Previous,
        None,
    ),
    (
        "workbench.action.navigateToLastNavigationLocation",
        List::Jumps,
        Step::Last,
        Some("canNavigateToLastNavigationLocation"),
    ),
];

pub(super) fn handles(id: &str) -> bool {
    COMMANDS.iter().any(|command| command.0 == id)
}

/// Which places one history covers.
#[derive(Clone, Copy, Default, PartialEq)]
enum Scope {
    #[default]
    Everything,
    Group,
    Editor,
}

#[derive(Default)]
pub(super) struct Navigation {
    scope: Scope,
    histories: BTreeMap<String, Locations>,
    /// The groups that were there last time.
    groups: Vec<u64>,
}

impl Navigation {
    fn all(&mut self) -> impl Iterator<Item = &mut Locations> {
        self.histories.values_mut()
    }

    pub(super) fn read(&mut self, settings: &Settings) {
        let scope = match settings.get(SCOPE, "").as_str() {
            Some("editorGroup") => Scope::Group,
            Some("editor") => Scope::Editor,
            _ => Scope::Everything,
        };
        if self.scope != scope {
            self.scope = scope;
            self.histories.clear();
        }
    }

    #[cfg(feature = "smoke")]
    pub(super) fn has(&self, path: &Path) -> bool {
        self.histories.values().any(|list| list.has(path))
    }

    /// Follow a renamed file or folder, or forget a deleted one.
    pub(super) fn remap(&mut self, old: &Path, new: Option<&Path>) {
        self.all().for_each(|list| match new {
            Some(new) => list.renamed(old, new),
            None => list.forget_file(old),
        });
    }

    /// A closed file can open again. Nothing brings other tabs back.
    pub(super) fn closed(&mut self, tab: &str, file: bool) {
        if self.scope == Scope::Editor {
            self.histories.remove(tab);
        } else if !file {
            self.all().for_each(|list| list.forget(tab));
        }
    }
}

impl Tab {
    /// The file that brings this tab back after it closes. A comparison also
    /// has a path, but opening that would show something else.
    pub(super) fn reopens(&self) -> Option<&Path> {
        match self {
            Self::Doc(doc) => doc.path.as_deref(),
            Self::Linked(view) => view.path.as_deref(),
            Self::Custom(editor) => editor.file(),
            Self::Notebook(book) | Self::Twin(book) => book.path.as_deref(),
            Self::Search(page) => page.path(),
            Self::Unopened(page) => Some(&page.path),
            Self::Image(page) => Some(&page.path),
            _ => None,
        }
    }
}

impl Workbench {
    fn place(&self, ix: usize, cx: &App) -> Option<Place> {
        let tab = self.tabs.get(self.groups.outer(ix))?;
        let text = &self.tabs[ix];
        Some(Place {
            tab: tab.tab_id(),
            path: tab.reopens().map(Path::to_owned),
            group: self.groups.id(self.groups.group_of(ix)?),
            // The page has several texts with places of their own.
            range: text
                .editor()
                .filter(|_| !matches!(tab, Tab::Virtual(doc) if doc.page.is_some()))
                .map(|editor| document::selections(editor.read(cx)).0),
        })
    }

    fn history_scope(&self) -> String {
        match self.navigation.scope {
            Scope::Everything => String::new(),
            Scope::Group => self.groups.id(self.groups.focused()).to_string(),
            Scope::Editor => self.front_tab().map(Tab::tab_id).unwrap_or_default(),
        }
    }

    /// Groups open and close. What was in a closed one is no longer a place.
    fn regroup_places(&mut self) {
        let groups: Vec<_> = (0..self.groups.len())
            .map(|at| self.groups.id(at))
            .collect();
        if groups == self.navigation.groups {
            return;
        }
        let tabs = self.tabs.iter().enumerate();
        let open: Vec<_> = tabs
            .filter_map(|(ix, tab)| Some((tab.tab_id(), groups[self.groups.group_of(ix)?])))
            .collect();
        for list in self.navigation.all() {
            list.regroup(&open, &groups);
        }
        self.navigation.groups = groups;
    }

    /// Remember where the user is now.
    pub(super) fn note_place(&mut self, cause: Cause, cx: &App) {
        if self.quick.preview.active() {
            return;
        }
        self.regroup_places();
        if let Some(place) = self.place(self.active, cx) {
            let scope = self.history_scope();
            self.navigation
                .histories
                .entry(scope)
                .or_default()
                .note(place, cause);
        }
    }

    /// Move the cursor for a command such as Go to Definition.
    pub(super) fn jump(&mut self, start: Pos, end: Pos, cx: &mut Context<Self>) {
        self.set_selection(self.active, start, end, cx);
        self.note_place(Cause::Jump, cx);
    }

    /// Opening a tab often sets its selection right after. Wait for it, so
    /// that both make one place.
    pub(super) fn note_place_later(&mut self, cx: &mut Context<Self>) {
        let app = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = app.update(cx, |app, cx| app.note_place(Cause::Move, cx));
        });
    }

    /// A tab has closed. Its file may open again.
    pub(super) fn left_tab(&mut self, tab: &Tab) {
        self.navigation
            .closed(&tab.tab_id(), tab.reopens().is_some());
        self.quick.left(tab);
    }

    pub(super) fn can_navigate(&self, id: &str) -> bool {
        COMMANDS
            .iter()
            .find(|command| command.0 == id)
            .is_some_and(|&(_, list, step, _)| {
                self.navigation
                    .histories
                    .get(&self.history_scope())
                    .is_some_and(|history| history.can(list, step))
            })
    }

    pub(super) fn navigation_context(&self) -> impl Iterator<Item = (&'static str, bool)> {
        COMMANDS
            .iter()
            .filter_map(|&(id, _, _, key)| Some((key?, self.can_navigate(id))))
    }

    pub(super) fn navigate(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(&(_, list, step, _)) = COMMANDS.iter().find(|command| command.0 == id) else {
            return;
        };
        self.regroup_places();
        let scope = self.history_scope();
        self.went_on();
        self.walk_places(&scope, (list, step), w, cx);
        cx.notify();
    }

    /// Skip places that cannot be opened any more. Each try removes one.
    fn walk_places(
        &mut self,
        scope: &str,
        way: (List, Step),
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = self.place(self.active, cx);
        while let Some(place) = self
            .navigation
            .histories
            .get_mut(scope)
            .and_then(|history| history.step(way.0, way.1, now.as_ref()))
        {
            if self.arrives_at(scope, way, &place, w, cx) {
                break;
            }
        }
    }

    /// Whether the user gets to a place, now or as soon as its file is here.
    fn arrives_at(
        &mut self,
        scope: &str,
        way: (List, Step),
        place: &Place,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let open = self.tabs.iter().any(|tab| tab.tab_id() == place.tab);
        if let Some(path) = place.path.as_deref().filter(|_| !open)
            && self.is_away(path)
        {
            let (scope, place) = (scope.to_owned(), place.clone());
            return self.goes_later(path, w, cx, move |app, w, cx| {
                if !app.arrives_at(&scope, way, &place, w, cx) {
                    app.walk_places(&scope, way, w, cx);
                }
            });
        }
        if self.go_to_place(place, w, cx) {
            if let Some(place) = self.place(self.active, cx)
                && let Some(history) = self.navigation.histories.get_mut(scope)
            {
                history.arrived(way.0, place);
            }
            return true;
        }
        for history in self.navigation.all() {
            match &place.path {
                Some(path) => history.forget_file(path),
                None => history.forget(&place.tab),
            }
        }
        false
    }

    /// Follows a side button of the mouse, or a swipe with three fingers.
    pub(super) fn navigate_by_mouse(
        &mut self,
        back: bool,
        swiped: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let on = |name: &str, usual| {
            let value = self.settings.get(&format!("workbench.editor.{name}"), "");
            value.as_bool().unwrap_or(usual)
        };
        if swiped && on("swipeToNavigate", false) {
            let id = if back {
                editor_walk::OLDER
            } else {
                editor_walk::NEWER
            };
            self.walk_editors(id, &Value::Null, w, cx);
        } else if on("mouseBackForwardToNavigate", true) {
            self.navigate(if back { "back" } else { "forward" }, w, cx);
        }
    }

    fn go_to_place(&mut self, place: &Place, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let open = |app: &Self| app.tabs.iter().position(|tab| tab.tab_id() == place.tab);
        if let Some(ix) = open(self) {
            self.activate(ix, w, cx);
        } else {
            // A file of another computer is here by now, or isn't there any more.
            let there = |path: &&Path| match crate::remote::is(path) {
                true => {
                    self.key_index(path).is_some() || disk::metadata(path).is_ok_and(|m| m.file)
                }
                false => path.is_file(),
            };
            let Some(path) = place.path.as_deref().filter(there) else {
                return false;
            };
            let placement = host::Placement {
                column: self.groups.with_id(place.group).map(|group| group as i32),
                preview: Some(true),
                ..Default::default()
            };
            let auto = place.range.is_none();
            let Some(ix) = self.open_file_as(path, None, auto, placement, w, cx) else {
                return false;
            };
            // An extension can still be opening its editor.
            let Some(tab) = self.tabs.get(ix).map(Tab::tab_id) else {
                return true;
            };
            for history in self.navigation.all() {
                history.reopened(&place.tab, &tab);
            }
        }
        if let Some((anchor, cursor)) = place.range {
            self.set_selection(self.active, anchor, cursor, cx);
        }
        true
    }
}
