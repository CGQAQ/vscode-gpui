//! Quick Open. One field lists files, commands, symbols, lines and more, and
//! the first characters choose which.
use super::*;
use fuzzy::Marks;
use gpui::{App, Keystroke};
use quick_input::matching::Query;

pub(super) mod commands;
pub(super) mod files;
pub(super) mod fuzzy;
pub(super) mod history;
pub(super) mod issues;
pub(super) mod keys;
mod lines;
mod preview;
mod similar;
mod text;
pub(super) mod views;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Mode {
    Files,
    Commands,
    Symbols,
    AllSymbols,
    Line,
    Text,
    Editors,
    Views,
    Terminals,
    Tasks,
    Debug,
    Extensions,
    Issues,
    Help,
}

pub(super) struct Prefix {
    pub mode: Mode,
    pub text: &'static str,
    title: &'static str,
    /// The command with the shortcut that the help shows.
    command: &'static str,
}

const fn prefix(
    mode: Mode,
    text: &'static str,
    title: &'static str,
    command: &'static str,
) -> Prefix {
    Prefix {
        mode,
        text,
        title,
        command,
    }
}

/// In the order of the help.
const PREFIXES: [Prefix; 19] = [
    prefix(Mode::Files, "", "Go to File", "quick"),
    prefix(Mode::Text, "%", "Search for Text", text::SHOW),
    prefix(Mode::Line, ":", "Go to Line/Column", "line"),
    prefix(Mode::Line, "::", "Go to Offset", lines::OFFSET),
    prefix(Mode::Commands, ">", "Show and Run Commands", "commands"),
    prefix(Mode::Symbols, "@", "Go to Symbol in Editor", "gotoSymbol"),
    prefix(
        Mode::Symbols,
        "@:",
        "Go to Symbol in Editor by Category",
        "",
    ),
    prefix(
        Mode::AllSymbols,
        "#",
        "Go to Symbol in Workspace",
        "showAllSymbols",
    ),
    prefix(
        Mode::Debug,
        "debug ",
        "Start Debugging",
        "debug.selectAndStart",
    ),
    prefix(
        Mode::Editors,
        "edt ",
        "Show All Opened Editors by Appearance",
        editor_switch::SHOW,
    ),
    prefix(
        Mode::Editors,
        "edt active ",
        "Show Editors in Active Group by Most Recently Used",
        editor_switch::SHOW_GROUP,
    ),
    prefix(
        Mode::Editors,
        "edt mru ",
        "Show All Opened Editors by Most Recently Used",
        editor_switch::SHOW_MRU,
    ),
    prefix(Mode::Extensions, "ext ", "Manage Extensions", ""),
    prefix(
        Mode::Extensions,
        "ext install ",
        "Install or Search Extensions",
        "",
    ),
    prefix(
        Mode::Issues,
        issues::PREFIX,
        "Open Issue Reporter",
        crate::workbench::developer::report::OPEN,
    ),
    prefix(Mode::Tasks, "task ", "Run Task", "runTask"),
    prefix(
        Mode::Terminals,
        "term ",
        "Show All Opened Terminals",
        views::TERMINALS,
    ),
    prefix(Mode::Views, "view ", "Open View", views::OPEN),
    prefix(Mode::Help, "?", "Show All Quick Access Providers", ""),
];

/// The longest prefix decides. The user can turn off the one for reports.
fn find(text: &str, issues: bool) -> &'static Prefix {
    (PREFIXES.iter())
        .filter(|prefix| text.starts_with(prefix.text) && (issues || prefix.mode != Mode::Issues))
        .max_by_key(|prefix| prefix.text.len())
        .unwrap()
}

/// What a row stands for. Commands have an own numbering.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Row {
    File(PathBuf),
    /// An open tab without a file of its own.
    Tab(String),
    Symbol(host::WorkspaceSymbol),
    Link(String),
    Line(Pos),
    Hit(text::Place),
    /// All matches of a file, or of every file.
    More(Option<PathBuf>),
    View(views::Target),
    Prefix(&'static str),
    Extensions(String),
    /// A report about this extension, or about the app.
    Issue(Option<String>),
    Note,
}

/// Where the choice goes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct How {
    pub side: bool,
    pub keep: bool,
    /// Look at the changes of a new name first.
    pub preview: bool,
    /// The list stays open and has the keyboard.
    pub background: bool,
}

impl How {
    pub fn pressed(keys: gpui::Modifiers, cx: &App) -> Self {
        Self {
            side: keys.alt,
            keep: keys.secondary(cx),
            preview: keys.shift,
            background: false,
        }
    }
}

impl Mode {
    /// Whether `Quick::rows` tells what the rows mean.
    pub fn has_rows(self) -> bool {
        !matches!(
            self,
            Self::Commands | Self::Symbols | Self::AllSymbols | Self::Editors
        )
    }
}

#[derive(Default)]
pub(super) struct List {
    rows: Vec<Row>,
    choices: Vec<Choice>,
}

impl List {
    fn add(&mut self, row: Row, title: impl Into<String>, detail: impl Into<String>) {
        self.choices.push(Choice {
            index: self.rows.len(),
            title: title.into(),
            detail: detail.into(),
            ..Default::default()
        });
        self.rows.push(row);
    }

    fn push(&mut self, row: Row, choice: Choice) {
        let index = self.rows.len();
        self.choices.push(Choice { index, ..choice });
        self.rows.push(row);
    }

    fn last(&mut self) -> &mut Choice {
        self.choices.last_mut().unwrap()
    }

    /// Name the rows from here on as a group.
    fn group(&mut self, start: usize, label: &'static str) {
        if let Some(choice) = self.choices.get_mut(start) {
            choice.group = Some(label.into());
        }
    }
}

#[derive(Default)]
pub(super) struct Quick {
    pub(super) opened: history::Opened,
    pub(super) stored: history::Stored,
    /// The last text that was accepted for each prefix.
    last: BTreeMap<&'static str, String>,
    pub(super) rows: Vec<Row>,
    /// The text and the rows that the selection belongs to.
    shown: Option<String>,
    range: Option<(Pos, Pos)>,
    /// `file` of `file@symbol`.
    pub(super) base: String,
    pub(super) preview: preview::State,
    /// Releasing the modifier keys accepts the choice.
    held: bool,
    /// Whether a card explains the chosen row.
    pub(super) card: bool,
    /// Also list the prefixes until something is typed.
    help: bool,
    files: files::State,
    pub(super) text: text::State,
}

fn stored() -> anyhow::Result<history::Stored> {
    history::stored(&settings::profile()?)
}

impl Quick {
    /// Files that were open, newest first.
    pub fn recent_files(&self) -> impl Iterator<Item = &std::path::Path> {
        self.opened.iter().filter_map(|visit| match visit {
            history::Visit::File(path) => Some(path.as_path()),
            history::Visit::Tab(_) => None,
        })
    }

    pub fn load() -> Self {
        Self {
            stored: stored().unwrap_or_default(),
            ..Default::default()
        }
    }

    /// Forget a closed tab that cannot open again.
    pub fn left(&mut self, tab: &Tab) {
        if tab.reopens().is_none() {
            self.opened.remove(&history::Visit::Tab(tab.tab_id()));
        }
    }
}

impl Picker {
    pub(super) fn quick_mode(&self) -> Option<Mode> {
        Some(match self {
            Self::Files => Mode::Files,
            Self::Commands => Mode::Commands,
            Self::DocumentSymbols { .. } => Mode::Symbols,
            Self::WorkspaceSymbols { .. } => Mode::AllSymbols,
            Self::Line => Mode::Line,
            Self::Text => Mode::Text,
            Self::Editors(editors) if editors.quick_open => Mode::Editors,
            Self::Views(_) => Mode::Views,
            Self::Terminals(_) => Mode::Terminals,
            Self::Extensions => Mode::Extensions,
            Self::Issues => Mode::Issues,
            Self::Help => Mode::Help,
            _ => return None,
        })
    }
}

impl Workbench {
    pub(super) fn quick_mode(&self) -> Option<Mode> {
        self.picker.as_ref()?.quick_mode()
    }

    fn prefix(&self, text: &str) -> &'static Prefix {
        find(text, self.takes_issues())
    }

    /// Open the list for a prefix. What was typed for another one stays.
    pub(super) fn show_quick(&mut self, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        let prefix = self.prefix(text);
        let mode = self.quick_mode();
        let typed = self.query.read(cx).value().to_string();
        if mode == Some(prefix.mode) && text == prefix.text {
            self.select_after(prefix.text.len().min(typed.len()), cx);
            return;
        }
        let mut text = text.to_owned();
        let rest = |typed: &str| typed[self.prefix(typed).text.len()..].to_owned();
        let typed = mode.map(|_| rest(&typed)).filter(|text| !text.is_empty());
        if text != prefix.text {
            // The caller knows what to look for.
        } else if let Some(typed) = typed {
            text.push_str(&typed);
        } else if self.keeps_text(prefix.mode)
            && let Some(last) = self.quick.last.get(prefix.text)
        {
            text = last.clone();
        }
        self.open_quick(&text, w, cx);
        self.select_after(prefix.text.len(), cx);
    }

    /// Open the list with just this text, ready to type more.
    pub(super) fn show_quick_as_is(&mut self, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.open_quick(text, w, cx);
        self.select_after(text.len(), cx);
    }

    fn keeps_text(&self, mode: Mode) -> bool {
        let key = match mode {
            Mode::Files => "workbench.quickOpen.preserveInput",
            Mode::Commands => "workbench.commandPalette.preserveInput",
            Mode::Text => "search.quickAccess.preserveInput",
            _ => return false,
        };
        self.settings.get(key, "") == true
    }

    fn select_after(&mut self, start: usize, cx: &mut Context<Self>) {
        self.query.update(cx, |query, cx| {
            let end = query.value().len();
            query.set_selected_range(start.min(end)..end, cx);
        });
    }

    fn open_quick(&mut self, text: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.picker.is_none() {
            self.remember_focus(w, cx);
            // Another window may have run a command.
            if let Ok(state) = stored() {
                self.quick.stored = state;
            }
        }
        self.quick.base.clear();
        match self.prefix(text).mode {
            Mode::Files => self.quick_open(text, w, cx),
            Mode::Commands => self.pick_with_query(Picker::Commands, text, w, cx),
            Mode::Symbols => self.document_symbols(text, w, cx),
            Mode::AllSymbols => self.workspace_symbols(text, w, cx),
            Mode::Line => self.pick_with_query(Picker::Line, text, w, cx),
            Mode::Text => {
                self.quick.text = Default::default();
                self.pick_with_query(Picker::Text, text, w, cx);
            }
            Mode::Editors => {
                let picker = self.quick_editors(text);
                self.pick_with_query(picker, text, w, cx);
            }
            Mode::Views => {
                let picker = Picker::Views(self.view_targets());
                self.pick_with_query(picker, text, w, cx);
            }
            Mode::Terminals => {
                let picker = Picker::Terminals(self.terminal_targets());
                self.pick_with_query(picker, text, w, cx);
            }
            Mode::Extensions => self.pick_with_query(Picker::Extensions, text, w, cx),
            Mode::Issues => self.pick_with_query(Picker::Issues, text, w, cx),
            Mode::Help => self.pick_with_query(Picker::Help, text, w, cx),
            Mode::Tasks => {
                self.dismiss(w, cx);
                self.command(&Cmd("runTask"), w, cx);
            }
            Mode::Debug => {
                let term = text.strip_prefix(self.prefix(text).text);
                self.dismiss(w, cx);
                self.browse_launches(term, w, cx);
            }
        }
    }

    /// The text changed. A different prefix brings a different list.
    pub(super) fn quick_typed(&mut self, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(mode) = self.quick_mode() else {
            return false;
        };
        let text = self.query.read(cx).value().to_string();
        self.quick.held = false;
        let base = &self.quick.base;
        if !base.is_empty() && text.starts_with(base.as_str()) {
            self.filter(cx);
        } else if !base.is_empty() || self.prefix(&text).mode != mode {
            self.open_quick(&text, w, cx);
        } else if self.symbols_of_file(&text, w, cx) {
            // `file@` lists what is inside the file.
        } else if mode == Mode::AllSymbols {
            self.workspace_symbols(&text, w, cx);
        } else {
            if let Some(Picker::Editors(_)) = self.picker {
                self.picker = Some(self.quick_editors(&text));
            }
            self.filter(cx);
        }
        true
    }

    /// What was typed behind the prefix.
    pub(super) fn quick_term<'a>(&self, text: &'a str) -> &'a str {
        if let Some(rest) = text.strip_prefix(self.quick.base.as_str())
            && !self.quick.base.is_empty()
        {
            return rest;
        }
        let prefix = self.prefix(text);
        // The list of symbols reads the colon for groups itself.
        let taken = match prefix.mode {
            Mode::Symbols => 1,
            _ => prefix.text.len(),
        };
        &text[taken..]
    }

    /// Accept the selected row once this update is over.
    fn accept_later(&mut self, how: How, cx: &mut Context<Self>) {
        let Some(window) = self.quick.preview.window else {
            return;
        };
        let app = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, w, cx| {
                app.update(cx, |app, cx| app.choose_with(app.selected, how, w, cx))
            });
        });
    }

    /// Fill the list for the modes that this module draws.
    pub(super) fn filter_quick(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(mode) = self.quick_mode() else {
            return false;
        };
        let text = self.query.read(cx).value().to_string();
        match mode {
            Mode::Files => self.list_files(&text, cx),
            Mode::Commands => self.list_commands(&text, cx),
            Mode::Line => self.list_line(&text, cx),
            Mode::Text => self.list_text(&text, cx),
            Mode::Views | Mode::Terminals => self.list_views(&text, cx),
            Mode::Extensions => self.list_extensions(&text, cx),
            Mode::Issues => self.list_issues(&text, cx),
            Mode::Help => self.list_help(&text, cx),
            _ => {
                self.quick.shown = None;
                return false;
            }
        }
        true
    }

    /// Show the rows. The selection stays unless the text changed.
    fn show_rows(&mut self, list: List, cx: &mut Context<Self>) {
        let text = self.query.read(cx).value().to_string();
        let same = |one: &Choice, other: &Choice| {
            (&one.title, &one.detail, one.header) == (&other.title, &other.detail, other.header)
        };
        let previous = (self.quick.shown.as_deref() == Some(text.as_str()))
            .then(|| self.choices.get(self.selected))
            .flatten()
            .and_then(|old| list.choices.iter().position(|new| same(old, new)));
        let first = list.choices.iter().position(|choice| !choice.header);
        self.quick.rows = list.rows;
        self.choices = list.choices;
        self.selected = previous.or(first).unwrap_or(0);
        self.quick.shown = Some(text);
        let strategy = match previous {
            Some(_) => ScrollStrategy::Nearest,
            None => ScrollStrategy::Top,
        };
        let shown = if previous.is_some() { self.selected } else { 0 };
        self.choice_scroll.scroll_to_item(shown, strategy);
        self.choice_focused(cx);
        cx.notify();
    }

    fn list_help(&mut self, text: &str, cx: &mut Context<Self>) {
        let term = self.quick_term(text);
        let mut list = List::default();
        self.help_rows(term, &mut list, cx);
        self.show_rows(list, cx);
    }

    fn help_rows(&self, term: &str, list: &mut List, cx: &App) {
        let issues = self.takes_issues();
        let query = Query::new(term);
        let hidden = |mode| mode == Mode::Help || mode == Mode::Issues && !issues;
        for prefix in PREFIXES.iter().filter(|prefix| !hidden(prefix.mode)) {
            let label = match prefix.text {
                "" => "…",
                text => text,
            };
            let title = say(prefix.title);
            let (named, titled) = (query.marks(label), query.marks(title));
            if named.is_none() && titled.is_none() {
                continue;
            }
            list.add(Row::Prefix(prefix.text), label, title);
            let entry = COMMANDS.iter().find(|entry| entry.0 == prefix.command);
            let keys = entry.map(|(id, _, key)| self.palette_shortcut(id, key, cx));
            let choice = list.last();
            choice.keys = keys.unwrap_or_default();
            choice.marks = named.unwrap_or_default();
            choice.detail_marks = titled.unwrap_or_default();
        }
    }

    fn list_extensions(&mut self, text: &str, cx: &mut Context<Self>) {
        let term = self.quick_term(text).trim().to_owned();
        let title = match self.prefix(text).text {
            "ext " => "Press Enter to manage extensions.".to_owned(),
            _ if term.is_empty() => "Type an extension name to install or search.".to_owned(),
            _ => format!("Press Enter to search for '{term}'."),
        };
        let mut list = List::default();
        list.add(Row::Extensions(term), title, "");
        self.show_rows(list, cx);
    }

    /// Act on a row of this module. The picker closes unless the choice
    /// opens in the background or needs more text.
    pub(super) fn choose_quick(
        &mut self,
        ix: usize,
        how: How,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(mode) = self.quick_mode() else {
            return false;
        };
        let text = self.query.read(cx).value().to_string();
        if self.quick.base.is_empty() && !how.background {
            self.quick.last.insert(self.prefix(&text).text, text);
        }
        if (mode == Mode::Files && self.wait_for_files(how))
            || (mode == Mode::Text && self.quick.text.wait(how))
        {
            return true;
        }
        if !mode.has_rows() {
            return false;
        }
        let row = self.choices.get(ix).filter(|choice| !choice.header);
        let Some(row) = row.and_then(|choice| self.quick.rows.get(choice.index)) else {
            return true;
        };
        match row.clone() {
            Row::Note => {}
            Row::Prefix(text) => self.show_quick_as_is(text, w, cx),
            row if how.background => {
                self.open_row(row, how, w, cx);
                let query = self.query.focus_handle(cx);
                w.focus(&query, cx);
            }
            row => {
                let chosen = match &row {
                    Row::Hit(hit) => Some(hit.path.clone()),
                    _ => None,
                };
                self.settle_preview(chosen.as_deref(), w, cx);
                self.dismiss(w, cx);
                self.open_row(row, how, w, cx);
            }
        }
        cx.notify();
        true
    }

    fn open_row(&mut self, row: Row, how: How, w: &mut Window, cx: &mut Context<Self>) {
        match row {
            Row::File(path) => {
                let range = self.quick.range;
                self.open_chosen(&path, range, how, w, cx);
            }
            Row::Tab(id) => {
                if let Some(ix) = self.tabs.iter().position(|tab| tab.tab_id() == id) {
                    self.activate(ix, w, cx);
                }
            }
            Row::Symbol(item) => {
                let range = Some((item.symbol.start, item.symbol.end));
                self.open_chosen(&item.path, range, how, w, cx);
                if !how.background {
                    self.say_line(item.symbol.start, cx);
                }
            }
            Row::Link(link) => self.open_page(&link, sites::From::User, false, w, cx),
            Row::Line(at) => {
                if !self.reveal_modified(at, cx) {
                    self.jump(at, at, cx);
                    self.say_line(at, cx);
                }
            }
            Row::Hit(hit) => {
                let range = hit.goal.is_none().then_some((hit.start, hit.end));
                self.open_chosen(&hit.path, range, how, w, cx);
                if let Some(goal) = hit.goal
                    && let Some(tab) = self.notebook_index(&hit.path)
                {
                    self.go_in_notebook(tab, &goal, !how.background, w, cx);
                }
            }
            Row::More(path) => self.search_view_for(path, w, cx),
            Row::View(target) => self.open_view_target(target, w, cx),
            Row::Extensions(term) => {
                self.show_side(Sidebar::Extensions, w, cx);
                if !term.is_empty() {
                    let query = self.gallery.query.clone();
                    query.update(cx, |query, cx| query.replace_all(term, w, cx));
                }
            }
            Row::Issue(id) => self.report_issue_of(id.as_deref(), w, cx),
            Row::Prefix(_) | Row::Note => {}
        }
    }

    /// Open a file and maybe select a place in it.
    fn open_chosen(
        &mut self,
        path: &Path,
        range: Option<(Pos, Pos)>,
        how: How,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = "workbench.editor.enablePreviewFromQuickOpen";
        let kept = self.settings.at(Some(path), key, "") != true;
        let placement = host::Placement {
            column: (how.side || (kept && how.keep)).then_some(-2),
            preview: Some(!(kept || how.keep || how.background)),
            preserve_focus: how.background,
            ..Default::default()
        };
        self.open_with_range(path, range, placement, w, cx);
    }

    /// Open a file, and select a place in it once it is there.
    pub(super) fn open_with_range(
        &mut self,
        path: &Path,
        range: Option<(Pos, Pos)>,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if range.is_some() && self.is_away(path) {
            let file = path.to_owned();
            self.loads_for(path, &placement, w, cx, move |app, placement, w, cx| {
                app.open_with_range(&file, range, placement, w, cx);
            });
            return;
        }
        let auto = range.is_none();
        let at = range.map(|range| range.0);
        let Some(ix) = self.open_file_as(path, at, auto, placement, w, cx) else {
            return;
        };
        if let Some((start, end)) = range
            && self.tabs.get(ix).is_some_and(|tab| tab.text().is_some())
        {
            self.set_selection(ix, start, end, cx);
            self.note_place(locations::Cause::Jump, cx);
        }
    }

    /// Remember which tab is in use.
    pub(super) fn quick_visit(&mut self) {
        if self.quick.preview.active() {
            return;
        }
        let Some(tab) = self.front_tab() else {
            return;
        };
        let visit = match tab.reopens() {
            Some(path) => history::Visit::File(path.to_owned()),
            None if matches!(tab, Tab::Terminal(_)) => return,
            None => history::Visit::Tab(tab.tab_id()),
        };
        self.quick.opened.add(visit);
    }

    /// Whether this is an editor with changes that nobody saves soon.
    pub(super) fn is_unsaved_choice(&self, choice: &Choice) -> bool {
        if choice.header || !self.quick_mode().is_some_and(Mode::has_rows) {
            return false;
        }
        let unsaved = |tab: &dyn Fn(&Tab) -> bool| {
            let mut tabs = self.tabs.iter().enumerate();
            tabs.any(|(ix, it)| tab(it) && self.has_changes(ix) && !self.saves_soon(ix))
        };
        match self.quick.rows.get(choice.index) {
            Some(Row::File(path)) => unsaved(&|tab| tab.path() == Some(path.as_path())),
            Some(Row::Tab(id)) => unsaved(&|tab| tab.tab_id() == *id),
            _ => false,
        }
    }

    /// What a screen reader says for a row.
    pub(super) fn choice_name(&self, choice: &Choice) -> SharedString {
        match self.is_unsaved_choice(choice) {
            true => {
                let text = format!("{} unsaved changes", choice.title);
                phrase(&text).into_owned().into()
            }
            false => choice.title.clone().into(),
        }
    }

    /// The buttons at the end of a row.
    pub(super) fn quick_buttons(&self, choice: &Choice) -> Vec<Button> {
        if matches!(self.picker, Some(Picker::NewFile(_))) {
            return vec![Button::Keys];
        }
        if let Some(Picker::Browser(menu)) = &self.picker {
            return menu.buttons(choice);
        }
        if let Some(Picker::Runs(menu)) = &self.picker {
            return menu.buttons(choice);
        }
        if let Some(Picker::TerminalProfile(menu)) = &self.picker {
            return menu.buttons(choice.index);
        }
        let Some(mode) = self.quick_mode() else {
            return vec![];
        };
        if mode == Mode::Commands {
            let mut buttons = vec![Button::Keys];
            if self.used_command(choice.index, choice) {
                buttons.push(Button::Forget);
            }
            return buttons;
        }
        if !mode.has_rows() || choice.header {
            return vec![];
        }
        match self.quick.rows.get(choice.index) {
            Some(Row::File(path)) => {
                let visit = history::Visit::File(path.clone());
                let recent = self.quick.opened.iter().any(|old| *old == visit);
                let forget = recent.then_some(Button::Forget);
                [Button::Side].into_iter().chain(forget).collect()
            }
            Some(Row::Tab(_)) => vec![Button::Forget],
            Some(Row::Symbol(_)) => vec![Button::Side],
            Some(Row::Hit(_)) => vec![Button::Panel],
            Some(Row::Issue(Some(_))) => vec![Button::Page],
            _ if mode == Mode::Line && self.query_is_offset(choice) => vec![Button::Zero],
            _ => vec![],
        }
    }

    pub(super) fn press_quick_button(
        &mut self,
        ix: usize,
        button: Button,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(choice) = self.choices.get(ix).cloned() else {
            return;
        };
        let row = self.quick.rows.get(choice.index).cloned();
        match (button, row) {
            (_, _) if matches!(self.picker, Some(Picker::Browser(_))) => {
                self.press_page_button(choice.index, button, w, cx);
            }
            (_, _) if matches!(self.picker, Some(Picker::Runs(_))) => {
                self.press_run_button(choice.index, button, w, cx);
            }
            (Button::Profile, _) => self.configure_profile(choice.index, w, cx),
            (Button::Zero, _) => {
                self.change_stored(|state| state.zero_offset ^= true, cx);
                self.filter(cx);
            }
            (Button::Keys, _) => {
                let id = match &self.picker {
                    Some(Picker::NewFile(menu)) => {
                        let typed = self.query.read(cx).value();
                        menu.chosen(choice.index, &typed).map(|(id, _)| id)
                    }
                    _ => self.palette_id(choice.index, cx),
                };
                if let Some(id) = id {
                    self.dismiss(w, cx);
                    self.configure_keys(&id, w, cx);
                }
            }
            (Button::Forget, _) if self.quick_mode() == Some(Mode::Commands) => {
                if let Some(id) = self.palette_id(choice.index, cx) {
                    self.forget_command(&id, cx);
                    self.filter(cx);
                }
            }
            (Button::Forget, Some(row)) => {
                let visit = match row {
                    Row::File(path) => history::Visit::File(path),
                    Row::Tab(id) => history::Visit::Tab(id),
                    _ => return,
                };
                self.quick.opened.remove(&visit);
                self.filter(cx);
            }
            (Button::Side, _) => {
                let how = How {
                    side: true,
                    ..Default::default()
                };
                self.choose_with(ix, how, w, cx);
            }
            (Button::Page, Some(Row::Issue(Some(id)))) => {
                self.dismiss(w, cx);
                self.preview_local(&id, w, cx);
            }
            (Button::Panel, Some(Row::Hit(hit))) => {
                self.dismiss(w, cx);
                self.search_view_for(Some(hit.path), w, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// Commands that work on the open list. Every other command closes it.
    /// Whether a command opens the list with files, commands or places.
    pub(super) fn opens_quick(id: &str) -> bool {
        matches!(
            id,
            "quick"
                | "commands"
                | "line"
                | "gotoSymbol"
                | "showAllSymbols"
                | "recent"
                | keys::RECENT
                | lines::OFFSET
                | text::SHOW
                | views::OPEN
                | views::QUICK
                | views::TERMINALS
                | "workbench.action.quickOpenWithModes"
                | "workbench.action.openPreviousEditorFromHistory"
                | "workbench.action.quickOpenPreviousEditor"
        )
    }

    pub(super) fn quick_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mode = self.quick_mode();
        match id {
            "quick" if mode == Some(Mode::Files) => self.hold_and_move(false, w, cx),
            // Shift with the keys that are still down goes back.
            "commands" if mode == Some(Mode::Files) && self.quick.held => {
                self.hold_and_move(true, w, cx)
            }
            views::QUICK if mode == Some(Mode::Views) => self.hold_and_move(false, w, cx),
            "recent" | keys::RECENT if matches!(self.picker, Some(Picker::Recent)) => {
                self.hold_and_move(false, w, cx);
            }
            keys::RECENT => {
                self.choose_recent(w, cx);
                self.quick.held = w.modifiers().modified();
            }
            keys::TOP | keys::CENTER => {
                self.change_stored(|state| state.centered = id == keys::CENTER, cx);
            }
            "quick" => self.show_quick("", w, cx),
            "commands" => self.show_quick(">", w, cx),
            "line" => self.show_quick(":", w, cx),
            lines::OFFSET => self.show_quick("::", w, cx),
            "gotoSymbol" => self.show_quick("@", w, cx),
            "showAllSymbols" => self.show_quick("#", w, cx),
            text::SHOW => {
                let seed = self.selected_term(false, cx);
                match seed.filter(|seed| !seed.contains('\n')) {
                    Some(seed) => self.show_quick(&format!("%{seed}"), w, cx),
                    None => self.show_quick("%", w, cx),
                }
            }
            views::OPEN => self.show_quick("view ", w, cx),
            views::QUICK => {
                self.show_quick("view ", w, cx);
                self.quick.held = w.modifiers().modified();
            }
            views::TERMINALS => self.show_quick("term ", w, cx),
            "workbench.action.quickOpenWithModes" => {
                self.show_quick("", w, cx);
                self.quick.help = true;
                self.filter(cx);
            }
            "workbench.action.openPreviousEditorFromHistory" => {
                self.show_quick("", w, cx);
                self.hold_and_move(false, w, cx);
            }
            "workbench.action.quickOpenPreviousEditor" => {
                self.show_quick("", w, cx);
                self.move_choice(false, cx);
            }
            _ if self.picker.is_none() => return keys::list_only(id),
            id if id.starts_with(keys::NAVIGATE) => {
                self.hold_and_move(id.contains("Previous"), w, cx);
            }
            "workbench.action.quickOpenSelectNext" => self.move_choice(false, cx),
            "workbench.action.quickOpenSelectPrevious" => self.move_choice(true, cx),
            "workbench.action.focusQuickOpen" => {
                let query = self.query.focus_handle(cx);
                w.focus(&query, cx);
            }
            "workbench.action.acceptSelectedQuickOpenItem" => self.choose(self.selected, w, cx),
            "workbench.action.alternativeAcceptSelectedQuickOpenItem" => {
                let how = How {
                    keep: true,
                    ..Default::default()
                };
                self.choose_with(self.selected, how, w, cx);
            }
            "workbench.action.closeQuickOpen" => self.leave_quick(w, cx),
            "workbench.action.quickPickManyToggle" => {
                self.toggle_choice(self.selected, w, cx);
            }
            "workbench.action.quickInputBack" => self.press_back(),
            id => {
                let how = How::default();
                let background = id == "quickInput.acceptInBackground";
                return self.list_command(id, How { background, ..how }, w, cx);
            }
        }
        true
    }

    /// Move while the keys of the shortcut stay down. Letting go accepts.
    fn hold_and_move(&mut self, previous: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.quick.held |= w.modifiers().modified();
        self.move_choice(previous, cx);
    }

    /// The modifier keys changed.
    pub(super) fn finish_held(
        &mut self,
        keys: gpui::Modifiers,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.quick.held && self.picker.is_some() && !keys.modified() {
            self.quick.held = false;
            self.choose(self.selected, w, cx);
        }
    }

    /// The list closes, or another one takes its place.
    pub(super) fn quick_closed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(
            self.picker,
            Some(Picker::Themes | Picker::IconThemes { .. })
        ) {
            self.end_theme_preview(cx);
        }
        self.quick.held = false;
        self.quick.help = false;
        self.quick.shown = None;
        self.quick.files.cancel();
        if let Some((session, _, _)) = self.quick.files.symbols.take() {
            self.send(json!({"type":"dismissWorkspaceSymbols", "session":session}));
        }
        let returns = matches!(self.quick_mode(), Some(Mode::Line | Mode::Symbols))
            && self.quick.base.is_empty();
        if let Some(place) = self.quick.preview.take() {
            match returns {
                true => self.return_to(place, w, cx),
                false => {
                    self.found.marks.point_away();
                    self.point_away_from_cells();
                }
            }
        }
    }

    /// The file that the chosen symbol is in.
    pub(super) fn chosen_file(&self) -> Option<PathBuf> {
        match &self.picker {
            Some(Picker::DocumentSymbols { path, .. }) => Some(path.clone()),
            _ => None,
        }
    }

    fn query_is_offset(&self, choice: &Choice) -> bool {
        choice.index == 0
            && self
                .quick
                .shown
                .as_ref()
                .is_some_and(|text| text.starts_with("::"))
    }

    /// Escape brings back what was in the editor before the previews.
    pub(super) fn leave_quick(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.path_back(cx) {
            return;
        }
        let place = self.quick.preview.take();
        self.dismiss(w, cx);
        if let Some(place) = place {
            self.return_to(place, w, cx);
        }
        self.focus_previous(w, cx);
    }

    /// Someone clicked next to the list.
    pub(super) fn click_beside(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let key = "workbench.quickOpen.closeOnFocusLost";
        let extension = matches!(self.picker, Some(Picker::Extension { .. }));
        if matches!(&self.picker, Some(Picker::LocalHistory(menu)) if menu.is_input()) {
            return;
        }
        if extension || self.settings.get(key, "") != false {
            self.dismiss(w, cx);
        }
    }

    /// Select a row, or the next one that can be chosen.
    fn select_near(&mut self, target: usize, up: bool, cx: &mut Context<Self>) {
        let free = |ix: &usize| self.choices.get(*ix).is_some_and(|choice| !choice.header);
        let above = || (0..=target).rev().find(free);
        let below = || (target..self.choices.len()).find(free);
        let found = match up {
            true => above().or_else(below),
            false => below().or_else(above),
        };
        if let Some(ix) = found {
            self.select_choice(ix, cx);
        }
    }

    /// Go to the first row of the next group, or of this or the previous one.
    fn move_group(&mut self, up: bool, cx: &mut Context<Self>) {
        let starts: Vec<_> = (self.choices.iter().enumerate())
            .filter(|(_, choice)| choice.header || choice.group.is_some())
            .map(|(ix, choice)| ix + usize::from(choice.header))
            .collect();
        let next = match up {
            true => (starts.iter().rev()).find(|start| **start < self.selected),
            false => starts.iter().find(|start| **start > self.selected),
        };
        if let Some(ix) = next.or(match up {
            true => starts.last(),
            false => starts.first(),
        }) {
            self.select_choice(*ix, cx);
        }
    }

    pub(super) fn select_choice(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = ix.min(self.choices.len().saturating_sub(1));
        self.choice_focused(cx);
        self.choice_scroll
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        cx.notify();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Button {
    Side,
    Forget,
    /// Forget everything of a day.
    Day,
    /// Decide about a permission of a site, or take that back.
    Allow,
    Block,
    Reset,
    Keys,
    Panel,
    /// The page of an extension.
    Page,
    Zero,
    /// Keep a command on top of the list, or no longer.
    Pin,
    Unpin,
    /// What a command printed.
    Output,
    /// The file that a list comes from.
    File,
    /// Put a shell into the settings.
    Profile,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_longest_prefix_chooses_the_list() {
        let find = |text| super::find(text, true);
        let mode = |text| find(text).mode;
        assert_eq!(mode("issue py"), Mode::Issues);
        assert_eq!(super::find("issue py", false).mode, Mode::Files);
        assert_eq!(mode("main.rs"), Mode::Files);
        assert_eq!(mode(">close"), Mode::Commands);
        assert_eq!(mode("::12"), Mode::Line);
        assert_eq!(find("::12").text, "::");
        assert_eq!(find("@:render").text, "@:");
        assert_eq!(find("edt mru a").text, "edt mru ");
        assert_eq!(find("edt activex").text, "edt ");
        assert_eq!(mode("view"), Mode::Files);
        assert_eq!(mode("view s"), Mode::Views);
        assert_eq!(find("ext install rust").text, "ext install ");
        assert_eq!(mode("?"), Mode::Help);
    }
}
