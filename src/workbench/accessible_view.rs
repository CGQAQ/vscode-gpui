//! The Accessible View: a text of what has the keyboard, to read it line by
//! line. The same view shows help about each part of the window.
use super::*;
use gpui::{App, FocusHandle, Focusable, Keystroke};
use gpui_kit::component::input::RopeExt;
use std::ops::RangeInclusive;

mod content;
mod guides;
mod help;
mod hints;
mod keys;
mod lists;
mod own;
mod plain;
mod preferences;
mod symbols;
mod terminal;

pub(crate) use keys::{CONTEXT, keys};
pub(super) use keys::{handles, view_only};
pub(super) use lists::is_pick;
pub(super) use preferences::preferences;

pub(crate) const VIEW: &str = "editor.action.accessibleView";
pub(crate) const HELP: &str = "editor.action.accessibilityHelp";
pub(super) const NEXT: &str = "editor.action.accessibleViewNext";
pub(super) const PREVIOUS: &str = "editor.action.accessibleViewPrevious";
const SYMBOL: &str = "editor.action.accessibleViewGoToSymbol";
const NEXT_CODE: &str = "editor.action.accessibleViewNextCodeBlock";
const PREVIOUS_CODE: &str = "editor.action.accessibleViewPreviousCodeBlock";
const LINK: &str = "editor.action.accessibilityHelpOpenHelpLink";
const NO_HINT: &str = "editor.action.accessibleViewDisableHint";
const ACCEPT: &str = "editor.action.accessibleViewAcceptInlineCompletion";
const MORE: &str = "editor.action.increaseHoverVerbosityLevelFromAccessibleView";
const LESS: &str = "editor.action.decreaseHoverVerbosityLevelFromAccessibleView";
const GIVE_KEYS: &str = "editor.action.accessibilityHelpConfigureKeybindings";
const CHANGE_KEYS: &str = "editor.action.accessibilityHelpConfigureAssignedKeybindings";
pub(super) const TERMINAL: &str = "workbench.action.terminal.focusAccessibleBuffer";
const NEXT_COMMAND: &str = "workbench.action.terminal.accessibleBufferGoToNextCommand";
const PREVIOUS_COMMAND: &str = "workbench.action.terminal.accessibleBufferGoToPreviousCommand";
const BOTTOM: &str = "workbench.action.terminal.scrollToBottomAccessibleView";
const TOP: &str = "workbench.action.terminal.scrollToTopAccessibleView";

const CLOSE_ON_KEY: &str = "accessibility.accessibleView.closeOnKeyPress";
pub(super) const HIDDEN: &str = "accessibility.hideAccessibleView";

/// What a text or a help is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Topic {
    Editor,
    Diff,
    Merge,
    Notebook,
    Repl,
    Terminal,
    Console,
    Debug,
    Comments,
    Changes,
    /// The list beside the changes of several files.
    Files,
    Search,
    Find,
    TerminalFind,
    PageFind,
    ProblemFilter,
    OutputFilter,
    Shortcuts,
    Walkthrough,
    Hover,
    Suggestion,
    Notification,
    Notes,
    View,
    /// A view or an editor whose extension brings the help.
    Own,
}

impl Topic {
    fn name(self) -> &'static str {
        match self {
            Self::Editor => "Text Editor",
            Self::Diff => "Comparison",
            Self::Merge => "Merge Editor",
            Self::Notebook => "Notebook",
            Self::Repl => "REPL",
            Self::Terminal => "Terminal",
            Self::Console => "Debug Console",
            Self::Debug => "Run and Debug",
            Self::Comments => "Comments",
            Self::Changes => "Source Control",
            Self::Files => "Changed Files",
            Self::Search => "Search",
            Self::Find => "Find",
            Self::TerminalFind => "Find in the Terminal",
            Self::PageFind => "Find in the Page",
            Self::ProblemFilter => "Filter of Problems",
            Self::OutputFilter => "Filter of Output",
            Self::Shortcuts => "Keyboard Shortcuts",
            Self::Walkthrough => "Walkthrough",
            Self::Hover => "Hover",
            Self::Suggestion => "Inline Suggestion",
            Self::Notification => "Notification",
            Self::Notes => "Release Notes",
            Self::View => "Accessible View",
            Self::Own => "Extension",
        }
    }

    /// The setting that turns the hints about it off.
    fn verbosity(self) -> Option<&'static str> {
        Some(match self {
            Self::Diff => "accessibility.verbosity.diffEditor",
            Self::Notebook => "accessibility.verbosity.notebook",
            Self::Repl => "accessibility.verbosity.replEditor",
            Self::Terminal => "accessibility.verbosity.terminal",
            Self::Console | Self::Debug => "accessibility.verbosity.debug",
            Self::Comments => "accessibility.verbosity.comments",
            Self::Changes => "accessibility.verbosity.sourceControl",
            Self::Files => "accessibility.verbosity.multiDiffEditorFileList",
            Self::Search
            | Self::Find
            | Self::TerminalFind
            | Self::PageFind
            | Self::ProblemFilter
            | Self::OutputFilter => "accessibility.verbosity.find",
            Self::Shortcuts => "accessibility.verbosity.keybindingsEditor",
            Self::Walkthrough => "accessibility.verbosity.walkthrough",
            Self::Hover => "accessibility.verbosity.hover",
            Self::Suggestion => "accessibility.verbosity.inlineCompletions",
            Self::Notification => "accessibility.verbosity.notification",
            Self::Notes => "accessibility.verbosity.releaseNotes",
            Self::Editor | Self::Merge | Self::View | Self::Own => return None,
        })
    }

    /// The page with more than the help says. VS Code has the same two.
    fn link(self) -> Option<&'static str> {
        match self {
            Self::Editor => Some("https://go.microsoft.com/fwlink/?linkid=851010"),
            Self::Terminal => Some(
                "https://code.visualstudio.com/docs/editor/accessibility#_terminal-accessibility",
            ),
            _ => None,
        }
    }
}

/// One text of several. Next and Previous go from one to the other.
#[derive(Debug, Default, PartialEq)]
struct Page {
    title: String,
    text: String,
    /// Whether the user reads from the end, as in a log.
    at_end: bool,
    /// The lines with pieces of code.
    code: Vec<RangeInclusive<usize>>,
}

struct Shown {
    topic: Topic,
    help: bool,
    pages: Vec<Page>,
    page: usize,
    editor: Entity<EditorState>,
    /// What had the keyboard before.
    back: Option<FocusHandle>,
    /// The text that this is the help for.
    under: Option<Box<Shown>>,
    terminal: Option<terminal::Source>,
    /// The commands of a help that have a key, and those that have none.
    commands: [Vec<String>; 2],
    /// The view or the editor of an extension that this is the help for.
    own: Option<String>,
    /// What a screen reader says when the keyboard comes here.
    label: String,
}

/// What the window draws.
pub(super) struct Panel<'a> {
    pub editor: &'a Entity<EditorState>,
    pub title: String,
    pub label: String,
    pub several: bool,
    pub help: bool,
}

impl Shown {
    fn page(&self) -> &Page {
        &self.pages[self.page]
    }

    fn title(&self) -> String {
        let name = &self.page().title;
        match self.pages.len() {
            1 => name.clone(),
            count => format!("{name} ({} of {count})", self.page + 1),
        }
    }

    /// The setting for the hints about what is shown.
    fn verbosity(&self) -> Option<&'static str> {
        match (&self.under, self.topic) {
            (Some(under), Topic::View) => under.verbosity(),
            (_, topic) => topic.verbosity(),
        }
    }

    fn line(&self, cx: &App) -> usize {
        let state = self.editor.read(cx);
        state.text().offset_to_point(state.cursor()).row
    }

    fn go_to(&self, line: usize, cx: &mut App) {
        self.editor.update(cx, |state, cx| {
            let last = state.text().offset_to_point(state.text().len()).row;
            let at = state.text().line_start_offset(line.min(last));
            state.set_selected_range(at..at, cx);
        });
    }
}

#[derive(Default)]
pub(super) struct State {
    shown: Option<Box<Shown>>,
    terminals: terminal::Memory,
    hints: hints::Last,
    helped: own::Seen,
}

impl State {
    pub(super) fn is_open(&self) -> bool {
        self.shown.is_some()
    }

    /// The text itself, also while the help about it is above it.
    fn text(&self) -> Option<&Shown> {
        let shown = self.shown.as_deref()?;
        let below = shown.under.as_deref().unwrap_or(shown);
        (!below.help).then_some(below)
    }

    fn text_mut(&mut self) -> Option<&mut Shown> {
        let shown = self.shown.as_deref_mut()?;
        let below = match shown.under.is_some() {
            true => shown.under.as_deref_mut()?,
            false => shown,
        };
        (!below.help).then_some(below)
    }

    /// Whether the editor with the inline suggestion must keep it.
    pub(super) fn reads_suggestion(&self) -> bool {
        self.text()
            .is_some_and(|text| text.topic == Topic::Suggestion)
    }

    pub(super) fn reads_hover(&self) -> bool {
        self.text().is_some_and(|text| text.topic == Topic::Hover)
    }
}

/// What to show, before it has an editor.
struct Found {
    topic: Topic,
    pages: Vec<Page>,
    page: usize,
}

/// What the command says when there is no text for it.
const NOTHING: &str = "There is nothing to read here.";

impl Workbench {
    pub(super) fn accessible_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        match id {
            VIEW => return self.show_accessible_view(w, cx),
            HELP => return self.show_accessible_help(w, cx),
            TERMINAL => return self.show_accessible_terminal(w, cx),
            _ => {}
        }
        let Some(shown) = &self.accessible.shown else {
            return;
        };
        match id {
            NEXT | PREVIOUS => self.turn_page(id == NEXT, w, cx),
            SYMBOL => self.list_places(w, cx),
            NEXT_CODE | PREVIOUS_CODE => self.go_to_code(id == NEXT_CODE, cx),
            LINK => {
                if let Some(link) = shown.topic.link().filter(|_| shown.help) {
                    self.open_page(link, sites::From::User, false, w, cx);
                }
            }
            NO_HINT => self.stop_hints(w, cx),
            ACCEPT => self.accept_read_suggestion(w, cx),
            MORE | LESS => self.adjust_read_hover(id == MORE),
            GIVE_KEYS | CHANGE_KEYS => self.list_help_commands(id == CHANGE_KEYS, w, cx),
            NEXT_COMMAND | PREVIOUS_COMMAND => self.go_to_command(id == NEXT_COMMAND, cx),
            TOP => shown.go_to(0, cx),
            BOTTOM => shown.go_to(usize::MAX, cx),
            _ => {}
        }
    }

    fn show_accessible_view(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        // The help about a text is above it.
        if self.accessible.shown.is_some() {
            self.close_accessible(true, w, cx);
            return;
        }
        if self.focused_terminal(w, cx).is_some() {
            return self.show_accessible_terminal(w, cx);
        }
        match self.readable(w, cx) {
            Some(found) => self.open_accessible(found, false, w, cx),
            None => {
                self.message("info", NOTHING, cx);
            }
        }
    }

    fn show_accessible_help(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.accessible.shown.as_ref().is_some_and(|s| s.help) {
            return;
        }
        let topic = self.accessible_topic(w, cx);
        let setting = match &self.accessible.shown {
            Some(shown) => shown.verbosity(),
            None => topic.verbosity(),
        };
        let own = (topic == Topic::Own).then(|| self.own_help(w, cx));
        let own = own.flatten();
        let help = match &own {
            Some(own) => self.own_help_text(own, cx),
            None => self.help_text(topic, setting, cx),
        };
        let name = own.as_ref().map_or(topic.name(), |own| &own.title);
        let page = Page {
            title: format!("{name} Help"),
            text: help.text,
            ..Page::default()
        };
        let found = Found {
            topic,
            pages: vec![page],
            page: 0,
        };
        self.open_accessible(found, true, w, cx);
        if let Some(shown) = &mut self.accessible.shown {
            shown.commands = help.commands;
            shown.own = own.map(|own| own.id);
            if let Some(id) = &shown.own {
                self.accessible.helped.add(id);
            }
        }
    }

    fn open_accessible(
        &mut self,
        found: Found,
        help: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(w, cx)
                .language("plaintext")
                .soft_wrap(true)
                .line_number(false);
            state.set_readonly(true, cx);
            state
        });
        bound::born(&editor, w, cx);
        let under = self.accessible.shown.take().filter(|_| help);
        let back = match &under {
            Some(under) => under.back.clone(),
            None => w.focused(cx),
        };
        editor.update(cx, |state, cx| state.focus(w, cx));
        self.accessible.shown = Some(Box::new(Shown {
            topic: found.topic,
            help,
            pages: found.pages,
            page: found.page,
            editor,
            back,
            under,
            terminal: None,
            commands: Default::default(),
            own: None,
            label: String::new(),
        }));
        self.show_page(w, cx);
    }

    /// Write the text of the page that is due.
    fn show_page(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = &self.accessible.shown else {
            return;
        };
        let label = self.reading_label(shown, cx);
        let page = shown.page();
        let text = page.text.clone();
        let at = if page.at_end { text.len() } else { 0 };
        shown.editor.update(cx, |state, cx| {
            state.set_value(text, w, cx);
            state.set_selected_range(at..at, cx);
        });
        if let Some(shown) = &mut self.accessible.shown {
            shown.label = label;
        }
        cx.notify();
    }

    /// The panel to draw.
    pub(super) fn accessible_view(&self) -> Option<Panel<'_>> {
        let shown = self.accessible.shown.as_ref()?;
        Some(Panel {
            editor: &shown.editor,
            title: shown.title(),
            label: shown.label.clone(),
            several: shown.pages.len() > 1,
            help: shown.help,
        })
    }

    pub(super) fn leave_accessible_view(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.close_accessible(true, w, cx);
    }

    /// Whether a command does something with what is shown.
    pub(super) fn accessible_offers(&self, id: &str) -> bool {
        let Some(shown) = &self.accessible.shown else {
            return false;
        };
        let read = !shown.help;
        match id {
            NEXT | PREVIOUS => shown.pages.len() > 1,
            NEXT_CODE | PREVIOUS_CODE => !shown.page().code.is_empty(),
            LINK => shown.help && shown.topic.link().is_some(),
            NO_HINT => shown.verbosity().is_some_and(|key| self.verbose(key)),
            ACCEPT => read && shown.topic == Topic::Suggestion,
            MORE | LESS => read && shown.topic == Topic::Hover,
            GIVE_KEYS => !shown.commands[1].is_empty(),
            CHANGE_KEYS => !shown.commands[0].is_empty(),
            NEXT_COMMAND | PREVIOUS_COMMAND => shown.terminal.is_some(),
            _ => true,
        }
    }

    /// Go to the next piece of code, or to the one before.
    fn go_to_code(&mut self, next: bool, cx: &mut Context<Self>) {
        let Some(shown) = &self.accessible.shown else {
            return;
        };
        let (line, code) = (shown.line(cx), &shown.page().code);
        let found = match next {
            true => code.iter().find(|lines| *lines.start() > line),
            false => code.iter().rev().find(|lines| *lines.end() < line),
        };
        match found {
            Some(lines) => shown.go_to(*lines.start(), cx),
            None => {
                let way = if next { "below" } else { "above" };
                self.announce(format!("There is no code {way} this line."), cx);
            }
        }
    }

    fn turn_page(&mut self, next: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = &mut self.accessible.shown else {
            return;
        };
        let page = match next {
            true => shown.page + 1,
            false => shown.page.wrapping_sub(1),
        };
        if page >= shown.pages.len() {
            let edge = if next { "last" } else { "first" };
            return self.announce(format!("This is the {edge} one."), cx);
        }
        shown.page = page;
        let (title, topic) = (shown.title(), shown.topic);
        self.announce(title, cx);
        self.show_page(w, cx);
        // The comparison goes along, with its signals.
        if topic == Topic::Diff {
            let id = match next {
                true => diff::commands::NEXT,
                false => diff::commands::PREVIOUS,
            };
            self.comparison_command(id, None, w, cx);
        }
    }

    /// Close what is shown. With `again` the keyboard goes back to where it
    /// was, and otherwise it is somewhere else already.
    fn close_accessible(&mut self, again: bool, w: &mut Window, cx: &mut Context<Self>) {
        let suggested = self.accessible.reads_suggestion();
        let Some(shown) = self.accessible.shown.take() else {
            return;
        };
        self.remember_place(&shown, cx);
        cx.notify();
        if let Some(under) = shown.under.filter(|_| again) {
            under.editor.update(cx, |state, cx| state.focus(w, cx));
            self.accessible.shown = Some(under);
            return;
        }
        if again {
            match &shown.back {
                Some(focus) => w.focus(focus, cx),
                None => self.focus_editor(w, cx),
            }
            // The page goes on with the step that was read last.
            let steps = (shown.topic == Topic::Walkthrough).then(|| self.guide_steps());
            if let Some(step) = steps.and_then(|steps| steps.into_iter().nth(shown.page)) {
                self.select_guide_step(&step, w, cx);
            }
        }
        if suggested {
            match again {
                true => self.choose_inline(shown.page, w, cx),
                false => self.cancel_inline(false, cx),
            }
        }
    }

    fn accept_read_suggestion(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.accessible.reads_suggestion() {
            // The help can be above the suggestion.
            while self.accessible.shown.is_some() {
                self.close_accessible(true, w, cx);
            }
            self.accept_chosen(w, cx);
        }
    }

    /// Whether a list gives the keyboard back to this view.
    pub(super) fn in_accessible_view(&self, focus: &FocusHandle, cx: &App) -> bool {
        let shown = self.accessible.shown.as_ref();
        shown.is_some_and(|shown| shown.editor.focus_handle(cx) == *focus)
    }

    /// Called before each frame.
    pub(super) fn sync_accessible_view(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.sync_read_terminal(w, cx);
        self.sync_read_hover(w, cx);
        let left = self.accessible.shown.as_ref().is_some_and(|shown| {
            !shown.editor.focus_handle(cx).is_focused(w)
                && self.picker.is_none()
                && !self.menu_bar.active()
                && !view::popup_menu::is_open(w, cx)
        });
        if left {
            self.close_accessible(false, w, cx);
        }
        self.sync_hints(w, cx);
    }

    /// What key bindings can ask about the view.
    pub(super) fn accessible_context(&self, cx: &App) -> Vec<(&'static str, bool)> {
        let shown = self.accessible.shown.as_deref();
        let is = |test: &dyn Fn(&Shown) -> bool| shown.is_some_and(test);
        let last = |shown: &Shown| {
            let text = shown.editor.read(cx);
            shown.line(cx) == text.text().offset_to_point(text.text().len()).row
        };
        let in_code = |shown: &Shown| {
            let line = shown.line(cx);
            shown.page().code.iter().any(|lines| lines.contains(&line))
        };
        let [with_keys, without] = [0, 1].map(|ix| is(&|s| !s.commands[ix].is_empty()));
        vec![
            ("accessibilityModeEnabled", self.reader_optimized()),
            ("accessibleViewIsShown", is(&|s| !s.help)),
            ("accessibilityHelpIsShown", is(&|s| s.help)),
            (
                "accessibleViewSupportsNavigation",
                is(&|s| s.pages.len() > 1),
            ),
            (
                "accessibleViewVerbosityEnabled",
                is(&|s| s.verbosity().is_some_and(|key| self.verbose(key))),
            ),
            ("accessibleViewGoToSymbolSupported", shown.is_some()),
            ("accessibleViewOnLastLine", is(&last)),
            (
                "accessibleViewContainsCodeBlocks",
                is(&|s| !s.page().code.is_empty()),
            ),
            ("accessibleViewInCodeBlock", is(&in_code)),
            ("accessibleViewHasAssignedKeybindings", with_keys),
            ("accessibleViewHasUnassignedKeybindings", without),
        ]
    }

    /// The name that VS Code has for what is shown.
    pub(super) fn accessible_provider(&self) -> Option<&str> {
        let shown = self.accessible.shown.as_ref()?;
        Some(match (shown.topic, shown.help) {
            (Topic::Own, _) => shown.own.as_deref()?,
            (Topic::TerminalFind, _) => "terminalFindHelp",
            (Topic::PageFind, _) => "webviewFindHelp",
            (Topic::ProblemFilter, _) => "problemsFilterHelp",
            (Topic::OutputFilter, _) => "outputFindHelp",
            (Topic::Terminal, false) => "terminal",
            (Topic::Terminal, true) => "terminal-help",
            (Topic::Console, false) => "repl",
            (Topic::Console, true) => "replHelp",
            (Topic::Diff, _) => "diffEditor",
            (Topic::Merge, _) => "mergeEditor",
            (Topic::Notebook, _) => "notebook",
            (Topic::Repl, _) => "replEditor",
            (Topic::Debug, _) => "runAndDebug",
            (Topic::Comments, _) => "comments",
            (Topic::Changes, _) => "scm",
            (Topic::Files, _) => "multiDiffEditorFileList",
            (Topic::Search, _) => "searchHelp",
            (Topic::Find, _) => "editorFindHelp",
            (Topic::Shortcuts, _) => "keybindingsEditor",
            (Topic::Hover, _) => "hover",
            (Topic::Suggestion, _) => "inlineCompletions",
            (Topic::Notification, _) => "notification",
            (Topic::Walkthrough, _) => "walkthrough",
            (Topic::Notes, _) => "releaseNotes",
            (Topic::Editor | Topic::View, _) => "editor",
        })
    }
}
