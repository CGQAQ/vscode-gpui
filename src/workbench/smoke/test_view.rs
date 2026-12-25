//! How the Testing view shows tests: orders, a list, hidden tests, the number
//! at its icon and a run that it follows. Files with changes are saved before
//! a run, and Explorer runs the tests of a file.
use super::*;
use crate::workbench::{test_view::Sign, view::popup_menu};
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    test_results_probe::launch(root)
}

fn labels(app: &Workbench) -> Vec<&str> {
    let items = app.testing.items.iter();
    items.map(|item| item.label.as_str()).collect()
}

/// The tests of the last run, by name.
fn ran(app: &Workbench) -> Vec<&str> {
    let tests = app.results.runs[0].tests.iter();
    let tests = tests.filter(|test| test.state(0) != host::testing::State::Unset);
    let mut names: Vec<_> = tests.map(|test| test.label.as_str()).collect();
    names.sort_unstable();
    names
}

fn chosen(app: &Workbench) -> Option<&str> {
    let row = app.selected_test()?;
    Some(&app.testing.items[row].label)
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
    macro_rules! with {
        ($cx:ident, |$app:ident, $w:ident, $c:ident| $body:expr) => {
            view.downgrade()
                .update_in($cx, |$app, $w, $c| $body)
                .unwrap()
        };
    }
    let command = |cx: &mut AsyncApp, id| with!(cx, |app, w, c| app.command(&Cmd(id), w, c));
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let menu = |cx: &mut AsyncApp| with!(cx, |_app, w, c| popup_menu::shown(w, c));
    let done = |app: &Workbench, runs: usize| {
        !app.testing.running && app.results.runs.len() == runs && !app.results.runs[0].running
    };
    let select = |cx: &mut AsyncApp, label: &str| {
        view.update(cx, |app, _| {
            let mut items = app.testing.items.iter();
            let row = items.position(|item| item.label == label).unwrap();
            app.select_test(row);
        });
    };
    let turn = |cx: &mut AsyncApp, label: &str| {
        view.update(cx, |app, cx| {
            let test = app.testing.items.iter().find(|item| item.label == label);
            let id = test.unwrap().id.clone();
            app.test_action("toggle", Some(&id), cx);
        });
    };

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.test-results-fixture"));
    set(cx, "window.menuStyle", json!("custom"));
    set(
        cx,
        "testing.automaticallyOpenTestResults",
        json!("neverOpen"),
    );
    command(cx, "workbench.view.testing.focus");
    view.read_with(cx, |app, _| {
        assert!(app.sidebar == Sidebar::Testing && app.sidebar_visible);
    });
    // The only controller has no row.
    wait_for!(|app: &Workbench, _: &App| labels(app) == ["Math", "Text"]);
    turn(cx, "Math");
    turn(cx, "Text");
    wait_for!(|app: &Workbench, _: &App| app.testing.items.len() == 6);
    view.read_with(cx, |app, _| assert_eq!(app.test_sign(), Sign::None));
    command(cx, "testing.runSelected");
    wait_for!(|app: &Workbench, _: &App| done(app, 1));

    // The menu of the view has the orders. The order by status puts what
    // failed first.
    draw(cx, "test-view");
    click(cx, 280., 51.);
    draw(cx, "test-view-menu");
    let items = menu(cx).expect("the menu of the view");
    let first = [
        "Collapse All Tests",
        "Clear All Results",
        "-",
        "Sort by Duration",
        "Sort by Location",
        "Sort by Status",
        "-",
        "View as List",
        "View as Tree",
    ];
    assert_eq!(items[..first.len()], first.map(String::from), "{items:?}");
    key(cx, "escape");
    draw(cx, "");
    command(cx, "testing.sortByStatus");
    wait_for!(|app: &Workbench, _: &App| labels(app)[1] == "divides numbers");
    command(cx, "testing.sortByLocation");
    wait_for!(|app: &Workbench, _: &App| labels(app)[1] == "adds numbers");
    command(cx, "testing.viewAsList");
    let list = [
        "adds numbers",
        "divides numbers",
        "joins lines",
        "trims lines",
    ];
    wait_for!(|app: &Workbench, _: &App| labels(app) == list);
    draw(cx, "test-view-list");
    command(cx, "testing.sortByDuration");
    wait_for!(|app: &Workbench, _: &App| labels(app)[0] == "divides numbers");
    command(cx, "testing.sortByLocation");

    // The number at the icon.
    let count = |count, text: &str| Sign::Count(count, text.into());
    view.read_with(cx, |app, _| {
        assert_eq!(app.test_sign(), count(2, "2 failed tests"));
    });
    set(cx, "testing.countBadge", json!("skipped"));
    view.read_with(cx, |app, _| {
        assert_eq!(app.test_sign(), count(1, "1 skipped test"));
    });
    set(cx, "testing.countBadge", json!("off"));
    view.read_with(cx, |app, _| assert_eq!(app.test_sign(), Sign::None));
    set(cx, "testing.countBadge", json!("failed"));

    // The extension host looks for new settings now and then, and a run after
    // the next one needs these.
    set(cx, "testing.followRunningTest", json!(true));
    set(cx, "testing.alwaysRevealTestOnStateChange", json!(true));

    // A hidden test is not shown, and nothing runs it with the others.
    select(cx, "divides numbers");
    command(cx, "testing.hideTest");
    wait_for!(|app: &Workbench, _: &App| app.testing.hides && app.testing.items.len() == 3);
    command(cx, "testing.runAll");
    wait_for!(|app: &Workbench, _: &App| done(app, 2));
    view.read_with(cx, |app, _| {
        assert_eq!(ran(app), ["adds numbers", "joins lines", "trims lines"]);
    });
    with!(cx, |app, w, c| app.toggle_test_filter("@hidden", w, c));
    wait_for!(|app: &Workbench, _: &App| app.testing.items.len() == 4);
    command(cx, "testing.viewAsTree");
    wait_for!(|app: &Workbench, _: &App| app.testing.items.len() == 6);
    draw(cx, "test-view-hidden");
    // Pale icons for results that are out of date, and a test that is busy.
    view.update(cx, |app, _| {
        app.testing.items[1].outdated = true;
        app.testing.items[2].outdated = true;
        app.testing.items[4].busy = true;
    });
    draw(cx, "test-view-outdated");
    command(cx, "testing.unhideAllTests");
    wait_for!(|app: &Workbench, _: &App| !app.testing.hides);
    with!(cx, |app, w, c| app.set_test_filter("", w, c));
    command(cx, "testing.collapseAll");
    wait_for!(|app: &Workbench, _: &App| labels(app) == ["Math", "Text"]);

    // A letter in the tree begins a filter.
    with!(cx, |app, w, c| w.focus(&app.test_tree.focus, c));
    key(cx, "d");
    key(cx, "i");
    view.read_with(cx, |app, _| assert_eq!(app.results.memory.filter, "di"));
    with!(cx, |app, w, c| app.set_test_filter("", w, c));

    // The view follows a run, and files are saved before it.
    with!(cx, |app, w, c| {
        app.open_file(&root.join("text.test.js"), None, w, c);
    });
    wait_for!(|app: &Workbench, _: &App| {
        app.active_path()
            .is_some_and(|path| path.ends_with("text.test.js"))
    });
    with!(cx, |app, w, c| app.focus_editor(w, c));
    key(cx, "x");
    draw(cx, "");
    let is_dirty = |app: &Workbench, _: &App| app.tabs[app.active].dirty();
    assert!(view.read_with(cx, is_dirty));
    select(cx, "Text");
    view.update(cx, |app, cx| {
        let id = app.test_tree.selected.clone().unwrap();
        app.test_action("run", Some(&id), cx);
    });
    wait_for!(|app: &Workbench, _: &App| done(app, 3));
    wait_for!(|app: &Workbench, _: &App| chosen(app) == Some("trims lines"));
    assert!(!view.read_with(cx, is_dirty));
    let saved = fs::read_to_string(root.join("text.test.js")).unwrap();
    assert!(saved.contains('x'), "{saved}");
    draw(cx, "test-view-follow");

    // Explorer runs the tests of a file.
    command(cx, "explorer");
    let position = gpui::point(gpui::px(150.), gpui::px(300.));
    with!(cx, |app, w, c| {
        app.explorer_menu(root.join("math.test.js"), false, position, w, c);
    });
    let mut items = None;
    for _ in 0..100 {
        draw(cx, "");
        items = menu(cx);
        if items.is_some() {
            break;
        }
        let wait = cx.background_executor().timer(Duration::from_millis(40));
        wait.await;
    }
    draw(cx, "test-view-explorer");
    let items = items.expect("the menu of a file");
    assert!(items.iter().any(|item| item == "Run Tests"), "{items:?}");
    assert!(items.iter().any(|item| item == "Debug Tests"), "{items:?}");
    key(cx, "escape");
    command(cx, "testing.run.uri");
    wait_for!(|app: &Workbench, _: &App| done(app, 4));
    view.read_with(cx, |app, _| {
        assert_eq!(ran(app), ["adds numbers", "divides numbers"]);
    });
    println!(
        "Verified orders, a list and hidden tests in Testing, the number at its icon, a run that it follows, saved files, and tests of a file in Explorer."
    );
}
