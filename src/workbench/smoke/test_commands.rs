//! Commands of extensions for tests: running them by their IDs, showing one
//! in its file and in the tree, the first error of a group, and the list of
//! profiles.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let mut launch = test_results_probe::launch(root);
    let extension = root.with_file_name("caller-extension");
    fs::create_dir(&extension).unwrap();
    let manifest = json!({"name":"caller","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./main.cjs","activationEvents":["onCommand:call"]});
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    // Answers are shown as messages.
    let main = r"
const { commands, extensions, window } = require('vscode');
exports.activate = async context => {
  await extensions.getExtension('gpui.test-results-fixture').activate();
  context.subscriptions.push(commands.registerCommand('call', async (id, ...args) => {
    const answer = await commands.executeCommand(id, ...args);
    window.showInformationMessage(id + ': ' + JSON.stringify(answer?.label ?? answer ?? null));
  }));
};
";
    fs::write(extension.join("main.cjs"), main).unwrap();
    launch.extensions.push(extension);
    launch
}

fn peeked(app: &Workbench) -> Option<String> {
    let peek = app.results.peek.as_ref()?;
    let test = app.results.runs.test(peek.viewer.subject.as_ref()?)?;
    Some(test.label.clone())
}

/// The file, the line of its cursor and how many groups of editors there are.
fn place(app: &Workbench, cx: &App) -> (String, usize, usize) {
    let doc = app.tabs[app.active].doc().unwrap();
    let name = doc.path.as_deref().and_then(Path::file_name);
    let name = name.unwrap_or_default().to_string_lossy().into_owned();
    let line = doc.current_selection(cx).1.line;
    (name, line, app.groups.len())
}

fn chosen(app: &Workbench) -> Option<&str> {
    let row = app.selected_test()?;
    Some(&app.testing.items[row].label)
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
    wait_for!(
        |app: &Workbench, _: &App| app.is_loaded("gpui.test-results-fixture")
            && app.is_loaded("fixture.caller")
    );
    let call = |cx: &mut AsyncApp, args: Value| {
        view.update(cx, |app, _| {
            app.send(json!({"type":"command","id":"call","args":args}));
        });
    };
    let answered = |app: &Workbench, text: &str| {
        let mut all = app.notices.list.items().iter();
        all.any(|notice| notice.text.shown == text)
    };
    let clear = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd(notices::CLEAR_ALL), w, cx);
            })
            .unwrap();
    };
    let (adds, text) = ("results\0math\0adds", "results\0text");

    // Nothing has opened the Testing view before a test runs.
    view.read_with(cx, |app, _| {
        assert_ne!(app.sidebar, Sidebar::Testing);
        assert!(app.results.runs.is_empty());
    });
    let run = [
        json!("vscode.runTestsById"),
        json!(2),
        json!(adds),
        json!(text),
    ];
    call(cx, json!(run));
    wait_for!(
        |app: &Workbench, _: &App| answered(app, "vscode.runTestsById: null")
            && !app.results.runs.is_empty()
            && !app.results.runs[0].running
    );
    view.read_with(cx, |app, _| {
        let run = &app.results.runs[0];
        let ran = run
            .tests
            .iter()
            .filter(|test| test.state(0) != host::testing::State::Unset);
        let mut ran: Vec<_> = ran.map(|test| test.label.as_str()).collect();
        ran.sort_unstable();
        assert_eq!(ran, ["adds numbers", "joins lines", "trims lines"]);
    });
    clear(cx);

    // A group shows the first of its tests that failed.
    call(cx, json!(["vscode.peekTestError", text]));
    wait_for!(|app: &Workbench, _: &App| answered(app, "vscode.peekTestError: true"));
    draw(cx, "test-commands-peek");
    view.read_with(cx, |app, cx| {
        assert_eq!(peeked(app).as_deref(), Some("joins lines"));
        assert_eq!(place(app, cx), ("text.test.js".into(), 2, 1));
    });
    clear(cx);
    call(cx, json!(["vscode.peekTestError", adds]));
    wait_for!(|app: &Workbench, _: &App| answered(app, "vscode.peekTestError: false"));
    view.read_with(cx, |app, _| assert!(peeked(app).is_some()));

    // The file of a test opens beside, and the peek makes room.
    call(cx, json!(["vscode.revealTest", adds, {"openToSide": true}]));
    wait_for!(|app: &Workbench, cx: &App| {
        answered(app, "vscode.revealTest: null") && place(app, cx) == ("math.test.js".into(), 3, 2)
    });
    draw(cx, "test-commands-reveal");
    view.read_with(cx, |app, _| {
        assert_eq!(peeked(app), None);
        assert_ne!(app.sidebar, Sidebar::Testing);
        // The tree knows it already.
        assert_eq!(chosen(app), Some("adds numbers"));
    });

    // The Testing view opens for a test, and the editor keeps the keys.
    let joins = json!({"extId": "results\0text\0joins"});
    call(cx, json!(["_revealTestInExplorer", joins]));
    wait_for!(|app: &Workbench, _: &App| app.sidebar == Sidebar::Testing
        && chosen(app) == Some("joins lines"));
    draw(cx, "test-commands-tree");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.sidebar_visible);
            let editor = app.tabs[app.active].editor().unwrap();
            assert!(editor.focus_handle(cx).is_focused(w));
        })
        .unwrap();
    call(cx, json!(["_revealTestInExplorer", joins, true]));
    let focused = |app: &mut Workbench, w: &mut Window, _: &mut Context<Workbench>| {
        app.test_tree.focus.is_focused(w)
    };
    for _ in 0..200 {
        if view.downgrade().update_in(cx, focused).unwrap() {
            break;
        }
        let wait = cx.background_executor().timer(Duration::from_millis(40));
        wait.await;
    }
    assert!(view.downgrade().update_in(cx, focused).unwrap());

    // Extensions ask for a profile, and get the one that was chosen.
    clear(cx);
    call(
        cx,
        json!(["vscode.pickTestProfile", {"placeholder": "Run with"}]),
    );
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "test-commands-profiles");
    view.read_with(cx, |app, _| {
        let Some(Picker::Extension {
            items: Some(items),
            placeholder,
            ..
        }) = &app.picker
        else {
            panic!("Expected a list of profiles");
        };
        assert_eq!(placeholder.as_deref(), Some("Run with"));
        let rows = items
            .iter()
            .map(|item| (item.group.as_deref(), item.label.as_str()));
        assert_eq!(
            rows.collect::<Vec<_>>(),
            [(Some("Run"), "Run"), (Some("Debug"), "Debug")]
        );
    });
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| answered(app, "vscode.pickTestProfile: \"Debug\""));
    println!(
        "Verified tests that extensions run by ID, show in a file, peek and select in the tree, and the list of profiles."
    );
}
