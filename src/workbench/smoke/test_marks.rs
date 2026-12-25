//! Tests beside the line numbers: their states, clicks, menus and settings,
//! beside a breakpoint, in a second editor and in a comparison.
use super::*;
use crate::workbench::view::popup_menu;
use gpui::{
    AsyncApp, InputEvent as _, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    PlatformInput, Point,
};
use host::testing::State;

const TEXT: &str =
    "suite('Math', () => {\n  test('adds', () => {});\n\n  each('case', [1, 2]);\n});\n";

pub(super) fn launch(root: &Path) -> Launch {
    fs::write(root.join("test.js"), TEXT).unwrap();
    fs::write(root.join("old.js"), TEXT.replace("[1, 2]", "[1]")).unwrap();
    let extension = root.with_file_name("comparing-extension");
    fs::create_dir(&extension).unwrap();
    let manifest = json!({"name":"comparing","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./main.cjs","activationEvents":["onCommand:compare"]});
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    let main = r"
const { commands, workspace, Uri } = require('vscode');
exports.activate = context => {
  const file = name => Uri.joinPath(workspace.workspaceFolders[0].uri, name);
  context.subscriptions.push(commands.registerCommand('compare', () =>
    commands.executeCommand('vscode.diff', file('old.js'), file('test.js'), 'Old and new')));
};
";
    fs::write(extension.join("main.cjs"), main).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![root.join("test.js").into()],
        extensions: vec![here.join("host/test/test-marks-fixture"), extension],
    }
}

fn editor(app: &Workbench) -> &Entity<EditorState> {
    app.tabs[app.active].editor().unwrap()
}

/// The rows with tests, and how these ended.
fn marks(app: &Workbench) -> Vec<(usize, Vec<State>)> {
    let marks = app.tests_beside(editor(app).entity_id());
    let marks = marks.into_iter().flat_map(|marks| marks.iter());
    let states = |mark: &host::testing::Mark| mark.tests.iter().map(|test| test.state).collect();
    marks.map(|it| (it.row, states(&it.mark))).collect()
}

fn output(app: &Workbench) -> String {
    let runs = app.results.runs.iter();
    let names = runs.map(|run| run.tasks[0].name.as_str());
    names.collect::<Vec<_>>().join(",")
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    use State::{Failed, Passed, Unset};
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    macro_rules! with {
        ($cx:ident, |$app:ident, $w:ident, $c:ident| $body:expr) => {
            view.downgrade()
                .update_in($cx, |$app, $w, $c| $body)
                .unwrap()
        };
    }
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        let sent = handle.update(cx, |_, w, cx| {
            w.dispatch_event(event, cx);
        });
        sent.unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, position: Point<Pixels>, button, alt| {
        let modifiers = Modifiers {
            alt,
            ..Default::default()
        };
        let down = MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            ..Default::default()
        };
        send(cx, down.to_platform_input());
        let up = MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: 1,
        };
        send(cx, up.to_platform_input());
    };
    let tap = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    // The button of a row is left of its number.
    let place = |cx: &mut AsyncApp, row: usize| {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            app.test_marks.places[&(editor(app).entity_id(), row)]
        })
    };
    let menu = |cx: &mut AsyncApp| {
        with!(cx, |_app, w, c| popup_menu::shown(w, c)).expect("a menu beside the line")
    };
    let has = |menu: &[String], name: &str| menu.iter().any(|item| item == name);

    wait_for!(|app: &Workbench, _: &App| marks(app).len() == 3);
    set(cx, "window.menuStyle", json!("custom"));
    set(cx, "debug.allowBreakpointsEverywhere", json!(true));
    draw(cx, "test-marks");
    let fresh = vec![(0, vec![Unset]), (1, vec![Unset]), (3, vec![Unset, Unset])];
    view.read_with(cx, |app, _| assert_eq!(marks(app), fresh));

    // A click runs the test. It doesn't make a breakpoint.
    let adds = place(cx, 1);
    press(cx, adds, MouseButton::Left, false);
    wait_for!(|app: &Workbench, _: &App| marks(app)[1].1 == [Passed]);
    view.read_with(cx, |app, _| {
        assert!(app.debug.points.is_empty());
        assert_eq!(output(app), "Run");
    });
    // With several tests in the line it runs all of them, and Alt debugs them.
    let cases = place(cx, 3);
    press(cx, cases, MouseButton::Left, false);
    wait_for!(|app: &Workbench, _: &App| marks(app)[2].1 == [Failed, Passed]);
    draw(cx, "test-marks-results");
    for alt in [true, false] {
        let modifiers = Modifiers {
            alt,
            ..Default::default()
        };
        let capslock = Default::default();
        let event = gpui::ModifiersChangedEvent {
            modifiers,
            capslock,
        };
        send(cx, event.to_platform_input());
        draw(cx, if alt { "test-marks-alt" } else { "" });
    }
    press(cx, cases, MouseButton::Left, true);
    wait_for!(|app: &Workbench, _: &App| marks(app)[2].1 == [Passed, Passed]);
    view.read_with(cx, |app, _| assert_eq!(output(app), "Debug,Run,Run"));

    // The menu of one test has the entry of an extension, and breakpoints.
    press(cx, adds, MouseButton::Right, false);
    let one = menu(cx);
    draw(cx, "test-marks-menu");
    for name in [
        "Run Test",
        "Debug Test",
        "Reveal in Test Explorer",
        "Show Path of Test",
    ] {
        assert!(has(&one, name), "{name}: {one:?}");
    }
    assert!(!has(&one, "Peek Error") && !has(&one, "Run with Coverage"));
    assert!(has(&one, "Add Breakpoint"), "{one:?}");
    tap(cx, "escape");
    press(cx, cases, MouseButton::Right, false);
    let all = menu(cx);
    draw(cx, "test-marks-menu-all");
    let first = ["Run All Tests", "Debug All Tests", "-"];
    assert_eq!(all[..3], first.map(String::from));
    assert!(all[3].starts_with("Big > case") && all[4].starts_with("Small > case"));
    tap(cx, "down");
    tap(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| marks(app)[2].1 == [Failed, Passed]);
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        let editor = editor(app);
        let words = |at| {
            let text = editor.read(cx).text();
            app.test_words(editor.entity_id(), text, &(at..at))
        };
        let at = TEXT.find("each").unwrap();
        let shown = words(at).unwrap().value;
        assert!(
            shown.contains("Failed") && shown.contains("vscode.peekTestError"),
            "{shown}"
        );
        assert!(words(at + 6).is_none());
    });

    // They move with the text, and a breakpoint gets a column of its own.
    with!(cx, |app, w, c| {
        let start = Pos::default();
        app.set_selection(app.active, start, start, c);
        app.focus_editor(w, c);
    });
    tap(cx, "enter");
    view.read_with(cx, |app, _| {
        let rows: Vec<_> = marks(app).into_iter().map(|(row, _)| row).collect();
        assert_eq!(rows, [1, 2, 4]);
    });
    tap(cx, "cmd-z");
    let before = place(cx, 3);
    tap(cx, "down");
    tap(cx, "f9");
    draw(cx, "test-marks-breakpoint");
    view.read_with(cx, |app, _| assert_eq!(app.debug.points.len(), 1));
    let runs = view.read_with(cx, |app, _| app.results.runs.len());
    let beside = place(cx, 1);
    assert!(beside.x <= before.x);
    press(cx, beside, MouseButton::Left, false);
    wait_for!(|app: &Workbench, _: &App| app.results.runs.len() == runs + 1);
    // The group shows how the latest run ended that had one of its tests.
    wait_for!(|app: &Workbench, _: &App| marks(app)[0].1 == [Passed]);
    tap(cx, "f9");

    // A setting says what a click does, and another one hides them.
    set(cx, "testing.defaultGutterClickAction", json!("contextMenu"));
    let adds = place(cx, 1);
    press(cx, adds, MouseButton::Left, false);
    assert!(has(&menu(cx), "Run Test"));
    tap(cx, "escape");
    set(cx, "testing.defaultGutterClickAction", json!("run"));
    set(cx, "testing.gutterEnabled", json!(false));
    draw(cx, "test-marks-off");
    view.read_with(cx, |app, _| assert!(marks(app).is_empty()));
    set(cx, "testing.gutterEnabled", json!(true));

    // The same file in a second editor.
    with!(cx, |app, w, c| app.command(
        &Cmd("workbench.action.splitEditor"),
        w,
        c
    ));
    draw(cx, "");
    draw(cx, "test-marks-split");
    view.read_with(cx, |app, _| {
        assert_eq!(app.groups.len(), 2);
        assert_eq!(marks(app).len(), 3);
    });
    let second = place(cx, 1);
    assert!(second.x > adds.x);
    let runs = view.read_with(cx, |app, _| app.results.runs.len());
    press(cx, second, MouseButton::Left, false);
    wait_for!(|app: &Workbench, _: &App| app.results.runs.len() == runs + 1);

    // A comparison has them beside the numbers of the modified file.
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command","id":"compare","args":[]}));
    });
    wait_for!(|app: &Workbench, _: &App| matches!(app.front_tab(), Some(Tab::Diff(..))));
    draw(cx, "");
    draw(cx, "test-marks-comparison");
    let (place, id) = view.read_with(cx, |app, _| {
        let Some(Tab::Diff(diff, _)) = app.front_tab() else {
            panic!("Expected a comparison");
        };
        let id = diff.right_editor().unwrap().entity_id();
        (app.test_marks.places[&(id, 3)], id)
    });
    let runs = view.read_with(cx, |app, _| {
        assert_eq!(app.tests_beside(id).unwrap().len(), 3);
        app.results.runs.len()
    });
    press(cx, place, MouseButton::Left, false);
    wait_for!(|app: &Workbench, _: &App| app.results.runs.len() == runs + 1);
    println!(
        "Verified tests beside line numbers: states, clicks, menus, edits, a breakpoint, settings, a second editor and a comparison."
    );
}
