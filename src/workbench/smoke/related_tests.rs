//! Going from code to its tests and back, as the extension with the tests
//! says, with one place and with several.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("related");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("code.js"), "add\nsub\nnone\n").unwrap();
    let tests = "test add\ntest add again\ntest sub\n";
    fs::write(base.join("code.test.js"), tests).unwrap();
    let extension = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/related-tests-fixture");
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("code.js").into()],
        extensions: vec![extension],
    }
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
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let go = |cx: &mut AsyncApp, name: &'static str, line: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let path = app.workspace.root.join(name);
                assert!(app.open_file(&path, Some(Pos { line, character: 0 }), w, cx));
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let at = |app: &Workbench, cx: &App, name: &str, line: usize| {
        let doc = app.tabs[app.active].doc().unwrap();
        doc.path.as_deref().unwrap().ends_with(name) && doc.current_selection(cx).1.line == line
    };
    let peeks = |app: &Workbench, title: &str, count: usize| {
        let peek = app.peek.as_ref();
        peek.is_some_and(|peek| peek.title == title && peek.places.list.len() == count)
    };
    // The entries of the menu of an editor for code and its tests.
    let offered = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let facts = app.facts(0, w, cx);
                let rows = menus::rows::tools_in("EditorContext", "testing", &facts);
                rows.iter().map(|row| row.id.to_owned()).collect::<Vec<_>>()
            })
            .unwrap()
    };
    wait_for!(|app: &Workbench, _: &App| app.testing.relates_code && app.testing.relates_tests);
    go(cx, "code.js", 0);
    let forward = ["testing.goToRelatedTest", "testing.peekRelatedTest"];
    let back = ["testing.goToRelatedCode", "testing.peekRelatedCode"];
    assert_eq!(offered(cx), forward);

    // Two tests show in a view, and one is a jump.
    run(cx, forward[0]);
    wait_for!(|app: &Workbench, _: &App| peeks(app, "Related Tests", 2));
    draw(cx, "related-tests-peek");
    key(cx, "escape");
    go(cx, "code.js", 1);
    run(cx, forward[0]);
    wait_for!(|app: &Workbench, cx: &App| at(app, cx, "code.test.js", 2));
    view.read_with(cx, |app, _| assert!(app.peek.is_none()));

    // Back again, without the tree of the tests.
    wait_for!(|app: &Workbench, _: &App| app.has_tests_here());
    view.read_with(cx, |app, _| assert_ne!(app.sidebar, Sidebar::Testing));
    let entries = offered(cx);
    assert!(
        back.iter()
            .all(|id| entries.iter().any(|entry| entry == id))
    );
    assert!(
        !forward
            .iter()
            .any(|id| entries.iter().any(|entry| entry == id))
    );
    run(cx, back[1]);
    wait_for!(|app: &Workbench, _: &App| peeks(app, "Related Code", 1));
    draw(cx, "related-tests-code");
    key(cx, "escape");
    run(cx, back[0]);
    wait_for!(|app: &Workbench, cx: &App| at(app, cx, "code.js", 1));

    // Code without a test says so, and a test runs from its code.
    go(cx, "code.js", 2);
    run(cx, forward[0]);
    wait_for!(|app: &Workbench, _: &App| {
        let mut all = app.notices.list.items().iter();
        all.any(|notice| notice.text.raw == "No related tests found.")
    });
    go(cx, "code.js", 1);
    run(cx, "testing.runAtCursor");
    wait_for!(|app: &Workbench, _: &App| {
        let runs = &app.results.runs;
        runs.first().is_some_and(|run| {
            let ran = |label: &str| {
                let mut tests = run.tests.iter();
                let test = tests.find(|test| test.label == label);
                test.is_some_and(|test| test.state(0) == host::testing::State::Passed)
            };
            !run.running && ran("sub") && !ran("add")
        })
    });
    println!(
        "Verified code and its tests: menus, several tests, one test, the code of a test, code without a test, and a run from the code."
    );
}
