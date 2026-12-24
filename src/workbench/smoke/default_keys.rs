//! Default keys that VS Code has as well: tests and comments at the cursor,
//! groups of editors, fields and lists. A user gives the keys of a view to
//! other commands.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let mut launch = test_results_probe::launch(root);
    launch.files.push(root.join("text.test.js").into());
    let extension = root.with_file_name("default-keys-extension");
    fs::create_dir(&extension).unwrap();
    let manifest = json!({"name":"notes","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./main.cjs","activationEvents":["*"]});
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    // Lines 1 to 4 and 7 to 9 can have comments, and lines 3 and 8 have one.
    let main = r"
const { comments, CommentMode, Range, Uri, workspace } = require('vscode');
exports.activate = context => {
  const notes = comments.createCommentController('notes', 'Notes');
  context.subscriptions.push(notes);
  notes.commentingRangeProvider = { provideCommentingRanges: document => document.fileName.endsWith('math.test.js')
    ? [new Range(0, 0, 2, 0), new Range(3, 0, 3, 0), new Range(6, 0, 8, 0)] : [] };
  const file = Uri.joinPath(workspace.workspaceFolders[0].uri, 'math.test.js');
  for (const [line, body] of [[2, 'Check for zero'], [7, 'Zero']]) {
    notes.createCommentThread(file, new Range(line, 2, line, 8), [{ body, mode: CommentMode.Preview, author: { name: 'Ada' } }]);
  }
};
";
    fs::write(extension.join("main.cjs"), main).unwrap();
    launch.extensions.push(extension);
    launch
}

fn cursor(app: &Workbench, cx: &App) -> (usize, usize) {
    let (_, at) = app.tabs[app.active].doc().unwrap().current_selection(cx);
    (at.line, at.character)
}

fn ran(app: &Workbench) -> Vec<&str> {
    let run = &app.results.runs[0];
    let ran = (run.tests.iter()).filter(|test| test.state(0) != host::testing::State::Unset);
    ran.map(|test| test.label.as_str()).collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let press = |cx: &mut AsyncApp, keys: &'static str| {
        for name in keys.split(' ') {
            key(cx, name);
            draw(cx, "");
        }
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let go = |cx: &mut AsyncApp, line| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let at = Pos { line, character: 0 };
                app.set_selection(app.active, at, at, cx);
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    cx.update(|cx| assert_eq!(text_keys::lost(cx), []));
    wait_for!(
        |app: &Workbench, _: &App| app.is_loaded("gpui.test-results-fixture")
            && app.is_loaded("fixture.notes")
    );

    // The last editor of a group, and a pinned one.
    let math = view.update(cx, |app, _| {
        (app.tabs.iter()).position(|tab| {
            tab.path()
                .is_some_and(|path| path.ends_with("math.test.js"))
        })
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.activate(math.unwrap(), w, cx))
        .unwrap();
    draw(cx, "");
    press(cx, "cmd-9");
    let name = |app: &Workbench| {
        let path = app.active_path().and_then(Path::file_name);
        path.unwrap_or_default().to_string_lossy().into_owned()
    };
    wait_for!(|app: &Workbench, _: &App| name(app) == "text.test.js");
    let pinned = |app: &Workbench, _: &App| app.groups.is_pinned(app.active);
    press(cx, "cmd-k shift-enter");
    wait_for!(pinned);
    press(cx, "cmd-k shift-enter");
    wait_for!(|app: &Workbench, cx: &App| !pinned(app, cx));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let math = app.tabs.iter().position(|tab| {
                tab.path()
                    .is_some_and(|path| path.ends_with("math.test.js"))
            });
            app.activate(math.unwrap(), w, cx);
        })
        .unwrap();
    draw(cx, "");

    // The test above the cursor, and those of the file.
    go(cx, 7);
    press(cx, "cmd-; c");
    let done = |runs: usize| {
        move |app: &Workbench, _: &App| {
            app.results.runs.len() == runs && !app.results.runs[0].running && !app.testing.running
        }
    };
    wait_for!(done(1));
    view.read_with(cx, |app, _| assert_eq!(ran(app), ["divides numbers"]));
    go(cx, 0);
    press(cx, "cmd-; c");
    wait_for!(|app: &Workbench, _: &App| {
        let mut all = app.notices.list.items().iter();
        all.any(|notice| notice.text.shown == "No tests found here")
    });
    press(cx, "cmd-; f");
    wait_for!(done(2));
    view.read_with(cx, |app, _| {
        let mut names = ran(app);
        names.sort_unstable();
        assert_eq!(names, ["adds numbers", "divides numbers"]);
    });
    draw(cx, "default-keys-tests");

    // Comments and the lines that can have some.
    go(cx, 0);
    wait_for!(
        |app: &Workbench, _: &App| app.comments.data.threads.len() == 2
            && !app.comments.data.controllers.is_empty()
    );
    press(cx, "alt-f10");
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx) == (2, 8));
    press(cx, "alt-f10");
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx) == (7, 8));
    draw(cx, "default-keys-comments");
    press(cx, "alt-shift-f10");
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx) == (2, 8));
    run(cx, signals::TOGGLE_READER);
    wait_for!(|app: &Workbench, _: &App| app.reader_optimized());
    press(cx, "cmd-k cmd-alt-down");
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx) == (6, 0));
    press(cx, "cmd-k cmd-alt-up");
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx) == (3, 0));
    run(cx, signals::TOGGLE_READER);

    // Breadcrumbs come back with their own key.
    run(cx, crumbs::TOGGLE);
    wait_for!(|app: &Workbench, _: &App| app.settings.get("breadcrumbs.enabled", "") == false);
    press(cx, "cmd-shift-.");
    wait_for!(|app: &Workbench, _: &App| app.settings.get("breadcrumbs.enabled", "") != false);
    press(cx, "escape");

    // An open list closes with modifiers as well.
    run(cx, "quick");
    view.read_with(cx, |app, _| assert!(app.picker.is_some()));
    press(cx, "alt-escape");
    view.read_with(cx, |app, _| assert!(app.picker.is_none()));

    // The console opens and closes with its key.
    let console = |app: &Workbench, _: &App| app.tab_open(Bottom::Debug);
    press(cx, "cmd-shift-y");
    wait_for!(console);
    draw(cx, "default-keys-console");
    press(cx, "cmd-shift-y");
    wait_for!(|app: &Workbench, cx: &App| !console(app, cx));

    // A field takes back what was undone.
    let filter =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.problem_view.filter.text.clone());
    run(cx, problems::VIEW);
    press(cx, "cmd-f o n e");
    assert_eq!(filter(cx), "one");
    press(cx, "cmd-z");
    assert_ne!(filter(cx), "one");
    press(cx, "cmd-shift-z cmd-shift-z cmd-shift-z");
    assert_eq!(filter(cx), "one");
    press(cx, "escape cmd-down");

    // The user gives a key of the view to another command, or takes it away.
    let in_list = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, _| app.problem_view.focus.is_focused(w))
            .unwrap()
    };
    let sidebar = view.read_with(cx, |app, _| app.sidebar_visible);
    assert!(in_list(cx));
    let held = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    let write = |command: &str| {
        let rules = json!([{ "key": format!("{held}+f"), "command": command }]);
        let file = settings::profile().unwrap().join("keybindings.json");
        fs::write(file, rules.to_string()).unwrap();
    };
    write("workbench.action.toggleSidebarVisibility");
    wait_for!(|app: &Workbench, _: &App| app.contributions.has_user_keys());
    press(cx, "cmd-f");
    wait_for!(|app: &Workbench, _: &App| app.sidebar_visible != sidebar);
    assert!(!in_list(cx));
    write("-problems.action.focusFilter");
    let mut quiet = false;
    for _ in 0..50 {
        run(cx, problems::VIEW);
        let before = view.read_with(cx, |app, _| app.sidebar_visible);
        press(cx, "cmd-f");
        quiet = in_list(cx) && view.read_with(cx, |app, _| app.sidebar_visible) == before;
        if quiet {
            break;
        }
        (cx.background_executor())
            .timer(Duration::from_millis(100))
            .await;
    }
    assert!(quiet);
    println!(
        "Verified default keys: tests and comments at the cursor, editors, breadcrumbs, lists, fields and the console, and rules of the user for the keys of a view."
    );
}
