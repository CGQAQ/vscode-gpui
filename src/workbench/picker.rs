use super::*;
use std::collections::BTreeSet;

pub(super) enum Picker {
    Commands,
    /// Choose the file to compare this one with.
    CompareFile(PathBuf),
    Editors(editor_switch::Editors),
    Recent,
    Windows(Vec<windows::WindowItem>),
    LocalHistory(Vec<local_history::Entry>),
    Versions(Box<installs::VersionMenu>),
    Rollback(Box<installs::RollbackMenu>),
    ExtensionProfiles(Vec<String>),
    NewExtensionProfile(bool),
    Transfer(Box<explorer::Review>),
    Repositories(Vec<usize>),
    GitStashes(Box<source_control::GitPlan>),
    Branches {
        list: Option<source_control::Branches>,
        _load: Task<()>,
    },
    NewBranch(source_control::Branches),
    Breakpoint(debug::BreakpointEdit),
    Debug(debug::DebugInput),
    Coverage(coverage::Menu),
    Modes(Vec<String>),
    Encoding(encoding::Menu),
    Eol(eol::Menu),
    Indent(indentation::Menu),
    TerminalFolder(terminals::Destination),
    TerminalProfile(Box<terminals::profiles::Menu>),
    ViewLocation(Box<view_locations::Menu>),
    DebugConsoles(Vec<(String, String, String)>),
    TaskRuns(tasks::Menu),
    TaskConfig(Box<tasks::Config>),
    FolderTasks(tasks::FolderMenu),
    OutputChannels(Vec<Option<String>>),
    LogLevel(String),
    Themes,
    IconThemes {
        kind: file_icons::Kind,
        items: Vec<file_icons::Entry>,
        _load: Task<()>,
    },
    Files,
    WorkspaceSymbols {
        session: u64,
        state: symbols::Search,
    },
    DocumentSymbols {
        panel: Option<String>,
        session: u64,
        path: PathBuf,
        version: u64,
        items: Option<Vec<host::Symbol>>,
    },
    Line,
    Extension {
        request_id: u64,
        title: Option<String>,
        placeholder: Option<String>,
        items: Option<Vec<host::PickItem>>,
        checked: Option<BTreeSet<usize>>,
        input: Box<quick_input::State>,
    },
    Locations {
        targets: Vec<language::Target>,
        references: bool,
    },
}

// The extension's original handles remain stable when the list is filtered,
// re-ranked, or contains gaps left by separators.
pub(super) fn checked_handles(
    many: bool,
    items: Option<&[host::PickItem]>,
) -> Option<BTreeSet<usize>> {
    let items = items?;
    many.then(|| {
        items
            .iter()
            .filter(|item| item.picked)
            .map(|item| item.handle)
            .collect()
    })
}

impl Picker {
    pub(super) fn input(&self) -> Option<&quick_input::State> {
        match self {
            Self::Extension { input, .. } => Some(input),
            _ => None,
        }
    }

    pub(super) fn checked(&self) -> Option<&BTreeSet<usize>> {
        match self {
            Self::Extension { checked, .. } => checked.as_ref(),
            _ => None,
        }
    }

    pub(super) fn prompt(&self) -> &str {
        match self {
            Self::Breakpoint(edit) => edit.prompt(),
            Self::Debug(input) => input.prompt(),
            Self::Coverage(_) => "Filter Coverage by Test",
            Self::Encoding(menu) => menu.prompt(),
            Self::Eol(_) => "Select End of Line Sequence",
            Self::Indent(menu) => menu.prompt(),
            Self::Modes(_) => "Select Language Mode",
            Self::TerminalProfile(menu) => menu.prompt(),
            Self::ViewLocation(menu) => menu.prompt(),
            Self::TerminalFolder(_) => "Select the working directory for the new terminal",
            Self::Themes => "Select Color Theme",
            Self::TaskRuns(menu) => menu.prompt(),
            Self::TaskConfig(menu) => menu.prompt(),
            Self::FolderTasks(_) => "Folder-open tasks · Each command requires separate approval",
            Self::DebugConsoles(_) => "Select Debug Console",
            Self::OutputChannels(_) => "Show Output Channel",
            Self::LogLevel(_) => "Set Log Level",
            Self::IconThemes {
                kind: file_icons::Kind::Product,
                ..
            } => "Select Product Icon Theme",
            Self::IconThemes { .. } => "Select File Icon Theme",
            Self::Repositories(_) => "Select a Git repository",
            Self::GitStashes(_) => "Select a stash to apply and keep",
            Self::Branches { .. } => "Select a local branch to switch to",
            Self::NewBranch(_) => "Enter a new branch name",
            Self::Commands => "Type the name of a command to run",
            Self::Files => "Search files by name",
            Self::CompareFile(_) => "Select a file to compare with",
            Self::Editors(editors) => editors.prompt(),
            Self::Transfer(review) => review.prompt(),
            Self::LocalHistory(_) => "Search local history by file or date to compare and restore",
            Self::Versions(menu) => &menu.prompt,
            Self::Rollback(menu) => &menu.prompt,
            Self::ExtensionProfiles(_) => "Select an extension profile for this workspace",
            Self::NewExtensionProfile(_) => "Enter a new extension profile name",
            Self::Recent => "Search recently opened files, folders and workspaces",
            Self::Windows(_) => "Select a window to switch to",
            Self::WorkspaceSymbols { .. } => "Go to Symbol in Workspace",
            Self::DocumentSymbols { .. } => "Go to Symbol in Editor",
            Self::Line => "Go to Line/Column (e.g. 15:3)",
            Self::Extension { placeholder, .. } => placeholder.as_deref().unwrap_or(""),
            Self::Locations { references, .. } => {
                if *references {
                    "Go to reference"
                } else {
                    "Go to location"
                }
            }
        }
    }
}

#[derive(Clone)]
pub(super) struct Choice {
    pub glyph: Option<&'static [u8]>,
    pub title: String,
    pub detail: String,
    pub(super) index: usize,
    score: usize,
}

fn score(label: &str, query: &str) -> Option<usize> {
    if query.is_empty() {
        return Some(0);
    }
    let label = label.to_lowercase();
    if let Some(at) = label.find(query) {
        return Some(at);
    }
    let mut tail = label.as_str();
    for needle in query.chars() {
        let index = tail.find(needle)?;
        tail = &tail[index + needle.len_utf8()..];
    }
    // A query like "insertsnip" should find "Snippets: Insert Snippet"
    // before "Insert Test Snippet", even with the category in front.
    if label.contains(' ')
        && let Some(at) = label.replace(' ', "").find(query)
    {
        return Some(512 + at);
    }
    Some(1024 + label.len() - tail.len())
}

impl Workbench {
    pub(super) fn quick_open(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_with_query(Picker::Files, query, window, cx);
        self.index_quick_files(cx);
    }

    pub(super) fn index_quick_files(&mut self, cx: &mut Context<Self>) {
        let root = self.workspace.project.clone();
        let revision = self.folder_changes.revision;
        let exclusions = self.workspace.excludes.clone();
        let index = cx.background_spawn(async move {
            let files = workspace::list_files(&root, &exclusions);
            (files, exclusions)
        });
        cx.spawn(async move |this, cx| {
            let (files, exclusions) = index.await;
            let _ = this.update(cx, |this, cx| {
                if this.folder_changes.revision != revision
                    || !this.workspace.excludes.same_snapshot(&exclusions)
                {
                    return;
                }
                this.quick_files = files;
                if matches!(this.picker, Some(Picker::Files | Picker::CompareFile(_))) {
                    this.filter(cx)
                }
            });
        })
        .detach();
    }

    pub(super) fn pick(&mut self, picker: Picker, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_with_query(picker, "", window, cx);
    }

    pub(super) fn pick_with_query(
        &mut self,
        picker: Picker,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.picker.is_some() {
            self.dismiss(window, cx)
        }
        // A host prompt can interrupt review. Never leave a hidden approval live.
        if self.search.review.is_some() {
            self.search.cancel();
        }
        self.cancel_inline(false, cx);
        self.cancel_completion(cx);
        self.dismiss_signature(cx);
        self.query.update(cx, |q, cx| {
            // GPUI shapes the placeholder as one line. Multiline details are
            // rendered in full above the input, including workspace trust prompts.
            let prompt = picker.prompt();
            let hint = if prompt.contains(['\n', '\r']) {
                ""
            } else {
                prompt
            };
            q.set_masked(
                picker.input().is_some_and(|input| input.options.password),
                window,
                cx,
            );
            q.set_placeholder(hint.to_string(), window, cx);
            q.set_value(query.to_owned(), window, cx);
            q.focus(window, cx);
        });
        self.picker = Some(picker);
        self.input_changed(cx);
        self.filter(cx);
    }
    pub(super) fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.picker.take() {
            Some(Picker::Transfer(_)) => {
                window.focus(&self.explorer.focus, cx);
                cx.notify();
                return;
            }
            Some(Picker::Encoding(menu)) => menu.reply(self, false),
            Some(Picker::Eol(menu)) => menu.reply(self, false),
            Some(Picker::Extension {
                request_id, input, ..
            }) => {
                self.clear_masked_input(window, cx);
                if let Some(live) = input.options.live {
                    self.quick_event(live, "hide", Value::Null);
                } else {
                    self.reply(request_id, false, Value::Null);
                }
            }
            Some(Picker::WorkspaceSymbols { session, .. }) => {
                self.send(json!({"type":"dismissWorkspaceSymbols", "session":session}))
            }
            Some(Picker::DocumentSymbols {
                session,
                version,
                panel,
                items,
                ..
            }) => {
                if items.is_none() {
                    self.send(json!({"type":"dismissDocumentSymbols","session":session}));
                }
                if let Some(id) = panel {
                    self.send(json!({"type":"customNavigation","op":"restore","id":id,"version":version,"state":session}));
                }
            }
            _ => {}
        }
        self.focus_editor(window, cx);
        cx.notify();
    }

    pub(super) fn filter(&mut self, cx: &mut Context<Self>) {
        let Some(picker) = &self.picker else { return };
        if let Picker::Extension {
            items: None, input, ..
        } = picker
        {
            self.choices.clear();
            if input.options.rename_session.is_some() {
                let value = self.query.read(cx).value();
                for (index, candidate) in input.rename_names.iter().enumerate() {
                    if candidate.name != value.as_ref() {
                        self.choices.push(Choice {
                            glyph: None,
                            index,
                            title: candidate.name.clone(),
                            detail: if candidate.ai {
                                "AI generated".into()
                            } else {
                                String::new()
                            },
                            score: 0,
                        });
                    }
                }
                self.choice_scroll.scroll_to_item(0, ScrollStrategy::Top);
            }
            // The input owns Enter until the user navigates to a suggestion.
            self.selected = self.choices.len();
            cx.notify();
            return;
        }
        let input = self.query.read(cx).value().to_lowercase();
        let query = match picker {
            Picker::Editors(editors) => editors.term(&input),
            _ => input.as_str(),
        };
        let mut list = vec![];
        let mut add = |i, title: &str, detail: &str| {
            let key = score(title, query).or_else(|| score(detail, query).map(|rank| rank + 2048));
            if let Some(score) = key {
                list.push(Choice {
                    glyph: None,
                    index: i,
                    title: title.to_owned(),
                    detail: detail.to_owned(),
                    score,
                });
            }
        };
        match picker {
            Picker::Encoding(menu) => menu.choices(add),
            Picker::Eol(menu) => menu.choices(add),
            Picker::Indent(menu) => menu.choices(add),
            Picker::Editors(editors) => editors.choices(self, add),
            Picker::Transfer(review) => review.choices(&self.workspace, add),
            Picker::Versions(menu) => menu.choices(add),
            Picker::Rollback(menu) => menu.choices(add),
            Picker::ExtensionProfiles(names) => {
                let active = self.gallery.profile.name();
                add(
                    0,
                    crate::installed::profiles::DEFAULT,
                    if active.is_none() {
                        "Current"
                    } else {
                        "Original installations"
                    },
                );
                add(
                    1,
                    "Create from Current Extensions…",
                    "Copy packages and enablement",
                );
                add(2, "Create Empty Extension Profile…", "");
                for (i, name) in names.iter().enumerate() {
                    add(
                        i + 3,
                        name,
                        if active == Some(name.as_str()) {
                            "Current · Review packages"
                        } else {
                            "Named profile"
                        },
                    );
                }
            }
            Picker::LocalHistory(entries) => {
                for (index, entry) in entries.iter().enumerate() {
                    let path = self.workspace.project.relative(&entry.path);
                    let detail = format!(
                        "{}{}",
                        entry.description(),
                        entry.former_label(&self.workspace.project)
                    );
                    add(index, &path.to_string_lossy(), &detail);
                }
            }
            Picker::Recent => {
                for (index, entry) in cx.global::<recent::List>().0.iter().enumerate() {
                    add(index, &entry.label(), &entry.detail());
                }
            }
            Picker::Windows(items) => {
                for (index, item) in items.iter().enumerate() {
                    let detail = if item.current { "Current Window" } else { "" };
                    add(index, &self.window_choice(item, cx), detail);
                }
            }
            Picker::GitStashes(plan) => {
                for (index, (oid, message)) in plan.stashes.iter().enumerate() {
                    add(index, &format!("stash@{{{index}}}  {message}"), &oid[..10]);
                }
            }
            Picker::Repositories(candidates) => {
                for &index in candidates {
                    let folder = &self.workspace.project.folders[index];
                    let mark = if index == self.git_folders.selected {
                        "✓ "
                    } else {
                        ""
                    };
                    add(
                        index,
                        &folder.name,
                        &format!("{mark}{}", folder.path.display()),
                    );
                }
            }
            Picker::Branches {
                list: Some(list), ..
            } => {
                add(0, "Create new branch…", &format!("From {}", list.current));
                for (i, (name, oid)) in list.items.iter().enumerate() {
                    let mark = if name == &list.current { "✓ " } else { "" };
                    add(i + 1, name, &format!("{mark}{}", &oid[..8]));
                }
            }
            Picker::WorkspaceSymbols {
                state: symbols::Search::Ready(items),
                ..
            } => {
                for (index, host::WorkspaceSymbol { path, symbol }) in items.iter().enumerate() {
                    let relative = self.workspace.project.relative(path);
                    let path = relative.to_string_lossy();
                    let detail = match &symbol.container {
                        Some(name) => format!("{name} · {path}"),
                        None => path.into_owned(),
                    };
                    list.push(Choice {
                        index,
                        title: symbol.name.clone(),
                        detail,
                        score: 0,
                        glyph: symbol.glyph(),
                    });
                }
            }
            Picker::DocumentSymbols {
                items: Some(items), ..
            } => {
                let term = query.strip_prefix('@').unwrap_or(query);
                let grouped = term.starts_with(':');
                let term = term.strip_prefix(':').unwrap_or(term).trim();
                for (index, symbol) in items.iter().enumerate() {
                    let container = symbol.container.as_deref().unwrap_or("");
                    let detail = [Some(container), symbol.detail.as_deref()]
                        .into_iter()
                        .flatten()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    if let Some(score) = score(&symbol.name, term).or_else(|| {
                        score(&format!("{} {container}", symbol.name), term).map(|s| s + 2048)
                    }) {
                        list.push(Choice {
                            index,
                            score,
                            glyph: symbol.glyph(),
                            title: symbol.name.clone(),
                            detail: if grouped {
                                if detail.is_empty() {
                                    symbol.kind_label().into()
                                } else {
                                    format!("{} · {detail}", symbol.kind_label())
                                }
                            } else {
                                detail
                            },
                        });
                    }
                }
                if grouped {
                    list.sort_by_key(|c| (items[c.index].kind_label(), c.score));
                } else {
                    list.sort_by_key(|c| c.score);
                }
            }
            Picker::TerminalProfile(menu) => menu.choices(add),
            Picker::ViewLocation(menu) => menu.choices(add),
            Picker::TerminalFolder(_) => {
                let project = &self.workspace.project;
                for i in terminals::shell_folders(project, self.active_path()) {
                    let folder = &project.folders[i];
                    add(i, &folder.name, &folder.path.to_string_lossy());
                }
            }
            Picker::Modes(modes) => {
                for (i, id) in modes.iter().enumerate() {
                    add(i, &mode_name(id), id);
                }
            }
            Picker::Commands => {
                let diff = matches!(self.tabs.get(self.active), Some(Tab::Diff(..)));
                for (i, (id, title, key)) in COMMANDS.iter().enumerate() {
                    if search_editor::in_editor(id)
                        && !matches!(self.tabs.get(self.active), Some(Tab::Search(_)))
                    {
                        continue;
                    }
                    if (*id == replacement::REVIEW
                        && (!self.search.replacing || self.search.matches.is_empty()))
                        || (*id == replacement::CANCEL && !self.search.searching)
                    {
                        continue;
                    }
                    if *id == search_editor::HANDOFF && self.search.matches.is_empty() {
                        continue;
                    }
                    if browsers::handles(id) && !self.browser_available(id) {
                        continue;
                    }
                    if find_view::handles(id) && !self.search_available(id) {
                        continue;
                    }
                    if file_commands::hidden(id)
                        || tree_find::handles(id)
                        || explorer::compact(id).is_some()
                    {
                        continue;
                    }
                    if !self.partial_available(id) || !self.merge_available(id) {
                        continue;
                    }
                    if !self.sizing_available(id) {
                        continue;
                    }
                    if zen::command(id) && *id != zen::TOGGLE && !self.zen_active() {
                        continue;
                    }
                    if let Some(action) = hierarchy::command(id)
                        && !self
                            .hierarchy
                            .as_ref()
                            .is_some_and(|view| view.page.allows(action))
                    {
                        continue;
                    }
                    let title = match *id {
                        "navigate.next" if self.active_merge().is_some() => "Go to Next Conflict",
                        "navigate.prev" if self.active_merge().is_some() => {
                            "Go to Previous Conflict"
                        }
                        "navigate.next" if diff => "Go to Next Change",
                        "navigate.prev" if diff => "Go to Previous Change",
                        "highlight.trigger" if diff => continue,
                        coverage::FILTER if !self.coverage.can_filter() => continue,
                        coverage::FILTER_EDITOR
                            if !self
                                .tabs
                                .get(self.active)
                                .and_then(Tab::doc)
                                .is_some_and(|doc| self.coverage.editor_filter(doc)) =>
                        {
                            continue;
                        }
                        coverage::CLEAR_FILTER if self.coverage.filtered_test().is_none() => {
                            continue;
                        }
                        "git.selectRepository" if self.workspace.project.folders.len() <= 1 => {
                            continue;
                        }
                        _ => title,
                    };
                    let shortcut = self.palette_shortcut(id, key, cx);
                    add(i, title, &shortcut);
                }
                for (i, (cmd, key)) in self.palette_entries(cx).enumerate() {
                    let detail = key.map(|k| format!("{}   {k}", cmd.id));
                    add(
                        COMMANDS.len() + i,
                        &cmd.title,
                        detail.as_deref().unwrap_or(&cmd.id),
                    );
                }
            }
            Picker::IconThemes { kind, items, .. } => {
                let active = self.active_icon_theme(*kind);
                for (i, item) in items.iter().enumerate() {
                    let mark = if item.id.as_deref() == active {
                        "✓ "
                    } else {
                        ""
                    };
                    add(i, &item.label, &format!("{mark}{}", item.detail));
                }
            }
            Picker::FolderTasks(menu) => {
                for (index, (name, detail)) in menu.choices().enumerate() {
                    add(index, name, detail)
                }
            }
            Picker::TaskConfig(menu) => {
                for (index, (name, detail)) in menu.choices().enumerate() {
                    add(index, name, detail);
                }
            }
            Picker::TaskRuns(menu) => {
                for (index, (_, name, detail)) in menu.items.iter().enumerate() {
                    add(index, name, detail);
                }
            }
            Picker::Coverage(menu) => menu.choices(add),
            Picker::DebugConsoles(items) => {
                for (index, (_, label, detail)) in items.iter().enumerate() {
                    add(index, label, detail);
                }
                add(items.len(), "Start a New Debug Session", "");
            }
            Picker::OutputChannels(items) => {
                for (i, id) in items.iter().enumerate() {
                    let mark = if *id == self.channels.selected {
                        "✓ "
                    } else {
                        ""
                    };
                    if let Some(key) = id {
                        if let Some(ch) = self.channels.listed(key) {
                            add(i, &ch.label, &format!("{mark}{}", ch.extension));
                        }
                    } else {
                        add(i, "Code GPUI", &format!("{mark}Workbench"));
                    }
                }
            }
            Picker::LogLevel(id) => {
                if let Some(ch) = self.channels.listed(id) {
                    for (ix, level) in output::LEVELS.iter().enumerate() {
                        add(ix, level, if ch.level == Some(ix) { "✓" } else { "" });
                    }
                }
            }
            Picker::Themes => {
                let active = &cx.global::<theme::Active>().id;
                for (i, theme) in self.themes.iter().enumerate() {
                    let mark = if &theme.id == active { "✓ " } else { "" };
                    let detail = format!("{mark}{} · {}", theme.source, theme.kind);
                    add(i, &theme.label, &detail);
                }
            }
            Picker::Files | Picker::CompareFile(_) => {
                for (i, path) in self.quick_files.iter().enumerate() {
                    let relative = self.workspace.project.relative(path);
                    add(i, &name(path), &relative.to_string_lossy());
                    if query.is_empty() && i >= 199 {
                        break;
                    }
                }
            }
            Picker::Extension {
                items: Some(items),
                input,
                ..
            } => {
                let options = &input.options;
                for item in items {
                    let rank = score(&item.label, query)
                        .or_else(|| {
                            item.description
                                .as_deref()
                                .filter(|_| options.match_description != Some(false))
                                .and_then(|s| score(s, query))
                                .map(|n| n + 2048)
                        })
                        .or_else(|| {
                            item.detail
                                .as_deref()
                                .filter(|_| options.match_detail)
                                .and_then(|s| score(s, query))
                                .map(|n| n + 4096)
                        })
                        .or_else(|| item.always_show.then_some(usize::MAX));
                    if let Some(rank) = rank {
                        list.push(Choice {
                            glyph: None,
                            index: item.handle,
                            title: item.label.clone(),
                            detail: item.description.clone().unwrap_or_default(),
                            score: if options.keep_order { 0 } else { rank },
                        });
                    }
                }
            }
            Picker::Locations { targets, .. } => {
                for (i, t) in targets.iter().enumerate() {
                    let relative = self.workspace.project.relative(&t.path);
                    let display = format!(
                        "{}:{}:{}",
                        name(&t.path),
                        t.start.line + 1,
                        t.start.character + 1
                    );
                    add(i, &display, &relative.to_string_lossy());
                }
            }
            _ => {}
        }
        if let Picker::Versions(menu) = picker {
            // Version pages accumulate so filtering can still reach older results.
            list.sort_by_key(|c| c.score);
            if menu.more() {
                list.push(Choice {
                    glyph: None,
                    index: usize::MAX,
                    title: "Load More Versions…".into(),
                    detail: "Open VSX".into(),
                    score: usize::MAX,
                });
            }
        } else if !matches!(
            picker,
            Picker::DocumentSymbols { .. } | Picker::WorkspaceSymbols { .. } | Picker::Coverage(_)
        ) {
            list.sort_by_key(|c| c.score);
            if !matches!(
                picker,
                Picker::Editors(_)
                    | Picker::TaskConfig(_)
                    | Picker::FolderTasks(_)
                    | Picker::Extension { .. }
            ) {
                list.truncate(200);
            }
        }
        self.choices = list;
        let active = match picker {
            Picker::Coverage(_) if query.is_empty() => Some(self.coverage.active_choice()),
            Picker::TerminalProfile(menu) if query.is_empty() => menu.current(),
            Picker::Encoding(menu) if query.is_empty() => menu.current(),
            Picker::Eol(menu) if query.is_empty() => Some(menu.current()),
            Picker::Indent(menu) if query.is_empty() => menu.current(),
            _ => picker.input().and_then(|input| input.options.active),
        };
        self.selected = active
            .and_then(|id| self.choices.iter().position(|row| row.index == id))
            .unwrap_or(0);
        if !picker
            .input()
            .is_some_and(|input| input.options.keep_scroll)
        {
            self.choice_scroll
                .scroll_to_item(self.selected, ScrollStrategy::Top);
        }
        self.choice_focused(cx);
        cx.notify();
    }

    pub(super) fn toggle_choice(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Picker::Extension {
            checked: Some(checked),
            input,
            ..
        }) = &mut self.picker
        else {
            return false;
        };
        if input.options.disabled {
            return true;
        }
        if let Some(choice) = self.choices.get(ix) {
            if !checked.remove(&choice.index) {
                checked.insert(choice.index);
            }
            self.selected = ix;
            let change = input.options.live.map(|live| (live, json!(checked)));
            self.choice_focused(cx);
            if let Some((live, value)) = change {
                self.quick_event(live, "selection", value);
            }
            window.focus(&self.query.focus_handle(cx), cx);
            cx.notify();
        }
        true
    }

    pub(super) fn choose(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Picker::Extension { input, .. }) = &mut self.picker
            && !input.can_accept()
        {
            return;
        }
        if self.accept_live_input(ix, cx) {
            return;
        }
        let item = self.choices.get(ix).map(|choice| choice.index);
        let query = self.query.read(cx).value();
        if item.is_none()
            && matches!(
                self.picker,
                Some(
                    Picker::DocumentSymbols { .. }
                        | Picker::WorkspaceSymbols { .. }
                        | Picker::Versions(_)
                        | Picker::Rollback(_)
                )
            )
        {
            return;
        }
        let Some(picker) = self.picker.take() else {
            return;
        };
        if !matches!(picker, Picker::WorkspaceSymbols { .. }) {
            self.focus_editor(window, cx);
        }
        match picker {
            Picker::Editors(editors) => {
                if let Some(ix) = item.and_then(|row| editors.resolve(row, self)) {
                    self.activate(ix, window, cx);
                }
            }
            Picker::Transfer(review) => self.choose_transfer(review, item, window, cx),
            Picker::Rollback(menu) => {
                if let Some(index) = item {
                    menu.choose(self, index, window, cx);
                }
            }
            Picker::Versions(menu) => {
                if let Some(index) = item {
                    menu.choose(self, index, query.to_string(), window, cx);
                }
            }
            Picker::ExtensionProfiles(names) => {
                use crate::installed::profiles::Source;
                match item {
                    Some(0) => self.review_profile(Source::Workspace, window, cx),
                    Some(choice @ (1 | 2)) => {
                        self.pick(Picker::NewExtensionProfile(choice == 1), window, cx)
                    }
                    Some(i) => {
                        if let Some(name) = names.get(i - 3) {
                            self.review_profile(Source::Named(name.clone()), window, cx)
                        }
                    }
                    _ => {}
                }
            }
            Picker::NewExtensionProfile(copy) => {
                self.review_profile(
                    crate::installed::profiles::Source::Create {
                        name: query.trim().to_owned(),
                        copy,
                    },
                    window,
                    cx,
                );
            }
            Picker::LocalHistory(entries) => {
                if let Some(entry) = item.and_then(|index| entries.get(index)) {
                    self.preview_history(entry.clone(), window, cx);
                }
            }
            Picker::Recent => {
                if let Some(entry) = item
                    .and_then(|index| cx.global::<recent::List>().0.get(index))
                    .cloned()
                {
                    self.open_recent(entry, windows::place(window.modifiers(), cx), window, cx);
                }
            }
            Picker::Windows(items) => {
                if let Some(item) = item.and_then(|index| items.get(index)) {
                    let handle = item.handle;
                    cx.defer(move |cx| {
                        let _ = handle.update(cx, |_, w, _| w.activate_window());
                    });
                }
            }
            Picker::WorkspaceSymbols { session, .. } => {
                self.picker = Some(Picker::WorkspaceSymbols {
                    session,
                    state: symbols::Search::Resolving,
                });
                self.filter(cx);
                self.send(
                    json!({"type":"resolveWorkspaceSymbol", "session":session, "index":item}),
                );
            }
            Picker::DocumentSymbols {
                path,
                version,
                items,
                panel,
                session,
            } => {
                if let Some(id) = &panel {
                    self.send(
                        json!({"type":"customNavigation","op":"release","id":id,"state":session}),
                    );
                }
                if let Some(symbol) = item.and_then(|i| items.as_ref()?.get(i))
                    && self.active_path() == Some(&path)
                    && self.tabs[self.active].pane().map(|pane| &pane.id) == panel.as_ref()
                    && self.tabs[self.active]
                        .doc()
                        .is_some_and(|doc| doc.version == version)
                {
                    self.jump(symbol.start, symbol.end, cx);
                }
            }
            Picker::TerminalProfile(menu) => menu.submit(item, self, window, cx),
            Picker::ViewLocation(menu) => menu.submit(item, self, window, cx),
            Picker::TerminalFolder(destination) => {
                if let Some(index) = item {
                    self.create_shell(index, destination, window, cx);
                }
            }
            Picker::Encoding(menu) => menu.submit(item, self, window, cx),
            Picker::Eol(menu) => menu.submit(item, self, window, cx),
            Picker::Indent(menu) => {
                if let Some(item) = item {
                    menu.submit(item, self, window, cx);
                }
            }
            Picker::Breakpoint(edit) => self.submit_point(edit, &query, cx),
            Picker::Debug(input) => self.submit_debug_input(input, &query, cx),
            Picker::Modes(modes) => {
                if let Some(id) = item.and_then(|i| modes.get(i)) {
                    self.set_mode(self.active, id.clone(), true, cx);
                    self.start_script_host(window, cx);
                }
            }
            Picker::Commands => {
                if let Some(i) = item {
                    if let Some((id, _, _)) = COMMANDS.get(i) {
                        if (matches!(*id, group_sizing::BIGGER | group_sizing::SMALLER)
                            || panel_position::handles(id))
                            && let Some(focus) =
                                self.parts.previous.take().and_then(|f| f.upgrade())
                        {
                            window.focus(&focus, cx);
                        }
                        self.command(&Cmd(id), window, cx)
                    } else if let Some((cmd, _)) = self.palette_entries(cx).nth(i - COMMANDS.len())
                    {
                        self.execute(&cmd.id);
                    }
                }
            }
            Picker::IconThemes { kind, items, .. } => {
                if let Some(choice) = item.and_then(|i| items.get(i)) {
                    self.select_icon_theme(kind, choice, cx);
                }
            }
            Picker::FolderTasks(menu) => menu.submit(self, item, window, cx),
            Picker::TaskConfig(menu) => menu.submit(self, item, &query, window, cx),
            Picker::TaskRuns(menu) => {
                if let Some((key, _, _)) = item.and_then(|i| menu.items.get(i)) {
                    self.choose_task_run(menu.action, *key, window, cx);
                }
            }
            Picker::Coverage(menu) => {
                if let Some(index) = item {
                    self.choose_coverage_test(menu, index, cx);
                }
            }
            Picker::DebugConsoles(items) => {
                if item == Some(items.len()) {
                    self.command(&Cmd("debug.selectAndStart"), window, cx)
                } else if let Some((id, _, _)) = item.and_then(|i| items.get(i)) {
                    self.choose_debug_console(id, window, cx);
                }
            }
            Picker::OutputChannels(items) => {
                if let Some(entry) = item.and_then(|i| items.get(i)) {
                    self.choose_output(entry.clone(), false, window, cx)
                }
            }
            Picker::LogLevel(id) => {
                if let Some(level) = item
                    && self.channels.listed(&id).is_some()
                {
                    self.send(json!({"type":"outputLevel","id":id,"level":level}));
                    self.show_bottom(Bottom::Output, window, cx);
                }
            }
            Picker::Themes => {
                if let Some(theme) = item.and_then(|i| self.themes.get(i)) {
                    let key = "workbench.colorTheme";
                    let workspace = self.settings.workspace.get(key).is_some();
                    self.set_preference(workspace, key, json!(theme.id), cx);
                }
            }
            Picker::CompareFile(active) => {
                if let Some(path) = item.and_then(|ix| self.quick_files.get(ix)).cloned() {
                    self.compare_files(active, path, window, cx);
                }
            }
            Picker::Files => {
                if let Some(path) = item.and_then(|ix| self.quick_files.get(ix)).cloned() {
                    if self.settings.at(
                        Some(&path),
                        "workbench.editor.enablePreviewFromQuickOpen",
                        "",
                    ) == true
                    {
                        self.preview_file(&path, None, window, cx);
                    } else {
                        self.open_file(&path, None, window, cx);
                    }
                }
            }
            Picker::GitStashes(plan) => {
                if let Some(index) = item {
                    self.approve_git_action(*plan, index, window, cx);
                }
            }
            Picker::Repositories(_) => {
                if let Some(index) = item {
                    self.select_repository(index, window, cx);
                }
            }
            Picker::Branches {
                list: Some(list), ..
            } => {
                if let Some(i) = item {
                    if i == 0 {
                        self.pick(Picker::NewBranch(list), window, cx);
                    } else if let Some((name, _)) = list.items.get(i - 1).cloned() {
                        self.confirm_branch(list, name, false, window, cx);
                    }
                }
            }
            Picker::Branches { list: None, .. } => {}
            Picker::NewBranch(list) => {
                self.confirm_branch(list, query.trim().to_owned(), true, window, cx)
            }
            Picker::Line => {
                let mut nums = query
                    .split(':')
                    .map(|s| s.trim().parse::<usize>().unwrap_or(1).saturating_sub(1));
                let pos = Pos {
                    line: nums.next().unwrap_or_default(),
                    character: nums.next().unwrap_or_default(),
                };
                self.jump(pos, pos, cx);
            }
            Picker::Extension {
                request_id,
                items,
                checked,
                input,
                ..
            } => {
                self.clear_masked_input(window, cx);
                if input.options.rename_session.is_some() {
                    let name = self
                        .choices
                        .get(ix)
                        .map_or(query.as_ref(), |row| row.title.as_str());
                    self.reply(request_id, true, json!(name));
                } else if let Some(checked) = checked {
                    // An accepted empty list is different from dismissing the picker.
                    self.reply(request_id, true, json!(checked));
                } else if items.is_none() {
                    self.reply(request_id, true, json!(query.as_ref()));
                } else {
                    self.reply(request_id, item.is_some(), json!(item));
                }
            }
            Picker::Locations { targets, .. } => {
                if let Some(target) = item.and_then(|i| targets.get(i)) {
                    self.go_to_target(target, window, cx);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn capture(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let count = self.choices.len();
        if key == "escape" && cx.stop_active_drag(window) {
            // Releasing the GPUI preview also cancels a pending tree transfer.
        } else if key == "escape" && self.language_status.anchor.is_some() {
            self.language_status.dismiss();
        } else if self.sticky_key(event, window, cx)
            || self.hierarchy_key(event, window, cx)
            || self.explorer_key(event, window, cx)
            || self.open_editors_key(event, window, cx)
            || self.outline_key(event, window, cx)
            || self.search_key(event, window, cx)
        {
            // Focused sidebar controls own tree navigation and inline editing.
        } else if self.picker.is_some() {
            match key {
                "escape" => self.dismiss(window, cx),
                "enter" => self.choose(self.selected, window, cx),
                "space" if event.keystroke.modifiers.control => {
                    let Some(session) = self.rename_session() else {
                        return;
                    };
                    self.request_rename_suggestions(session, false, cx);
                }
                "space"
                    if event.keystroke.modifiers == Default::default()
                        && self.toggle_choice(self.selected, window, cx) => {}
                "up" | "down" if count > 0 => self.move_choice(key == "up", cx),
                _ => return,
            }
        } else if matches!(key, "up" | "down")
            && event.keystroke.modifiers == Default::default()
            && self.focus.is_focused(window)
            && self.partial_available("git.selectNextChangedLine")
        {
            let id = if key == "down" {
                "git.selectNextChangedLine"
            } else {
                "git.selectPreviousChangedLine"
            };
            self.partial_command(id, None, window, cx);
        } else if key == "escape"
            && self.side_visible(Sidebar::Extensions)
            && self.gallery.query.focus_handle(cx).is_focused(window)
            && !self.gallery.query.read(cx).value().is_empty()
        {
            self.gallery
                .query
                .update(cx, |input, cx| input.clean(window, cx));
        } else if key == "escape" && self.toast.is_some() {
            self.toast = None
        } else if self.zen_escape(event, window, cx) {
            window.prevent_default();
            cx.stop_propagation();
            return;
        } else {
            return;
        }
        self.zen.escape = None;
        window.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }
}

pub(super) fn mode_name(id: &str) -> String {
    match id {
        "plaintext" => "Plain Text".into(),
        "javascript" => "JavaScript".into(),
        "typescript" => "TypeScript".into(),
        "javascriptreact" => "JavaScript React".into(),
        "typescriptreact" => "TypeScript React".into(),
        "cpp" => "C++".into(),
        "shellscript" => "Shell Script".into(),
        "json" | "jsonc" | "css" | "scss" | "html" | "toml" | "yaml" | "sql" | "xml" => {
            id.to_uppercase()
        }
        _ => {
            let mut chars = id.chars();
            chars
                .next()
                .map(|c| format!("{}{}", c.to_uppercase(), chars.as_str()))
                .unwrap_or_default()
        }
    }
}

impl Workbench {
    pub(super) fn choose_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.get(self.active).and_then(Tab::doc).is_none() {
            return;
        }
        let mut modes = self.modes.clone();
        if modes.is_empty() {
            modes = "plaintext javascript typescript javascriptreact typescriptreact json jsonc rust toml python markdown css scss less html yaml shellscript go c cpp java ruby sql xml swift"
                .split_whitespace().map(str::to_owned).collect();
        }
        modes.sort();
        self.pick(Picker::Modes(modes), window, cx);
    }

    pub(super) fn set_mode(
        &mut self,
        ix: usize,
        id: String,
        publish: bool,
        cx: &mut Context<Self>,
    ) {
        if id.is_empty() {
            return;
        }
        let active = self.active == ix && self.tabs.get(ix).and_then(Tab::pane).is_none();
        if active {
            self.cancel_inline(false, cx);
            self.reset_smart_select();
        }
        if let Some(doc) = self.tabs.get_mut(ix).and_then(Tab::doc_mut) {
            doc.editor.update(cx, |state, cx| {
                state.set_highlighter(document::grammar(&id).to_owned(), cx);
                state.refresh(cx);
            });
            doc.mode = Some(id);
            doc.configure_editor(&self.settings, self.host.as_ref(), cx);
            if publish
                && doc.path.is_some()
                && let Some(host) = &self.host
            {
                host.send(doc.snapshot(active));
            }
            if active {
                self.refresh_highlights(true, cx);
            }
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quick_pick_preserves_sparse_handles_and_accepted_empty_selection() {
        let wire = json!({"type":"pick", "requestId":1, "canPickMany":true,
            "items":[{"handle":0,"label":"Two","picked":true}, {"handle":2,"label":"One"},
                {"handle":3,"label":"Two","picked":true}]});
        let host::Event::Pick {
            items,
            can_pick_many,
            ..
        } = serde_json::from_value(wire).unwrap()
        else {
            panic!()
        };
        let items = items.as_deref();
        assert_eq!(json!(checked_handles(can_pick_many, items)), json!([0, 3]));
        assert_eq!(json!(checked_handles(true, Some(&[]))), json!([]));
        assert!(checked_handles(false, items).is_none());
        assert!(checked_handles(true, None).is_none());
        let single: host::Event = serde_json::from_value(json!({
            "type":"pick","requestId":2,"items":[{"handle":5,"label":"single"}]
        }))
        .unwrap();
        assert!(matches!(
            single,
            host::Event::Pick {
                can_pick_many: false,
                ..
            }
        ));
    }

    #[test]
    fn direct_match_beats_subsequence() {
        assert!(score("RUST", "rust") < score("run set", "rust"));
        assert_eq!(score("draft", "dft"), Some(1029));
        assert!(score("中文", "文中").is_none());
    }

    #[test]
    fn command_words_without_spaces_beat_scattered_letters() {
        let query = "insertsnip";
        let joined = score("Snippets: Insert Snippet", query).unwrap();
        assert!(score("InsertSnippet", query).unwrap() < joined);
        assert!(joined < score("Insert Test Snippet", query).unwrap());
    }
}
