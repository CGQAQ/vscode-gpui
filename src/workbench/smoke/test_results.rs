//! The Test Results view and the peek: messages, output, call stacks, older
//! runs, and the filter of the Testing view.
use super::*;
use crate::workbench::test_results::{Body, Kind, Subject};
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let math = "// Math\nfunction divide(a, b) {\n  return check(a / b);\n}\n\n// Tests\ntest('divides', () => {\n  divide(1, 0);\n});\n";
    fs::write(root.join("math.test.js"), math).unwrap();
    let text = "// Text\ntest('joins', () => {\n  join(['one', 'two', 'three']);\n});\ntest('trims', () => {});\n";
    fs::write(root.join("text.test.js"), text).unwrap();
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![root.join("math.test.js").into()],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/test-results-fixture"),
        ],
    }
}

/// What the view in the panel or the peek shows, by names.
fn shown(app: &Workbench, subject: Option<&Subject>) -> Option<(String, Option<usize>)> {
    let subject = subject?;
    let test = app.results.runs.test(subject);
    Some((
        test.map_or("output".into(), |test| test.label.clone()),
        subject.message,
    ))
}

fn peeked(app: &Workbench) -> Option<(String, Option<usize>)> {
    let peek = app.results.peek.as_ref()?;
    shown(app, peek.viewer.subject.as_ref())
}

fn file(app: &Workbench) -> String {
    let path = app.active_path().and_then(Path::file_name);
    path.unwrap_or_default().to_string_lossy().into_owned()
}

fn labels(app: &Workbench) -> Vec<&str> {
    let items = app.testing.items.iter();
    items.map(|item| item.label.as_str()).collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let some = |name: &str, message| Some((name.to_owned(), message));
    let done = |app: &Workbench, runs: usize| {
        !app.testing.running && app.results.runs.len() == runs && !app.results.runs[0].running
    };
    let configure = |cx: &mut AsyncApp, name: &'static str, value: Value| {
        view.downgrade()
            .update_in(cx, |app, _, cx| {
                app.write_preference(false, name, value, cx).unwrap();
                app.apply_settings(cx);
            })
            .unwrap();
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.test-results-fixture"));
    // The panel has no such view before the first run.
    view.read_with(cx, |app, _| assert_ne!(app.bottom, Bottom::TestResults));
    command(cx, "workbench.view.testing");
    wait_for!(|app: &Workbench, _: &App| labels(app).contains(&"Math"));

    // A run opens its output, with the tests beside it.
    key(cx, "cmd-;");
    key(cx, "a");
    wait_for!(|app: &Workbench, _: &App| done(app, 1));
    draw(cx, "test-results-output");
    view.read_with(cx, |app, cx| {
        assert!(app.bottom_visible && app.bottom == Bottom::TestResults);
        assert_eq!(
            shown(app, app.results.viewer.subject.as_ref()),
            some("output", None)
        );
        let screen = app.results.viewer.screen().unwrap();
        let text = screen.terminal.read(cx).contents();
        assert!(
            text.contains("Starting 4 tests") && text.contains("added 1 and 2"),
            "{text}"
        );
        let names: Vec<_> = (app.results.tree.rows.iter())
            .map(|row| match row.kind {
                Kind::Task(..) => "task",
                Kind::Test { test, .. } => app.results.runs[0].tests[test].label.as_str(),
                Kind::Message { .. } => "message",
                _ => "past",
            })
            .collect();
        // Tests that failed come first.
        assert_eq!(
            names,
            [
                "task",
                "divides numbers",
                "joins lines",
                "message",
                "message",
                "adds numbers",
                "trims lines"
            ]
        );
    });

    // Keys go through the tree and show each result.
    command(cx, "workbench.panel.testResults.view.focus");
    key(cx, "home");
    key(cx, "down");
    key(cx, "enter");
    draw(cx, "test-results-message");
    view.read_with(cx, |app, cx| {
        let viewer = &app.results.viewer;
        assert_eq!(
            shown(app, viewer.subject.as_ref()),
            some("divides numbers", Some(0))
        );
        let Some(Body::Message(screen)) = &viewer.body else {
            panic!("Expected a message");
        };
        assert!(
            screen
                .terminal
                .read(cx)
                .contents()
                .contains("Cannot divide by zero")
        );
        let frames: Vec<_> = viewer
            .frames
            .iter()
            .map(|f| (f.label.as_str(), f.lines.len()))
            .collect();
        assert_eq!(frames, [("divide", 4), ("runner", 0), ("native code", 0)]);
    });
    for _ in 0..2 {
        key(cx, "down");
    }
    key(cx, "enter");
    draw(cx, "test-results-comparison");
    view.read_with(cx, |app, _| {
        assert!(matches!(app.results.viewer.body, Some(Body::Compare(_))));
    });
    key(cx, "left");
    key(cx, "left");
    view.read_with(cx, |app, _| assert_eq!(app.results.tree.rows.len(), 5));
    key(cx, "right");
    view.read_with(cx, |app, _| assert_eq!(app.results.tree.rows.len(), 7));

    // The mouse chooses a row, and a line of the call stack opens its file.
    let area = view.read_with(cx, |app, _| app.results.area.get());
    let [left, top, width] = [area.origin.x, area.origin.y, area.size.width].map(f32::from);
    click(cx, left + width * 0.5 + 60., top + 33.);
    view.read_with(cx, |app, _| {
        let subject = app.results.viewer.subject.as_ref();
        assert_eq!(shown(app, subject), some("divides numbers", Some(0)));
    });
    draw(cx, "");
    // Below the header, the message and the name of the place comes line 1.
    click(cx, left + 200., top + 24. + 26. + 24. + 19. * 2.5);
    view.read_with(cx, |app, cx| {
        let doc = app.tabs[app.active].doc().unwrap();
        assert_eq!(
            (file(app).as_str(), doc.current_selection(cx).1.line),
            ("math.test.js", 2)
        );
    });

    // The peek starts with the message that is closest, and goes on from there.
    key(cx, "cmd-;");
    key(cx, "cmd-m");
    draw(cx, "test-peek");
    view.read_with(cx, |app, cx| {
        assert_eq!(peeked(app), some("divides numbers", Some(0)));
        let peek = app.results.peek.as_ref().unwrap();
        assert_eq!(peek.line, 7);
        let (line, rows) = app.test_peek_rows(&peek.editor, cx).unwrap();
        assert!(line == 7 && rows >= 4, "{rows}");
        assert_eq!(file(app), "math.test.js");
    });
    command(cx, "testing.collapsePeekStack");
    view.read_with(cx, |app, _| {
        let peek = app.results.peek.as_ref().unwrap();
        assert!(!peek.viewer.frames.is_empty());
        assert!(peek.viewer.frames.iter().all(|frame| !frame.open));
    });
    draw(cx, "test-peek-collapsed");
    for (id, name, message) in [
        ("testing.goToNextMessage", "joins lines", 0),
        ("testing.goToNextMessage", "joins lines", 1),
        ("testing.goToNextMessage", "divides numbers", 0),
        ("testing.goToPreviousMessage", "joins lines", 1),
        ("testing.goToPreviousMessage", "joins lines", 0),
    ] {
        command(cx, id);
        view.read_with(cx, |app, _| {
            assert_eq!(peeked(app), some(name, Some(message)));
            let wanted = if name == "joins lines" {
                "text.test.js"
            } else {
                "math.test.js"
            };
            assert_eq!(file(app), wanted);
        });
    }
    key(cx, "alt-h");
    draw(cx, "test-peek-history");
    view.read_with(cx, |app, _| assert!(app.results.memory.history));
    key(cx, "alt-h");
    view.read_with(cx, |app, _| assert!(!app.results.memory.history));
    key(cx, "alt-f8");
    draw(cx, "test-peek-markdown");
    view.read_with(cx, |app, _| {
        let peek = app.results.peek.as_ref().unwrap();
        assert!(matches!(peek.viewer.body, Some(Body::Markdown(_))));
    });
    key(cx, "escape");
    view.read_with(cx, |app, _| assert!(app.results.peek.is_none()));

    // A comparison and a text open in tabs of their own.
    command(cx, "testing.openOutputPeek");
    view.read_with(cx, |app, _| {
        assert_eq!(peeked(app), some("joins lines", Some(0)))
    });
    command(cx, "testing.openMessageInEditor");
    view.read_with(cx, |app, _| {
        assert!(matches!(app.front_tab(), Some(Tab::Diff(..))))
    });
    key(cx, "cmd-w");
    command(cx, "testing.goToPreviousMessage");
    command(cx, "testing.openMessageInEditor");
    view.read_with(cx, |app, _| {
        let text = app.tabs[app.active].doc().unwrap().text.to_string();
        assert_eq!(text, "Cannot divide by zero");
    });
    key(cx, "cmd-w");

    // A call stack runs or debugs its own test, and the peek makes room.
    command(cx, "testing.openOutputPeek");
    view.read_with(cx, |app, _| {
        assert_eq!(peeked(app), some("divides numbers", Some(0)))
    });
    command(cx, "testing.callStack.debug");
    wait_for!(|app: &Workbench, _: &App| done(app, 2));
    view.read_with(cx, |app, _| {
        assert!(app.results.peek.is_none());
        let run = &app.results.runs[0];
        assert_eq!(run.tasks[0].name, "Debugged tests");
        let ran: Vec<_> = run
            .tests
            .iter()
            .filter(|t| t.failed())
            .map(|t| t.label.as_str())
            .collect();
        assert_eq!(ran, ["divides numbers"]);
        assert!(matches!(
            app.results.tree.rows.last().unwrap().kind,
            Kind::Older(1)
        ));
    });
    // The older run opens below the new one.
    command(cx, "workbench.panel.testResults.view.focus");
    key(cx, "end");
    key(cx, "enter");
    key(cx, "end");
    key(cx, "enter");
    configure(cx, "testing.resultsView.layout", json!("treeLeft"));
    draw(cx, "test-results-older");
    view.read_with(cx, |app, _| {
        let rows = &app.results.tree.rows;
        assert!(rows.iter().any(|row| matches!(row.kind, Kind::Run(1))));
        assert!(
            rows.iter()
                .any(|row| matches!(row.kind, Kind::Test { run: 1, .. }))
        );
    });
    command(cx, "testing.toggleResultsViewLayout");
    view.read_with(cx, |app, _| {
        assert_eq!(
            app.settings.get("testing.resultsView.layout", ""),
            "treeRight"
        );
    });

    // The settings decide what a run opens.
    configure(
        cx,
        "testing.automaticallyOpenTestResults",
        json!("neverOpen"),
    );
    configure(
        cx,
        "testing.automaticallyOpenPeekView",
        json!("failureAnywhere"),
    );
    command(cx, "panel");
    view.read_with(cx, |app, _| assert!(!app.bottom_visible));
    command(cx, "testing.runAll");
    wait_for!(|app: &Workbench, _: &App| done(app, 3) && app.results.peek.is_some());
    view.read_with(cx, |app, _| assert!(!app.bottom_visible));
    command(cx, "editor.closeTestPeek");
    configure(cx, "testing.automaticallyOpenPeekView", json!("never"));

    // The filter finds tests, and the buttons above the tests run what it shows.
    view.downgrade()
        .update_in(cx, |app, _, cx| {
            let math = app.testing.items.iter().find(|item| item.label == "Math");
            let id = math.unwrap().id.clone();
            app.test_action("toggle", Some(&id), cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| labels(app).contains(&"adds numbers"));
    command(cx, "testing.explorer.filter");
    for letter in ["d", "i", "v", "i", "d", "e"] {
        key(cx, letter);
    }
    wait_for!(
        |app: &Workbench, _: &App| labels(app) == ["Math", "divides numbers"]
            || labels(app) == ["Results", "Math", "divides numbers"]
    );
    draw(cx, "test-filter");
    command(cx, "testing.runSelected");
    wait_for!(|app: &Workbench, _: &App| done(app, 4));
    view.read_with(cx, |app, _| {
        let ran = app.results.runs[0]
            .tests
            .iter()
            .filter(|t| t.state(0) != host::testing::State::Unset);
        assert_eq!(
            ran.map(|t| t.label.as_str()).collect::<Vec<_>>(),
            ["divides numbers"]
        );
    });
    // A click on a test that failed shows why.
    draw(cx, "");
    click(cx, 157., 166.);
    view.read_with(cx, |app, _| {
        assert_eq!(peeked(app), some("divides numbers", Some(0)))
    });
    key(cx, "escape");
    let toggle = |cx: &mut AsyncApp, term: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.toggle_test_filter(term, w, cx))
            .unwrap();
    };
    toggle(cx, "@doc");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&root.join("text.test.js"), None, w, cx);
        })
        .unwrap();
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| app.testing.items.is_empty());
    draw(cx, "test-filter-nothing");
    toggle(cx, "@doc");
    wait_for!(|app: &Workbench, _: &App| labels(app).contains(&"divides numbers"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.set_test_filter("", w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| labels(app).contains(&"Text"));

    // Without results there is no view for them.
    command(cx, "workbench.panel.testResults");
    view.read_with(cx, |app, _| assert!(app.bottom_visible));
    command(cx, "testing.clearTestResults");
    wait_for!(|app: &Workbench, _: &App| app.results.runs.is_empty());
    view.read_with(cx, |app, _| assert_ne!(app.bottom, Bottom::TestResults));
    println!(
        "Verified test output, messages, comparisons, call stacks, older runs, the peek, its settings and the filter for tests."
    );
}
