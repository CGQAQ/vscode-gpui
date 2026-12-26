//! The keys that commands have without a file of the user, and where each one
//! works. The last one that applies wins.
use crate::workbench::{self, windows};
use gpui::OperatingSystem::{self, Linux, Mac};

pub(crate) struct Key {
    pub keys: String,
    pub id: &'static str,
    /// The element that must have the keyboard, in the words of GPUI.
    pub place: Option<String>,
}

/// The names of all commands with their keys.
type Commands<'a> = &'a [(&'static str, &'a str)];

struct List {
    os: OperatingSystem,
    keys: Vec<Key>,
}

impl List {
    fn new(os: OperatingSystem) -> Self {
        Self { os, keys: vec![] }
    }

    fn add(&mut self, keys: &str, id: &'static str, place: Option<&str>) {
        let held = if self.os == Mac { "cmd-" } else { "ctrl-" };
        self.keys.push(Key {
            keys: keys.replace("secondary-", held).replace("cmd-", held),
            id,
            place: place.map(str::to_owned),
        });
    }
}

const EDITOR: &str = "CodeTextEditor > Input";
const CELL: &str = "Notebook > Input";

/// Where the key of a command in the list of all commands works.
fn place(id: &str) -> Option<&'static str> {
    Some(match id {
        // Ctrl+R belongs to shell history when a terminal has focus.
        "recent" => "!Terminal",
        // The same key takes a picture for a report.
        "saveAs" => "!IssueReporter",
        // F11 steps into a call while debugging.
        workbench::frame::FULL_SCREEN => "!Debugging",
        // F6 pauses a program that runs.
        "workbench.action.focusNextPart" => "!Running",
        "debug.pause" => "Running",
        "debug.stepIn" | "debug.stepIntoTarget" | "debug.restart" => "Debugging",
        // They open the Accessible Diff Viewer in a comparison.
        "navigate.next" | "navigate.prev" => "!DiffEditor",
        // These keys go through test messages while one is open.
        "editor.action.marker.next" | "editor.action.marker.prev" => "!TestPeek",
        "testing.toggleTestingPeekHistory" => "TestPeek",
        // In a text this key reverts the selected lines.
        "workbench.action.keybindingsReference" => "!(CodeTextEditor > Input) && !Comparison",
        // The key is only taken while a comment is visible.
        "workbench.action.collapseVisibleComments" => "CommentWidget > CodeTextEditor > Input",
        workbench::walkthroughs::BACK => "WelcomePage",
        "search.action.openInEditor" => "SearchSidebar > Input",
        "rerunSearchEditorSearch" => "SearchEditor",
        "editor.action.defineKeybinding" => "KeyFile > Input",
        "editor.action.addSelectionToNextFindMatch"
        | "editor.action.selectHighlights"
        | "editor.action.insertCursorAtEndOfEachLineSelected"
        | "editor.action.moveSelectionToNextFindMatch"
        | "editor.action.changeAll" => "CodeTextEditor",
        _ if workbench::tests_here::handles(id) => EDITOR,
        _ if id.starts_with("workbench.action.issueReporter.") => "IssueReporter",
        // A comparison has its own commands with these keys.
        _ if id.starts_with("workbench.action.editor.") && id.ends_with("Change") => {
            "!Comparison && !MultiDiff"
        }
        _ if id.starts_with("testing.goTo") => "TestPeek",
        _ if id.starts_with("testing.coverage.goTo") => "CodeTextEditor",
        _ => {
            return workbench::diff_key_context(id)
                .or(workbench::halves::key_context(id))
                .or(workbench::multi_diff_key_context(id))
                .or_else(|| other_place(id));
        }
    })
}

fn other_place(id: &str) -> Option<&'static str> {
    Some(if workbench::playground::scrolls(id) {
        workbench::playground::CONTEXT
    } else if id.starts_with("workbench.action.browser.") {
        "IntegratedBrowser"
    } else if workbench::is_repl_command(id) {
        "Repls && !Terminal"
    } else if workbench::line_commands::is_command(id)
        || workbench::editor_commands::handles(id)
        || workbench::debug::in_editor(id)
        || id == workbench::linked_editing::START
        || id == workbench::detection::DETECT
        || workbench::code_actions::handles(id)
        || workbench::quick_diff::handles(id)
        || id == workbench::menu_key::SHOW
    {
        // Match at the same depth as the editor's Enter binding.
        EDITOR
    } else if let Some(context) = workbench::git_key_context(id) {
        context
    } else if workbench::in_message(id) {
        "ScmInput > Input"
    } else if id.starts_with("workbench.action.moveActiveEditorGroup") {
        // The same keys move a view that has the keyboard.
        "!FocusedView"
    } else if id.starts_with("views.moveView") {
        "FocusedView"
    } else {
        return None;
    })
}

/// Other keys of commands that have one in the list of all commands.
pub(crate) fn second(os: OperatingSystem) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mac = [
        ("next", "cmd-shift-]"),
        ("previous", "cmd-shift-["),
        (workbench::LAST_IN_GROUP, "cmd-9"),
    ];
    let mac = mac.into_iter().filter(move |_| os == Mac);
    let others = (os != Mac).then_some((workbench::LAST_IN_GROUP, "ctrl-9"));
    let close = (os == OperatingSystem::Windows).then_some(("close", "ctrl-f4"));
    let window = (
        "workbench.action.terminal.newInNewWindow",
        "ctrl-alt-shift-`",
    );
    [("back", "back"), ("forward", "forward"), window]
        .into_iter()
        .chain(mac)
        .chain(others)
        .chain(close)
}

/// The keys of the text editor and of the list of all commands. Those of
/// notebooks and pages come next.
pub(crate) fn early(os: OperatingSystem, commands: Commands) -> Vec<Key> {
    let mut list = List::new(os);
    for &(id, keys) in commands {
        if keys.is_empty() || workbench::merge_key_context(id).is_some() {
            continue;
        }
        list.add(keys, id, place(id));
        if workbench::in_every_text(id) {
            list.add(keys, id, Some(CELL));
        }
    }
    for (id, key) in workbench::trigger_keys(os) {
        list.add(key, id, Some(EDITOR));
        list.add(key, id, Some(CELL));
    }
    for (id, key) in workbench::editor_commands::keys(os) {
        list.add(key, id, Some(EDITOR));
    }
    for (id, key) in workbench::editor_text_keys(os) {
        list.add(key, id, Some(EDITOR));
    }
    for (id, key) in second(os) {
        list.add(key, id, None);
    }
    list.keys
}

/// The keys that win over those of the text editor.
pub(crate) fn late(os: OperatingSystem, commands: Commands) -> Vec<Key> {
    let mut list = List::new(os);
    for &(id, keys) in commands {
        if let Some(context) = workbench::merge_key_context(id) {
            list.add(keys, id, Some(context));
        }
    }
    // Breadcrumbs come before Replace with Next Value, as in VS Code.
    list.add("secondary-shift-.", workbench::PICK_CRUMBS, Some(EDITOR));
    if os == Mac {
        // The remote menu comes before overtype mode, as in VS Code.
        list.add("cmd-alt-o", workbench::SHOW_REMOTE_MENU, Some(EDITOR));
    }
    for (id, key) in workbench::selecting::COLUMN_KEYS {
        list.add(key, id, Some("ColumnSelection > Input"));
    }
    for (id, key) in windows::keys(os) {
        list.add(key, id, None);
    }
    list.add("f2", "explorer.rename", Some("ExplorerName > Input"));
    for (id, key) in workbench::local_file_keys(os == Mac) {
        list.add(key, id, Some("PathDialog > Input"));
    }
    for (id, key) in workbench::explorer::keys(os) {
        list.add(key, id, Some("Explorer"));
    }
    for (id, key) in workbench::ports::keys(os) {
        list.add(key, id, Some("PortsView"));
    }
    for (id, key, context) in workbench::debug::keys(os).chain(workbench::search_keys(os)) {
        list.add(key, id, Some(context));
    }
    let id = "editor.action.cancelSelectionAnchor";
    list.add("escape", id, Some("SelectionAnchor > Input"));
    let (stop, place) = (workbench::line_hints::STOP, workbench::line_hints::CONTEXT);
    list.add("escape", stop, Some(place));
    for (id, key) in workbench::modal::KEYS.into_iter().skip(1) {
        list.add(key, id, Some("ModalNavigation"));
    }
    let menu = workbench::menu_key::SHOW;
    let in_window = Some("EditorWindow > Input");
    for context in [Some(EDITOR), Some(CELL), in_window] {
        list.add(workbench::menu_key::KEY, menu, context);
    }
    list.add("shift-f10", menu, in_window);
    for (id, key, context) in workbench::details_find_keys(os) {
        list.add(key, id, Some(context));
    }
    // Escape closes the find widget first.
    for context in workbench::finder::CONTEXTS {
        for (id, key) in workbench::finder::keys(os) {
            list.add(key, id, Some(context));
        }
    }
    for (id, key, context) in workbench::webviews::keys(os) {
        list.add(key, id, Some(context));
    }
    // These win over the keys that work everywhere.
    for (id, key, context) in workbench::browser_keys(os, commands) {
        list.add(&key, id, Some(context));
    }
    if let Some((id, key)) = workbench::browser_open_key(os) {
        list.add(key, id, None);
    }
    for (id, key) in workbench::accessible_view::keys(os) {
        list.add(key, id, Some(workbench::accessible_view::CONTEXT));
    }
    let (id, key, context) = workbench::reading::CURSOR_KEYS;
    list.add(key, id, Some(context));
    if os == Linux {
        // The desktop can have the other keys.
        list.add("alt-f1", workbench::accessible_view::HELP, None);
        list.add("alt-f2", workbench::accessible_view::VIEW, None);
    }
    for (id, key) in workbench::quick_diff::KEYS {
        list.add(key, id, Some("QuickDiff > Input"));
    }
    for (id, key) in workbench::debug::exception_box::KEYS {
        list.add(key, id, Some("Exception > Input"));
        list.add(key, id, Some("ExceptionBox"));
    }
    for (id, key) in workbench::debug::edit::KEYS {
        use workbench::debug::edit::{ACCEPT, AROUND, CONTEXT};
        list.add(key, id, Some(&format!("{CONTEXT} > Input")));
        if id != ACCEPT {
            list.add(key, id, Some(CONTEXT));
            list.add(key, id, Some(&format!("{AROUND} > Input")));
        }
    }
    list.add("cmd-shift-=", workbench::frame::ZOOM_IN, None);
    if os != Linux {
        list.add("cmd-shift--", workbench::frame::ZOOM_OUT, None);
    }
    terminal(&mut list);
    list.add("f1", "commands", None);
    if os != Mac {
        list.add("ctrl-e", "quick", None);
    }
    list.keys
}

fn terminal(list: &mut List) {
    let mac = list.os == Mac;
    let (terminal, tabs) = (Some("Terminal"), Some("TerminalTabs"));
    let (split, split_tab) = (
        "workbench.action.terminal.split",
        "workbench.action.terminal.splitActiveTab",
    );
    let kill = "workbench.action.terminal.killActiveTab";
    let hover = "workbench.action.terminal.focusHover";
    for place in [terminal, tabs] {
        list.add("secondary-k secondary-i", hover, place);
    }
    list.add("ctrl-shift-5", split, terminal);
    list.add("ctrl-shift-5", split_tab, tabs);
    list.add("delete", kill, tabs);
    if mac {
        list.add("cmd-backspace", kill, tabs);
    } else {
        // Enter does it on macOS.
        list.add("f2", "workbench.action.terminal.renameActiveTab", tabs);
    }
    let id = "workbench.action.terminal.sizeToContentWidth";
    list.add("alt-z", id, terminal);
    if mac {
        list.add("cmd-\\", split, terminal);
        list.add("cmd-\\", split_tab, tabs);
    }
    let (previous, next) = (
        "workbench.action.terminal.focusPreviousPane",
        "workbench.action.terminal.focusNextPane",
    );
    let held = if mac { "cmd-alt-" } else { "alt-" };
    for (arrow, id) in [
        ("left", previous),
        ("up", previous),
        ("right", next),
        ("down", next),
    ] {
        list.add(
            &format!("{held}{arrow}"),
            id,
            Some("SplitTerminal > Terminal"),
        );
    }
}

/// All default keys that GPUI looks up.
#[cfg(test)]
pub(crate) fn all(os: OperatingSystem, commands: Commands) -> impl Iterator<Item = Key> {
    let early = early(os, commands).into_iter();
    early.chain(late(os, commands))
}
