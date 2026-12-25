//! The Test Coverage view: folders, files, functions, sorting and filtering,
//! and coverage in Explorer, beside the lines, in the text and in a toolbar.
use super::*;
use crate::workbench::coverage::{Kind, Order};
use gpui::AsyncApp;

const DIVIDE: &str = "export function divide(a, b) {\n  if (b === 0) {\n    throw new Error(\"Division by zero\");\n  }\n  const round = value => Math.round(value);\n  return round(a / b);\n}\n\nexport function half(a) {\n  return divide(a, 2);\n}\n";

/// The files that the extension has numbers for.
pub(super) fn files(root: &Path) {
    let files = [
        ("src/divide.js", DIVIDE),
        (
            "src/text/trim.js",
            "export const trim = text => text.trim();\n",
        ),
        (
            "src/text/words.js",
            "export const words = text => text.split(' ');\n",
        ),
        ("lib/old/index.js", "old();\nolder();\n"),
        ("notes.md", "# Notes\n"),
    ];
    for (path, text) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

pub(super) fn launch(root: &Path) -> Launch {
    files(root);
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![root.join("notes.md").into()],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/coverage-view-fixture"),
        ],
    }
}

/// The rows of the view below the first one, with their totals.
fn rows(app: &Workbench) -> Vec<String> {
    (app.coverage.tree.rows.iter().skip(1))
        .map(|row| {
            let label = row.label.replace('\\', "/");
            let total = row.sums.map(|sums| format!(" {:.0}%", sums.total() * 100.));
            format!(
                "{}{label}{}",
                "  ".repeat(row.depth - 1),
                total.unwrap_or_default()
            )
        })
        .collect()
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
    // Go to a row with the keys, as a user would.
    let go_to = |cx: &mut AsyncApp, label: &str| {
        key(cx, "home");
        for _ in 0..40 {
            let at = view.read_with(cx, |app, _| {
                let tree = &app.coverage.tree;
                tree.rows[tree.position().unwrap()].label.clone()
            });
            if at == label {
                return;
            }
            key(cx, "down");
        }
        panic!("No row {label}");
    };
    let selected = |app: &Workbench, cx: &App| {
        let doc = app.tabs[app.active].doc().unwrap();
        let (a, b) = doc.current_selection(cx);
        ((a.line, a.character), (b.line, b.character))
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.coverage-view-fixture"));
    view.read_with(cx, |app, _| {
        assert!(app.coverage.tree.rows.is_empty() && !app.coverage.is_open());
    });

    // A run with coverage lists folders and files, each with its totals.
    command(cx, "testing.coverageAll");
    wait_for!(|app: &Workbench, _: &App| app.coverage.is_open() && !app.testing.running);
    let all = [
        "lib/old 0%",
        "  index.js 0%",
        "src 53%",
        "  divide.js 64%",
        "  text 38%",
        "    trim.js 100%",
        "    words.js 17%",
    ];
    view.read_with(cx, |app, _| {
        assert_eq!(rows(app), all);
        let top = &app.coverage.tree.rows[0].label;
        assert_eq!(Some(top.as_str()), root.file_name().unwrap().to_str());
    });
    draw(cx, "coverage-view");

    // The search hides the rows without a match.
    command(cx, coverage::VIEW);
    for name in ["f3", "w", "o", "r"] {
        key(cx, name);
    }
    draw(cx, "");
    command(cx, tree_find::MODE);
    draw(cx, "coverage-view-search");
    view.read_with(cx, |app, _| {
        let found = ["src 53%", "  text 38%", "    words.js 17%"];
        assert_eq!(rows(app), found);
    });
    key(cx, "escape");
    view.read_with(cx, |app, _| assert_eq!(rows(app), all));

    // The functions of a file are below it, also those inside each other.
    go_to(cx, "divide.js");
    key(cx, "right");
    wait_for!(|app: &Workbench, _: &App| rows(app).contains(&"    half".to_owned()));
    go_to(cx, "divide");
    key(cx, "right");
    view.read_with(cx, |app, _| {
        assert_eq!(
            rows(app)[3..7],
            [
                "  divide.js 64%",
                "    divide 71%",
                "      round 100%",
                "    half"
            ]
        );
    });
    go_to(cx, "round");
    key(cx, "enter");
    wait_for!(
        |app: &Workbench, cx: &App| app.active_path() == Some(&root.join("src/divide.js"))
            && app.coverage.probe(cx).is_some()
    );
    view.read_with(cx, |app, cx| {
        assert_eq!(selected(app, cx), ((4, 16), (4, 42)));
        // Only the line numbers have colors.
        assert_eq!(app.coverage.probe(cx).unwrap().1, 0);
        let hits = app
            .coverage
            .hits(app.tabs[app.active].editor().unwrap())
            .unwrap();
        let line = |row: usize| {
            let line = &hits.lines[&row];
            (line.covered, line.missing)
        };
        assert_eq!(
            [1, 2, 3, 5, 9].map(line),
            [
                (true, false),
                (true, true),
                (true, true),
                (true, false),
                (false, true)
            ]
        );
    });
    draw(cx, "coverage-view-lines");

    // The text gets colors too.
    key(cx, "cmd-;");
    key(cx, "cmd-shift-i");
    view.read_with(cx, |app, cx| {
        assert!(app.coverage.inline && app.coverage.probe(cx).unwrap().1 > 5);
    });
    // First a function that never ran, then what is in it.
    for line in [8, 9] {
        key(cx, "alt-f9");
        view.read_with(cx, |app, cx| assert_eq!(selected(app, cx).1.0, line));
    }
    key(cx, "shift-alt-f9");
    key(cx, "shift-alt-f9");
    view.read_with(cx, |app, cx| assert_eq!(selected(app, cx).1.0, 2));
    command(cx, coverage::TOOLBAR);
    wait_for!(
        |app: &Workbench, _: &App| app.settings.get("testing.coverageToolbarEnabled", "") == true
    );
    draw(cx, "coverage-view-toolbar");
    // "Hide Inline"
    click(cx, 489., 107.);
    view.read_with(cx, |app, cx| {
        assert_eq!(app.coverage.probe(cx).unwrap().1, 0);
    });

    // The mouse closes and opens a folder.
    for open in [false, true] {
        draw(cx, "");
        click(cx, 90., 460.);
        view.read_with(cx, |app, _| {
            assert_eq!(app.coverage.tree.rows[0].open, Some(open));
        });
    }

    // A file whose details can't be read says so.
    command(cx, coverage::VIEW);
    go_to(cx, "words.js");
    key(cx, "right");
    wait_for!(|app: &Workbench, _: &App| rows(app)
        .last()
        .is_some_and(|row| row == "      The extension could not load coverage for this file."));

    // The most covered comes first, and the window keeps this order.
    command(cx, coverage::SORT);
    view.read_with(cx, |app, _| {
        assert_eq!(app.choices[app.selected].title, "Sort by Location");
    });
    key(cx, "down");
    key(cx, "enter");
    view.read_with(cx, |app, _| {
        assert!(matches!(app.coverage.order, Order::Coverage));
        assert!(matches!(app.results.memory.coverage_order, Order::Coverage));
        assert_eq!(rows(app)[..2], ["src 53%", "  divide.js 64%"]);
        assert_eq!(rows(app).last().unwrap(), "  index.js 0%");
    });
    draw(cx, "coverage-view-sorted");
    command(cx, coverage::COLLAPSE);
    view.read_with(cx, |app, _| assert_eq!(app.coverage.tree.rows.len(), 1));

    // One test shows its files, and a click on its name chooses another.
    command(cx, coverage::FILTER);
    for ch in ["t", "r", "i", "m", "enter"] {
        key(cx, ch);
    }
    view.read_with(cx, |app, _| {
        let tree = &app.coverage.tree;
        assert_eq!(app.coverage.filtered_test().unwrap().label, "trims text");
        assert!(tree.rows.iter().all(|row| row.sums.is_none()));
        assert!(matches!(&tree.rows[0].kind, Kind::Folder(path) if path.ends_with("text")));
    });
    command(cx, coverage::COLLAPSE);
    command(cx, coverage::VIEW);
    key(cx, "home");
    key(cx, "right");
    view.read_with(cx, |app, _| assert_eq!(rows(app), ["trim.js", "words.js"]));
    draw(cx, "coverage-view-test");
    command(cx, coverage::CLEAR_FILTER);
    wait_for!(|app: &Workbench, cx: &App| app.coverage.probe(cx).is_some());

    // Explorer has the totals too, until its setting is off.
    command(cx, "explorer");
    view.read_with(cx, |app, cx| {
        let shown = |path: &str| app.coverage_badge(&root.join(path), cx).is_some();
        assert!(shown("src") && shown("src/divide.js") && !shown("notes.md"));
    });
    draw(cx, "coverage-view-explorer");
    command(cx, coverage::EXPLORER);
    wait_for!(|app: &Workbench, cx: &App| app.coverage_badge(&root.join("src"), cx).is_none());

    // Test Results closes the coverage and opens it again.
    let row = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                use crate::workbench::test_results::{Kind, Spot};
                let rows = &app.results.tree.rows;
                let row = rows.iter().find(|row| row.kind == Kind::Coverage).unwrap();
                app.pick_result(Spot::Panel, &row.key.clone(), w, cx);
            })
            .unwrap();
    };
    row(cx);
    wait_for!(|app: &Workbench, cx: &App| !app.coverage.is_open()
        && app.coverage.probe(cx).is_none()
        && app.coverage.tree.rows.is_empty());
    draw(cx, "coverage-view-closed");
    row(cx);
    wait_for!(|app: &Workbench, _: &App| app.coverage.is_open());
    view.read_with(cx, |app, _| {
        assert_eq!(app.sidebar, Sidebar::Testing);
        assert_eq!(rows(app).len(), 7);
    });
    key(cx, "cmd-;");
    key(cx, "cmd-shift-l");
    wait_for!(|app: &Workbench, _: &App| app.testing.history_size == 2
        && app.coverage.is_open()
        && !app.testing.running);
    println!(
        "Verified folders, files and functions of test coverage, their order, one test, line and text colors, the toolbar, Explorer and closing coverage."
    );
}
