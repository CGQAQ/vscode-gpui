//! The keys of all text fields. The component library brings most of them, and
//! the app adds those that VS Code has besides.
use super::*;
use gpui::{App, KeyBinding, KeyBindingContextPredicate, OperatingSystem};

type Row = (&'static str, &'static str);

const FIELD: &str = "Input";

const REDO: &str = "redo";
const COPY: &str = "editor.action.clipboardCopyAction";
const CUT: &str = "editor.action.clipboardCutAction";
const PASTE: &str = "editor.action.clipboardPasteAction";

/// The ones of the app. They run what the library does for the same command.
fn added(os: OperatingSystem) -> Vec<Row> {
    let own: &[Row] = match os {
        OperatingSystem::Mac => &[
            ("cursorDown", "ctrl-n"),
            ("cursorUp", "ctrl-p"),
            ("deleteRight", "ctrl-d"),
            ("deleteRight", "ctrl-delete"),
        ],
        OperatingSystem::Windows => &[
            (REDO, "ctrl-shift-z"),
            (COPY, "ctrl-insert"),
            (PASTE, "shift-insert"),
            (CUT, "shift-delete"),
            ("cursorUpSelect", "ctrl-shift-up"),
            ("cursorDownSelect", "ctrl-shift-down"),
        ],
        _ => &[(REDO, "ctrl-shift-z"), (PASTE, "shift-insert")],
    };
    let mut rows = vec![("cancelSelection", "shift-escape")];
    rows.extend(own);
    rows
}

/// The ones of the library, by the names of VS Code. Those that the list of
/// all shortcuts has anyway are missing.
fn library(os: OperatingSystem) -> Vec<Row> {
    let own: &[Row] = match os {
        OperatingSystem::Mac => &[
            ("deleteLeft", "ctrl-h"),
            ("deleteLeft", "ctrl-backspace"),
            ("deleteAllLeft", "cmd-backspace"),
            ("deleteAllRight", "cmd-delete"),
            ("deleteAllRight", "ctrl-k"),
            ("cursorLeft", "ctrl-b"),
            ("cursorRight", "ctrl-f"),
            ("cursorHome", "cmd-left"),
            ("cursorEnd", "cmd-right"),
            ("cursorHomeSelect", "cmd-shift-left"),
            ("cursorEndSelect", "cmd-shift-right"),
        ],
        OperatingSystem::Windows => &[],
        _ => &[(REDO, "ctrl-y")],
    };
    let mut rows = vec![
        ("deleteLeft", "backspace"),
        ("deleteLeft", "shift-backspace"),
        ("deleteRight", "delete"),
        ("cancelSelection", "escape"),
        ("removeSecondaryCursors", "escape"),
        ("removeSecondaryCursors", "shift-escape"),
    ];
    rows.extend(own);
    rows
}

/// Keys of the library that only make sense in the text editor.
pub(super) fn in_text(os: OperatingSystem) -> [Row; 5] {
    let (indent, outdent, above, below) = match os {
        OperatingSystem::Mac => ("cmd-]", "cmd-[", "cmd-alt-up", "cmd-alt-down"),
        OperatingSystem::Windows => ("ctrl-]", "ctrl-[", "ctrl-alt-up", "ctrl-alt-down"),
        _ => ("ctrl-]", "ctrl-[", "alt-shift-up", "alt-shift-down"),
    };
    [
        ("outdent", "shift-tab"),
        ("editor.action.indentLines", indent),
        ("editor.action.outdentLines", outdent),
        ("editor.action.insertCursorAbove", above),
        ("editor.action.insertCursorBelow", below),
    ]
}

/// What Keyboard Shortcuts lists for all fields.
pub(super) fn listed(os: OperatingSystem) -> impl Iterator<Item = Row> {
    added(os).into_iter().chain(library(os))
}

/// Keys of the text editor only, for commands that fields don't have.
pub(crate) fn of_editor(os: OperatingSystem) -> Vec<Row> {
    let mut rows = vec![
        ("cursorPageUpSelect", "shift-pageup"),
        ("cursorPageDownSelect", "shift-pagedown"),
    ];
    let own: &[Row] = match os {
        OperatingSystem::Mac => &[
            ("cursorLineStart", "ctrl-a"),
            ("cursorLineEnd", "ctrl-e"),
            ("cursorLineStartSelect", "ctrl-shift-a"),
            ("cursorLineEndSelect", "ctrl-shift-e"),
            ("expandSelection", "ctrl-shift-right"),
            ("shrinkSelection", "ctrl-shift-left"),
        ],
        OperatingSystem::Windows => &[],
        _ => &[
            ("editor.action.insertCursorAbove", "ctrl-shift-up"),
            ("editor.action.insertCursorBelow", "ctrl-shift-down"),
        ],
    };
    rows.extend(own);
    rows
}

/// Before all others, so that the parts of the window can have other
/// commands with these keys.
pub fn bind(cx: &mut App) {
    let os = cx.platform_info().os;
    for (id, key) in added(os) {
        let Some(action) = menus::user::input_action(id) else {
            continue;
        };
        let place = KeyBindingContextPredicate::parse(FIELD).unwrap();
        let usual = usual(id, &*action, &place, cx);
        let binding = KeyBinding::load(key, action, Some(place.into()), false, None, cx);
        cx.bind_keys([binding.unwrap()].into_iter().chain(usual));
    }
}

/// The key of the library for something in menus. They show the last one that
/// was bound, and Code OSS has this one there.
fn usual(
    id: &str,
    action: &dyn gpui::Action,
    place: &KeyBindingContextPredicate,
    cx: &App,
) -> Option<KeyBinding> {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    let mut known = keymap.bindings_for_action(action).rev();
    let is_mine = |key: &&KeyBinding| key.predicate().is_some_and(|other| *other == *place);
    let shown = [REDO, COPY, CUT, PASTE].contains(&id);
    shown.then(|| known.find(is_mine).cloned()).flatten()
}

/// Keys that the library doesn't have any more.
#[cfg(feature = "smoke")]
pub(super) fn lost(cx: &App) -> Vec<Row> {
    let os = cx.platform_info().os;
    let field = [gpui::KeyContext::parse(FIELD).unwrap()];
    let keymap = cx.key_bindings();
    let mut rows = library(os);
    rows.extend(in_text(os));
    rows.retain(|(_, key)| {
        let key = gpui::Keystroke::parse_with_os(key, os).unwrap();
        keymap
            .borrow()
            .bindings_for_input(&[key], &field)
            .0
            .is_empty()
    });
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use OperatingSystem::{Linux, Mac, Windows};

    #[test]
    fn every_key_that_the_app_adds_has_an_action() {
        for os in [Mac, Windows, Linux] {
            for (id, key) in added(os) {
                assert!(menus::user::input_action(id).is_some(), "{id}");
                assert!(gpui::Keystroke::parse_with_os(key, os).is_ok(), "{key}");
            }
        }
    }
}
