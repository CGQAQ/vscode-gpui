//! The keys of terminals. They mean something else in the rest of the window,
//! and most of them only work while a terminal has a selection or a history.
use super::*;
use crate::terminal::Shell;
use gpui::{App, KeybindingKeystroke, Keystroke, OperatingSystem};

const SEND: &str = "workbench.action.terminal.sendSequence";

#[derive(Clone, Copy, Debug, PartialEq)]
enum When {
    /// A terminal has the keyboard.
    Focus,
    /// There is history to scroll through.
    Buffer,
    Selected,
    /// Escape first hides the search field.
    Unsearched,
    /// In the panel, not in an editor.
    Panel,
    /// Alt and an arrow go to the next terminal of a split one.
    Whole,
    /// PowerShell pastes several lines as one command.
    PowerShell,
    /// It has names of its own for keys that the usual sequences lack.
    Named,
    /// The window serves a screen reader.
    Reader,
    /// There can be suggestions, but there is no list.
    Suggests,
    /// The list of suggestions is open.
    Listed,
    /// One of them is selected.
    Chosen,
    /// Someone went down in the list, so Up goes back.
    Back,
    /// Up goes to the last command.
    History,
    /// Enter inserts the selected suggestion.
    Insert,
    /// Enter can also run it.
    Run,
}

pub(super) struct Key {
    pub id: &'static str,
    key: &'static str,
    /// What the shell gets, for `sendSequence`.
    text: &'static str,
    when: When,
}

const fn run(id: &'static str, key: &'static str, when: When) -> Key {
    let text = "";
    Key {
        id,
        key,
        text,
        when,
    }
}

const fn send(text: &'static str, key: &'static str, when: When) -> Key {
    Key {
        id: SEND,
        key,
        text,
        when,
    }
}

macro_rules! terminal {
    ($name:literal) => {
        concat!("workbench.action.terminal.", $name)
    };
}

/// For the list of suggestions, before all others.
static LIST: &[Key] = &[
    run(terminal!("triggerSuggest"), "ctrl-space", When::Suggests),
    run(
        terminal!("suggestToggleDetails"),
        "ctrl-space",
        When::Chosen,
    ),
    run(
        terminal!("suggestToggleDetails"),
        "secondary-i",
        When::Chosen,
    ),
    run(
        terminal!("suggestToggleDetailsFocus"),
        "ctrl-alt-space",
        When::Listed,
    ),
    run(terminal!("selectPrevSuggestion"), "up", When::Back),
    run(
        terminal!("hideSuggestWidgetAndNavigateHistory"),
        "up",
        When::History,
    ),
    run(terminal!("selectNextSuggestion"), "down", When::Listed),
    run(
        terminal!("selectPrevPageSuggestion"),
        "pageup",
        When::Listed,
    ),
    run(
        terminal!("selectNextPageSuggestion"),
        "pagedown",
        When::Listed,
    ),
    run(terminal!("acceptSelectedSuggestion"), "tab", When::Chosen),
    run(
        terminal!("acceptSelectedSuggestionEnter"),
        "enter",
        When::Run,
    ),
    run(terminal!("acceptSelectedSuggestion"), "enter", When::Insert),
    run(terminal!("hideSuggestWidget"), "escape", When::Listed),
    run(super::suggest::EXPLAIN, "secondary-/", When::Listed),
];

const ALL: &[Key] = &[
    run(terminal!("clearSelection"), "escape", When::Unsearched),
    run(terminal!("runRecentCommand"), "secondary-r", When::Reader),
    send("\x12", "ctrl-alt-r", When::Reader),
    run(terminal!("runRecentCommand"), "ctrl-alt-r", When::Focus),
    run(
        terminal!("openDetectedLink"),
        "secondary-shift-o",
        When::Focus,
    ),
    // The scripts of the shell integration know these as F12 and a letter.
    send("\x1b[24~a", "ctrl-space", When::Named),
    send("\x1b[24~b", "alt-space", When::Named),
    send("\x1b[24~c", "shift-enter", When::Named),
    send("\0", "ctrl-shift-2", When::Focus),
    send("\x1e", "ctrl-shift-6", When::Focus),
    send("\x07", "ctrl-alt-g", When::Focus),
];

const MAC: &[Key] = &[
    run(terminal!("focusAccessibleBuffer"), "cmd-up", When::Reader),
    run(terminal!("focusAccessibleBuffer"), "alt-f2", When::Reader),
    run(terminal!("goToRecentDirectory"), "cmd-g", When::Focus),
    run(terminal!("copySelection"), "cmd-c", When::Selected),
    run(terminal!("paste"), "cmd-v", When::Focus),
    run(terminal!("selectAll"), "cmd-a", When::Focus),
    run(terminal!("clear"), "cmd-k", When::Focus),
    run(terminal!("searchWorkspace"), "cmd-shift-f", When::Selected),
    run(terminal!("scrollUp"), "cmd-alt-pageup", When::Buffer),
    run(terminal!("scrollDown"), "cmd-alt-pagedown", When::Buffer),
    run(terminal!("scrollUpPage"), "pageup", When::Buffer),
    run(terminal!("scrollDownPage"), "pagedown", When::Buffer),
    run(terminal!("scrollToTop"), "cmd-home", When::Buffer),
    run(terminal!("scrollToBottom"), "cmd-end", When::Buffer),
    run(terminal!("scrollToPreviousCommand"), "cmd-up", When::Focus),
    run(terminal!("scrollToNextCommand"), "cmd-down", When::Focus),
    run(
        terminal!("selectToPreviousCommand"),
        "cmd-shift-up",
        When::Focus,
    ),
    run(
        terminal!("selectToNextCommand"),
        "cmd-shift-down",
        When::Focus,
    ),
    run(terminal!("focusTabs"), "cmd-shift-\\", When::Focus),
    run(terminal!("focusNext"), "cmd-shift-]", When::Panel),
    run(terminal!("focusPrevious"), "cmd-shift-[", When::Panel),
    run(terminal!("resizePaneLeft"), "cmd-ctrl-left", When::Focus),
    run(terminal!("resizePaneRight"), "cmd-ctrl-right", When::Focus),
    run(terminal!("resizePaneUp"), "cmd-ctrl-up", When::Focus),
    run(terminal!("resizePaneDown"), "cmd-ctrl-down", When::Focus),
    run(terminal!("deleteWordLeft"), "alt-backspace", When::Focus),
    run(terminal!("deleteWordRight"), "alt-delete", When::Focus),
    run(terminal!("deleteToLineStart"), "cmd-backspace", When::Focus),
    run(terminal!("moveToLineStart"), "cmd-left", When::Focus),
    run(terminal!("moveToLineEnd"), "cmd-right", When::Focus),
    send("\x1b[1;5A", "alt-up", When::Focus),
    send("\x1b[1;5B", "alt-down", When::Focus),
    send("\x1bf", "alt-right", When::Focus),
    send("\x1bb", "alt-left", When::Focus),
    send("\x1b[24~d", "cmd-shift-right", When::Named),
    send("\x1b[1;2H", "cmd-shift-left", When::Named),
];

/// Windows and Linux.
const OTHERS: &[Key] = &[
    run(terminal!("focusAccessibleBuffer"), "ctrl-up", When::Reader),
    run(terminal!("copySelection"), "ctrl-shift-c", When::Selected),
    run(terminal!("paste"), "ctrl-shift-v", When::Focus),
    run(terminal!("searchWorkspace"), "ctrl-shift-f", When::Selected),
    run(terminal!("scrollUpPage"), "shift-pageup", When::Buffer),
    run(terminal!("scrollDownPage"), "shift-pagedown", When::Buffer),
    run(terminal!("scrollToPreviousCommand"), "ctrl-up", When::Focus),
    run(terminal!("scrollToNextCommand"), "ctrl-down", When::Focus),
    run(
        terminal!("selectToPreviousCommand"),
        "ctrl-shift-up",
        When::Focus,
    ),
    run(
        terminal!("selectToNextCommand"),
        "ctrl-shift-down",
        When::Focus,
    ),
    run(terminal!("focusTabs"), "ctrl-shift-\\", When::Focus),
    run(terminal!("focusNext"), "ctrl-pagedown", When::Panel),
    run(terminal!("focusPrevious"), "ctrl-pageup", When::Panel),
    run(terminal!("goToRecentDirectory"), "ctrl-g", When::Focus),
    run(terminal!("deleteWordLeft"), "ctrl-backspace", When::Focus),
    run(terminal!("deleteWordRight"), "ctrl-delete", When::Focus),
    send("\x1b[1;5A", "alt-up", When::Whole),
    send("\x1b[1;5B", "alt-down", When::Whole),
    send("\x1b[1;5C", "alt-right", When::Whole),
    send("\x1b[1;5D", "alt-left", When::Whole),
];

const WINDOWS: &[Key] = &[
    run(terminal!("focusAccessibleBuffer"), "alt-f2", When::Reader),
    run(terminal!("pastePwsh"), "ctrl-v", When::PowerShell),
    run(terminal!("paste"), "ctrl-v", When::Focus),
    run(terminal!("copyAndClearSelection"), "ctrl-c", When::Selected),
    run(terminal!("scrollUp"), "ctrl-alt-pageup", When::Buffer),
    run(terminal!("scrollDown"), "ctrl-alt-pagedown", When::Buffer),
    run(terminal!("scrollToTop"), "ctrl-home", When::Buffer),
    run(terminal!("scrollToBottom"), "ctrl-end", When::Buffer),
];

const LINUX: &[Key] = &[
    run(terminal!("pasteSelection"), "shift-insert", When::Focus),
    run(
        terminal!("focusAccessibleBuffer"),
        "alt-shift-f2",
        When::Reader,
    ),
    // Selecting to a command has the same keys and comes first.
    run(terminal!("scrollUp"), "ctrl-shift-up", When::Buffer),
    run(terminal!("scrollDown"), "ctrl-shift-down", When::Buffer),
    run(terminal!("scrollToTop"), "shift-home", When::Buffer),
    run(terminal!("scrollToBottom"), "shift-end", When::Buffer),
    run(terminal!("resizePaneLeft"), "ctrl-shift-left", When::Focus),
    run(
        terminal!("resizePaneRight"),
        "ctrl-shift-right",
        When::Focus,
    ),
];

fn table(os: OperatingSystem) -> impl Iterator<Item = &'static Key> {
    let (own, others): (_, &[Key]) = match os {
        OperatingSystem::Mac => (MAC, &[]),
        OperatingSystem::Windows => (WINDOWS, OTHERS),
        _ => (LINUX, OTHERS),
    };
    LIST.iter().chain(others).chain(own).chain(ALL)
}

pub(in crate::workbench) fn keys(
    os: OperatingSystem,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    table(os).map(|key| (key.id, key.key))
}

/// What the terminal with the keyboard is like.
#[derive(Clone, Copy, Debug, Default)]
struct Now {
    selected: bool,
    full_screen: bool,
    finds: bool,
    editor: bool,
    split: bool,
    shell: Shell,
    reader: bool,
    named: bool,
    list: crate::terminal::suggest::Now,
}

impl When {
    fn holds(self, now: Now) -> bool {
        match self {
            Self::Focus => true,
            Self::Buffer => !now.full_screen,
            Self::Selected => now.selected,
            Self::Unsearched => now.selected && !now.finds,
            Self::Panel => !now.editor,
            Self::Whole => !now.split,
            Self::PowerShell => now.shell == Shell::Pwsh && !now.reader,
            Self::Named => now.shell == Shell::Pwsh && !now.reader && now.named,
            Self::Reader => now.reader,
            Self::Suggests => now.list.available && !now.list.visible,
            Self::Listed => now.list.visible,
            Self::Chosen => now.list.row.is_some(),
            Self::Back => now.list.visible && !now.list.history,
            Self::History => now.list.visible && now.list.history,
            Self::Insert => now.list.enter,
            Self::Run => now.list.runs,
        }
    }
}

impl Workbench {
    /// The key to show in the command palette, if it was opened from a
    /// terminal.
    pub(in crate::workbench) fn terminal_palette_key(
        &self,
        id: &str,
        cx: &App,
    ) -> Option<&'static str> {
        if self.contributions.palette_focus != 2 || id == SEND {
            return None;
        }
        let mut keys = keys(cx.platform_info().os);
        keys.find(|(command, _)| *command == id).map(|(_, key)| key)
    }

    /// The keys that VS Code has for terminals. All others go to the shell.
    pub(in crate::workbench) fn terminal_shortcut(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(found) = self.shortcut_here(key, w, cx) else {
            return false;
        };
        let arg = match found.text {
            "" => Value::Null,
            text => json!({ "text": text }),
        };
        self.run_terminal_command(found.id, &arg, w, cx);
        true
    }

    /// What a key does with the list of suggestions, by the last part of the
    /// name of its command.
    pub(super) fn suggestion_key(
        &self,
        key: &Keystroke,
        w: &Window,
        cx: &App,
    ) -> Option<&'static str> {
        let found = self.shortcut_here(key, w, cx)?;
        let own = LIST.iter().any(|entry| std::ptr::eq(entry, found));
        own.then(|| found.id.rsplit('.').next()).flatten()
    }

    pub(super) fn shortcut_here(
        &self,
        key: &Keystroke,
        w: &Window,
        cx: &App,
    ) -> Option<&'static Key> {
        // Alt Gr on Windows types letters with Ctrl and Alt.
        let types = |text: &String| !text.chars().all(char::is_control);
        let plain =
            key.key_char.as_ref().is_some_and(types) && (!key.modifiers.modified() || alt_gr(key));
        if self.picker.is_some() || plain || w.has_pending_keystrokes() {
            return None;
        }
        let term = self.focused_terminal(w, cx)?;
        if !term.focus_handle(cx).is_focused(w) {
            return None;
        }
        let editor = self.is_terminal_editor(term);
        let state = term.read(cx);
        let now = Now {
            selected: state.has_selection(),
            full_screen: state.full_screen(),
            finds: state.finds(),
            shell: state.shell(),
            reader: self.reader_optimized(),
            named: state.names_keys(),
            list: state.suggest_state(),
            split: !editor && self.terminals.layout.visible().len() > 1,
            editor,
        };
        let os = cx.platform_info().os;
        let written = shifted::written(key, cx);
        let pressed = |keys: &str| {
            let target = Keystroke::parse_with_os(keys, os);
            target.is_ok_and(|target| {
                let target = KeybindingKeystroke::from_keystroke(target);
                key.should_match(&target)
                    || written
                        .as_ref()
                        .is_some_and(|key| key.should_match(&target))
            })
        };
        table(os).find(|entry| {
            entry.when.holds(now) && pressed(entry.key) && !self.takes_key(entry.id, key, w, cx)
        })
    }
}

pub(super) fn alt_gr(key: &Keystroke) -> bool {
    cfg!(windows) && key.modifiers.control && key.modifiers.alt && key.key_char.is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SYSTEMS: [OperatingSystem; 3] = [
        OperatingSystem::Mac,
        OperatingSystem::Windows,
        OperatingSystem::Linux,
    ];

    fn first(os: OperatingSystem, key: &str, now: Now) -> Option<&'static Key> {
        table(os).find(|entry| entry.key == key && entry.when.holds(now))
    }

    #[test]
    fn every_key_is_valid_and_runs_a_command() {
        for os in SYSTEMS {
            for (id, key) in keys(os) {
                assert!(Keystroke::parse_with_os(key, os).is_ok(), "{key}");
                assert!(COMMANDS.iter().any(|entry| entry.0 == id), "{id}");
            }
        }
    }

    #[test]
    fn a_key_depends_on_what_the_terminal_shows() {
        let id = |os, key, now| first(os, key, now).map(|key| key.id.rsplit('.').next().unwrap());
        let windows = OperatingSystem::Windows;
        let selected = Now {
            selected: true,
            ..Default::default()
        };
        let plain = Now::default();
        assert_eq!(id(windows, "ctrl-c", plain), None);
        assert_eq!(
            id(windows, "ctrl-c", selected),
            Some("copyAndClearSelection")
        );
        assert_eq!(id(OperatingSystem::Linux, "ctrl-c", selected), None);
        assert_eq!(id(windows, "escape", selected), Some("clearSelection"));
        let finds = Now {
            finds: true,
            ..selected
        };
        assert_eq!(id(windows, "escape", finds), None);
        assert_eq!(id(windows, "shift-pageup", plain), Some("scrollUpPage"));
        let full_screen = Now {
            full_screen: true,
            ..plain
        };
        assert_eq!(id(windows, "shift-pageup", full_screen), None);
        assert_eq!(id(windows, "ctrl-v", plain), Some("paste"));
        let shell = Now {
            shell: Shell::Pwsh,
            ..plain
        };
        assert_eq!(id(windows, "ctrl-v", shell), Some("pastePwsh"));
        assert_eq!(id(windows, "shift-enter", shell), None);
        let named = Now {
            named: true,
            ..shell
        };
        assert_eq!(
            first(windows, "shift-enter", named).unwrap().text,
            "\x1b[24~c"
        );
        let reader = Now {
            reader: true,
            ..named
        };
        assert_eq!(id(windows, "ctrl-v", reader), Some("paste"));
        assert_eq!(id(windows, "shift-enter", reader), None);
        assert_eq!(first(windows, "alt-left", plain).unwrap().text, "\x1b[1;5D");
        let split = Now {
            split: true,
            ..plain
        };
        assert_eq!(id(windows, "alt-left", split), None);
        let editor = Now {
            editor: true,
            ..plain
        };
        assert_eq!(id(windows, "ctrl-pagedown", plain), Some("focusNext"));
        assert_eq!(id(windows, "ctrl-pagedown", editor), None);
        let linux = id(OperatingSystem::Linux, "ctrl-shift-up", plain);
        assert_eq!(linux, Some("selectToPreviousCommand"));
    }
}
