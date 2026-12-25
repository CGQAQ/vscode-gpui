//! Keys of notebooks. While a cell is chosen in the list, letters are
//! commands. In the text of a cell most keys belong to its editor.
use super::*;
use gpui::{KeyBinding, OperatingSystem};

/// A key was pressed in a notebook. What it does depends on the cell.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct Pressed(pub &'static str);

type When = fn(&State) -> bool;

/// Moves in the list, which VS Code leaves to its lists.
pub(super) const DOWN: &str = "list.focusDown";
pub(super) const UP: &str = "list.focusUp";
pub(super) const EXTEND_DOWN: &str = "list.expandSelectionDown";
pub(super) const EXTEND_UP: &str = "list.expandSelectionUp";
pub(super) const ALL: &str = "list.selectAll";
pub(super) const ONE: &str = "list.clear";

const LIST: When = |s| s.list;
const CELL: When = |s| s.list && s.cell;
/// An arrow key came here from a text, and goes on into the next one.
const WALKS: When = |s| CELL(s) && s.markup && !s.editing && s.leaves_cell && s.walked;
const TEXT: When = |s| s.text;
const BOTH: When = |s| s.cell;
const OUTPUT: When = |s| s.in_output;
const FINDING: When = |s| s.finding;
const READER: When = |s| s.text && s.reader;
const WINDOW: When = |s| s.interactive && !s.repl && !s.in_box;
const REPL: When = |s| s.asks && s.repl;
/// The arrows belong to the box, and not to suggestions or a selection.
const ASKS: When = |s| s.asks && !s.suggests && !s.selection && !s.cursors;
const ONE_PLACE: When = |s| s.text && !s.selection && !s.cursors;

type Row = (&'static str, &'static str, When);

/// The keys with their commands. The first one that applies runs.
fn table(os: OperatingSystem) -> Vec<Row> {
    let mac = os == OperatingSystem::Mac;
    let windows = os == OperatingSystem::Windows;
    let key = |on_mac, elsewhere| if mac { on_mac } else { elsewhere };
    let replace = key("cmd-alt-f", "ctrl-h");
    let format = match os {
        OperatingSystem::Linux => "cmd-shift-i",
        _ => "shift-alt-f",
    };
    let run = match os {
        OperatingSystem::Mac => "ctrl-enter",
        OperatingSystem::Windows => "ctrl-alt-enter",
        _ => "super-enter",
    };
    let mut rows: Vec<Row> = vec![
        ("enter", repls::RUN, |s| REPL(s) && !s.with_shift),
        ("shift-enter", repls::RUN, |s| REPL(s) && s.with_shift),
        (key("cmd-enter", "ctrl-enter"), repls::RUN, REPL),
        ("enter", interactive::RUN, |s| s.asks && !s.with_shift),
        ("shift-enter", interactive::RUN, |s| {
            WINDOW(s) && s.with_shift
        }),
        (key("cmd-enter", "ctrl-enter"), interactive::RUN, WINDOW),
        ("up", interactive::OLDER, |s| ASKS(s) && s.at_start),
        ("up", interactive::START, |s| ASKS(s) && s.first_row),
        ("down", interactive::NEWER, |s| ASKS(s) && s.at_end),
        ("down", interactive::END, |s| ASKS(s) && s.last_row),
        (
            "cmd-up",
            interactive::CELLS,
            if mac {
                |s| s.asks && s.at_start
            } else {
                |s| s.asks
            },
        ),
        (key("cmd-up", "ctrl-home"), interactive::TOP, WINDOW),
        (key("cmd-down", "ctrl-end"), interactive::BOTTOM, WINDOW),
        ("cmd-down", repls::BOX, |s| {
            s.interactive && (s.list || s.text)
        }),
        ("escape", cursors::EXIT, |s| s.text && s.cursors_state > 0),
        ("cmd-d", cursors::NEXT, |s| s.text && s.cell_cursors),
        ("cmd-shift-l", cursors::ALL, |s| {
            (s.text || s.in_box) && s.cell_cursors
        }),
        ("escape", "notebook.hideFind", FINDING),
        ("cmd-f", "notebook.find", LIST),
        ("cmd-f", finder::FIND, |s| s.text || s.in_box),
        (replace, finder::REPLACE, |s| s.list || s.text || s.in_box),
        ("f3", "notebook.findNext.fromWidget", FINDING),
        ("shift-f3", "notebook.findPrevious.fromWidget", FINDING),
        ("f3", finder::NEXT, TEXT),
        ("shift-f3", finder::PREVIOUS, TEXT),
        ("enter", "notebook.cell.edit", CELL),
        ("escape", ONE, |s| s.list && s.several),
        ("escape", "notebook.cell.quitEdit", |s| {
            ONE_PLACE(s) || s.in_output
        }),
        ("down", "notebook.focusNextEditor", WALKS),
        ("up", "notebook.focusPreviousEditor", WALKS),
        ("down", DOWN, CELL),
        ("up", UP, CELL),
        ("shift-down", EXTEND_DOWN, CELL),
        ("shift-up", EXTEND_UP, CELL),
        ("down", "notebook.focusNextEditor", |s| {
            ONE_PLACE(s) && s.leaves_cell && s.last_row && s.at_end
        }),
        ("up", "notebook.focusPreviousEditor", |s| {
            ONE_PLACE(s) && s.leaves_cell && s.first_row && s.at_start
        }),
        ("ctrl-pagedown", "notebook.focusNextEditor", READER),
        ("ctrl-pageup", "notebook.focusPreviousEditor", READER),
        // VS Code's cursor goes to the end of the text first.
        ("down", "cursorBottom", |s| {
            ONE_PLACE(s) && s.last_row && !s.at_end
        }),
        ("up", "cursorTop", |s| {
            ONE_PLACE(s) && s.first_row && !s.at_start
        }),
        ("pagedown", paging::PAGE_DOWN, CELL),
        ("pageup", paging::PAGE_UP, CELL),
        ("pagedown", "notebook.cell.cursorPageDown", TEXT),
        ("pageup", "notebook.cell.cursorPageUp", TEXT),
        ("shift-pagedown", "notebook.cell.cursorPageDownSelect", TEXT),
        ("shift-pageup", "notebook.cell.cursorPageUpSelect", TEXT),
        (
            key("ctrl-cmd-down", "cmd-down"),
            "notebook.focusNextEditor",
            OUTPUT,
        ),
        (
            key("ctrl-cmd-down", "cmd-shift-down"),
            paging::INTO_OUTPUT,
            |s| s.outputs,
        ),
        (
            key("ctrl-cmd-up", "cmd-shift-up"),
            paging::OUT_OF_OUTPUT,
            OUTPUT,
        ),
        (key("cmd-up", "ctrl-home"), "notebook.focusTop", LIST),
        (key("cmd-down", "ctrl-end"), "notebook.focusBottom", LIST),
        ("cmd-a", ALL, CELL),
        ("cmd-a", whole_output::SELECT, OUTPUT),
        ("cmd-c", whole_output::COPY, |s| {
            s.in_output && s.all_outputs
        }),
        ("cmd-.", failures::ACTIONS, |s| CELL(s) && s.failure),
        (run, "notebook.cell.quitEdit", |s| s.text && s.markup),
        (run, "notebook.cell.execute", BOTH),
        ("ctrl-enter", "notebook.cell.execute", BOTH),
        ("shift-enter", "notebook.cell.executeAndSelectBelow", BOTH),
        ("alt-enter", "notebook.cell.executeAndInsertBelow", BOTH),
        ("cmd-shift-enter", "notebook.cell.insertCodeCellAbove", CELL),
        ("alt-up", "notebook.cell.moveUp", CELL),
        ("alt-down", "notebook.cell.moveDown", CELL),
        ("shift-alt-up", "notebook.cell.copyUp", CELL),
        ("shift-alt-down", "notebook.cell.copyDown", CELL),
        ("cmd-k cmd-shift-\\", "notebook.cell.split", TEXT),
        (
            key("ctrl-alt-j", "super-alt-j"),
            "notebook.cell.joinBelow",
            BOTH,
        ),
        (
            key("ctrl-alt-shift-j", "super-alt-shift-j"),
            "notebook.cell.joinAbove",
            BOTH,
        ),
        (key("cmd-backspace", "delete"), "notebook.cell.delete", CELL),
        ("d d", "notebook.cell.delete", CELL),
        ("alt-delete", "notebook.cell.clearOutputs", |s| {
            s.list && s.outputs
        }),
        ("y", "notebook.cell.changeToCode", |s| CELL(s) && s.markup),
        ("m", "notebook.cell.changeToMarkdown", |s| {
            CELL(s) && !s.markup
        }),
        ("cmd-k cmd-c", "notebook.cell.collapseCellInput", |s| {
            CELL(s) && !s.input_hidden
        }),
        ("cmd-k cmd-c", "notebook.cell.expandCellInput", CELL),
        ("cmd-k t", "notebook.cell.collapseCellOutput", |s| {
            s.list && s.outputs && !s.output_hidden
        }),
        ("cmd-k t", "notebook.cell.expandCellOutput", |s| {
            s.list && s.outputs
        }),
        ("cmd-k y", "notebook.cell.toggleOutputScrolling", |s| {
            s.list && s.outputs
        }),
        (detection::KEY, detection::DETECT_CELL, BOTH),
        (format, texts::FORMAT, LIST),
        (format, texts::FORMAT_CELL, TEXT),
        ("cmd-/", texts::COMMENT, CELL),
        ("cmd-k m", "notebook.cell.changeLanguage", BOTH),
        ("ctrl-l", "notebook.centerActiveCell", BOTH),
        ("cmd-c", "notebook.cell.copy", CELL),
        ("cmd-x", "notebook.cell.cut", CELL),
        ("cmd-v", "notebook.cell.paste", LIST),
        ("cmd-shift-v", "notebook.cell.pasteAbove", LIST),
        ("cmd-z", "undo", LIST),
        (key("cmd-shift-z", "ctrl-y"), "redo", LIST),
        ("left", "notebook.fold", CELL),
        ("right", "notebook.unfold", CELL),
        (key("cmd-alt-[", "ctrl-shift-["), "notebook.fold", CELL),
        (key("cmd-alt-]", "ctrl-shift-]"), "notebook.unfold", CELL),
    ];
    if mac {
        rows.extend([
            ("cmd-g", "notebook.findNext.fromWidget", FINDING),
            ("cmd-shift-g", "notebook.findPrevious.fromWidget", FINDING),
            ("cmd-g", finder::NEXT, TEXT),
            ("cmd-shift-g", finder::PREVIOUS, TEXT),
            ("cmd-enter", "notebook.cell.insertCodeCellBelow", CELL),
            ("cmd-home", "notebook.focusTop", LIST),
            ("cmd-end", "notebook.focusBottom", LIST),
        ] as [Row; 7]);
    }
    if windows {
        rows.extend([
            ("cmd-down", paging::INTO_OUTPUT, |s| s.outputs),
            ("ctrl-insert", "notebook.cell.copy", CELL),
            ("shift-delete", "notebook.cell.cut", CELL),
            ("shift-insert", "notebook.cell.paste", LIST),
        ] as [Row; 4]);
    }
    rows
}

/// Keys and commands for the Keyboard Shortcuts page.
pub(in crate::workbench) fn listed(
    os: OperatingSystem,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    let rows = table(os).into_iter();
    // The editor has these keys, and other cells do the same.
    let typed = [
        (cursors::DELETE_LEFT, "backspace"),
        (cursors::DELETE_RIGHT, "delete"),
    ];
    rows.filter(|(_, id, _)| commands::handles(id))
        .map(|(key, id, _)| (id, key))
        .chain(typed)
}

/// The first key of a command, for the command palette.
pub(in crate::workbench) fn key_of(id: &str, cx: &App) -> Option<&'static str> {
    let os = cx.platform_info().os;
    let found = commands::handles(id).then(|| listed(os).find(|row| row.0 == id));
    found.flatten().map(|(_, key)| key)
}

/// Whether a key can do something in the text of a cell. The others must not
/// be bound there: "d" would wait for another one before it is typed.
fn is_for_text(key: &str, os: OperatingSystem) -> bool {
    let at = |end| State {
        text: true,
        finding: true,
        cell: true,
        outputs: true,
        first_row: true,
        last_row: true,
        at_start: end,
        at_end: end,
        leaves_cell: true,
        cell_cursors: true,
        cursors_state: 1,
        ..Default::default()
    };
    let asks = |with_shift| State {
        interactive: true,
        asks: true,
        at_start: true,
        at_end: true,
        with_shift,
        ..Default::default()
    };
    let states = [at(true), at(false), asks(true), asks(false)];
    table(os)
        .iter()
        .any(|(other, _, when)| *other == key && states.iter().any(when))
}

/// The same for the buttons of the find box. Its fields are texts.
fn is_for_box(key: &str, os: OperatingSystem) -> bool {
    let state = State {
        finding: true,
        in_box: true,
        cell_cursors: true,
        ..Default::default()
    };
    let rows = table(os).into_iter();
    { rows }.any(|(other, id, when)| {
        other == key && when(&state) && (find::handles(id) || id == cursors::ALL)
    })
}

/// The same for outputs, which scroll with the other keys.
fn is_for_output(key: &str, os: OperatingSystem) -> bool {
    let state = State {
        in_output: true,
        all_outputs: true,
        cell: true,
        outputs: true,
        ..Default::default()
    };
    let rows = table(os).into_iter();
    { rows }.any(|(other, _, when)| other == key && when(&state))
}

pub fn bind(cx: &mut App) {
    let os = cx.platform_info().os;
    let mut seen = std::collections::HashSet::new();
    for (key, _, _) in table(os) {
        if !seen.insert(key) {
            continue;
        }
        let mut places = vec!["NotebookList"];
        if is_for_text(key, os) {
            places.push("Notebook > Input");
        }
        if is_for_box(key, os) {
            places.push("NotebookFind");
        }
        if is_for_output(key, os) {
            places.push("NotebookOutput");
        }
        let strokes = menus::user::native_keys(key, os);
        // What the keyboard sends for keys such as Shift+[.
        #[cfg(not(windows))]
        let typed = shifted::typed(&strokes, os);
        #[cfg(windows)]
        let typed = None;
        for strokes in std::iter::once(strokes).chain(typed) {
            for place in &places {
                let context = gpui::KeyBindingContextPredicate::parse(place).unwrap();
                let action = Box::new(Pressed(key));
                let context = Some(context.into());
                let binding = KeyBinding::load(&strokes, action, context, false, None, cx);
                cx.bind_keys([binding.unwrap()]);
            }
        }
    }
}

impl Workbench {
    pub(super) fn notebook_key(
        &mut self,
        pressed: &Pressed,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let state = self.notebook_state(w, cx);
        let state = state.filter(|s| s.list || s.text || s.in_box || s.in_output || s.asks);
        let os = cx.platform_info().os;
        let row = state.and_then(|state| {
            table(os).into_iter().find(|(key, id, when)| {
                *key == pressed.0
                    && when(&state)
                    && (!state.in_box || find::handles(id) || *id == cursors::ALL)
                    && !self.is_removed(id, key, w, cx)
            })
        });
        match row {
            Some((_, id, _)) => self.notebook_command(id, w, cx),
            None => cx.propagate(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(os: OperatingSystem, key: &str, state: &State) -> Option<&'static str> {
        let rows = table(os).into_iter();
        { rows }
            .find(|(k, _, when)| *k == key && when(state))
            .map(|(_, id, _)| id)
    }

    #[test]
    fn letters_and_arrows_are_commands_in_the_list_only() {
        let os = OperatingSystem::Windows;
        let list = State {
            list: true,
            cell: true,
            leaves_cell: true,
            ..Default::default()
        };
        let text = State {
            list: false,
            text: true,
            ..list.clone()
        };
        let has = |key, state: &State| run(os, key, state);
        assert_eq!(has("m", &list), Some("notebook.cell.changeToMarkdown"));
        assert_eq!(has("y", &list), None);
        assert_eq!(has("d d", &list), Some("notebook.cell.delete"));
        for key in ["m", "y", "d d", "enter", "left", "cmd-c", "cmd-z", "delete"] {
            assert_eq!(has(key, &text), None, "{key}");
        }
        for key in ["m", "y", "d d", "left", "cmd-k cmd-c", "cmd-z"] {
            assert!(!is_for_text(key, os), "{key}");
        }
        for key in ["escape", "up", "down", "shift-enter", "cmd-k cmd-shift-\\"] {
            assert!(is_for_text(key, os), "{key}");
        }
        assert_eq!(has("ctrl-enter", &text), Some("notebook.cell.execute"));
        assert_eq!(has("down", &list), Some(DOWN));
        assert_eq!(has("escape", &list), None);
        assert_eq!(has("cmd-enter", &list), None);
        let mac = run(OperatingSystem::Mac, "cmd-enter", &list);
        assert_eq!(mac, Some("notebook.cell.insertCodeCellBelow"));
    }

    #[test]
    fn keys_go_into_outputs_and_out_again() {
        let output = State {
            in_output: true,
            cell: true,
            outputs: true,
            ..Default::default()
        };
        let list = State {
            in_output: false,
            list: true,
            ..output.clone()
        };
        let next = Some("notebook.focusNextEditor");
        let windows = OperatingSystem::Windows;
        for (os, down, up) in [
            (windows, "cmd-down", "cmd-shift-up"),
            (OperatingSystem::Linux, "cmd-down", "cmd-shift-up"),
            (OperatingSystem::Mac, "ctrl-cmd-down", "ctrl-cmd-up"),
        ] {
            assert_eq!(run(os, down, &output), next);
            assert_eq!(run(os, up, &output), Some(paging::OUT_OF_OUTPUT));
            assert_eq!(run(os, up, &list), None);
            assert_eq!(run(os, "escape", &output), Some("notebook.cell.quitEdit"));
            assert!(is_for_output(down, os) && is_for_output("shift-enter", os));
            assert!(!is_for_output("d d", os) && !is_for_output("pagedown", os));
        }
        let enter = Some(paging::INTO_OUTPUT);
        assert_eq!(run(windows, "cmd-down", &list), enter);
        assert_eq!(run(windows, "cmd-shift-down", &list), enter);
        assert_eq!(run(OperatingSystem::Mac, "ctrl-cmd-down", &list), enter);
        assert_eq!(run(OperatingSystem::Linux, "cmd-down", &list), None);
    }

    #[test]
    fn up_and_down_leave_a_cell_at_the_ends_of_its_text() {
        let has = |key, state: &State| run(OperatingSystem::Linux, key, state);
        let mut state = State {
            text: true,
            cell: true,
            leaves_cell: true,
            last_row: true,
            ..Default::default()
        };
        assert_eq!(has("down", &state), Some("cursorBottom"));
        assert_eq!(has("up", &state), None);
        state.at_end = true;
        assert_eq!(has("down", &state), Some("notebook.focusNextEditor"));
        state.selection = true;
        assert_eq!(has("down", &state), None);
        assert_eq!(has("escape", &state), None);
        state.selection = false;
        assert_eq!(has("escape", &state), Some("notebook.cell.quitEdit"));
        state.leaves_cell = false;
        assert_eq!(has("down", &state), None);
        // A formatted text on the way doesn't stop the arrows.
        let mut state = State {
            list: true,
            cell: true,
            markup: true,
            leaves_cell: true,
            ..Default::default()
        };
        assert_eq!(has("down", &state), Some(DOWN));
        state.walked = true;
        assert_eq!(has("down", &state), Some("notebook.focusNextEditor"));
        assert_eq!(has("up", &state), Some("notebook.focusPreviousEditor"));
        assert_eq!(has("shift-down", &state), Some(EXTEND_DOWN));
        state.markup = false;
        assert_eq!(has("down", &state), Some(DOWN));
    }

    #[test]
    fn the_box_of_an_interactive_window_has_keys_of_its_own() {
        let has = |key, state: &State| run(OperatingSystem::Windows, key, state);
        let mut state = State {
            interactive: true,
            asks: true,
            at_end: true,
            ..Default::default()
        };
        assert_eq!(has("enter", &state), Some(interactive::RUN));
        assert_eq!(has("shift-enter", &state), None);
        assert_eq!(has("ctrl-enter", &state), Some(interactive::RUN));
        assert_eq!(has("up", &state), None);
        assert_eq!(has("down", &state), Some(interactive::NEWER));
        state.first_row = true;
        assert_eq!(has("up", &state), Some(interactive::START));
        assert_eq!(has("cmd-up", &state), Some(interactive::CELLS));
        assert_eq!(
            run(OperatingSystem::Mac, "cmd-up", &state),
            Some(interactive::TOP)
        );
        state.suggests = true;
        assert_eq!(has("down", &state), None);
        state.with_shift = true;
        assert_eq!(has("enter", &state), None);
        assert_eq!(has("shift-enter", &state), Some(interactive::RUN));
        // A REPL has a command of its own, for the box only.
        state.repl = true;
        assert_eq!(has("shift-enter", &state), Some(repls::RUN));
        assert_eq!(has("ctrl-enter", &state), Some(repls::RUN));
        assert_eq!(has("ctrl-home", &state), None);
        // The list of cells keeps its keys.
        let mut list = State {
            interactive: true,
            list: true,
            cell: true,
            ..Default::default()
        };
        assert_eq!(has("enter", &list), Some("notebook.cell.edit"));
        assert_eq!(has("ctrl-enter", &list), Some(interactive::RUN));
        assert_eq!(has("down", &list), Some(DOWN));
        assert_eq!(has("cmd-down", &list), Some(repls::BOX));
        assert!(is_for_text("enter", OperatingSystem::Windows));
        list.repl = true;
        assert_ne!(has("ctrl-enter", &list), Some(repls::RUN));
        assert_eq!(has("cmd-down", &list), Some(repls::BOX));
    }

    #[test]
    fn every_key_can_be_read_and_every_command_is_known() {
        for os in [
            OperatingSystem::Mac,
            OperatingSystem::Windows,
            OperatingSystem::Linux,
        ] {
            for (key, id, _) in table(os) {
                for stroke in menus::user::native_keys(key, os).split(' ') {
                    assert!(
                        gpui::Keystroke::parse_with_os(stroke, os).is_ok(),
                        "{stroke}"
                    );
                }
                let own = [
                    DOWN,
                    UP,
                    EXTEND_DOWN,
                    EXTEND_UP,
                    ALL,
                    ONE,
                    paging::PAGE_DOWN,
                    paging::PAGE_UP,
                ];
                let editor = ["undo", "redo", "cursorBottom", "cursorTop"];
                let editor = [&editor[..], &[interactive::START, interactive::END]].concat();
                assert!(
                    own.contains(&id)
                        || editor.contains(&id)
                        || commands::handles(id)
                        || find::handles(id)
                        || whole_output::handles(id),
                    "{id}"
                );
            }
        }
    }
}
