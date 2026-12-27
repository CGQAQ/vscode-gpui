//! The lists of the Extensions view. As in VS Code each one is a view with a
//! header: it can be closed, sized and moved, and hidden if it shows without
//! a search. The profile keeps which are hidden and their order. The folder
//! keeps their sizes, which are closed, and a search of what is installed.
use super::query::{Filter, Query, Sort, Source};
use super::*;
use gpui::{App, Bounds, Pixels, UniformListScrollHandle};
use std::{cell::RefCell, rc::Rc};

pub(in crate::workbench) mod keys;
pub(in crate::workbench) mod popular;
mod store;
pub(in crate::workbench) use store::Memory;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::workbench) enum Shelf {
    Installed,
    /// On the computer that has the folder of the window.
    There,
    Session,
    Popular,
    Recommended,
    Enabled,
    Disabled,
    Registry,
    SearchInstalled,
    Outdated,
    RecentlyUpdated,
    Deprecated,
    Restart,
    SearchEnabled,
    SearchDisabled,
    Builtin,
    Features,
    Themes,
    Languages,
    /// Those that can do less in this window, or nothing.
    Held,
    Unsupported,
    Limited,
    Virtual,
    VirtualLimited,
    Workspace,
    Others,
}
use Shelf::*;

/// The space above the rows of a shelf.
pub(in crate::workbench) const HEADER: f32 = 25.;
/// An open shelf keeps at least this height.
pub(in crate::workbench) const LEAST: f32 = 80.;

impl Shelf {
    pub const ALL: [Self; 26] = [
        Installed,
        There,
        Session,
        Popular,
        Recommended,
        Enabled,
        Disabled,
        Registry,
        SearchInstalled,
        Outdated,
        RecentlyUpdated,
        Deprecated,
        Restart,
        SearchEnabled,
        SearchDisabled,
        Builtin,
        Features,
        Themes,
        Languages,
        Held,
        Unsupported,
        Limited,
        Virtual,
        VirtualLimited,
        Workspace,
        Others,
    ];

    /// The ones that the user can hide, because no search asks for them.
    pub const OWN: [Self; 5] = [Installed, Popular, Recommended, Enabled, Disabled];

    /// VS Code has the same names, except for what only exists here.
    pub fn id(self) -> &'static str {
        match self {
            Installed => "workbench.views.extensions.installed",
            There => "workbench.views.extensions.remote.installed",
            Session => "workbench.views.extensions.session",
            Popular => "workbench.views.extensions.popular",
            Recommended => "extensions.recommendedList",
            Enabled => "workbench.views.extensions.enabled",
            Disabled => "workbench.views.extensions.disabled",
            Registry => "workbench.views.extensions.marketplace",
            SearchInstalled => "workbench.views.extensions.searchInstalled",
            Outdated => "workbench.views.extensions.searchOutdated",
            RecentlyUpdated => "workbench.views.extensions.searchRecentlyUpdated",
            Deprecated => "workbench.views.extensions.deprecatedExtensions",
            Restart => "workbench.views.extensions.restartRequired",
            SearchEnabled => "workbench.views.extensions.searchEnabled",
            SearchDisabled => "workbench.views.extensions.searchDisabled",
            Builtin => "workbench.views.extensions.searchBuiltin",
            Features => "workbench.views.extensions.builtinFeatureExtensions",
            Themes => "workbench.views.extensions.builtinThemeExtensions",
            Languages => "workbench.views.extensions.builtinProgrammingLanguageExtensions",
            Held => "workbench.views.extensions.searchWorkspaceUnsupported",
            Unsupported => "workbench.views.extensions.untrustedUnsupportedExtensions",
            Limited => "workbench.views.extensions.untrustedPartiallySupportedExtensions",
            Virtual => "workbench.views.extensions.virtualUnsupportedExtensions",
            VirtualLimited => "workbench.views.extensions.virtualPartiallySupportedExtensions",
            Workspace => "workbench.views.extensions.workspaceRecommendations",
            Others => "workbench.views.extensions.otherRecommendations",
        }
    }

    pub fn named(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|shelf| shelf.id() == id)
    }

    pub fn title(self) -> &'static str {
        match self {
            Installed | SearchInstalled | There => "Installed",
            Session => "Loaded for Session",
            Popular => "Popular",
            Recommended => "Recommended",
            Enabled | SearchEnabled => "Enabled",
            Disabled | SearchDisabled => "Disabled",
            Registry => "Open VSX",
            Outdated => "Available Updates",
            RecentlyUpdated => "Recently Updated",
            Deprecated => "Deprecated",
            Restart => "Restart Required",
            Builtin => "Built-in",
            Features => "Features",
            Themes => "Themes",
            Languages => "Programming Languages",
            Held => "Workspace Unsupported",
            Unsupported => "Disabled in Restricted Mode",
            Limited => "Limited in Restricted Mode",
            Virtual => "Disabled in Virtual Workspaces",
            VirtualLimited => "Limited in Virtual Workspaces",
            Workspace => "Workspace Recommendations",
            Others => "Other Recommendations",
        }
    }

    fn hidden_at_first(self) -> bool {
        matches!(self, Enabled | Disabled)
    }

    /// Popular extensions come from the registry, so someone has to open it.
    fn closed_at_first(self) -> bool {
        self == Popular
    }

    /// How much of the room it gets while nobody moved an edge.
    fn weight(self) -> f32 {
        match self {
            Popular => 60.,
            Recommended | Enabled => 40.,
            Disabled => 10.,
            _ => 100.,
        }
    }

    pub fn row_height(self) -> f32 {
        if self.recommends() { 44. } else { 72. }
    }

    pub fn recommends(self) -> bool {
        matches!(self, Recommended | Workspace | Others)
    }

    pub fn remote(self) -> bool {
        matches!(self, Popular | Registry)
    }

    /// The filters that find its rows.
    fn filters(self) -> &'static [Filter] {
        match self {
            Installed | SearchInstalled | There => &[Filter::Installed],
            Outdated => &[Filter::Outdated],
            RecentlyUpdated => &[Filter::RecentlyUpdated],
            Deprecated => &[Filter::Deprecated],
            Restart => &[Filter::Restart],
            Enabled | SearchEnabled => &[Filter::Enabled],
            Disabled | SearchDisabled => &[Filter::Disabled],
            Builtin | Features | Themes | Languages => &[Filter::Builtin],
            Held => &[Filter::Unsupported],
            Unsupported => &[Filter::Untrusted],
            Limited => &[Filter::UntrustedPartly],
            Virtual => &[Filter::Virtual],
            VirtualLimited => &[Filter::VirtualPartly],
            _ => &[],
        }
    }
}

/// The shelves that a search can show, in their usual order.
fn candidates(query: &Query) -> &'static [Shelf] {
    if query.is_plain() {
        return &[
            Installed,
            There,
            Session,
            Popular,
            Recommended,
            Enabled,
            Disabled,
        ];
    }
    match query.source() {
        Source::Help => &[],
        Source::Registry => &[Registry],
        Source::Recommended if query.by_workspace => &[Workspace],
        Source::Recommended => &[Workspace, Others],
        Source::Local => match query.filters.first() {
            None | Some(Filter::Installed) => &[SearchInstalled],
            Some(Filter::Outdated) => &[Outdated],
            Some(Filter::Updates) => &[Outdated, RecentlyUpdated],
            Some(Filter::RecentlyUpdated) => &[RecentlyUpdated],
            Some(Filter::Deprecated) => &[Deprecated],
            Some(Filter::Restart) => &[Restart],
            Some(Filter::Disabled) => &[SearchDisabled],
            Some(Filter::Enabled) => &[SearchEnabled],
            Some(Filter::Unsupported) => &[Held, Unsupported, Limited, Virtual, VirtualLimited],
            Some(Filter::Untrusted) => &[Unsupported],
            Some(Filter::UntrustedPartly) => &[Limited],
            Some(Filter::Virtual) => &[Virtual],
            Some(Filter::VirtualPartly) => &[VirtualLimited],
            Some(Filter::Builtin) if query.is_only(Filter::Builtin) => {
                &[Features, Themes, Languages]
            }
            Some(Filter::Builtin) => &[Builtin],
        },
    }
}

pub(in crate::workbench) struct Focus {
    pub head: FocusHandle,
    pub body: FocusHandle,
}

/// The edge between two open shelves follows the pointer.
struct Drag {
    shelves: [Shelf; 2],
    sizes: [f32; 2],
    from: f32,
}

/// Both keep the room that they have together.
fn divide(sizes: [f32; 2], moved: f32) -> [f32; 2] {
    let room = sizes[0] + sizes[1];
    if room < 2. * LEAST {
        return sizes;
    }
    let first = (sizes[0] + moved).clamp(LEAST, room - LEAST);
    [first, room - first]
}

pub(in crate::workbench) struct Shelves {
    kept: store::Kept,
    pub(super) memory: Memory,
    focus: BTreeMap<Shelf, Focus>,
    scroll: BTreeMap<Shelf, UniformListScrollHandle>,
    /// The row that the keyboard is on.
    pub selected: Option<(Shelf, String)>,
    /// The shelf whose header has the keyboard, and the one whose rows have.
    pub head: Option<Shelf>,
    pub body: Option<Shelf>,
    pub pointed: Option<Shelf>,
    /// Where each open shelf was last drawn.
    pub bounds: Rc<RefCell<BTreeMap<Shelf, Bounds<Pixels>>>>,
    drag: Option<Drag>,
    pub popular: popular::Popular,
}

impl Shelves {
    pub fn new(cx: &App) -> Self {
        let kept = settings::profile().and_then(|dir| store::load(&dir));
        let focus = || Focus {
            head: cx.focus_handle().tab_stop(true),
            body: cx.focus_handle().tab_stop(true),
        };
        Self {
            kept: kept.unwrap_or_default(),
            memory: Default::default(),
            focus: Shelf::ALL.map(|shelf| (shelf, focus())).into(),
            scroll: Shelf::ALL
                .map(|shelf| (shelf, UniformListScrollHandle::new()))
                .into(),
            selected: None,
            head: None,
            body: None,
            pointed: None,
            bounds: Default::default(),
            drag: None,
            popular: Default::default(),
        }
    }

    pub fn focus(&self, shelf: Shelf) -> &Focus {
        &self.focus[&shelf]
    }

    pub fn scroll(&self, shelf: Shelf) -> &UniformListScrollHandle {
        &self.scroll[&shelf]
    }

    pub fn hidden(&self, shelf: Shelf) -> bool {
        self.kept.hidden(shelf)
    }

    pub fn collapsed(&self, shelf: Shelf) -> bool {
        self.memory.collapsed(shelf)
    }

    pub fn point(&mut self, shelf: Shelf, hovered: bool) {
        if hovered {
            self.pointed = Some(shelf);
        } else if self.pointed == Some(shelf) {
            self.pointed = None;
        }
    }

    /// What it gets of the room, and whether the user decided that.
    pub fn share(&self, shelf: Shelf) -> (f32, bool) {
        let share = self.memory.share(shelf);
        (share.unwrap_or_else(|| shelf.weight()), share.is_some())
    }
}

impl Workbench {
    fn has_rows(&self, shelf: Shelf) -> bool {
        match shelf {
            There => !self.far_versions().is_empty(),
            Session => self.session_extensions().next().is_some(),
            // Nothing is installed yet, so these may help.
            Popular => self.installed.is_empty(),
            Recommended => {
                self.is_trusted()
                    && self.lists_recommendations()
                    && self.gallery.asked.sort != Some(Sort::UpdateDate)
                    && !self.all_recommendations().is_empty()
            }
            RecentlyUpdated if self.gallery.asked.has(Filter::Updates) => {
                !self.shelf_ids(shelf).is_empty()
            }
            Features | Themes | Languages => !self.shelf_ids(shelf).is_empty(),
            Held => !self.is_trusted() || self.is_virtual(),
            Virtual | VirtualLimited if self.gallery.asked.has(Filter::Unsupported) => {
                self.is_virtual()
            }
            Enabled | Disabled => {
                !self.installed.is_empty() || self.session_extensions().next().is_some()
            }
            // An empty window has no workspace that could recommend something.
            Workspace => self.gallery.asked.by_workspace || !self.workspace.project.is_empty(),
            _ => true,
        }
    }

    /// The shelves that show now, from top to bottom.
    pub(in crate::workbench) fn extension_shelves(&self) -> Vec<Shelf> {
        let state = &self.gallery.shelves;
        let mut shelves: Vec<_> = candidates(&self.gallery.asked)
            .iter()
            .copied()
            .filter(|shelf| !state.hidden(*shelf) && self.has_rows(*shelf))
            .collect();
        shelves.sort_by_key(|shelf| state.kept.place(*shelf));
        shelves
    }

    fn session_extensions(&self) -> impl Iterator<Item = &host::Extension> {
        let loaded = self.extensions.iter();
        // Those of another computer have a shelf of their own.
        loaded.filter(move |ext| ext.far.is_none() && !self.is_installed(&ext.id))
    }

    /// The title of a shelf, which can name a computer.
    pub(in crate::workbench) fn shelf_title(&self, shelf: Shelf) -> String {
        match shelf {
            There => format!("{} - {}", self.far_place(), shelf.title()),
            Installed if self.authority().is_some() => format!("Local - {}", shelf.title()),
            _ => shelf.title().to_owned(),
        }
    }

    /// The extensions of a shelf, as it lists them.
    pub(in crate::workbench) fn shelf_ids(&self, shelf: Shelf) -> Vec<&str> {
        let asked = &self.gallery.asked;
        match shelf {
            Session => self.session_extensions().map(|ext| &*ext.id).collect(),
            Recommended => self.all_recommendations(),
            Workspace => self.recommended_extensions(&asked.text.to_lowercase()),
            Others => self.other_recommendations(&asked.text.to_lowercase()),
            Registry | Popular => {
                let items = self.shelf_listings(shelf);
                items.iter().map(|item| &*item.id).collect()
            }
            _ => {
                let mut query = asked.clone();
                if query.filters.is_empty() && query.adds.is_some() {
                    // These can be from anywhere.
                } else if query.filters.len() < 2 {
                    query.filters = shelf.filters().to_vec();
                } else if let [only] = shelf.filters() {
                    query.filters[0] = *only;
                }
                let mut ids = self.filtered_extensions(&query);
                let category = |id: &str, name: &str| {
                    let categories = self.local_info(id).map(|ext| &ext.categories);
                    categories.is_some_and(|all| all.iter().any(|own| own == name))
                };
                match shelf {
                    Installed => ids.retain(|id| self.is_installed(id)),
                    There => ids.retain(|id| self.far_version(id).is_some()),
                    Themes => ids.retain(|id| category(id, "Themes")),
                    Languages => ids.retain(|id| category(id, "Programming Languages")),
                    Features => ids.retain(|id| {
                        !category(id, "Themes") && !category(id, "Programming Languages")
                    }),
                    _ => {}
                }
                ids
            }
        }
    }

    pub(in crate::workbench) fn shelf_listings(&self, shelf: Shelf) -> &[Listing] {
        match shelf {
            Popular => &self.gallery.shelves.popular.items,
            Registry => &self.gallery.results,
            _ => &[],
        }
    }

    /// Everything that a shelf says about itself beside its title.
    pub(in crate::workbench) fn shelf_detail(&self, shelf: Shelf) -> Option<String> {
        let scoped = matches!(shelf, Installed | SearchInstalled);
        scoped.then(|| match self.gallery.profile.name() {
            Some(name) => name.to_owned(),
            None => "Workspace".to_owned(),
        })
    }

    pub(in crate::workbench) fn toggle_shelf(
        &mut self,
        shelf: Shelf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.gallery.shelves;
        let collapsed = !state.collapsed(shelf);
        state.memory.collapse(shelf, collapsed);
        w.focus(&state.focus(shelf).head, cx);
        if shelf == Popular && !collapsed {
            self.load_popular(false, cx);
        }
        cx.notify();
    }

    /// One of the own shelves always stays.
    pub(in crate::workbench) fn can_hide_shelf(&self, shelf: Shelf) -> bool {
        let state = &self.gallery.shelves;
        let others = Shelf::OWN.into_iter().filter(|other| *other != shelf);
        Shelf::OWN.contains(&shelf)
            && (state.hidden(shelf) || others.into_iter().any(|other| !state.hidden(other)))
    }

    pub(in crate::workbench) fn hide_shelf(
        &mut self,
        shelf: Shelf,
        hidden: bool,
        cx: &mut Context<Self>,
    ) {
        if self.can_hide_shelf(shelf) {
            self.keep_shelves(|kept| kept.hide(shelf, hidden), cx);
        }
    }

    /// Put a shelf before or after another one.
    pub(in crate::workbench) fn move_shelf(
        &mut self,
        shelf: Shelf,
        to: Shelf,
        after: bool,
        cx: &mut Context<Self>,
    ) {
        if shelf != to {
            self.keep_shelves(|kept| kept.put(shelf, to, after), cx);
        }
    }

    /// The neighbour above or below, among those that show.
    fn shelf_beside(&self, shelf: Shelf, down: bool) -> Option<Shelf> {
        let shown = self.extension_shelves();
        let at = shown.iter().position(|other| *other == shelf)?;
        let next = if down { at + 1 } else { at.checked_sub(1)? };
        shown.get(next).copied()
    }

    fn keep_shelves(&mut self, change: impl Fn(&mut store::Kept), cx: &mut Context<Self>) {
        let saved = settings::profile().and_then(|dir| store::change(&dir, &change));
        match saved {
            Ok(kept) => self.gallery.shelves.kept = kept,
            Err(error) => {
                change(&mut self.gallery.shelves.kept);
                let text = format!("The views of Extensions were not saved: {error:#}");
                self.message("error", text, cx);
            }
        }
        cx.notify();
    }

    pub(in crate::workbench) fn start_shelf_drag(&mut self, shelves: [Shelf; 2], from: f32) {
        let state = &mut self.gallery.shelves;
        // From now on every open shelf has the size that it shows.
        for (shelf, bounds) in state.bounds.borrow().iter() {
            state.memory.size(*shelf, f32::from(bounds.size.height));
        }
        let sizes = shelves.map(|shelf| state.share(shelf).0);
        state.drag = Some(Drag {
            shelves,
            sizes,
            from,
        });
        self.resizing = Some(Resize::Extensions);
    }

    /// Give two shelves the same size.
    pub(in crate::workbench) fn even_shelves(&mut self, shelves: [Shelf; 2]) {
        self.start_shelf_drag(shelves, 0.);
        self.resizing = None;
        let sizes = shelves.map(|shelf| self.gallery.shelves.share(shelf).0);
        self.drag_shelf((sizes[1] - sizes[0]) / 2.);
        self.gallery.shelves.drag = None;
    }

    pub(in crate::workbench) fn drag_shelf(&mut self, to: f32) {
        let state = &mut self.gallery.shelves;
        if let Some(drag) = &state.drag {
            let sizes = divide(drag.sizes, to - drag.from);
            for (shelf, size) in drag.shelves.into_iter().zip(sizes) {
                state.memory.size(shelf, size);
            }
        }
    }

    /// What the folder keeps about the view.
    pub(in crate::workbench) fn shelves_memory(&self) -> Memory {
        let mut memory = self.gallery.shelves.memory.clone();
        // Another search would ask the registry again without a reason.
        let local = matches!(self.gallery.asked.source(), Source::Local);
        memory.search = (local && !self.gallery.asked.is_plain())
            .then(|| self.gallery.asked_text.clone())
            .filter(|text| text.len() < 512);
        memory
    }

    pub(in crate::workbench) fn recall_shelves(
        &mut self,
        memory: Memory,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = memory.search.clone().unwrap_or_default();
        self.gallery.shelves.memory = memory;
        let query = Query::parse(&text);
        if query.source() == Source::Local {
            let input = &self.gallery.query;
            input.update(cx, |input, cx| input.set_value(text, w, cx));
            self.search_extensions(cx);
        }
    }

    pub(in crate::workbench) fn sync_shelves(&mut self, w: &Window) {
        let find = |body: bool| {
            let mut all = self.gallery.shelves.focus.iter();
            all.find(|(_, focus)| match body {
                true => focus.body.is_focused(w),
                false => focus.head.is_focused(w),
            })
            .map(|(shelf, _)| *shelf)
        };
        let (head, body) = (find(false), find(true));
        self.gallery.shelves.head = head;
        self.gallery.shelves.body = body;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_search_has_its_shelves() {
        let shelves = |term: &str| candidates(&Query::parse(term)).to_vec();
        let own = shelves("");
        assert_eq!(own[0], Installed);
        assert_eq!(own, shelves("@sort:name"));
        assert_eq!(shelves("rust"), [Registry]);
        assert_eq!(shelves("@id:a.b"), [Registry]);
        assert_eq!(shelves("@popular"), [Registry]);
        assert_eq!(shelves("@recommended:keymaps"), [Registry]);
        assert_eq!(shelves("@recommended git"), [Workspace, Others]);
        assert_eq!(shelves("@recommended:workspace"), [Workspace]);
        assert_eq!(
            shelves("@workspaceUnsupported"),
            [Held, Unsupported, Limited, Virtual, VirtualLimited]
        );
        assert_eq!(shelves("@workspaceUnsupported:virtual"), [Virtual]);
        assert_eq!(shelves("@installed git"), [SearchInstalled]);
        assert_eq!(shelves("@updates"), [Outdated, RecentlyUpdated]);
        assert_eq!(shelves("@outdated"), [Outdated]);
        assert_eq!(shelves("@builtin"), [Features, Themes, Languages]);
        assert_eq!(shelves("@builtin @sort:name").len(), 3);
        assert_eq!(shelves("@builtin css"), [Builtin]);
        assert_eq!(shelves("@builtin @disabled"), [SearchDisabled]);
        assert_eq!(shelves("@deprecated"), [Deprecated]);
        assert_eq!(shelves("@restartRequired"), [Restart]);
        assert_eq!(shelves("@contribute:themes night"), [SearchInstalled]);
        assert_eq!(shelves("@contribute:themes @enabled"), [SearchEnabled]);
        assert!(shelves("@inst").is_empty());
    }

    #[test]
    fn ids_name_one_shelf_each() {
        for shelf in Shelf::ALL {
            assert_eq!(Shelf::named(shelf.id()), Some(shelf));
        }
        assert_eq!(Shelf::named("workbench.views.extensions"), None);
    }

    #[test]
    fn an_edge_moves_room_from_one_shelf_to_the_other() {
        assert_eq!(divide([200., 200.], 50.), [250., 150.]);
        assert_eq!(divide([200., 200.], -500.), [80., 320.]);
        assert_eq!(divide([200., 200.], 500.), [320., 80.]);
        assert_eq!(divide([80., 40.], 500.), [80., 40.]);
    }
}
