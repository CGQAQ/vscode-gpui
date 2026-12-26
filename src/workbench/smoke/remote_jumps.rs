//! Going to places in closed files of "another computer". Each file comes
//! first, and then the right text is selected, as in a file of this one.
use super::*;
use crate::{
    remote,
    workbench::{debug::edit::BreakpointEdit, distant::Reach, search::list::Opening},
};
use gpui::AsyncApp;

const MANIFEST: &str = r#"{"publisher":"test","name":"far","version":"1.0.0","engines":{"vscode":"^1.90.0"},
"main":"./main.js","activationEvents":["onStartupFinished"],"contributes":{"breakpoints":[{"language":"plaintext"}]}}"#;

const CODE: &str = r#"const { languages, tests, workspace, Diagnostic, Location, Range, TestMessage, TestRunProfileKind, Uri } = require('vscode');
exports.activate = context => {
  const root = workspace.workspaceFolders[0].uri, at = name => Uri.joinPath(root, name);
  const place = (name, line) => new Location(at(name), new Range(line, 2, line, 8));
  const places = (doc, at) => ({
    one: [place('first.txt', 30)], many: [place('second.txt', 10), place('third.txt', 20)],
  })[doc.getText(doc.getWordRangeAtPosition(at))];
  const start = { pattern: '**/start.txt' };
  const found = languages.createDiagnosticCollection('far');
  found.set(at('odd.txt'), [new Diagnostic(new Range(12, 2, 12, 8), 'This line is odd')]);
  const all = tests.createTestController('far', 'Far');
  const test = all.createTestItem('bad', 'is bad', at('test.txt'));
  test.range = new Range(3, 0, 3, 8);
  all.items.add(test);
  all.createRunProfile('Run', TestRunProfileKind.Run, request => {
    const run = all.createTestRun(request), message = new TestMessage('It is bad');
    message.location = place('test.txt', 25);
    run.started(test);
    run.failed(test, message);
    run.end();
  }, true);
  context.subscriptions.push(found, all,
    languages.registerDefinitionProvider(start, { provideDefinition: places }),
    languages.registerReferenceProvider(start, { provideReferences: places }));
};"#;

/// The folder as the window knows it, and the other side.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let path = there.join("files").to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), there)
}

pub(super) fn launch(cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Trust Workspace");
    let (folder, there) = folder();
    let files = there.join("files");
    fs::create_dir_all(&files).unwrap();
    fs::write(files.join("start.txt"), "one\nmany\nlast\n").unwrap();
    for name in [
        "first", "second", "third", "gone", "odd", "point", "test", "slow",
    ] {
        let lines = (1..=40).map(|line| format!("{name} line {line}\n"));
        let text: String = lines.collect();
        fs::write(files.join(name).with_extension("txt"), text).unwrap();
    }
    let extension = there.join("server/extensions/test.far-1.0.0");
    fs::create_dir_all(&extension).unwrap();
    fs::write(extension.join("package.json"), MANIFEST).unwrap();
    fs::write(extension.join("main.js"), CODE).unwrap();
    let finder = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![finder],
        disable_extensions: false,
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..375 {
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
    let (folder, there) = &folder();
    let update =
        |cx: &mut AsyncApp, act: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| act(app, w, cx))
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    // The file that is in front, and what is selected in it.
    let place = |app: &Workbench, cx: &App| {
        let tab = app.tabs.get(app.active)?;
        let editor = tab.editor()?.read(cx);
        let ((from, to), _) = document::selections(editor);
        let name = tab.path()?.file_name()?.to_str()?.to_owned();
        Some((name, (from.line, from.character), (to.line, to.character)))
    };
    // The line of the cursor is on the screen.
    macro_rules! shows {
        ($line:expr) => {{
            let line: usize = $line;
            wait_for!(|app: &Workbench, cx: &App| {
                let editor = app.tabs[app.active].editor().unwrap().read(cx);
                editor
                    .visible_row_range()
                    .is_some_and(|rows| rows.contains(&line))
            });
        }};
    }
    // Wait for a file with this range. A closed one comes from there first.
    macro_rules! at {
        ($name:expr, $line:expr, $from:expr, $to:expr) => {{
            let wanted = ($name.to_owned(), ($line, $from), ($line, $to));
            let mut found = None;
            for _ in 0..375 {
                draw(cx, "");
                found = view.read_with(cx, place);
                if found.as_ref() == Some(&wanted) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            assert_eq!(found, Some(wanted));
            shows!($line);
        }};
    }
    let cursor = |cx: &mut AsyncApp, line: usize| {
        let at = Pos { line, character: 1 };
        update(cx, &|app, _, cx| app.set_selection(app.active, at, at, cx));
    };
    let is_open = |cx: &mut AsyncApp, name: &str| {
        let path = folder.join(name);
        view.read_with(cx, |app, _| app.key_index(&path).is_some())
    };

    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Here);
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && !app.trust.prompting);
    // The extension runs as soon as it tells of its problem.
    wait_for!(|app: &Workbench, _: &App| app.problems.len() == 1 && app.is_settled());
    update(cx, &|app, w, cx| {
        app.open_file(&folder.join("start.txt"), None, w, cx);
    });
    at!("start.txt", 0, 0, 0);

    // A definition in a closed file, and the way back and forward.
    cursor(cx, 0);
    run(cx, "editor.action.revealDefinition");
    at!("first.txt", 30, 2, 2);
    run(cx, "back");
    at!("start.txt", 0, 1, 1);
    run(cx, "forward");
    at!("first.txt", 30, 2, 2);
    run(cx, "close");
    at!("start.txt", 0, 1, 1);
    assert!(!is_open(cx, "first.txt"));
    run(cx, "back");
    at!("first.txt", 30, 2, 2);

    // A file that is no longer there is not a place any more.
    update(cx, &|app, w, cx| {
        app.open_file(&folder.join("gone.txt"), None, w, cx);
    });
    at!("gone.txt", 0, 0, 0);
    cursor(cx, 20);
    run(cx, "close");
    at!("first.txt", 30, 2, 2);
    fs::remove_file(there.join("files/gone.txt")).unwrap();
    run(cx, "back");
    wait_for!(|app: &Workbench, _: &App| !app.navigation.has(&folder.join("gone.txt")));
    assert!(!is_open(cx, "gone.txt"));

    // References below the line. The view goes along into another file.
    update(cx, &|app, w, cx| {
        app.open_file(&folder.join("start.txt"), None, w, cx);
    });
    cursor(cx, 1);
    run(cx, "editor.action.goToReferences");
    wait_for!(|app: &Workbench, _: &App| app.peek.is_some());
    run(cx, "goToNextReference");
    at!("third.txt", 20, 2, 2);
    wait_for!(|app: &Workbench, _: &App| app.peek.is_some());
    draw(cx, "remote-jumps-references");
    update(cx, &|app, w, cx| app.reveal_reference(0, w, cx));
    at!("second.txt", 10, 2, 8);
    assert!(view.read_with(cx, |app, _| app.peek.is_none()));

    // Each definition in turn.
    update(cx, &|app, w, cx| {
        let key = "editor.gotoLocation.multipleDefinitions";
        (app.write_preference(false, key, json!("goto"), cx)).unwrap();
        app.apply_settings(cx);
        app.open_file(&folder.join("start.txt"), None, w, cx);
    });
    at!("start.txt", 1, 1, 1);
    run(cx, "workbench.action.closeOtherEditors");
    assert!(!is_open(cx, "second.txt") && !is_open(cx, "third.txt"));
    run(cx, "editor.action.revealDefinition");
    at!("second.txt", 10, 2, 2);
    run(cx, "editor.gotoNextSymbolFromResult");
    at!("third.txt", 20, 2, 2);

    // The next problem, with its message, and its row in the list.
    run(cx, "editor.action.marker.nextInFiles");
    at!("odd.txt", 12, 2, 8);
    wait_for!(|app: &Workbench, _: &App| app.problem_view.is_walking());
    draw(cx, "remote-jumps-problem");
    run(cx, "close");
    run(cx, "problems");
    wait_for!(|app: &Workbench, _: &App| app.problem_view.tree.rows.len() == 2);
    update(cx, &|app, w, cx| {
        app.problem_view.tree.selected = Some(1);
        let how = Opening {
            focus: true,
            ..Default::default()
        };
        app.open_problem_row(how, w, cx);
    });
    at!("odd.txt", 12, 2, 8);

    // A breakpoint selects its line. Its condition can change there.
    update(cx, &|app, w, cx| {
        app.open_file(&folder.join("point.txt"), None, w, cx);
    });
    at!("point.txt", 0, 0, 0);
    cursor(cx, 7);
    run(cx, "debug.toggle");
    let path = &folder.join("point.txt");
    let point = view.read_with(cx, |app, _| {
        app.debug.on_line(path, 8).next().expect("a point").clone()
    });
    run(cx, "close");
    assert!(!is_open(cx, "point.txt"));
    update(cx, &|app, w, cx| {
        app.open_point(&point.id, host::Placement::default(), w, cx);
    });
    at!("point.txt", 7, 0, 12);
    run(cx, "close");
    update(cx, &|app, w, cx| {
        app.edit_point(&BreakpointEdit::of(&point), w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| app.debug.widget.is_some());
    assert!(is_open(cx, "point.txt"));
    draw(cx, "remote-jumps-point");
    run(cx, "close");

    // What a test says shows below the line that it names.
    run(cx, "testing.runAll");
    wait_for!(|app: &Workbench, _: &App| !app.testing.running && app.results.runs.len() == 1);
    assert!(!is_open(cx, "test.txt"));
    run(cx, "testing.openOutputPeek");
    wait_for!(|app: &Workbench, _: &App| app.results.peek.is_some());
    assert!(is_open(cx, "test.txt"));
    shows!(25);
    draw(cx, "remote-jumps-test");

    // Another place that the user goes to meanwhile wins.
    update(cx, &|app, w, cx| {
        app.open_file(&folder.join("start.txt"), None, w, cx);
    });
    let target = language::Target {
        path: folder.join("slow.txt"),
        start: Pos::default(),
        end: Pos::default(),
    };
    update(cx, &|app, w, cx| {
        app.go_to_target(&target, w, cx);
        app.navigate("back", w, cx);
    });
    let pause = Duration::from_millis(700);
    cx.background_executor().timer(pause).await;
    draw(cx, "");
    assert!(!is_open(cx, "slow.txt"));
    println!(
        "Verified places in closed files of another computer: definitions, references, going back and forward, a deleted file, problems, breakpoints and messages of tests."
    );
}
