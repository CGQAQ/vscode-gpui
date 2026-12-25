//! A list of files with changes has the messages of tests behind its lines, and
//! hovers for texts that extensions put between the letters.
use super::*;
use crate::workbench::{diff::DiffEditor, test_notes::Home};
use gpui::{AsyncApp, Bounds, MouseMoveEvent, Pixels, PlatformInput, Point, point};
use hovers_probe::says;

const SUM: &str = "test('adds', () => {\n  log(sum(2, 2));\n  equal(sum(2, 2), 4);\n});\n";
const JOIN: &str = "test('joins', () => {\n  log('a');\n  equal(join('a', 'b'), 'ab');\n});\n";

const MAIN: &str = r"
const { Location, Position, Range, TestMessage, TestRunProfileKind, Uri, commands, languages, tests, window, workspace } = require('vscode');
exports.activate = context => {
  const file = name => Uri.joinPath(workspace.workspaceFolders[0].uri, name);
  const names = ['sum.js', 'join.js'];
  const controller = tests.createTestController('listed', 'Listed');
  const items = names.map(name => {
    const item = controller.createTestItem(name, name, file(name));
    item.range = new Range(0, 0, 3, 3);
    return item;
  });
  controller.items.replace(items);
  controller.createRunProfile('Run', TestRunProfileKind.Run, request => {
    const run = controller.createTestRun(request);
    for (const item of items) {
      run.appendOutput('ran ' + item.id + '\r\n', new Location(item.uri, new Position(1, 2)), item);
      const wrong = TestMessage.diff('Wrong', 'good', item.id);
      wrong.location = new Location(item.uri, new Position(2, 2));
      run.failed(item, wrong, 1);
    }
    run.end();
  }, true);
  const kind = window.createTextEditorDecorationType({ after: { contentText: ' drawn', color: '#c08040' } });
  const mark = editors => editors.filter(editor => editor.document.uri.scheme === 'file').forEach(editor => {
    const line = editor.document.lineAt(1);
    editor.setDecorations(kind, [{ range: new Range(1, 0, 1, line.text.length), hoverMessage: 'about ' + line.text.trim() }]);
  });
  context.subscriptions.push(controller, kind, window.onDidChangeVisibleTextEditors(mark),
    workspace.registerTextDocumentContentProvider('before', { provideTextDocumentContent: () => 'test\n});\n' }),
    commands.registerCommand('listed.all', () => commands.executeCommand('vscode.changes', 'Tested files',
      names.map(name => [file(name), Uri.parse('before:/' + name), file(name)]))),
    commands.registerCommand('listed.one', () => commands.executeCommand('vscode.diff', Uri.parse('before:/sum.js'), file('sum.js'), 'One')));
  mark(window.visibleTextEditors);
};
";

pub(super) fn launch(root: &Path) -> Launch {
    fs::write(root.join("sum.js"), SUM).unwrap();
    fs::write(root.join("join.js"), JOIN).unwrap();
    let extension = root.with_file_name("listed-extension");
    fs::create_dir(&extension).unwrap();
    let manifest = json!({"name":"listed","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./main.cjs","activationEvents":["*"]});
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    fs::write(extension.join("main.cjs"), MAIN).unwrap();
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![],
        extensions: vec![extension],
    }
}

/// A file of the list.
fn listed<'a>(app: &'a Workbench, name: &str) -> Option<&'a DiffEditor> {
    app.active_multi_diff()?.text_of(name)
}

fn home(diff: &DiffEditor) -> Home {
    match diff.right_editor() {
        Some(editor) => Home::Editor(editor.entity_id()),
        None => Home::Still(diff.version),
    }
}

fn notes(app: &Workbench, home: Home) -> Vec<(usize, &str)> {
    let notes = app.notes_at(home).unwrap_or_default().iter();
    notes.map(|note| (note.row, note.text())).collect()
}

fn place(app: &Workbench, home: Home, row: usize) -> Option<Bounds<Pixels>> {
    app.test_notes.places.get(&(home, row)).copied()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..100 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    macro_rules! with {
        (|$app:ident, $w:ident, $c:ident| $body:expr) => {{
            let result = view
                .downgrade()
                .update_in(cx, |$app: &mut Workbench, $w, $c| $body)
                .unwrap();
            draw(cx, "");
            result
        }};
    }
    let mouse = |cx: &mut AsyncApp, position: Point<Pixels>| {
        for step in [px(1.), px(0.)] {
            let position = position - point(step, px(0.));
            view.downgrade()
                .update_in(cx, |_, w, cx| {
                    w.defer(cx, move |w, cx| {
                        let event = MouseMoveEvent {
                            position,
                            ..Default::default()
                        };
                        w.dispatch_event(PlatformInput::MouseMove(event), cx);
                    });
                })
                .unwrap();
            draw(cx, "");
        }
    };

    wait_for!(|app: &Workbench, _: &App| app.testing.items.len() == 2);
    with!(|app, _w, c| {
        let quiet = json!("neverOpen");
        app.write_preference(false, "testing.automaticallyOpenTestResults", quiet, c)
            .unwrap();
        app.apply_settings(c);
    });
    with!(|app, w, c| app.command(&Cmd("testing.runAll"), w, c));
    wait_for!(|app: &Workbench, _: &App| {
        app.results.runs.len() == 1 && !app.results.runs[0].running
    });
    with!(|app, _w, _c| app.send(json!({"type":"command","id":"listed.all","args":[]})));
    wait_for!(|app: &Workbench, _: &App| {
        listed(app, "sum.js").is_some() && listed(app, "join.js").is_some()
    });

    // Both have their messages, also the one that nobody types in.
    let said = [
        ("sum.js", "ran sum.js ", "sum.js != good"),
        ("join.js", "ran join.js ", "join.js != good"),
    ];
    for (name, output, error) in said {
        wait_for!(|app: &Workbench, _: &App| {
            let home = home(listed(app, name).unwrap());
            place(app, home, 1).is_some() && place(app, home, 2).is_some()
        });
        view.read_with(cx, |app, _| {
            let home = home(listed(app, name).unwrap());
            assert_eq!(notes(app, home), [(1, output), (2, error)]);
            let [log, wrong] = [1, 2].map(|row| place(app, home, row).unwrap());
            assert!(log.top() < wrong.top());
        });
    }
    let still = |app: &Workbench| {
        let files = ["sum.js", "join.js"].into_iter();
        let mut files = files.filter(|name| !listed(app, name).unwrap().is_live());
        files.next()
    };
    let name = view.read_with(cx, |app, _| still(app).expect("a file without an editor"));
    // The text of an extension stands between its line and the message.
    let drawn = |app: &Workbench| {
        let texts = listed(app, name)?.drawn_texts();
        texts.into_iter().find(|(line, _)| *line == 1)
    };
    wait_for!(|app: &Workbench, _: &App| {
        let log = place(app, Home::Still(listed(app, name).unwrap().version), 1);
        let end = drawn(app).map(|(_, area)| area.right());
        log.zip(end).is_some_and(|(log, end)| log.left() > end)
    });
    draw(cx, "list-marks");

    // The mouse over it shows what the extension says about the line.
    let (_, area) = view.read_with(cx, |app, _| drawn(app)).unwrap();
    mouse(cx, area.center());
    let about = match name {
        "sum.js" => "about log(sum(2, 2));",
        _ => "about log('a');",
    };
    wait_for!(|app: &Workbench, _: &App| says(app).contains(&about.to_owned()));
    draw(cx, "list-marks-hover");
    mouse(cx, point(px(2.), px(2.)));
    wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_none());

    // A click on an error opens it below its line, in the file.
    let error = view.read_with(cx, |app, _| {
        let home = home(listed(app, name).unwrap());
        place(app, home, 2).unwrap().center()
    });
    click(cx, error.x.into(), error.y.into());
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        let peek = app.results.peek.as_ref().expect("the message");
        assert_eq!(peek.line(cx), 2);
        let path = app.tabs[app.active].path().unwrap();
        assert!(path.ends_with(name), "{}", path.display());
    });
    key(cx, "escape");

    // A comparison of its own has them in the editor of the file.
    with!(|app, _w, _c| app.send(json!({"type":"command","id":"listed.one","args":[]})));
    let single = |app: &Workbench| match app.front_tab() {
        Some(Tab::Diff(diff, _)) if diff.is_live() => Some(home(diff)),
        _ => None,
    };
    wait_for!(|app: &Workbench, _: &App| {
        single(app).is_some_and(|home| place(app, home, 2).is_some())
    });
    view.read_with(cx, |app, _| {
        let notes = notes(app, single(app).unwrap());
        assert_eq!(notes, [(1, said[0].1), (2, said[0].2)]);
    });
    draw(cx, "list-marks-single");
    println!(
        "Verified messages of tests and hovers over drawn texts in lists of files with changes, and messages in a single comparison."
    );
}
