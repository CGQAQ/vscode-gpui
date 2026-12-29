//! What conditions ask about the views and their lists, and about the
//! debugger.
use super::{
    super::items::{Fact, flag},
    *,
};
use debug::list::Row as Point;
use gallery::query::{Filter, Sort as Order, Source};
use outline::model::Sort;
use search::results::Item;

/// Names of things that this app doesn't have.
const NEVER: [&str; 17] = [
    "isSessionsWindow",
    "isAuxiliaryWindowFocusedContext",
    "isChromeOS",
    "isCompactTitleBar",
    "hasWebFileSystemAccess",
    "serverlessWebContext",
    "inAutomation",
    "editorPartInPartGrid",
    "editorGroupLockActionsHidden",
    "activeEditorCannotClose",
    "auxiliaryBarMaximizeHidden",
    "inInlineEditsPreviewEditor",
    "imageCarouselMarkingUp",
    "hasRemoteServer",
    "hasWebServer",
    "searchResultHeaderFocused",
    "terminalWebExtensionContributedProfile",
];

const FILTERS: [(&str, Filter); 10] = [
    ("searchInstalledExtensions", Filter::Installed),
    ("searchRecentlyUpdatedExtensions", Filter::RecentlyUpdated),
    ("searchExtensionUpdates", Filter::Updates),
    ("searchOutdatedExtensions", Filter::Outdated),
    ("searchEnabledExtensions", Filter::Enabled),
    ("searchDisabledExtensions", Filter::Disabled),
    ("searchDeprecatedExtensions", Filter::Deprecated),
    ("searchBuiltInExtensions", Filter::Builtin),
    ("searchRestartRequiredExtensions", Filter::Restart),
    ("searchUnsupportedWorkspaceExtensions", Filter::Unsupported),
];

fn flags<const N: usize>(all: [(&'static str, bool); N]) -> impl Iterator<Item = Fact> {
    all.into_iter().map(|(name, on)| (name, flag(on)))
}

impl Workbench {
    pub(super) fn view_facts(&self, w: &Window, cx: &App) -> Vec<Fact> {
        let mut facts: Vec<Fact> = NEVER.map(|name| (name, flag(false))).into();
        facts.extend(self.list_facts(w, cx));
        facts.extend(self.debug_facts(w));
        facts.extend(self.search_facts(w, cx));
        facts.extend(self.gallery_facts(cx));
        facts.push(("remoteFileDialogVisible", flag(self.asks_for_path())));
        // Where a page has nothing for it, the app brings it along.
        facts.push(("isEditContextSupported", flag(true)));
        let git = &self.repositories;
        let active = (git.all.iter()).find(|known| Some(known.id) == git.shown);
        let active = active.map(|known| self.repository_name(&known.place.root));
        facts.extend([
            ("scmActiveRepositoryName", active.unwrap_or_default().into()),
            ("scm.historyProviderCount", git.all.len().to_string().into()),
            (
                "testing.explorerViewMode",
                if self.testing.list { "list" } else { "true" }.into(),
            ),
            (
                "testing.explorerViewSorting",
                match &*self.testing.sorting {
                    "" => "location".into(),
                    order => order.to_owned().into(),
                },
            ),
        ]);
        facts
    }

    /// The Explorer, Outline, Timeline, Comments, Ports and Open Editors.
    fn list_facts(&self, w: &Window, cx: &App) -> Vec<Fact> {
        let outline = &self.outline.memory;
        let sort = match outline.sort {
            Sort::Position => "0",
            Sort::Name => "1",
            Sort::Category => "2",
        };
        let order = match self.comments.memory.newest {
            true => "updatedAtDescending",
            false => "resourceAscending",
        };
        let above = self.explorer.selection.cursor.as_deref();
        let above = above.and_then(Path::parent);
        let row = (self.open_editors.selected.as_ref()).and_then(|key| self.row_of(key));
        let chosen = match row {
            Some(open_editors::Row::Editor { ix, .. }) => Some(ix),
            _ => None,
        };
        let is = |test: &dyn Fn(usize) -> bool| chosen.is_some_and(test);
        let mut facts: Vec<Fact> = flags([
            ("outlineFollowsCursor", outline.follow_cursor),
            ("outlineFiltersOnType", outline.filter_on_type),
            ("outlineAllCollapsed", self.outline.collapsed()),
            ("outlineFocused", self.outline.focus.is_focused(w)),
            ("timelineFocused", self.timeline.focus.is_focused(w)),
            ("timelineFollowActiveEditor", !self.timeline.pinned()),
            (
                "commentsView.commentFocused",
                self.comments.focus.is_focused(w),
            ),
            ("activeCursorHasComment", self.comment_at_cursor(cx)),
            ("openEditorsFocus", self.open_editors.focus.is_focused(w)),
            (
                "groupFocusedInOpenEditors",
                matches!(row, Some(open_editors::Row::Group(_))),
            ),
            (
                "dirtyEditorFocusedInOpenEditors",
                is(&|ix| self.has_changes(ix)),
            ),
            (
                "readonlyEditorFocusedInOpenEditors",
                is(&|ix| self.tabs[ix].file().is_none() && !self.can_compare(ix)),
            ),
            (
                "openEditorsSelectedFileOrUntitled",
                is(&|ix| self.can_compare(ix)),
            ),
            (
                "explorerResourceParentReadonly",
                above.is_some_and(|folder| self.readonly_reason(folder).is_some()),
            ),
            (
                "explorerFindProviderActive",
                self.explorer.find.open && self.filters_files(),
            ),
            ("forwardedPortsViewOnlyEnabled", false),
            ("tunnelViewMultiSelection", false),
        ])
        .collect();
        facts.extend([
            ("outlineSortMode", sort.into()),
            ("commentsView.sortBy", order.into()),
        ]);
        facts
    }

    fn comment_at_cursor(&self, cx: &App) -> bool {
        let Some(editor) = self.review_editor() else {
            return false;
        };
        let line = document::selections(editor.read(cx)).0.1.line;
        let mut threads = self.comments.data.threads.iter();
        threads.any(|thread| {
            self.current_thread(thread)
                && (thread.range).is_some_and(|range| range[0] <= line && line <= range[2])
        })
    }

    fn debug_facts(&self, w: &Window) -> Vec<Fact> {
        let debug = &self.debug;
        let session = debug.active_session();
        let is = |yes: fn(&host::debug::Session) -> bool| session.is_some_and(yes);
        let frame = (debug.frames.iter()).find(|frame| Some(frame.id) == debug.selected);
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        let language = doc.map_or("", |doc| doc.language());
        let languages = debug.languages.as_deref();
        let point = debug.list.chosen.as_ref();
        let conditional = point.is_some_and(|point| debug.takes_condition(point));
        let kind = match point {
            Some(Point::Exception(_)) => "exception",
            Some(Point::Data(_)) => "data",
            _ => "source",
        };
        let modes = (debug.modes.iter())
            .filter(|mode| mode.applies_to.iter().any(|part| part == kind))
            .count();
        let bytes = debug.data.iter().any(|data| {
            data.address.is_some() && matches!(point, Some(Point::Data(id)) if *id == data.id)
        });
        let stack = debug.stack.focus.as_ref();
        let input = match &self.picker {
            Some(Picker::Debug(input)) => Some(input),
            _ => None,
        };
        let value = input.is_some_and(|input| {
            use debug::DebugInput::{Set, Watch};
            matches!(input, Watch(_) | Set { .. })
        });
        let mut facts: Vec<Fact> = flags([
            (
                "debugExtensionAvailable",
                languages.is_none_or(|all| !all.is_empty()),
            ),
            (
                "debuggerInterestedInActiveEditor",
                languages.is_some_and(|all| all.iter().any(|name| name == language)),
            ),
            ("focusedSessionIsNoDebug", is(|session| session.no_debug)),
            ("terminateDebuggeeSupported", is(|session| session.detaches)),
            ("suspendDebuggeeSupported", is(|session| session.suspends)),
            ("callStackSessionIsAttach", is(|session| session.attached)),
            ("callStackSessionHasOneThread", debug.threads.len() == 1),
            (
                "callStackFocused",
                stack.is_some_and(|focus| focus.is_focused(w)),
            ),
            (
                "stackFrameSupportsRestart",
                debug.supports_restart && frame.is_some_and(|frame| frame.can_restart),
            ),
            ("breakpointSupportsCondition", conditional),
            ("breakpointHasModes", modes > 1),
            ("breakpointItemBytes", bytes),
            ("breakpointInputFocused", input.is_some() && !value),
            ("expressionSelected", value),
            ("multiSessionDebug", debug.sessions.len() > 1),
            ("multiSessionRepl", self.repl.console_names().len() > 1),
        ])
        .collect();
        facts.push(("debugStartLanguage", language.to_owned().into()));
        facts
    }

    fn search_facts(&self, w: &Window, cx: &App) -> Vec<Fact> {
        let (search, found) = (&self.search, &self.found);
        let has = |field: &Entity<InputState>| !field.read(cx).value().is_empty();
        let fields = [
            &search.query,
            &search.replacement,
            &search.include,
            &search.exclude,
        ];
        let typing = |field: &Entity<InputState>| field.focus_handle(cx).is_focused(w);
        let in_list = found.focus.is_focused(w);
        let row = found.results.at(&search.matches).filter(|_| in_list);
        let row = row.map(|row| &found.results.rows()[row].item);
        let folder = matches!(row, Some(Item::Folder { .. }));
        let state = match search.searching {
            true => "1",
            false => "0",
        };
        let mut facts: Vec<Fact> = flags([
            ("inputBoxFocus", fields.into_iter().any(typing)),
            ("searchResultListFocused", in_list),
            ("viewHasSearchPattern", has(&search.query)),
            ("viewHasReplacePattern", has(&search.replacement)),
            (
                "viewHasFilePattern",
                has(&search.include) || has(&search.exclude),
            ),
            ("viewHasSomeCollapsibleResult", found.results.any_open()),
            ("inTreeView", self.search_as_tree()),
            ("folderMatchWithResourceFocus", folder),
            (
                "fileMatchOrFolderMatchWithResourceFocus",
                folder || row == Some(&Item::File),
            ),
            ("isEditableItem", row.is_some()),
        ])
        .collect();
        facts.push(("searchState", state.into()));
        facts
    }

    /// The Extensions view.
    fn gallery_facts(&self, cx: &App) -> Vec<Fact> {
        let gallery = &self.gallery;
        let asked = &gallery.asked;
        let sort = (Order::ALL.iter()).find(|(sort, _)| Some(*sort) == asked.sort);
        let source = asked.source();
        let mut facts: Vec<Fact> = flags([
            ("defaultExtensionViews", gallery.blank),
            ("extensionSearchHasText", !gallery.blank),
            ("hasOutdatedExtensions", self.outdated_count() > 0),
            ("hasInstalledExtensions", !self.extensions.is_empty()),
            ("hasGallery", true),
            ("hasLocalServer", true),
            ("galleryAllPublicRepositorySigned", true),
            ("galleryAllPrivateRepositorySigned", false),
            ("builtInExtensions", asked.has(Filter::Builtin)),
            ("installedExtensions", asked.has(Filter::Installed)),
            ("recommendedExtensions", source == Source::Recommended),
            (
                "searchMarketplaceExtensions",
                !gallery.blank && source == Source::Registry,
            ),
            ("sortByUpdateDate", asked.sort == Some(Order::UpdateDate)),
            (
                "inExtensionEditor",
                matches!(self.tabs.get(self.active), Some(Tab::Extension(_))),
            ),
        ])
        .collect();
        facts.extend(FILTERS.map(|(name, filter)| (name, flag(asked.has(filter)))));
        facts.extend([
            ("extensionsGalleryStatus", "available".into()),
            // Open VSX has no list of featured extensions.
            (
                "galleryFilterCapabilities",
                "_SearchText_Category_Tag_ExtensionId_ExtensionName_Target_".into(),
            ),
            (
                "gallerySortCapabilities",
                "_InstallCount_WeightedRating_Title_PublishedDate_UpdateDate_".into(),
            ),
            (
                "extensionsSortByValue",
                sort.map_or("", |(_, name)| name).into(),
            ),
            ("extensionsSearchValue", gallery.term(cx).into()),
        ]);
        facts
    }
}
