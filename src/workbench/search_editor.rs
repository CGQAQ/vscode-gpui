//! A Search Editor has a query and a text with the results, which is a
//! document of the language `search-result` like any other one.
use super::*;
mod arguments;
mod colors;
mod format;
mod kept;
mod opening;
mod place;
mod results;
mod saved;
mod there;
use crate::workspace::search::{EditorOptions, Match, Query, Results, SourceLine};
use search::Search;
use std::{ops::Range, rc::Rc};

pub(super) use kept::Kept;
pub(super) use opening::{Prior, opens};
pub(super) use results::{ALL, CLEAN, REMOVE};

pub(super) const LANGUAGE: &str = "search-result";

pub(super) const NEW: &str = "search.action.openNewEditor";
pub(super) const OPEN: &str = "search.action.openEditor";
pub(super) const SIDE: &str = "search.action.openNewEditorToSide";
pub(super) const HANDOFF: &str = "search.action.openInEditor";
pub(super) const RERUN: &str = "rerunSearchEditorSearch";
pub(super) const FOCUS: &str = "search.action.focusQueryEditorWidget";
pub(super) const INCLUDE: &str = "search.action.focusFilesToInclude";
pub(super) const EXCLUDE: &str = "search.action.focusFilesToExclude";
pub(super) const CASE: &str = "toggleSearchEditorCaseSensitive";
pub(super) const WORD: &str = "toggleSearchEditorWholeWord";
pub(super) const REGEX: &str = "toggleSearchEditorRegex";
pub(super) const FILTERS: &str = "searchEditor.details";
pub(super) const CANCEL: &str = "searchEditor.cancel";
pub(super) const CONTEXT: &str = "toggleSearchEditorContextLines";
pub(super) const MORE: &str = "increaseSearchEditorContextLines";
pub(super) const LESS: &str = "decreaseSearchEditorContextLines";
pub(super) const ONLY_OPEN: &str = "searchEditor.onlyOpenEditors";
pub(super) const IGNORE: &str = "searchEditor.ignoreExcludeSettings";

pub(super) fn in_editor(cmd: &str) -> bool {
    matches!(
        cmd,
        RERUN
            | FOCUS
            | INCLUDE
            | EXCLUDE
            | CASE
            | WORD
            | REGEX
            | FILTERS
            | CANCEL
            | CONTEXT
            | MORE
            | LESS
            | ONLY_OPEN
            | IGNORE
            | REMOVE
            | CLEAN
            | ALL
    )
}

pub(super) fn handles(cmd: &str) -> bool {
    in_editor(cmd) || matches!(cmd, NEW | OPEN | SIDE | HANDOFF)
}

/// The name of a tab, which also stands for the file without its ending.
fn title(query: &str, path: Option<&Path>) -> String {
    const MOST: usize = 12;
    let file = path.and_then(Path::file_stem);
    let label = match file {
        Some(file) => file.to_string_lossy().into_owned(),
        None => query.trim().replace(char::is_control, " "),
    };
    if label.is_empty() {
        return "Search".to_owned();
    }
    match file.is_none() && document::units(&label) >= MOST {
        true => format!(
            "Search: {}...",
            label.chars().take(MOST - 3).collect::<String>()
        ),
        false => format!("Search: {label}"),
    }
}

/// A name for the file of this search.
fn file_name(query: &str) -> String {
    let known = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | ' ' | '-');
    let mut name = String::new();
    let mut last = true;
    for c in query.chars() {
        // Several other letters become one.
        if known(c) || last {
            name.push(if known(c) { c } else { '_' });
        }
        last = known(c);
    }
    let name = if name.is_empty() { "Search" } else { &name };
    format!("{name}.code-search")
}

pub(super) struct Editor {
    pub title: String,
    /// What Save As suggests.
    pub file_name: String,
    pub search: Search,
    /// The results.
    pub doc: Document,
    /// Where the matches are in this text.
    pub marks: Rc<Vec<Range<usize>>>,
    /// The field that had the focus last, or the results.
    pub last_input: Option<FocusHandle>,
    pub cancelled: bool,
    pub dirty: bool,
    /// The text on disk.
    saved: Option<document::FileContents>,
    /// The file could not be written, so only the user tries it again.
    pub stuck: bool,
    /// The search as a file has it.
    header: String,
    prior_context: usize,
    colored: Option<colors::Colored>,
    coloring: Option<Task<()>>,
    /// A search writes the text right now.
    filling: bool,
    /// The current search ends in the results.
    to_results: bool,
    /// The current search shows its results from the start.
    resets: bool,
}

impl Editor {
    pub fn id(&self) -> u64 {
        self.search.id()
    }

    pub fn focus_target(&self, cx: &gpui::App) -> FocusHandle {
        match &self.last_input {
            Some(input) => input.clone(),
            None => self.search.query.focus_handle(cx),
        }
    }

    pub fn options(&self) -> &EditorOptions {
        self.search.editor.as_ref().unwrap()
    }

    pub fn path(&self) -> Option<&Path> {
        self.options().path.as_deref()
    }

    fn change_context(&mut self, cmd: &str) {
        let options = self.search.editor.as_mut().unwrap();
        let old = options.context;
        options.context = match cmd {
            MORE => old.saturating_add(1),
            LESS => old.saturating_sub(1),
            CONTEXT if old == 0 => self.prior_context.max(1),
            CONTEXT => 0,
            ONLY_OPEN => {
                self.search.only_open ^= true;
                old
            }
            IGNORE => {
                self.search.ignore_excludes ^= true;
                old
            }
            _ => old,
        };
        if old != 0 {
            self.prior_context = old;
        }
    }

    fn focus_input(&mut self, cmd: &str, w: &mut Window, cx: &mut Context<Workbench>) {
        let field = match cmd {
            INCLUDE => &self.search.include,
            EXCLUDE => &self.search.exclude,
            _ => &self.search.query,
        };
        self.search.filters |= cmd != FOCUS;
        let focus = field.focus_handle(cx);
        self.last_input = Some(focus.clone());
        w.focus(&focus, cx);
    }
}

impl Workbench {
    pub(super) fn search_editor_mut(&mut self, id: u64) -> Option<&mut Editor> {
        self.tabs.iter_mut().find_map(|tab| match tab {
            Tab::Search(page) if page.id() == id => Some(page.as_mut()),
            _ => None,
        })
    }

    pub(super) fn search_editor_command(
        &mut self,
        cmd: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if opens(cmd) {
            return self.open_search_with(cmd, &Value::Null, w, cx);
        }
        if in_editor(cmd) {
            let Some(Tab::Search(page)) = self.tabs.get_mut(self.active) else {
                return;
            };
            let id = page.id();
            match cmd {
                FOCUS | INCLUDE | EXCLUDE => page.focus_input(cmd, w, cx),
                FILTERS => {
                    page.search.filters = !page.search.filters;
                    if !page.search.filters {
                        page.focus_input(FOCUS, w, cx);
                    }
                }
                REMOVE => self.delete_file_results(w, cx),
                ALL => self.select_all_matches(w, cx),
                CLEAN => {
                    page.dirty = false;
                    self.sync_tabs();
                }
                CANCEL if page.search.searching => {
                    page.search.cancel();
                    page.cancelled = true;
                    page.to_results = false;
                    page.resets = false;
                }
                CASE | WORD | REGEX | RERUN | CONTEXT | MORE | LESS | ONLY_OPEN | IGNORE => {
                    match cmd {
                        CASE => page.search.case ^= true,
                        WORD => page.search.word ^= true,
                        REGEX => page.search.regex ^= true,
                        CONTEXT | MORE | LESS | ONLY_OPEN | IGNORE => page.change_context(cmd),
                        _ => {}
                    }
                    // The place in the results stays, as the text does.
                    let resets = matches!(cmd, ONLY_OPEN | IGNORE);
                    self.search_again(id, false, None, cx);
                    if let Some(page) = self.search_editor_mut(id) {
                        page.resets &= resets;
                    }
                }
                _ => return,
            }
            cx.notify();
            return;
        }

        self.open_search_editor(self.search.settings(cx), self.copied_lines(), w, cx);
    }

    /// Continue a search of the sidebar.
    pub(super) fn open_search_editor(
        &mut self,
        mut query: Query,
        context: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        query.replace = None;
        query.editor = Some(EditorOptions {
            context,
            path: None,
        });
        let id = self.add_search_editor(query, false, false, w, cx);
        self.search_again(id, false, None, cx);
    }

    pub(super) fn reopen_search_editor(
        &mut self,
        query: Query,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.add_search_editor(query, false, false, w, cx);
        self.start_search(id, false, cx);
    }

    /// A tab for a search, with the text that it shows so far.
    fn new_search_page(
        &mut self,
        query: Query,
        text: String,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Editor {
        let path = query.editor.as_ref().and_then(|editor| editor.path.clone());
        let title = title(&query.term, path.as_deref());
        let file_name = file_name(&query.term);
        let header = format::header(&query);
        let search = Search::from_query(query, w, cx);
        let id = search.id();
        let text = SharedString::from(text);
        let editor = self.new_text_editor(text.clone(), LANGUAGE, w, cx);
        let shown = document::FileContents {
            text,
            ..Default::default()
        };
        let mut doc = self.new_text(None, title.clone(), LANGUAGE, shown, editor, w, cx);
        doc.address = Some(format!("search-editor:#{id}").into());
        doc.mode = Some(LANGUAGE.to_owned());
        self.version += 1;
        doc.version = self.version;
        let focused = cx.subscribe(&doc.editor, move |app, editor, event, cx| {
            if let (InputEvent::Focus, Some(page)) = (event, app.search_editor_mut(id)) {
                page.last_input = Some(editor.focus_handle(cx));
            }
        });
        doc._subscriptions.push(focused);
        for field in [&search.query, &search.include, &search.exclude] {
            let left = cx.on_blur(&field.focus_handle(cx), w, move |app, w, cx| {
                if let Some(ix) = app.search_editor_index(id) {
                    app.auto_save(ix, saving::Reason::Blur, w, cx);
                }
            });
            doc._subscriptions.push(left);
        }
        Editor {
            title,
            file_name,
            search,
            doc,
            marks: Default::default(),
            last_input: None,
            cancelled: false,
            dirty: false,
            saved: None,
            stuck: false,
            header,
            prior_context: 1,
            colored: None,
            coloring: None,
            filling: false,
            to_results: false,
            resets: false,
        }
    }

    /// Add a tab for a search that did not start yet.
    pub(super) fn add_search_editor(
        &mut self,
        query: Query,
        details: bool,
        beside: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> u64 {
        let mut page = self.new_search_page(query, String::new(), w, cx);
        page.search.filters |= details;
        let id = page.id();
        self.tabs.push(Tab::Search(Box::new(page)));
        self.place_tab(
            self.tabs.len() - 1,
            host::Placement {
                column: beside.then_some(-2),
                preview: Some(false),
                ..Default::default()
            },
            w,
            cx,
        );
        id
    }

    /// The same search with the same text in a tab of its own.
    pub(super) fn copy_search_editor(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let Some(Tab::Search(page)) = self.tabs.get(ix) else {
            return None;
        };
        let mut query = page.search.settings(cx);
        if let Some(options) = &mut query.editor {
            options.path = None;
        }
        let (text, marks) = (page.doc.text.to_string(), page.marks.clone());
        let (dirty, filters) = (page.dirty, page.search.filters);
        let mut copy = self.new_search_page(query, text, w, cx);
        (copy.marks, copy.dirty) = (marks, dirty);
        copy.search.filters = filters;
        self.tabs.push(Tab::Search(Box::new(copy)));
        Some(self.tabs.len() - 1)
    }

    pub(super) fn search_editor_changed(
        &mut self,
        id: u64,
        typed: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.name_search_editor(id, w, cx);
        self.search_again(id, typed, None, cx);
        if let Some(page) = self.search_editor_mut(id) {
            // Other files are no reason to leave the place in the results.
            let filters = [&page.search.include, &page.search.exclude];
            page.resets &= !filters.iter().any(|f| f.focus_handle(cx).is_focused(w));
        }
    }

    fn name_search_editor(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.search_editor_mut(id) else {
            return;
        };
        page.note(cx);
        let query = page.search.query.read(cx).value();
        page.file_name = file_name(&query);
        let title = title(&query, page.path());
        if page.title != title {
            page.title = title;
            self.title(w);
        }
    }

    fn start_search(&mut self, id: u64, typed: bool, cx: &mut Context<Self>) {
        if let Some(page) = self.search_editor_mut(id) {
            page.cancelled = false;
            page.note(cx);
            let query = page.search.settings(cx);
            self.start_query(id, query, typed, cx);
        }
    }

    /// Go from the query through the files to the results. Back from the
    /// query is the results, too.
    fn next_search_field(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Search(page)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let focused = |field: &Entity<InputState>| field.focus_handle(cx).is_focused(w);
        let from = match (focused(&page.search.include), focused(&page.search.exclude)) {
            (true, _) => INCLUDE,
            (_, true) => EXCLUDE,
            _ => FOCUS,
        };
        let to = match (from, back) {
            (FOCUS, false) if page.search.filters => INCLUDE,
            (INCLUDE, false) => EXCLUDE,
            (INCLUDE, true) => FOCUS,
            (EXCLUDE, true) => INCLUDE,
            _ => return w.focus(&page.doc.editor.focus_handle(cx), cx),
        };
        page.focus_input(to, w, cx);
        cx.notify();
    }

    pub(super) fn recent_search_editor(&self) -> Option<usize> {
        let order = self.groups.editor_order(editor_switch::Order::Recent);
        (order.into_iter()).find(|&ix| matches!(self.tabs[ix], Tab::Search(_)))
    }

    pub(super) fn search_editor_key(
        &mut self,
        event: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Tab::Search(page)) = self.tabs.get_mut(self.active) else {
            return false;
        };
        let in_text = page.doc.editor.focus_handle(cx).is_focused(w);
        let fields = [
            &page.search.query,
            &page.search.include,
            &page.search.exclude,
        ];
        let in_field =
            page.search.focused(w, cx) && !fields.iter().any(|input| input.read(cx).is_composing());
        if !in_text && !in_field {
            return false;
        }
        let modifiers = event.modifiers;
        let plain = modifiers == Default::default();
        let alt = modifiers == gpui::Modifiers::alt();
        let mut toggle = gpui::Modifiers::alt();
        toggle.platform = cfg!(target_os = "macos");
        let mut shifted = gpui::Modifiers::secondary_key(cx);
        shifted.shift = true;
        let shifted = modifiers == shifted;
        match event.key.as_str() {
            "backspace" if in_text && shifted => self.search_editor_command(REMOVE, w, cx),
            "l" if shifted => self.search_editor_command(ALL, w, cx),
            "l" if modifiers == toggle => self.search_editor_command(CONTEXT, w, cx),
            "=" if alt => self.search_editor_command(MORE, w, cx),
            "-" if alt => self.search_editor_command(LESS, w, cx),
            "escape" if plain && page.search.searching => self.search_editor_command(CANCEL, w, cx),
            "escape" if plain && in_text => self.search_editor_command(FOCUS, w, cx),
            "f4" if plain || modifiers == gpui::Modifiers::shift() => {
                return self.step_search_editor(modifiers.shift, w, cx);
            }
            key @ ("up" | "down")
                if modifiers == gpui::Modifiers::secondary_key(cx) && in_field =>
            {
                self.next_search_field(key == "up", w, cx);
            }
            key @ ("up" | "down") if plain && in_field => {
                return self.step_search_editor(key == "up", w, cx);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_names_its_tab_and_its_file() {
        assert_eq!(title("", None), "Search");
        assert_eq!(title(" a\tb ", None), "Search: a b");
        assert_eq!(title("eleven char", None), "Search: eleven char");
        assert_eq!(title("twelve chars", None), "Search: twelve ch...");
        let path = Path::new("/notes/a long file name.code-search");
        assert_eq!(title("x", Some(path)), "Search: a long file name");

        assert_eq!(file_name(""), "Search.code-search");
        assert_eq!(file_name("a-b c_d9"), "a-b c_d9.code-search");
        assert_eq!(file_name("fn (.*)é!x"), "fn _x.code-search");
        assert_eq!(file_name("(__)"), "____.code-search");
    }
}
