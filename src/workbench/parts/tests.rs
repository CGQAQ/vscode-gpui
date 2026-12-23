use super::*;

const ALL: fn(Part) -> bool = |_| true;

#[test]
fn f6_goes_around_the_window_and_skips_hidden_parts() {
    use Part::*;
    let around = |back, visible: fn(Part) -> bool| {
        let mut part = Editor;
        let mut seen = vec![];
        loop {
            part = part.after(back, visible);
            seen.push(part);
            if part == Editor {
                return seen;
            }
        }
    };
    assert_eq!(
        around(false, ALL),
        [Panel, Secondary, Status, Activity, Primary, Editor]
    );
    assert_eq!(
        around(true, ALL),
        [Primary, Activity, Status, Secondary, Panel, Editor]
    );
    let few = |part| matches!(part, Status | Primary);
    assert_eq!(around(false, few), [Status, Primary, Editor]);
    assert_eq!(around(false, |_| false), [Editor]);
    // The part with the keyboard may be about to close.
    assert_eq!(Panel.after(false, |_| false), Editor);
}

#[test]
fn neighbors_follow_the_position_of_the_panel() {
    use Part::*;
    let from = |part: Part, panel, visible: fn(Part) -> bool| {
        [Left, Right, Up, Down].map(|side| part.beside(side, panel, visible))
    };
    let (primary, secondary) = (Some(Primary), Some(Secondary));
    let (editor, panel) = (Some(Editor), Some(Panel));
    for (at, middle, bottom, sides) in [
        (
            Position::Bottom,
            [primary, secondary, None, panel],
            [primary, secondary, editor, None],
            [editor, editor],
        ),
        (
            Position::Top,
            [primary, secondary, panel, None],
            [primary, secondary, None, editor],
            [panel, panel],
        ),
        (
            Position::Left,
            [panel, secondary, None, None],
            [primary, editor, None, None],
            [panel, editor],
        ),
        (
            Position::Right,
            [primary, panel, None, None],
            [editor, secondary, None, None],
            [editor, panel],
        ),
    ] {
        assert_eq!(from(Editor, Some(at), ALL), middle, "{at:?}");
        assert_eq!(from(Panel, Some(at), ALL), bottom, "{at:?}");
        assert_eq!(from(Primary, Some(at), ALL), [None, sides[0], None, None]);
        assert_eq!(from(Secondary, Some(at), ALL), [sides[1], None, None, None]);
    }
    assert_eq!(from(Editor, None, |_| false), [None; 4]);
    assert_eq!(from(Primary, None, ALL), [None, editor, None, None]);
    assert_eq!(from(Status, None, ALL), [None; 4]);
}

#[test]
fn turns_start_over_at_either_end() {
    assert_eq!(turn(None, 0, false), None);
    assert_eq!(turn(None, 3, false), Some(0));
    assert_eq!(turn(None, 3, true), Some(2));
    assert_eq!(turn(Some(2), 3, false), Some(0));
    assert_eq!(turn(Some(0), 3, true), Some(2));
    assert_eq!(turn(Some(1), 3, true), Some(0));
}

#[test]
fn every_command_of_the_parts_is_listed_and_every_key_has_one() {
    let listed: Vec<_> = COMMANDS.iter().filter(|entry| handles(entry.0)).collect();
    assert_eq!(listed.len(), 27);
    for (id, _) in STATUS_KEYS {
        assert!(listed.iter().any(|entry| entry.0 == id), "{id}");
    }
    let keys = |id: &str| listed.iter().find(|entry| entry.0 == id).unwrap().2;
    assert_eq!(keys("workbench.action.focusNextPart"), "f6");
    assert_eq!(keys("workbench.action.focusPreviousPart"), "shift-f6");
    assert_eq!(keys("workbench.action.focusSideBar"), "cmd-0");
}
