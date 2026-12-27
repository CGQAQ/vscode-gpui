use super::*;
use std::collections::BTreeSet;

pub(super) enum Picker {
    Commands,
    /// Choose the file to compare this one with.
    CompareFile(PathBuf),
    Editors(editor_switch::Editors),
    Recent,
    Windows(Vec<windows::WindowItem>),
    LocalHistory(Box<local_history::Menu>),
    SnippetFiles(Box<snippet_files::Menu>),
    Versions(Box<installs::VersionMenu>),
    Rollback(Box<installs::RollbackMenu>),
    Approvals(gallery::trust::Approvals),
    ExtensionProfiles(Vec<String>),
    /// IDs and names of installed extensions, to choose another version.
    Installed(Vec<(String, String)>),
    /// Extensions that another computer gets, or this one.
    OtherSide(installs::sides::Menu),
    Walkthroughs,
    /// Folders whose recommended extensions a command changes.
    Places(Box<gallery::recommend::Places>),
    /// The workspace files of the folder that is open.
    Workspaces(Vec<PathBuf>),
    NewExtensionProfile(bool),
    Transfer(Box<explorer::Review>),
    Repositories(Vec<source_control::repositories::Repo>),
    /// Commands above a line.
    Lenses(Vec<lenses::Listed>),
    /// The repository to show, or that of the editor.
    ActiveRepository(Vec<source_control::repositories::Repo>),
    /// The same for the graph.
    GraphRepository(Vec<source_control::repositories::Repo>),
    /// Branches and tags for the graph.
    GraphNames(source_control::graph::names::Menu),
    Debug(debug::DebugInput),
    Coverage(coverage::Menu),
    CoverageOrder,
    Modes(Box<languages::Menu>),
    Encoding(encoding::Menu),
    Settings(Box<settings::commands::Menu>),
    Profiles(Box<profiles::Menu>),
    Eol(eol::Menu),
    /// Editors for a comparison.
    Editor(Box<editor_types::compared::Menu>),
    Indent(indentation::Menu),
    Lookalikes(lookalikes::Menu),
    Snooze(inline::snooze::Menu),
    Zoom(media::Menu),
    ReportTarget(developer::report::Menu),
    Metered(metered::Menu),
    Pdf(media::search::Menu),
    TerminalFolder(terminals::Destination),
    /// Where the terminal of the system starts.
    ExternalShell,
    /// Which folder leaves the workspace.
    RemoveFolder,
    TerminalProfile(Box<terminals::profiles::Menu>),
    Terminal(Box<terminals::commands::Menu>),
    /// Where signs of commands show.
    Signs(terminals::signs::Places),
    ViewLocation(Box<view_locations::Menu>),
    DebugConsoles(Vec<(String, String, String)>),
    TaskRuns(tasks::Menu),
    TaskConfig(Box<tasks::Config>),
    FolderTasks(tasks::FolderMenu),
    OutputChannels(Vec<Option<String>>),
    Logs(output::Menu),
    Layout(arrangement::customize::Menu),
    /// Layouts that have a name.
    Layouts(arrangement::named::Menu),
    Themes,
    IconThemes {
        kind: file_icons::Kind,
        items: Vec<file_icons::Entry>,
        _load: Task<()>,
    },
    Files,
    /// Text in all files.
    Text,
    /// Choose files and folders without the dialog of the system.
    Path(Box<file_dialogs::simple::Dialog>),
    NewFile(new_file::Menu),
    /// The menu for other computers.
    Remote(distant::menu::Menu),
    /// Browser tabs, or the pages that were open.
    Browser(Box<browsers::list::Menu>),
    Views(Vec<quick_access::views::View>),
    Terminals(Vec<quick_access::views::View>),
    Extensions,
    Issues,
    Help,
    WorkspaceSymbols {
        session: u64,
        state: symbols::Search,
    },
    DocumentSymbols {
        panel: Option<String>,
        /// The notebook, if the symbols are entries of its outline.
        book: Option<String>,
        session: u64,
        path: PathBuf,
        version: u64,
        items: Option<Vec<host::Symbol>>,
    },
    Line,
    /// A match of the find box by its number.
    Match(finder::Numbers),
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
            Self::Places(places) => places.checked(),
            Self::GraphNames(menu) => Some(&menu.checked),
            Self::OtherSide(menu) => Some(&menu.checked),
            Self::Signs(places) => Some(&places.0),
            Self::Profiles(menu) => menu.checked(),
            _ => None,
        }
    }

    pub(super) fn prompt(&self) -> &str {
        match self {
            Self::Debug(input) => input.prompt(),
            Self::Coverage(_) => "Filter Coverage by Test",
            Self::CoverageOrder => "Sort the Test Coverage view...",
            Self::Encoding(menu) => menu.prompt(),
            Self::Settings(menu) => menu.prompt(),
            Self::Profiles(menu) => menu.prompt(),
            Self::Eol(_) => "Select End of Line Sequence",
            Self::Editor(menu) => menu.prompt(),
            Self::Indent(menu) => menu.prompt(),
            Self::Lookalikes(_) => lookalikes::Menu::TITLE,
            Self::Snooze(menu) => menu.prompt(),
            Self::Zoom(_) => "Select zoom level",
            Self::Remote(_) => "Select an option to open a Remote Window",
            Self::Pdf(_) => media::search::Menu::TITLE,
            Self::ReportTarget(_) => developer::report::Menu::TITLE,
            Self::Metered(_) => metered::Menu::TITLE,
            Self::Modes(menu) => menu.prompt(),
            Self::TerminalProfile(menu) => menu.prompt(),
            Self::Terminal(menu) => menu.prompt(),
            Self::Signs(_) => terminals::signs::Places::TITLE,
            Self::ViewLocation(menu) => menu.prompt(),
            Self::TerminalFolder(_) => "Select the working directory for the new terminal",
            Self::RemoveFolder | Self::ExternalShell => "Select workspace folder",
            Self::Themes => "Select Color Theme",
            Self::TaskRuns(menu) => menu.prompt(),
            Self::TaskConfig(menu) => menu.prompt(),
            Self::FolderTasks(_) => "Folder-open tasks · Each command requires separate approval",
            Self::DebugConsoles(_) => "Select Debug Console",
            Self::OutputChannels(_) => "Show Output Channel",
            Self::Logs(menu) => menu.title(),
            Self::Layout(_) => "Select what to show, and where",
            Self::IconThemes {
                kind: file_icons::Kind::Product,
                ..
            } => "Select Product Icon Theme (Up/Down Keys to Preview)",
            Self::IconThemes { .. } => "Select File Icon Theme (Up/Down Keys to Preview)",
            Self::Repositories(_) => "Select a Git repository",
            Self::Lenses(_) => "Select a command",
            Self::ActiveRepository(_) => {
                "Select the active repository, type to filter all repositories"
            }
            Self::GraphRepository(_) => {
                "Select the repository to view, type to filter all repositories"
            }
            Self::GraphNames(_) => {
                "Select one/more history item references to view, type to filter"
            }
            Self::OtherSide(_) => "Select extensions to install",
            Self::Commands => "Type the name of a command to run",
            Self::Files => "Search files by name (append : to go to line or @ to go to symbol)",
            Self::Text => "Search for text in your workspace files",
            Self::Path(_) => "Folder path",
            Self::NewFile(_) => "Select File Type or Enter File Name...",
            Self::Browser(menu) => menu.prompt(),
            Self::Views(_) => "Type the name of a view, output channel or terminal to open",
            Self::Terminals(_) => "Type the name of a terminal to open",
            Self::Extensions => "Type the name of an extension to install or search",
            Self::Issues => "Type the name of an extension to report on.",
            Self::Help => "Type '?' to get help on the actions you can take from here",
            Self::CompareFile(_) => "Select a file to compare with",
            Self::Editors(editors) => editors.prompt(),
            Self::Transfer(review) => review.prompt(),
            Self::LocalHistory(menu) => menu.prompt(),
            Self::SnippetFiles(menu) => menu.prompt(),
            Self::Layouts(menu) => menu.prompt(),
            Self::Versions(menu) => &menu.prompt,
            Self::Rollback(menu) => &menu.prompt,
            Self::Approvals(all) => all.prompt(),
            Self::Installed(_) => "Select Extension",
            Self::Walkthroughs => "Select a Walkthrough to Open",
            Self::Places(places) => places.prompt(),
            Self::Workspaces(_) => "Select a workspace to open",
            Self::ExtensionProfiles(_) => "Select an extension profile for this workspace",
            Self::NewExtensionProfile(_) => "Enter a new extension profile name",
            Self::Recent => "Search recently opened files, folders and workspaces",
            Self::Windows(_) => "Select a window to switch to",
            Self::WorkspaceSymbols { .. } => "Go to Symbol in Workspace",
            Self::DocumentSymbols { .. } => "Go to Symbol in Editor",
            Self::Line => {
                "Type the line number and optional column to go to (e.g. :42:5), or :: and a character offset"
            }
            Self::Match(numbers) => &numbers.prompt,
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

#[derive(Clone, Default)]
pub(super) struct Choice {
    pub glyph: Option<&'static [u8]>,
    /// The color of the glyph, if not the usual one.
    pub tint: Option<u32>,
    pub title: String,
    pub detail: String,
    /// Where the typed text is in both.
    pub marks: fuzzy::Marks,
    pub detail_marks: fuzzy::Marks,
    /// The same for the line below.
    pub note_marks: fuzzy::Marks,
    /// The name of the group that starts here.
    pub group: Option<SharedString>,
    /// Names the rows below. It cannot be chosen.
    pub header: bool,
    /// The shortcut of a command.
    pub keys: String,
    pub(super) index: usize,
    pub(super) score: usize,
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
        // Typing another prefix must not move the cursor.
        let typed = self.picker.is_some() && self.query.read(cx).value() == query;
        if self.picker.is_some() {
            self.dismiss(window, cx)
        } else if !self.query.focus_handle(cx).is_focused(window) {
            self.parts.previous = window.focused(cx).map(|focus| focus.downgrade());
        }
        self.quick.card = false;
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
                Default::default()
            } else {
                phrase(prompt)
            };
            q.set_masked(
                picker.input().is_some_and(|input| input.options.password),
                window,
                cx,
            );
            q.set_placeholder(hint.to_string(), window, cx);
            if !typed {
                q.set_value(query.to_owned(), window, cx);
            }
            q.focus(window, cx);
        });
        self.picker = Some(picker);
        self.auxiliary.asked = self.number_of(window).unwrap_or(groups::MAIN);
        self.input_changed(cx);
        self.filter(cx);
    }

    pub(super) fn dismiss(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.quick_closed(window, cx);
        match self.picker.take() {
            Some(Picker::Transfer(_)) => {
                window.focus(&self.explorer.focus, cx);
                cx.notify();
                return;
            }
            Some(Picker::Terminal(menu)) => {
                self.focus_again(window, cx);
                self.end_link_list(&menu, cx);
                cx.notify();
                return;
            }
            Some(Picker::Encoding(menu)) => menu.reply(self, false),
            Some(Picker::Pdf(menu)) => menu.stop(cx),
            Some(Picker::Eol(menu)) => menu.reply(self, false),
            Some(Picker::Extension {
                request_id, input, ..
            }) => {
                self.clear_masked_input(window, cx);
                if let Some(live) = input.options.live {
                    self.quick_event(live, "hide", Value::Null);
                } else if input.answer.is_none()
                    && !output::is_pick(request_id)
                    && !signals::is_pick(request_id)
                    && !accessible_view::is_pick(request_id)
                    && !notices::is_pick(request_id)
                {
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
                            index,
                            title: candidate.name.clone(),
                            detail: if candidate.ai {
                                "AI generated".into()
                            } else {
                                String::new()
                            },
                            ..Default::default()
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
        match picker {
            Picker::Path(_) => return self.list_paths(cx),
            Picker::NewFile(_) => return self.list_new_files(cx),
            Picker::Browser(_) => return self.list_pages(cx),
            _ => {}
        }
        if self.filter_match(cx)
            || self.filter_quick(cx)
            || self.filter_layout(cx)
            || self.filter_pdf(cx)
        {
            return;
        }
        let Some(picker) = &self.picker else { return };
        let input = self.query.read(cx).value().to_lowercase();
        let query = match picker {
            Picker::DocumentSymbols { .. } => self.quick_term(&input),
            Picker::Editors(editors) => editors.term(&input),
            Picker::Signs(_) => "",
            _ => input.as_str(),
        };
        let mut list = vec![];
        let mut add = |i, title: &str, detail: &str| {
            let key = score(title, query).or_else(|| score(detail, query).map(|rank| rank + 2048));
            if let Some(score) = key {
                list.push(Choice {
                    index: i,
                    title: title.to_owned(),
                    detail: detail.to_owned(),
                    score,
                    marks: quick_access::marks(title, query).unwrap_or_default(),
                    ..Default::default()
                });
            }
        };
        match picker {
            Picker::Encoding(menu) => menu.choices(add),
            Picker::Settings(menu) => menu.choices(add),
            Picker::Profiles(menu) => menu.choices(add),
            Picker::Eol(menu) => menu.choices(add),
            Picker::Editor(menu) => menu.choices(add),
            Picker::Indent(menu) => menu.choices(add),
            Picker::Lookalikes(menu) => menu.choices(add),
            Picker::Snooze(menu) => menu.choices(add),
            Picker::Zoom(menu) => menu.choices(add),
            Picker::Remote(menu) => menu.choices(add),
            Picker::ReportTarget(menu) => menu.choices(add),
            Picker::Metered(menu) => menu.choices(add),
            Picker::Signs(places) => places.choices(add),
            Picker::Editors(editors) => editors.choices(self, add),
            Picker::Transfer(review) => review.choices(&self.workspace, add),
            Picker::Versions(menu) => menu.choices(add),
            Picker::Rollback(menu) => menu.choices(add),
            Picker::Approvals(all) => {
                for (index, name) in all.names().iter().enumerate() {
                    add(index, name, "Remove");
                }
            }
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
            Picker::Installed(items) => {
                for (index, (id, name)) in items.iter().enumerate() {
                    add(index, name, id);
                }
            }
            Picker::OtherSide(menu) => menu.choices(add),
            Picker::Walkthroughs => {
                for (index, guide) in self.guides.all().enumerate() {
                    add(index, &guide.title, &guide.about());
                }
            }
            Picker::Places(places) => {
                for (index, (name, detail)) in places.choices().enumerate() {
                    add(index, name, detail);
                }
            }
            Picker::Workspaces(files) => {
                for (index, file) in files.iter().enumerate() {
                    add(index, &name(file), "");
                }
            }
            Picker::LocalHistory(menu) => menu.choices(&self.workspace.project, add),
            Picker::SnippetFiles(menu) => menu.choices(add),
            Picker::Layouts(menu) => menu.choices(add),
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
            Picker::Repositories(repos) => {
                let shown = self.shown_repository();
                for (ix, repo) in repos.iter().enumerate() {
                    let mark = if Some(repo.id) == shown { "✓ " } else { "" };
                    add(ix, &repo.name, &format!("{mark}{}", repo.title()));
                }
            }
            Picker::Lenses(lenses) => {
                for (ix, lens) in lenses.iter().enumerate() {
                    add(ix, &lens.title, "");
                }
            }
            Picker::ActiveRepository(repos) => {
                let auto = "The active repository is updated based on active editor";
                add(0, "Auto", auto);
                for (ix, repo) in repos.iter().enumerate() {
                    add(ix + 1, &repo.name, &repo.title());
                }
            }
            Picker::GraphRepository(repos) => {
                let auto = "Show the source control graph for the active repository";
                add(0, "Auto", auto);
                for (ix, repo) in repos.iter().enumerate() {
                    let root = repo.root.as_deref().unwrap_or(Path::new(""));
                    add(ix + 1, &repo.name, &workspace::full_label(root));
                }
            }
            Picker::GraphNames(menu) => {
                let rows = menu.rows();
                for (row, title, detail, _) in &rows {
                    add(*row, title, detail);
                }
                if query.is_empty() {
                    for (choice, row) in list.iter_mut().zip(rows) {
                        choice.group = row.3.map(Into::into);
                    }
                }
            }
            Picker::WorkspaceSymbols {
                state: symbols::Search::Ready(items),
                ..
            } => {
                let term = query.strip_prefix('#').unwrap_or(query).trim();
                for (index, item) in items.iter().enumerate() {
                    let title = item.symbol.name.clone();
                    list.push(Choice {
                        index,
                        detail: self.symbol_detail(item),
                        glyph: item.symbol.glyph(),
                        marks: quick_access::marks(&title, term).unwrap_or_default(),
                        title,
                        ..Default::default()
                    });
                }
            }
            Picker::DocumentSymbols {
                items: Some(items), ..
            } => {
                let grouped = input.starts_with("@:") || query.starts_with(':');
                let term = query.strip_prefix(':').unwrap_or(query).trim();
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
                            marks: quick_access::marks(&symbol.name, term).unwrap_or_default(),
                            detail,
                            ..Default::default()
                        });
                    }
                }
                if grouped {
                    let kind = |choice: &Choice| items[choice.index].kind_label();
                    list.sort_by_key(|c| (kind(c), c.score));
                    for ix in 0..list.len() {
                        let label = kind(&list[ix]);
                        if ix == 0 || kind(&list[ix - 1]) != label {
                            list[ix].group = Some(label.into());
                        }
                    }
                } else {
                    list.sort_by_key(|c| c.score);
                }
            }
            Picker::TerminalProfile(menu) => menu.choices(add),
            Picker::Terminal(menu) => {
                menu.choices(add);
                if query.is_empty() {
                    for row in &mut list {
                        row.group = menu.group(row.index).map(Into::into);
                    }
                }
                for row in &mut list {
                    (row.glyph, row.tint) = menu.picture(row.index, cx);
                }
            }
            Picker::ViewLocation(menu) => {
                menu.choices(add);
                if query.is_empty() {
                    for row in &mut list {
                        row.group = menu.group(row.index).map(Into::into);
                    }
                }
            }
            Picker::TerminalFolder(_) => {
                let project = &self.workspace.project;
                for (i, start) in self.shell_starts(cx) {
                    let start = workspace::full_label(&start);
                    add(i, &project.folders[i].name, &start);
                }
            }
            Picker::RemoveFolder => {
                for (i, folder) in self.workspace.project.folders.iter().enumerate() {
                    add(i, &folder.name, &workspace::full_label(&folder.path));
                }
            }
            Picker::ExternalShell => {
                for (i, folder) in self.workspace.project.on_disks() {
                    add(i, &folder.name, &workspace::full_label(&folder.path));
                }
            }
            Picker::Modes(menu) => menu.choices(add),
            Picker::IconThemes { items, .. } => {
                for (i, item) in items.iter().enumerate() {
                    add(i, &item.label, &item.detail);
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
            Picker::CoverageOrder => {
                for (index, (_, name, detail)) in coverage::Order::ALL.iter().enumerate() {
                    add(index, name, detail);
                }
            }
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
            Picker::Logs(menu) => {
                for (ix, name, detail) in self.channels.menu_rows(menu) {
                    add(ix, &name, &detail);
                }
            }
            Picker::Themes => {
                for (i, detail) in self.theme_rows() {
                    add(i, &self.themes[i].label, &detail);
                }
            }
            Picker::CompareFile(_) => {
                for (i, file) in self.quick_files.iter().enumerate() {
                    let label = self.workspace.project.label(&file.path);
                    add(i, &name(&file.path), &label);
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
                let typed = self.query.read(cx).value();
                let by_label = options.match_label != Some(false);
                let sought = if by_label { typed.as_ref() } else { "" };
                let query = quick_input::matching::Query::new(sought);
                let own = input.answer.is_some();
                for item in items {
                    let fits = |text: Option<&str>, wanted: bool| {
                        let text = text.filter(|_| wanted && !query.is_empty())?;
                        query.marks(text)
                    };
                    let marks = fits(Some(&item.label), true);
                    let describes = options.match_description != Some(false);
                    let detail_marks = fits(item.description.as_deref(), describes);
                    let note_marks = fits(item.detail.as_deref(), options.match_detail);
                    let found = [&marks, &detail_marks, &note_marks];
                    if query.is_empty() || item.always_show || found.iter().any(|m| m.is_some()) {
                        list.push(Choice {
                            index: item.handle,
                            title: item.label.clone(),
                            detail: item.description.clone().unwrap_or_default(),
                            score: usize::from(marks.is_none()),
                            glyph: item.glyph,
                            marks: marks.unwrap_or_default(),
                            detail_marks: detail_marks.unwrap_or_default(),
                            note_marks: note_marks.unwrap_or_default(),
                            ..Default::default()
                        });
                    }
                }
                let grouped = own && items.iter().any(|item| item.group.is_some());
                if grouped || own && query.is_empty() {
                    quick_input::arrange(&mut list, items, !query.is_empty());
                } else if options.keep_order || query.is_empty() {
                    list.iter_mut().for_each(|choice| choice.score = 0);
                    quick_input::name_groups(&mut list, items);
                } else {
                    let name = |row: &Choice| (row.score == 0).then(|| row.title.clone());
                    list.sort_by_cached_key(|row| query.rank(name(row).as_deref()));
                    for (place, choice) in list.iter_mut().enumerate() {
                        choice.score = place;
                    }
                }
            }
            Picker::Locations { targets, .. } => {
                for (i, t) in targets.iter().enumerate() {
                    let label = self.workspace.project.label(self.text_file(&t.path));
                    let display = self.spot_name(&t.path, t.start);
                    add(i, &display, &label);
                }
            }
            _ => {}
        }
        if let Picker::Versions(menu) = picker {
            // Version pages accumulate so filtering can still reach older results.
            list.sort_by_key(|c| c.score);
            if menu.more() {
                list.push(Choice {
                    index: usize::MAX,
                    title: "Load More Versions…".into(),
                    detail: "Open VSX".into(),
                    score: usize::MAX,
                    ..Default::default()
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
                    | Picker::LocalHistory(_)
                    | Picker::SnippetFiles(_)
                    | Picker::FolderTasks(_)
                    | Picker::Extension { .. }
            ) {
                list.truncate(200);
            }
        }
        if let Picker::SnippetFiles(menu) = picker
            && query.is_empty()
        {
            for choice in &mut list {
                choice.group = menu.group(choice.index).map(Into::into);
            }
        }
        if let Picker::Remote(menu) = picker
            && query.is_empty()
        {
            for choice in &mut list {
                choice.group = menu.group(choice.index).map(Into::into);
            }
        }
        if let Picker::LocalHistory(menu) = picker {
            for choice in &mut list {
                choice.glyph = menu.glyph();
            }
        }
        self.finish_theme_rows(picker, query, &mut list);
        if let Picker::Profiles(menu) = picker {
            for row in &mut list {
                row.glyph = menu.glyph(row.index);
            }
        }
        if let Picker::Modes(menu) = picker {
            menu.finish(query, &mut list);
        }
        self.choices = list;
        if self.list_live(cx) {
            return;
        }
        let Some(picker) = &self.picker else { return };
        let active = match picker {
            Picker::Coverage(_) if query.is_empty() => Some(self.coverage.active_choice()),
            Picker::CoverageOrder if query.is_empty() => Some(self.coverage.order.index()),
            Picker::TerminalProfile(menu) if query.is_empty() => menu.current(),
            Picker::Encoding(menu) if query.is_empty() => menu.current(),
            Picker::Eol(menu) if query.is_empty() => Some(menu.current()),
            Picker::Indent(menu) if query.is_empty() => menu.current(),
            Picker::Snooze(menu) if query.is_empty() => menu.current(),
            Picker::Layouts(menu) if query.is_empty() => menu.current(),
            Picker::Themes if query.is_empty() => self.current_theme(cx),
            Picker::Zoom(menu) if query.is_empty() => menu.current(),
            Picker::Metered(menu) if query.is_empty() => Some(menu.current()),
            Picker::IconThemes { kind, items, .. } if query.is_empty() => {
                self.current_icons(*kind, items)
            }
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
        if let Some(Picker::Profiles(menu)) = &mut self.picker {
            let row = self.choices.get(ix).map(|choice| choice.index);
            let toggled = row.is_some_and(|row| menu.toggle(row));
            if toggled {
                self.selected = ix;
                window.focus(&self.query.focus_handle(cx), cx);
                cx.notify();
            }
            return toggled;
        }
        if let Some(Picker::Places(places)) = &mut self.picker {
            let Some(checked) = places.checked_mut() else {
                return false;
            };
            if let Some(choice) = self.choices.get(ix) {
                if !checked.remove(&choice.index) {
                    checked.insert(choice.index);
                }
                self.selected = ix;
                window.focus(&self.query.focus_handle(cx), cx);
                cx.notify();
            }
            return true;
        }
        if let Some(Picker::GraphNames(menu)) = &mut self.picker {
            if let Some(choice) = self.choices.get(ix) {
                menu.toggle(choice.index);
                self.selected = ix;
                window.focus(&self.query.focus_handle(cx), cx);
                cx.notify();
            }
            return true;
        }
        if let Some(Picker::OtherSide(menu)) = &mut self.picker {
            if let Some(choice) = self.choices.get(ix) {
                menu.toggle(choice.index);
                self.selected = ix;
                window.focus(&self.query.focus_handle(cx), cx);
                cx.notify();
            }
            return true;
        }
        if matches!(self.picker, Some(Picker::Signs(_))) {
            self.toggle_place_of_signs(ix, cx);
            window.focus(&self.query.focus_handle(cx), cx);
            return true;
        }
        let rows = self.boxes_at(ix);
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
        if !rows.is_empty() {
            let all = rows.iter().all(|row| checked.contains(row));
            for row in rows {
                match all {
                    true => checked.remove(&row),
                    false => checked.insert(row),
                };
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
        self.choose_with(ix, Default::default(), window, cx);
    }

    pub(super) fn choose_with(
        &mut self,
        ix: usize,
        how: quick_access::How,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Picker::Extension { input, .. }) = &mut self.picker
            && !input.can_accept()
        {
            return;
        }
        if self.accept_live_input(ix, cx) || self.path_chosen(ix, window, cx) {
            return;
        }
        if self.choose_quick(ix, how, window, cx)
            || self.choose_layout(ix, window, cx)
            || self.choose_pdf_match(ix, cx)
        {
            return;
        }
        if how.background && matches!(self.picker, Some(Picker::LocalHistory(_))) {
            return self.open_history_aside(ix, window, cx);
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
        if let Some(Picker::SnippetFiles(menu)) = &mut self.picker
            && !menu.accepts(&query)
        {
            return cx.notify();
        }
        if let Some(Picker::Layouts(menu)) = &mut self.picker
            && !menu.accepts(&query)
        {
            return cx.notify();
        }
        self.settle_preview(self.chosen_file().as_deref(), window, cx);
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
            Picker::Approvals(all) => {
                if let Some(index) = item {
                    self.take_approval_back(all, index, cx);
                }
            }
            Picker::Versions(menu) => {
                if let Some(index) = item {
                    menu.choose(self, index, query.to_string(), window, cx);
                }
            }
            Picker::Places(places) => self.choose_places(*places, item, window, cx),
            Picker::Workspaces(files) => {
                if let Some(file) = item.and_then(|index| files.get(index)) {
                    self.open_edited_workspace(Some(file.clone()), window, cx);
                }
            }
            Picker::Installed(items) => {
                if let Some((id, _)) = item.and_then(|index| items.get(index)) {
                    self.versions_of(id, window, cx);
                }
            }
            Picker::Walkthroughs => {
                let guide = item.and_then(|index| self.guides.all().nth(index));
                if let Some(id) = guide.map(|guide| guide.id.clone()) {
                    self.show_guide(&id, window, cx);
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
            Picker::LocalHistory(menu) => menu.submit(item, &query, self, window, cx),
            Picker::SnippetFiles(menu) => self.submit_snippet_file(*menu, item, &query, window, cx),
            Picker::Layouts(menu) => self.submit_layout(menu, item, &query, window, cx),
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
                        let _ = handle.update(cx, |_, w, cx| crate::workbench::front::bring(w, cx));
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
                book,
                session,
            } => {
                if let Some(book) = &book {
                    if let Some(symbol) = item.and_then(|i| items.as_ref()?.get(i)) {
                        self.show_entry(book, symbol, true, window, cx);
                    }
                    return;
                }
                if let Some(id) = &panel {
                    self.send(
                        json!({"type":"customNavigation","op":"release","id":id,"state":session}),
                    );
                }
                if let Some(symbol) = item.and_then(|i| items.as_ref()?.get(i))
                    && self.active_key() == Some(&path)
                    && self.tabs[self.active].pane().map(|pane| &pane.id) == panel.as_ref()
                    && self.tabs[self.active]
                        .text()
                        .is_some_and(|doc| doc.version == version)
                {
                    self.jump(symbol.start, symbol.end, cx);
                }
            }
            Picker::TerminalProfile(menu) => menu.submit(item, self, window, cx),
            Picker::Terminal(menu) => menu.submit(item, &query, how.side, self, window, cx),
            Picker::ViewLocation(menu) => menu.submit(item, self, window, cx),
            Picker::TerminalFolder(destination) => {
                if let Some(index) = item {
                    self.shell_in_folder(index, destination, window, cx);
                }
            }
            Picker::ExternalShell => {
                let folders = &self.workspace.project.folders;
                if let Some(folder) = item.and_then(|index| folders.get(index)) {
                    self.external_shell(Some(folder.path.clone()), cx);
                }
            }
            Picker::RemoveFolder => {
                let folders = &self.workspace.project.folders;
                let folder = item.and_then(|index| folders.get(index));
                if let Some(path) = folder.map(|folder| folder.path.clone()) {
                    self.change_folders(Some(&path), vec![], window, cx);
                }
            }
            Picker::Encoding(menu) => menu.submit(item, self, window, cx),
            Picker::Settings(menu) => menu.submit(item, self, window, cx),
            Picker::Profiles(menu) => menu.submit(item, self, window, cx),
            Picker::Eol(menu) => menu.submit(item, self, window, cx),
            Picker::Editor(menu) => {
                if let Some(item) = item {
                    menu.submit(item, self, window, cx);
                }
            }
            Picker::Indent(menu) => {
                if let Some(item) = item {
                    menu.submit(item, self, window, cx);
                }
            }
            Picker::Lookalikes(menu) => {
                if let Some(item) = item {
                    menu.submit(item, self, cx);
                }
            }
            Picker::Snooze(menu) => menu.submit(item, &query, self, window, cx),
            Picker::Zoom(menu) => menu.submit(item, cx),
            Picker::Remote(menu) => {
                if let Some(id) = item.and_then(|ix| menu.id(ix)) {
                    self.choose_remote(id, window, cx);
                }
            }
            // Its rows keep the list open.
            Picker::Pdf(_) => {}
            Picker::Metered(_) => {
                if let Some(item) = item {
                    metered::Menu::submit(item, self, cx);
                }
            }
            Picker::ReportTarget(menu) => {
                if let Some(item) = item {
                    menu.submit(item, self, cx);
                }
            }
            Picker::Debug(input) => self.submit_debug_input(input, &query, cx),
            Picker::Modes(menu) => menu.submit(item, self, window, cx),
            Picker::Commands => {
                if let Some(i) = item {
                    if let Some(id) = self.palette_id(i, cx) {
                        self.record_command(&id, cx);
                    }
                    if let Some((id, _, _)) = COMMANDS.get(i) {
                        if matches!(*id, group_sizing::BIGGER | group_sizing::SMALLER)
                            || panel_position::handles(id)
                            || arrangement::handles(id)
                            || parts::handles(id)
                            || terminals::commands::handles(id)
                            || accessible_view::handles(id)
                        {
                            self.focus_again(window, cx);
                        }
                        self.command(&Cmd(id), window, cx)
                    } else if let Some((cmd, _)) = self.palette_entries(cx).nth(i - COMMANDS.len())
                    {
                        self.execute(&cmd.id);
                    }
                }
            }
            Picker::NewFile(menu) => {
                if let Some(chosen) = item.and_then(|at| menu.chosen(at, &query)) {
                    self.choose_new_file(chosen, window, cx);
                }
            }
            Picker::Browser(menu) => self.choose_page(*menu, item, window, cx),
            Picker::IconThemes { kind, items, .. } => {
                self.choose_icons(kind, item.and_then(|i| items.get(i)), cx);
            }
            Picker::Match(_) => self.go_to_match(item.unwrap_or(0), cx),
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
            Picker::CoverageOrder => {
                if let Some(index) = item {
                    self.sort_coverage(index, cx);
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
            Picker::Logs(menu) => {
                if let Some(row) = item {
                    self.choose_log(menu, row, window, cx);
                }
            }
            Picker::Themes => self.choose_theme(item, &query, window, cx),
            Picker::CompareFile(active) => {
                let file = item.and_then(|ix| self.quick_files.get(ix));
                if let Some(path) = file.map(|file| file.path.clone()) {
                    self.compare_files(active, path, window, cx);
                }
            }
            // These are chosen above.
            Picker::Files
            | Picker::Line
            | Picker::Text
            | Picker::Path(_)
            | Picker::Views(_)
            | Picker::Terminals(_)
            | Picker::Extensions
            | Picker::Issues
            | Picker::Layout(_)
            | Picker::Signs(_)
            | Picker::Help => {}
            Picker::Repositories(repos) => {
                if let Some(repo) = item.and_then(|ix| repos.get(ix)) {
                    self.show_repository(repo.id, window, cx);
                }
            }
            Picker::Lenses(lenses) => {
                if let Some(lens) = item.and_then(|ix| lenses.get(ix)) {
                    self.run_listed_lens(lens);
                }
            }
            Picker::ActiveRepository(repos) => {
                if let Some(ix) = item {
                    let repo = ix.checked_sub(1).and_then(|ix| repos.get(ix));
                    self.pin_repository(repo.map(|repo| repo.id), window, cx);
                }
            }
            Picker::GraphRepository(repos) => {
                if let Some(ix) = item {
                    let repo = ix.checked_sub(1).and_then(|ix| repos.get(ix));
                    let root = repo.and_then(|repo| repo.root.clone());
                    self.choose_graph_repository(root, window, cx);
                }
            }
            Picker::GraphNames(menu) => self.choose_graph_names(&menu, cx),
            Picker::OtherSide(menu) => self.install_checked(menu, window, cx),
            Picker::Extension {
                request_id,
                items,
                checked,
                input,
                ..
            } => {
                self.clear_masked_input(window, cx);
                let previews = input.options.preview && how.preview;
                let answer = |value: Value| match previews {
                    true => json!({"preview":value}),
                    false => value,
                };
                if let Some(answer) = input.answer {
                    let answered = match items {
                        Some(_) => item.map(|item| json!([item, query.as_ref()])),
                        None => Some(json!(query.as_ref())),
                    };
                    if let Some(value) = answered {
                        let _ = answer.try_send(value);
                    }
                } else if input.options.rename_session.is_some() {
                    let name = self
                        .choices
                        .get(ix)
                        .map_or(query.as_ref(), |row| row.title.as_str());
                    self.reply(request_id, true, answer(json!(name)));
                } else if let Some(checked) = checked {
                    // An accepted empty list is different from dismissing the picker.
                    if !self.picked_logs(request_id, &checked, window, cx)
                        && !self.picked_signals(request_id, &checked, cx)
                        && !self.picked_sources(request_id, &checked, cx)
                    {
                        self.reply(request_id, true, json!(checked));
                    }
                } else if items.is_none() {
                    self.reply(request_id, true, answer(json!(query.as_ref())));
                } else if !self.picked_in_view(request_id, item, window, cx) {
                    self.reply(request_id, item.is_some(), answer(json!(item)));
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
        } else if self.menu_bar.has_keys(window) {
            // All keys belong to the menus, also while a notification shows.
            return;
        } else if key == "escape" && self.language_status.anchor.is_some() {
            self.language_status.dismiss();
        } else if self.sticky_key(event, window, cx)
            || self.crumb_key(event, window, cx)
            || self.list_shortcut(event, window, cx)
            || self.field_key(event, window, cx)
            || self.hierarchy_key(event, window, cx)
            || self.explorer_key(event, window, cx)
            || self.history_key(event, window, cx)
            || self.open_editors_key(event, window, cx)
            || self.terminal_list_key(event, window, cx)
            || self.outline_key(event, window, cx)
            || self.ports_key(event, window, cx)
            || self.changes_key(event, window, cx)
            || self.repositories_key(event, window, cx)
            || self.graph_key(event, window, cx)
            || self.contents_key(event, window, cx)
            || self.search_key(event, window, cx)
            || self.filter_key(event, window, cx)
            || self.shelves_key(event, window, cx)
            || self.tree_key(event, window, cx)
            || self.test_key(event, window, cx)
        {
            // Focused sidebar controls own tree navigation and inline editing.
        } else if self.picker.is_some() {
            match key {
                "escape" => self.leave_quick(window, cx),
                _ if self.quick_key(&event.keystroke, window, cx) => {}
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
        } else if self.escape_move(event, window, cx) {
            // All changes of the file are back.
        } else if key == "escape" && self.escape_toasts(window, cx) {
            // They are still in the list.
        } else if self.modal_escape(event, window, cx) || self.zen_escape(event, window, cx) {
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

impl Workbench {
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
        if let Some(Tab::Virtual(doc)) = self.tabs.get_mut(ix) {
            doc.set_language(id.clone());
            if publish && let Some(host) = &self.host {
                host.send(json!({"type":"virtualLanguage","uri":doc.uri,"languageId":id}));
            }
        }
        let mut in_cell = false;
        if let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) {
            book.set_language(&id);
            book.configure_cells(&self.settings, self.host.as_ref(), cx);
            in_cell = true;
        }
        let provider = matches!(self.tabs.get(ix), Some(Tab::Virtual(_)));
        if let Some(doc) = self.tabs.get_mut(ix).and_then(Tab::text_mut) {
            doc.mode = Some(id);
            let grammar = doc.highlighter().to_owned();
            doc.editor.update(cx, |state, cx| {
                state.set_highlighter(grammar, cx);
                state.refresh(cx);
            });
            doc.guessed = false;
            if !in_cell {
                doc.configure_editor(&self.settings, self.host.as_ref(), cx);
            }
            if publish
                && !provider
                && doc.key().is_some()
                && let Some(host) = &self.host
            {
                host.send(doc.snapshot(active));
            }
            if active {
                self.refresh_highlights(true, cx);
                self.relink_names(cx);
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
