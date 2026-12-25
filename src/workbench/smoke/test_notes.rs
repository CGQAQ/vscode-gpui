//! What test runs say in the text: errors and output behind their lines, the
//! peek that a click opens, older runs, and what an edit takes away.
use super::*;
use gpui::{AsyncApp, Bounds, Pixels};

const TEXT: &str = "\
suite('Sum', () => {
  test('adds', () => {
    console.log('sum is', sum(2, 2));
    assert.equal(sum(2, 2), 4);
  });

  test('joins', () => {
    check('a', 'b');
  });
});

function check(one, two) {
  assert.ok(one + two === 'ba');
}
";

const MAIN: &str = r"
const { Location, Position, Range, TestMessage, TestMessageStackFrame, TestRunProfileKind, Uri, tests, workspace } = require('vscode');
exports.activate = context => {
  const controller = tests.createTestController('notes', 'Notes');
  context.subscriptions.push(controller);
  const uri = Uri.joinPath(workspace.workspaceFolders[0].uri, 'sum.js');
  const adds = controller.createTestItem('adds', 'adds', uri);
  adds.range = new Range(1, 2, 4, 5);
  const joins = controller.createTestItem('joins', 'joins', uri);
  controller.items.replace([adds, joins]);
  const at = line => new Location(uri, new Position(line, 4));
  let runs = 0;
  controller.createRunProfile('Run', TestRunProfileKind.Run, request => {
    const run = controller.createTestRun(request);
    if (++runs > 1) {
      run.passed(adds, 1);
      run.passed(joins, 1);
      return run.end();
    }
    run.appendOutput('ready\r\n', at(0));
    run.appendOutput('sum is 5\r\n  and not 4\r\n', at(2), adds);
    const wrong = TestMessage.diff('Wrong sum', '4', '5');
    wrong.location = at(3);
    run.failed(adds, wrong, 1);
    const other = new TestMessage('Not in this order\nab');
    other.stackTrace = [new TestMessageStackFrame('check', uri, new Position(12, 2)),
      new TestMessageStackFrame('joins', uri, new Position(7, 4))];
    run.failed(joins, other, 1);
    run.end();
  }, true);
};
";

pub(super) fn launch(root: &Path) -> Launch {
    fs::write(root.join("sum.js"), TEXT).unwrap();
    let extension = root.with_file_name("notes-extension");
    fs::create_dir(&extension).unwrap();
    let manifest = json!({"name":"notes","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./main.cjs","activationEvents":["*"]});
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    fs::write(extension.join("main.cjs"), MAIN).unwrap();
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![root.join("sum.js").into()],
        extensions: vec![extension],
    }
}

fn editor(app: &Workbench) -> gpui::EntityId {
    app.tabs[app.active].editor().unwrap().entity_id()
}

fn notes(app: &Workbench) -> Vec<(usize, &str)> {
    let notes = app.notes_in(editor(app)).unwrap_or_default().iter();
    notes.map(|note| (note.row, note.text())).collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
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
    let command = |cx: &mut AsyncApp, id| {
        with!(cx, |app, w, c| app.command(&Cmd(id), w, c));
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let place = |cx: &mut AsyncApp, row: usize| -> Option<Bounds<Pixels>> {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let home = test_notes::Home::Editor(editor(app));
            let place = app.test_notes.places.get(&(home, row));
            place.copied()
        })
    };
    let press = |cx: &mut AsyncApp, row: usize| {
        let middle = place(cx, row).expect("a message behind the line").center();
        click(cx, middle.x.into(), middle.y.into());
        draw(cx, "");
    };
    let shown = |app: &Workbench, cx: &App| {
        let peek = app.results.peek.as_ref()?;
        Some((peek.line(cx), peek.viewer.subject.clone()?.message))
    };
    let done = |app: &Workbench, runs: usize| {
        app.results.runs.len() == runs && !app.results.runs[0].running
    };

    wait_for!(|app: &Workbench, _: &App| app.testing.items.len() == 2);
    set(
        cx,
        "testing.automaticallyOpenTestResults",
        json!("neverOpen"),
    );
    command(cx, "testing.runAll");
    wait_for!(|app: &Workbench, _: &App| done(app, 1));
    draw(cx, "test-notes");
    let ready = (0, "ready ");
    let sum = (2, "sum is 5 and not 4 ");
    let wrong = (3, "5 != 4");
    let order = (12, "Not in this order");
    view.read_with(cx, |app, _| {
        assert_eq!(notes(app), [ready, sum, wrong, order]);
    });
    let [log, error] = [2, 3].map(|row| place(cx, row).unwrap());
    assert!(log.left() > error.left() && log.top() < error.top());

    // A click opens the message below its line, which then doesn't repeat it.
    press(cx, 3);
    draw(cx, "test-notes-peek");
    view.read_with(cx, |app, cx| assert_eq!(shown(app, cx), Some((3, Some(0)))));
    assert!(place(cx, 3).is_none());
    key(cx, "escape");
    draw(cx, "");
    view.read_with(cx, |app, cx| assert!(shown(app, cx).is_none()));
    assert!(place(cx, 3).is_some());
    press(cx, 2);
    view.read_with(cx, |app, cx| assert_eq!(shown(app, cx).unwrap().1, None));
    key(cx, "escape");

    // The output can go away. Errors stay.
    command(cx, "testing.toggleInlineTestOutput");
    draw(cx, "test-notes-errors");
    view.read_with(cx, |app, _| assert_eq!(notes(app), [wrong, order]));
    command(cx, "testing.toggleInlineTestOutput");
    set(cx, "workbench.colorTheme", json!("Light Modern"));
    draw(cx, "test-notes-light");
    view.read_with(cx, |app, _| assert_eq!(notes(app).len(), 4));

    // Only the last run counts, unless a setting asks for all of them.
    command(cx, "testing.runAll");
    wait_for!(|app: &Workbench, _: &App| done(app, 2));
    draw(cx, "");
    view.read_with(cx, |app, _| assert!(notes(app).is_empty()));
    set(cx, "testing.showAllMessages", json!(true));
    view.read_with(cx, |app, _| {
        assert_eq!(notes(app), [ready, sum, wrong, order]);
    });

    // An open message moves with its line.
    press(cx, 3);
    view.read_with(cx, |app, cx| assert_eq!(shown(app, cx).unwrap().0, 3));
    with!(cx, |app, w, c| {
        app.set_selection(app.active, Pos::default(), Pos::default(), c);
        app.focus_editor(w, c);
    });
    key(cx, "enter");
    draw(cx, "test-notes-moved");
    view.read_with(cx, |app, cx| {
        assert_eq!(shown(app, cx).unwrap().0, 4);
        let peek = app.results.peek.as_ref().unwrap();
        assert_eq!(app.test_peek_rows(&peek.editor, cx).unwrap().0, 4);
    });
    key(cx, "backspace");
    draw(cx, "");
    view.read_with(cx, |app, cx| assert_eq!(shown(app, cx).unwrap().0, 3));
    key(cx, "escape");
    view.read_with(cx, |app, cx| assert!(shown(app, cx).is_none()));

    // So do the others. An edit takes away what is about its line or test.
    with!(cx, |app, w, c| {
        let at = Pos {
            line: 5,
            character: 0,
        };
        app.set_selection(app.active, at, at, c);
        app.focus_editor(w, c);
    });
    key(cx, "enter");
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert_eq!(notes(app), [sum, wrong, (13, order.1)]);
    });
    for name in ["up", "up", "end", "x"] {
        key(cx, name);
        draw(cx, "");
    }
    draw(cx, "test-notes-edited");
    view.read_with(cx, |app, _| {
        assert_eq!(notes(app), [(13, order.1)]);
    });
    println!(
        "Verified messages of tests behind their lines: errors, output, the peek that moves with its line, older runs and edits."
    );
}
