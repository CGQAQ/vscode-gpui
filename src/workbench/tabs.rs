//! Mirror the native tab strip into Code - OSS without resending file contents.
use super::*;
use gpui_kit::component::input::RopeExt;

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) enum TabAction {
    Pin(String, bool),
    Keep(String),
    Window(String, &'static str),
    Close(String),
    MoveTerminalToPanel(String),
    /// A command that closes several editors, seen from this tab.
    CloseMany(String, &'static str),
    /// Split this group toward one side and open the editor there.
    Split(String, &'static str),
    /// Run a file command for the file of this tab.
    File(String, &'static str),
    /// Go to this tab and run a command there.
    Run(String, &'static str),
    /// A command from a menu of an extension. The flag tells the menu of
    /// Open Editors from the one of the tab itself.
    Extension(String, String, bool),
}

impl Tab {
    // Paths and labels can change during Save As. Use the lifetime of the
    // native editor or the extension host's handle for identity instead.
    pub(super) fn tab_id(&self) -> String {
        match self {
            Self::Diff(_, id) => format!("diff:{id}"),
            Self::Virtual(doc) if doc.page.is_some() => "playground".into(),
            Self::Virtual(doc) => format!("virtual:{}", doc.editor.entity_id().as_u64()),
            Self::Doc(doc) => doc.tab_id(),
            Self::Linked(view) => format!("text:{}", view.view_id),
            Self::Custom(editor) => format!("custom:{}", editor.pane.id),
            Self::Web(pane) => format!("web:{}", pane.id),
            Self::Terminal(page) => page.tab_id(),
            Self::Browser(page) => page.id.clone(),
            Self::Search(page) => format!("search:{}", page.id()),
            Self::Notebook(book) => format!("notebook:{}", book.id),
            Self::Settings(_) => "settings".into(),
            Self::Shortcuts(_) => "keybindings".into(),
            Self::Profiles(_) => "profiles".into(),
            Self::Tool(page) => page.kind.command().into(),
            Self::Extension(page) => format!("extension:{}", page.listing.id),
            Self::Unopened(page) => format!("unopened:{}", page.id),
            Self::Image(page) => format!("image:{}", page.id),
            Self::Images(pair) => format!("images:{}", pair.id),
            Self::Changes(page) => format!("changes:{}", page.id),
            Self::Carousel(page) => format!("carousel:{}", page.id),
        }
    }

    pub(super) fn tab_snapshot(&self) -> Value {
        let mut item = match self {
            Self::Diff(editor, _) if let Some(cells) = &editor.cells => {
                json!({"kind":"notebookDiff","original":editor.original,"modified":editor.modified,"viewType":cells.view_type})
            }
            Self::Diff(editor, _) => {
                json!({"kind":"diff","original":editor.original,"modified":editor.modified,"diffVersion":editor.version})
            }
            Self::Doc(doc) => json!({"kind":"text","path":doc.key()}),
            Self::Linked(view) => json!({"kind":"text","path":view.key}),
            Self::Virtual(doc) => {
                let mut item = json!({"kind":"virtual","uri":doc.uri,"languageId":doc.language,"writable":doc.writable});
                let known = doc.waiting().filter(|one| one.address.is_some());
                let waiting: Vec<_> = known.map(|one| &one.uri).collect();
                if !waiting.is_empty() {
                    item["waiting"] = json!(waiting);
                }
                item
            }
            Self::Web(pane) => json!({"kind":"webview","viewType":pane.view_type}),
            Self::Terminal(_) => json!({"kind":"terminal"}),
            Self::Browser(page) => json!({"kind":"browser","url":page.url}),
            Self::Custom(editor) => {
                json!({"kind":"custom","path":editor.path,"viewType":editor.pane.view_type})
            }
            Self::Notebook(book) => {
                let cell = book.entered_key();
                json!({"kind":"notebook","path":book.path,"uri":book.untitled_uri,"viewType":book.view_type,"notebookId":book.id,"cell":cell,"inputUri":book.input_key()})
            }
            Self::Settings(_) => json!({"kind":"settings"}),
            Self::Shortcuts(_) => json!({"kind":"keybindings"}),
            Self::Profiles(_) => json!({"kind":"profiles"}),
            Self::Tool(_) => json!({"kind":"tool"}),
            Self::Search(_) => json!({"kind":"searchEditor"}),
            Self::Extension(_) => json!({"kind":"extension"}),
            Self::Unopened(_) => json!({"kind":"unopened"}),
            Self::Image(page) => {
                json!({"kind":"custom","path":page.path,"viewType":page.kind.id()})
            }
            Self::Images(pair) => {
                json!({"kind":"images","original":pair.original,"modified":pair.modified})
            }
            Self::Carousel(_) => json!({"kind":"carousel"}),
            Self::Changes(page) => page.snapshot(),
        };
        item["id"] = self.tab_id().into();
        // Expose the Code OSS input kind without disclosing private profile
        // names, paths, commands, terminal identifiers or contents.
        item["title"] = match self {
            Self::Terminal(page) if page.private() => "Terminal",
            _ => self.title(),
        }
        .into();
        item["dirty"] = self.dirty().into();
        item
    }
}

// Publish the exact decoded text from the comparison, including unsaved edits.
// The workbench allocates unique versions for immutable comparisons. A tab move
// or focus change should never reserialize a multi-megabyte snapshot.
fn new_diff_documents<'a>(
    tabs: &'a [Tab],
    previous: Option<&Value>,
) -> impl Iterator<Item = Value> + 'a {
    let sent = previous
        .and_then(|snapshot| snapshot["tabs"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|tab| tab["diffVersion"].as_u64())
        .collect::<std::collections::BTreeSet<_>>();
    tabs.iter().filter_map(move |tab| {
        let Tab::Diff(diff, _) = tab else { return None };
        if diff.cells.is_some() || diff.is_waiting() || sent.contains(&diff.version) {
            return None;
        }
        let (before, text) = diff.both_texts();
        Some(
            json!({"type":"diffDocument","tabId":tab.tab_id(),"original":diff.original,
            "modified":diff.modified,"version":diff.version,"before":before,"text":text,
            "encoding":diff.encoding.id()}),
        )
    })
}

impl Workbench {
    /// What extensions know about a tab. A comparison in which the user can
    /// type also names its editor.
    fn tab_item(&self, ix: usize) -> Value {
        let mut item = self.tabs[ix].tab_snapshot();
        if let Some(own) = self.groups.inner(ix).map(|ix| &self.tabs[ix])
            && let Some(path) = own.view_key()
        {
            item["dirty"] = self.has_changes(ix).into();
            item["path"] = json!(path);
            item["view"] = own.tab_id().into();
        }
        item
    }

    pub(super) fn tab_context(&self, ix: usize, cx: &gpui::App) -> Option<Value> {
        let ix = self.groups.outer(ix);
        self.tabs.get(ix)?;
        let group = self.groups.group_of(ix)?;
        let slots = self.groups.indices(group);
        let index = slots.iter().position(|slot| *slot == ix)?;
        let mut context = self.tab_item(ix);
        context["groupId"] = (group + 1).into();
        context["editorIndex"] = index.into();
        context["groupCount"] = self.groups.len().into();
        context["groupSize"] = slots.len().into();
        context["pinned"] = self.groups.is_pinned(ix).into();
        context["preview"] = self.groups.is_preview(ix).into();
        context["groupLocked"] = self.groups.locked(group).into();
        let text = self.groups.text_tab(ix);
        if let Some(editor) = self.tabs[text].editor() {
            let state = editor.read(cx);
            context["hasSelection"] = (!state.selected_range().is_empty()).into();
            context["multipleSelections"] = (state.selections().len() > 1).into();
        }
        if let Some(doc) = self
            .model_index(text)
            .and_then(|model| self.tabs[model].doc())
        {
            context["languageId"] = doc.language().into();
        } else if let Some(path) = context["path"]
            .as_str()
            .or_else(|| context["modified"].as_str())
        {
            context["languageId"] = document::language(Path::new(path)).into();
        }
        Some(context)
    }

    pub(super) fn tab_menu(&self, ix: usize, mut menu: NativeMenu) -> NativeMenu {
        let pinned = self.groups.is_pinned(ix);
        let id = self.tabs[ix].tab_id();
        if !menu.is_empty() {
            menu = menu.separator();
        }
        menu = menu.menu("Close", Box::new(TabAction::Close(id.clone())));
        for (title, command) in [
            ("Close Others", closing::OTHERS),
            ("Close to the Left", closing::LEFT),
            ("Close to the Right", closing::RIGHT),
            ("Close Saved", closing::SAVED),
            ("Close All", closing::GROUP),
        ] {
            menu = menu.menu(title, Box::new(TabAction::CloseMany(id.clone(), command)));
        }
        if matches!(self.tabs[ix], Tab::Browser(_)) {
            let run = |command| Box::new(TabAction::Run(id.clone(), command));
            menu = menu
                .menu("Close All Browser Tabs", run(browsers::CLOSE_GROUP))
                .menu("Duplicate Tab", run(browsers::DUPLICATE));
        } else if self.tabs[ix].path().is_some_and(browsers::opens_file) {
            let action = TabAction::Run(id.clone(), browsers::OPEN_FILE);
            menu = menu.menu("Open in Integrated Browser", Box::new(action));
        }
        menu = menu
            .menu("Reopen Closed Editor", Box::new(Cmd("reopenClosed")))
            .separator();
        if self.tabs[ix].path().is_some() {
            for group in [
                [
                    ("Copy Path", file_commands::COPY_PATH),
                    ("Copy Relative Path", file_commands::COPY_RELATIVE),
                ],
                [
                    (file_commands::REVEAL_TITLE, file_commands::REVEAL),
                    ("Reveal in Explorer View", file_commands::SHOW),
                ],
            ] {
                for (title, command) in group {
                    menu = menu.menu(title, Box::new(TabAction::File(id.clone(), command)));
                }
                if group[0].1 == file_commands::COPY_PATH
                    && ix == self.active
                    && self.offers_crumbs(crumbs::COPY)
                {
                    menu = menu.menu("Copy Breadcrumbs Path", Box::new(Cmd(crumbs::COPY)));
                }
                menu = menu.separator();
            }
        }
        if self.model_index(ix).is_some() && !self.detached_tab(ix) {
            let mut sides = NativeMenu::new();
            for (title, command) in [
                ("Split Up", "workbench.action.splitEditorUp"),
                ("Split Down", "workbench.action.splitEditorDown"),
                ("Split Left", "workbench.action.splitEditorLeft"),
                ("Split Right", "workbench.action.splitEditorRight"),
            ] {
                sides = sides.menu(title, Box::new(TabAction::Split(id.clone(), command)));
            }
            menu = menu.submenu("Split", sides);
        }
        if let Some(term) = self.tab_terminal(ix) {
            let run = |name| Box::new(terminals::list::ListAction(term, name));
            menu = menu
                .menu("Change Color...", run("changeColor"))
                .menu("Change Icon...", run("changeIcon"))
                .menu(
                    "Move Terminal into Panel",
                    Box::new(TabAction::MoveTerminalToPanel(id.clone())),
                )
                .menu("Rename...", run("rename"))
                .menu("Toggle Size to Content Width", run("sizeToContentWidth"));
        }
        if self.roams(ix) {
            let action = |command| Box::new(TabAction::Window(id.clone(), command));
            menu = menu.menu("Move into New Window", action(detached::MOVE));
            if self.can_duplicate(ix) {
                menu = menu.menu("Copy into New Window", action(detached::COPY));
            }
        }
        if self.detachable_file(ix) {
            let (title, command) = if self.detached_tab(ix) {
                ("Return Editor to Main Window", detached::RETURN)
            } else {
                ("Move into New Window", detached::MOVE)
            };
            menu = menu
                .menu(title, Box::new(TabAction::Window(id.clone(), command)))
                .menu(
                    "Copy into New Window",
                    Box::new(TabAction::Window(id.clone(), detached::COPY)),
                );
        }
        if self.groups.is_preview(ix) {
            menu = menu.menu("Keep Open", Box::new(TabAction::Keep(id.clone())));
        }
        menu.menu(
            if pinned { "Unpin" } else { "Pin" },
            Box::new(TabAction::Pin(id, !pinned)),
        )
    }

    pub(super) fn tab_action(
        &mut self,
        action: &TabAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The tab order can change while a native context menu is open.
        let id = match action {
            TabAction::Pin(id, _)
            | TabAction::Window(id, _)
            | TabAction::Keep(id)
            | TabAction::Close(id)
            | TabAction::MoveTerminalToPanel(id)
            | TabAction::Extension(id, _, _)
            | TabAction::Run(id, _)
            | TabAction::Split(id, _)
            | TabAction::File(id, _)
            | TabAction::CloseMany(id, _) => id,
        };
        let Some(ix) = self.tabs.iter().position(|tab| tab.tab_id() == *id) else {
            return;
        };
        match action {
            TabAction::Extension(_, command, list) => {
                if self.may_use_extensions(cx)
                    && let Some(tab) = self.tab_context(ix, cx)
                {
                    self.send(
                        json!({"type":"tabCommand", "command":command, "tab":tab, "list":list}),
                    );
                }
            }
            TabAction::Run(_, command) => {
                self.activate(ix, w, cx);
                self.command(&Cmd(command), w, cx);
            }
            TabAction::Window(_, command) => {
                let returning = *command == detached::RETURN;
                if *command == detached::COPY || self.detached_tab(ix) == returning {
                    self.window_editor(command, ix, w, cx);
                }
            }
            TabAction::Close(_) => self.close(ix, w, cx),
            TabAction::MoveTerminalToPanel(_) => self.terminal_to_panel(ix, w, cx),
            TabAction::Keep(_) => self.keep_open(ix, cx),
            TabAction::Split(_, command) => {
                self.activate(ix, w, cx);
                self.split_editor(command, w, cx);
            }
            TabAction::File(_, command) => {
                if let Some(path) = self.tabs[ix].path().map(Path::to_owned) {
                    self.file_command(command, Some(path), w, cx);
                } else {
                    self.activate(ix, w, cx);
                    self.file_command(command, None, w, cx);
                }
            }
            TabAction::Pin(_, pinned) => self.pin_tab(ix, *pinned, cx),
            TabAction::CloseMany(_, command) => self.close_editors(command, Some(ix), w, cx),
        }
    }

    pub(super) fn keep_preview(&mut self, ix: usize, cx: &mut Context<Self>) {
        if !self.groups.is_preview(ix) {
            return;
        }
        self.groups.keep(ix);
        if let Some(path) = self.tabs[ix].path() {
            self.record_recent(recent::Entry::File(path.to_owned()), cx);
        }
    }

    fn keep_open(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.keep_preview(ix, cx);
        self.sync_tabs();
        cx.notify();
    }

    pub(super) fn pin_tab(&mut self, ix: usize, pinned: bool, cx: &mut Context<Self>) {
        let Some(group) = self.groups.group_of(ix) else {
            return;
        };
        if pinned {
            self.keep_preview(ix, cx);
        }
        self.groups.set_pinned(ix, pinned);
        if let Some(slot) = self.groups.indices(group).iter().position(|&i| i == ix) {
            self.groups.reveal(group, slot);
        }
        self.sync_tabs();
        cx.notify();
    }

    pub(super) fn place_tab(
        &mut self,
        ix: usize,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let quiet = placement.background || placement.preserve_focus;
        let away = self.turn_to_main(ix);
        let before = self.groups.let_roam(self.roams(ix));
        let ix = self.place_tab_in_front(ix, placement, w, cx);
        self.groups.let_roam(before);
        if let Some(tab) = away.filter(|_| quiet) {
            self.turn_back(&tab);
        }
        ix
    }

    fn place_tab_in_front(
        &mut self,
        mut ix: usize,
        mut placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        if !placement.background {
            self.keep_passing(ix);
        }
        if self.groups.group_of(ix).is_none() && !placement.background {
            self.choose_part(ix, &mut placement.column, w, cx);
            // A locked group only takes editors that ask for it.
            if matches!(placement.column, None | Some(-1)) && self.groups.locked_focus() {
                placement.column = Some(self.open_group() as i32);
            }
            self.after_open(ix, w, cx);
        }
        // Code - OSS sends zero-based columns. Beside targets the next
        // pane. The caller resolves an existing view in that pane first.
        let mut previous = self.active;
        let origin = self.groups.focused();
        let origin = match self.groups.selected(origin) {
            // The group above was made for this editor.
            None if self.groups.is_above(origin) => self.groups.main(),
            _ => origin,
        };
        let mut had_editor = self.groups.selected(origin).is_some();
        let empty_focus = !had_editor && previous == NO_EDITOR;
        if !placement.background {
            self.groups.position_new(ix, self.tabs.len());
        }
        if empty_focus && placement.background {
            self.groups.sync_background(self.tabs.len());
        } else {
            self.groups.sync(self.tabs.len(), previous);
        }
        if let Some(column) = placement.column {
            let down = self
                .settings
                .at(None, "workbench.editor.openSideBySideDirection", "")
                == "down";
            if self.roams(ix) {
                self.groups.place_column(ix, column, down);
            } else {
                (self.groups).in_main(|groups| groups.place_column(ix, column, down));
            }
        }
        if self.detached_tab(ix) || placement.preview == Some(false) {
            self.groups.keep(ix);
        } else if placement.preview == Some(true)
            && matches!(
                self.tabs[ix],
                Tab::Doc(_) | Tab::Linked(_) | Tab::Virtual(_) | Tab::Unopened(_) | Tab::Image(_)
            )
            && let Some(old) = self.groups.preview_tab(ix)
            && match &self.tabs[old] {
                Tab::Virtual(doc) => {
                    !doc.dirty() && !doc.saving() && doc.editor.read(cx).value() == doc.text
                }
                Tab::Doc(_) | Tab::Linked(_) => self
                    .model_index(old)
                    .and_then(|ix| self.tabs[ix].doc())
                    .is_some_and(|doc| {
                        !doc.dirty() && !doc.disk_warning && doc.editor.read(cx).value() == doc.text
                    }),
                Tab::Unopened(_) | Tab::Image(_) => true,
                Tab::Notebook(book) => book.can_give_way(),
                _ => false,
            }
        {
            // Retire the old view without publishing an intermediate focus
            // change or adding a replaced preview to the closed-editor list.
            self.discard_tab(old, w, cx);
            had_editor &= previous != old;
            ix -= usize::from(old < ix);
            previous = if previous == NO_EDITOR {
                NO_EDITOR
            } else if previous == old {
                ix
            } else {
                previous - usize::from(old < previous)
            };
            self.active = previous;
        }
        if empty_focus
            && (placement.background || placement.preserve_focus)
            && self.groups.focus_empty(origin)
        {
            self.sync_panels();
            self.title(w);
            if let Some(doc) = self.tabs[ix].doc().filter(|doc| doc.key().is_some()) {
                self.send(doc.snapshot(false));
            }
            cx.notify();
            return ix;
        }
        let still_visible = self.groups.visible(previous);
        if had_editor
            && (placement.background
                || (placement.preserve_focus
                    && still_visible
                    && (ix == self.groups.outer(previous) || self.groups.visible(ix))))
        {
            // A background document load or a reveal beside the active
            // editor must publish its model without stealing keyboard focus.
            self.groups.sync(self.tabs.len(), previous);
            self.sync_panels();
            self.title(w);
            if let Some(doc) = self.tabs[ix].doc().filter(|doc| doc.key().is_some()) {
                self.send(doc.snapshot(ix == previous));
            }
            cx.notify();
            return ix;
        }
        let focus = w.focused(cx).filter(|_| {
            placement.preserve_focus
                && !self.tabs.get(previous).is_some_and(|tab| {
                    #[cfg(any(target_os = "macos", windows))]
                    if let Some(pane) = tab.pane() {
                        return pane.panel.focus_handle(cx).is_focused(w);
                    }
                    if let Tab::Search(page) = tab {
                        return page.focus.is_focused(w) || page.search.focused(w, cx);
                    }
                    if let Tab::Image(page) = tab {
                        return page.focus(cx).is_focused(w);
                    }
                    if let Tab::Carousel(page) = tab {
                        return page.carousel.read(cx).has_focus(w, cx);
                    }
                    if let Tab::Changes(page) = tab {
                        return page.focus.is_focused(w);
                    }
                    if let Tab::Images(pair) = tab {
                        let viewer = pair.sides.read(cx).viewer();
                        return viewer.is_some_and(|v| v.focus_handle(cx).is_focused(w));
                    }
                    if let Tab::Terminal(page) = tab {
                        return self
                            .editor_terminal(page)
                            .is_some_and(|term| term.read(cx).owns_focus(w, cx));
                    }
                    if let Tab::Browser(page) = tab {
                        return page.browser.focus_handle(cx).is_focused(w)
                            || page.address.focus_handle(cx).is_focused(w);
                    }
                    tab.editor()
                        .is_some_and(|editor| editor.focus_handle(cx).is_focused(w))
                })
        });
        self.activate(ix, w, cx);
        if let Some(focus) = focus {
            w.focus(&focus, cx)
        }
        self.front_index()
    }

    pub(super) fn new_in_group(&mut self, group: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.in_main(true, w, cx, move |app, w, cx| {
            app.new_in_group(group, w, cx)
        }) {
            return;
        }
        let group = match self.groups.window_of(group) {
            groups::MAIN => group,
            _ => self.groups.chosen_in(groups::MAIN),
        };
        let place = host::Placement {
            column: Some(group as i32),
            ..Default::default()
        };
        self.new_file_at(place, w, cx);
    }

    pub(super) fn close_empty_group(
        &mut self,
        group: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let active = self.groups.focused() == group;
        if self.groups.close_empty(group) {
            if active {
                self.focus_group_at(self.groups.focused(), w, cx);
                return;
            }
            self.sync_tabs();
            self.sync_panels();
            cx.notify();
        }
    }

    pub(super) fn group_command(&mut self, command: &str, w: &mut Window, cx: &mut Context<Self>) {
        if linked::is_split(command) {
            self.split_editor(command, w, cx);
            return;
        }
        let focused = self.groups.focused();
        let grid = self.groups.grid();
        let count = grid.len();
        // The first, last, next and previous one are in the same window. The
        // numbers go through all windows.
        let target = match command {
            "group.first" => Some(grid.start),
            "group.second" => Some(1),
            "group.third" => Some(2),
            "group.fourth" => Some(3),
            "group.fifth" => Some(4),
            "group.sixth" => Some(5),
            "group.seventh" => Some(6),
            "group.eighth" => Some(7),
            "group.ninth" => Some(8),
            "group.last" => Some(grid.end - 1),
            "group.next" => Some(match focused + 1 {
                next if next < grid.end => next,
                _ => grid.start,
            }),
            "group.previous" => match focused > grid.start {
                true => Some(focused - 1),
                false => Some(grid.end - 1),
            },
            _ => None,
        };
        if let Some(group) = target {
            if group == self.groups.columns() {
                let stacked = self
                    .settings
                    .get("workbench.editor.openSideBySideDirection", "")
                    == "down";
                self.groups.add_empty_after(grid.end - 1, stacked);
                return self.focus_group_at(self.groups.focused(), w, cx);
            }
            self.focus_group_at(group, w, cx);
            return;
        }
        match command {
            "group.keep" => self.keep_open(self.active, cx),
            "group.pin" | "group.unpin" => self.pin_tab(self.active, command == "group.pin", cx),
            "group.toggleLayout" if self.groups.split() => {
                self.groups.set_maximized(false);
                self.groups.cancel_expansion();
                self.groups.layout.transpose();
                cx.notify();
            }
            "group.join" => {
                self.groups.merge();
                self.focus_group_at(self.groups.main(), w, cx);
            }
            "group.move" if self.groups.split() => {
                let next = grid.start + (focused + 1 - grid.start) % count;
                self.groups.move_to(self.active, next);
                self.activate(self.active, w, cx);
            }
            "group.move" | "group.toggleLayout" => {
                // Preserve the single-group layout actions without duplicating
                // a document when the user only asked to move it.
                if self.tabs.is_empty() {
                    self.new_file(w, cx);
                }
                let ix = if self.groups.indices(focused).len() == 1 {
                    self.untitled += 1;
                    let ix = self.add_doc(None, Default::default(), w, cx);
                    self.groups.sync(self.tabs.len(), self.active);
                    ix
                } else {
                    self.active
                };
                self.groups.split_tab(ix, command == "group.toggleLayout");
                self.activate(ix, w, cx);
            }
            _ => {}
        }
    }

    pub(super) fn sync_tabs(&mut self) {
        self.sync_moved_tabs(None);
    }

    pub(super) fn sync_moved_tabs(&mut self, moved: Option<&str>) {
        self.groups.sync(self.tabs.len(), self.active);
        self.sync_cli_wait();
        self.sync_active_problem_file();
        // Native shortcuts also work without a running extension host.
        self.cursor_goals.retain(|id, _| {
            (0..self.groups.len())
                .filter_map(|group| self.groups.showing(group))
                .any(|ix| self.tabs[ix].tab_id() == *id)
        });
        self.column_selections
            .retain(|id, _| self.cursor_goals.contains_key(id));
        // Extensions do not see tabs that are about to close again.
        if self.saves.hides_tabs() {
            return;
        }
        let Some(host) = &self.host else { return };
        // An editor inside of a comparison is a part of that tab.
        let own = (0..self.tabs.len()).filter(|ix| !self.groups.is_inner(*ix));
        let tabs = own.map(|ix| self.tab_item(ix)).collect::<Vec<_>>();
        let active = if self.active >= self.tabs.len() {
            -1
        } else {
            self.groups.public(self.front_index()) as i64
        };
        let mut snapshot = json!({"type":"tabs","active":active,"focused":self.groups.focused(),"tabs":tabs,"groups":self.groups.snapshot()});
        if self.active_merge().is_some() {
            snapshot["mergeEditor"] = true.into();
        }
        if self.last_tabs.as_ref() != Some(&snapshot) {
            self.sync_browser_tabs();
            // Reopening a hidden view creates a fresh TextEditor even if
            // the viewport, document version and tab ID are unchanged.
            let visible = (0..self.groups.len())
                .filter_map(|group| self.groups.showing(group))
                .map(|ix| self.tabs[ix].tab_id())
                .collect::<std::collections::BTreeSet<_>>();
            self.viewports.retain(|id, _| visible.contains(id));
            // The host pairs these bounded messages with the following layout.
            for document in new_diff_documents(&self.tabs, self.last_tabs.as_ref()) {
                host.send(document);
            }
            for list in diff::many::new_lists(&self.tabs, self.last_tabs.as_ref()) {
                host.send(list);
            }
            self.last_tabs = Some(snapshot.clone());
            if let Some(id) = moved {
                snapshot["movedTab"] = id.into();
            }
            host.send(snapshot);
        }
    }

    pub(super) fn close_tabs(
        &mut self,
        ids: &[String],
        preserve_focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.close_group_tabs(ids, &[], preserve_focus, w, cx)
    }

    pub(super) fn close_group_tabs(
        &mut self,
        ids: &[String],
        close_groups: &[usize],
        preserve_focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Preflight the entire request. Never let an extension discard unsaved
        // work or close an unrelated tab after the user rearranges the strip.
        let mut indices = Vec::with_capacity(ids.len());
        let mut dirty = std::collections::BTreeSet::new();
        for id in ids {
            let Some(ix) = self.tabs.iter().position(|t| &t.tab_id() == id) else {
                return false;
            };
            self.leave_list(ix);
            let tab = &self.tabs[ix];
            if self.detached_unsynced(ix, cx)
                || matches!(tab, Tab::Terminal(page) if self.terminal_running(page,cx))
                || matches!(tab, Tab::Virtual(doc) if doc.saving())
                || matches!(tab, Tab::Notebook(book) if book.saving())
            {
                return false;
            }
            if self.has_own_changes(ix) {
                let Some(model) = self.own_index(self.groups.text_tab(ix)) else {
                    return false;
                };
                dirty.insert(model);
            }
            indices.push(self.groups.outer(ix));
        }
        indices.sort_unstable();
        indices.dedup();
        // A dirty model must have a view outside the entire close request.
        // Checking tabs one at a time could allow two closing siblings to
        // count each other as the surviving editor.
        if !dirty.is_empty() {
            for ix in 0..self.tabs.len() {
                if indices.binary_search(&self.groups.outer(ix)).is_err()
                    && let Some(model) = self.own_index(ix)
                {
                    dirty.remove(&model);
                }
            }
            if !dirty.is_empty() {
                return false;
            }
        }
        let requested = close_groups
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        if !requested.is_empty() {
            // A group may have gained or lost tabs since the host snapshot.
            // Validate all memberships before closing anything.
            if requested.last().is_some_and(|&g| g >= self.groups.len()) {
                return false;
            }
            let mut members: Vec<_> = requested
                .iter()
                .flat_map(|&g| self.groups.indices(g).iter().copied())
                .collect();
            members.sort_unstable();
            if members != indices {
                return false;
            }
        }
        self.remove_tabs(indices, close_groups, preserve_focus, w, cx);
        true
    }

    /// Close these tabs without asking, then the groups that are now empty.
    pub(super) fn remove_tabs(
        &mut self,
        indices: Vec<usize>,
        close_groups: &[usize],
        preserve_focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let requested = close_groups
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        let focus = w
            .focused(cx)
            .filter(|_| preserve_focus && !indices.contains(&self.front_index()));
        let auto_close = self.groups.closes_empty();
        if auto_close {
            // Already empty groups must go before tab removals can renumber them.
            for &group in requested.iter().rev() {
                if self.groups.indices(group).is_empty() {
                    self.close_empty_group(group, w, cx);
                }
            }
        }
        self.closed_editors.begin_batch();
        // Close inactive tabs first so selection never jumps through tabs that
        // are also closing. Retain tab identities while global indices change.
        let mut ordered = indices
            .into_iter()
            .map(|ix| {
                (
                    ix == self.front_index(),
                    self.groups.visible(ix),
                    self.tabs[ix].tab_id(),
                )
            })
            .collect::<Vec<_>>();
        ordered.reverse();
        ordered.sort_by_key(|&(active, visible, _)| (active, visible));
        for (_, _, id) in ordered {
            if let Some(ix) = self.tabs.iter().position(|tab| tab.tab_id() == id) {
                self.remove(ix, w, cx);
            }
        }
        self.closed_editors.end_batch();
        if !auto_close {
            // Explicit group closes override the preference to retain empty
            // groups. An ordinary tab close never enters this loop.
            for &group in requested.iter().rev() {
                self.close_empty_group(group, w, cx);
            }
        }
        if let Some(focus) = focus {
            w.focus(&focus, cx);
        }
    }

    pub(super) fn reveal_range(
        &self,
        path: &Path,
        tab_id: Option<&str>,
        start: Pos,
        end: Pos,
        kind: u8,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self
            .text_view_index(path, tab_id)
            .filter(|&ix| self.groups.visible(ix))
            .and_then(|ix| self.tabs[ix].editor())
        else {
            return;
        };
        Self::reveal_editor(editor, start, end, kind, cx);
    }

    pub(super) fn reveal_editor(
        editor: &Entity<EditorState>,
        start: Pos,
        end: Pos,
        kind: u8,
        cx: &mut gpui::App,
    ) {
        editor.update(cx, |state, cx| {
            let height = f64::from(f32::from(state.line_height().unwrap_or(gpui::px(20.))));
            let bounds = state.input_bounds();
            let viewport = f64::from(f32::from(bounds.size.height)).max(height);
            let scroll = -state.scroll_y_f64();
            let first = start.line.min(state.text().lines_len().saturating_sub(1));
            let last = end
                .line
                .min(state.text().lines_len().saturating_sub(1))
                .max(first);
            let range = start.byte(state.text())..end.byte(state.text());
            // Folded and wrapped lines shift every row below them.
            let map = state.display_map();
            let row = |line| {
                if map.wrap_row_count() > 0 && map.text().len() == state.text().len() {
                    map.offset_to_display_row(state.text().line_start_offset(line), false)
                } else {
                    line
                }
            };
            // Prefer shaped coordinates for wrapped text already in the viewport.
            let (top, bottom) = if let Some(rect) = state.range_to_bounds(&range) {
                let y = scroll + f64::from(f32::from(rect.origin.y - bounds.origin.y));
                (y, y + f64::from(f32::from(rect.size.height)).max(height))
            } else {
                (row(first) as f64 * height, (row(last) + 1) as f64 * height)
            };
            let target = match kind {
                3 => top,
                4 => bottom - viewport,
                0 | 2 if top >= scroll && bottom <= scroll + viewport => return,
                1 | 2 => top - (viewport - (bottom - top)).max(0.) / 2.,
                _ if top < scroll => top,
                _ => (bottom - viewport).min(top),
            };
            state.set_scroll_y_f64(-target.max(0.), cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::diff::{DiffEditor, Prepared};
    use super::*;

    #[test]
    fn compared_texts_follow_snapshots_across_moves_refresh_and_host_restart() {
        let comparison = |id, version, uri: &str| {
            let mut editor = DiffEditor::new(
                "Changes".into(),
                "history:/old".into(),
                uri.into(),
                Prepared::new("before".into(), "draft 😀\r\n".into()),
            );
            editor.version = version;
            Tab::Diff(Box::new(editor), id)
        };
        let file = "file:///tmp/a%20b.txt";
        let tabs = [comparison(2, 2, "mem:/a"), comparison(3, 3, file)];
        let previous = json!({"tabs": tabs.iter().map(Tab::tab_snapshot).collect::<Vec<_>>()});
        let sent = |id, version, uri| {
            json!({"type":"diffDocument","tabId":id,"original":"history:/old","modified":uri,
            "version":version,"encoding":"utf8","before":"before","text":"draft 😀\r\n"})
        };
        let expected = |version| sent("diff:3", version, file);
        assert_eq!(
            new_diff_documents(&tabs, None).collect::<Vec<_>>(),
            [sent("diff:2", 2, "mem:/a"), expected(3)]
        );
        assert!(
            new_diff_documents(&tabs[..], Some(&previous))
                .next()
                .is_none()
        );
        let updated = [comparison(3, 7, file)];
        assert_eq!(
            new_diff_documents(&updated, Some(&previous)).collect::<Vec<_>>(),
            [expected(7)]
        );
        assert_eq!(
            new_diff_documents(&updated, None).collect::<Vec<_>>(),
            [expected(7)]
        );
    }
}
