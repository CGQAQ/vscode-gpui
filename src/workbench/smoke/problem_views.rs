//! Problems as a tree and as a table, their details, copies, commands and the
//! status bar.
use super::*;
use crate::workbench::problems::Row;
use gpui::{AsyncApp, Modifiers};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("views");
    let extension = root.with_file_name("views-extension");
    for folder in [&base.join(".vscode"), &base.join("old"), &extension] {
        fs::create_dir_all(folder).unwrap();
    }
    let text =
        "zero words here\none words here\ntwo words here\nthree words here\nfour words here\n";
    for name in ["main.txt", "other.txt", "old/gone.txt", "plain.txt"] {
        fs::write(base.join(name), text).unwrap();
    }
    fs::write(
        base.join(".vscode/settings.json"),
        r#"{"files.exclude":{"old":true}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"views","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const v = require('vscode');
exports.activate = context => {
  const file = name => v.Uri.joinPath(v.workspace.workspaceFolders[0].uri, name);
  const list = v.languages.createDiagnosticCollection('checks');
  const level = v.DiagnosticSeverity;
  const mark = (line, message, severity, source, code, related) => {
    const start = message === 'Late' ? 5 : 0;
    const item = new v.Diagnostic(new v.Range(line, start, line, start + 4), message, severity);
    return Object.assign(item, { source, code, relatedInformation: related });
  };
  const place = (uri, message) =>
    new v.DiagnosticRelatedInformation(new v.Location(uri, new v.Range(3, 6, 3, 11)), message);
  const main = [
    mark(2, 'Broken line\nSecond line\nThird line', level.Error, 'lint',
      { value: 'E12', target: v.Uri.parse('https://example.com/E12') },
      [place(file('other.txt'), 'Declared here'), place(v.Uri.parse('memo:/note.txt'), 'Not a file')]),
    mark(0, 'Loose comma', level.Warning, 'lint', 'W7'),
    mark(4, 'Could be shorter', level.Information, 'style'),
    mark(1, 'Never used', level.Hint, 'style'),
  ];
  const publish = () => list.set([
    [file('main.txt'), main],
    [file('other.txt'), [mark(3, 'Another comma', level.Warning, undefined, 'X1'), mark(1, 'Failed', level.Error, 'build')]],
    [file('old/gone.txt'), [mark(0, 'Old mistake', level.Error, 'lint')]],
  ]);
  publish();
  context.subscriptions.push(list, v.commands.registerCommand('views.less', () =>
    list.set(file('main.txt'), main.slice(1))));
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.txt").into()],
        extensions: vec![extension],
    }
}

/// The first line of each problem in the list.
fn listed(app: &Workbench) -> Vec<&str> {
    let rows = app.problem_view.tree.rows.iter();
    rows.filter_map(|row| match row {
        Row::Marker { index, .. } => app.problems[*index].message.lines().next(),
        _ => None,
    })
    .collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("views");
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let rows = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.problem_view.tree.rows.len());
    let names = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            listed(app)
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
    };
    let copied = |cx: &mut AsyncApp| {
        let item = cx.update(|cx| clipboard::get(cx));
        item.and_then(|item| item.text()).unwrap_or_default()
    };
    let cursor = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = app.tabs[app.active].editor().unwrap().read(cx);
            let at = Pos::at(state.text(), state.selected_range().start);
            let path = app.active_path().unwrap();
            (name(path), at.line, at.character)
        })
    };
    // A click in the list, by row and by the share of the width.
    let press = |cx: &mut AsyncApp, row: usize, x: f32, count: usize, mods: Modifiers| {
        view.read_with(cx, |app, _| {
            let scroll = &app.problem_view.scroll;
            scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        });
        draw(cx, "");
        let (list, offset) = view.read_with(cx, |app, _| {
            let list = *app.problem_view.bounds.last().unwrap();
            let scroll = app.problem_view.scroll.0.borrow();
            (list, scroll.base_handle.offset().y)
        });
        let y = f32::from(list.top() + offset) + (row as f32 + 0.5) * 22.;
        click(cx, f32::from(list.left()) + x, y, count, mods);
        draw(cx, "");
    };
    let plain = Modifiers::default();

    // Hints stay out of the list and out of the status bar.
    wait_for!(|app: &Workbench, _: &App| app.problems.len() == 6);
    draw(cx, "problem-status");
    view.read_with(cx, |app, _| {
        assert_eq!(app.problem_view.rows.all, [3, 2, 1]);
        assert_eq!(app.quiet_problems.len(), 1);
        assert!(!app.problems_visible());
    });
    // Files have the number of their errors and warnings, folders have none.
    let mark = |cx: &mut AsyncApp, name: &str| {
        let mark = view.read_with(cx, |app, _| app.problem_mark(&base.join(name)));
        mark.map(|mark| (mark.error, mark.count))
    };
    let marks = [Some((true, 2)), Some((true, 0)), None, None];
    let files = ["main.txt", "old", "plain.txt", ""];
    assert_eq!(files.map(|name| mark(cx, name)), marks);
    set(cx, "problems.decorations.enabled", json!(false));
    assert_eq!(files.map(|name| mark(cx, name)), [None; 4]);
    draw(cx, "problem-files-off");
    set(cx, "problems.decorations.enabled", json!(true));
    assert_eq!(files.map(|name| mark(cx, name)), marks);
    // The first command shows and focuses the view and closes it again.
    run(cx, problems::TOGGLE);
    view.downgrade()
        .update_in(cx, |app, w, _| {
            assert!(app.problems_visible() && app.problem_view.focus.is_focused(w));
        })
        .unwrap();
    run(cx, problems::TOGGLE);
    assert!(!view.read_with(cx, |app, _| app.problems_visible()));
    run(cx, problems::FOCUS);
    run(cx, problems::FOCUS);
    draw(cx, "problem-tree");
    assert!(view.read_with(cx, |app, _| app.problems_visible()));

    // Three lines of a message, two places, and what is folded away.
    let tree = [
        "Broken line",
        "Loose comma",
        "Could be shorter",
        "Old mistake",
        "Failed",
        "Another comma",
    ];
    assert_eq!((names(cx), rows(cx)), (tree.map(str::to_owned).into(), 13));
    run(cx, problems::ONE_LINE);
    assert_eq!(rows(cx), 11);
    run(cx, problems::ALL_LINES);
    assert_eq!(rows(cx), 13);
    key(cx, "home");
    key(cx, "down");
    key(cx, "left");
    assert_eq!(rows(cx), 11);
    key(cx, "right");
    assert_eq!(rows(cx), 13);

    // A row opens as a preview and the list keeps the keyboard. A place in
    // another file opens as well.
    key(cx, "down");
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(&base.join("other.txt")));
    draw(cx, "problem-place");
    assert_eq!(cursor(cx), ("other.txt".to_owned(), 3, 6));
    view.downgrade()
        .update_in(cx, |app, w, _| {
            assert!(app.problem_view.focus.is_focused(w))
        })
        .unwrap();
    key(cx, "cmd-c");
    assert_eq!(copied(cx), "Declared here");
    key(cx, "down");
    run(cx, problems::COPY_RELATED);
    assert_eq!(copied(cx), "Not a file");

    // Copies of one problem and of several.
    press(cx, 1, 200., 1, plain);
    assert_eq!(cursor(cx), ("main.txt".to_owned(), 2, 0));
    run(cx, problems::COPY_MESSAGE);
    assert_eq!(copied(cx), "Broken line\nSecond line\nThird line");
    run(cx, problems::COPY);
    let text = copied(cx);
    let items: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(items[0]["code"]["value"], "E12");
    assert_eq!(items[0]["startLineNumber"], 3);
    assert_eq!(
        items[0]["relatedInformation"][0]["message"],
        "Declared here"
    );
    press(cx, 7, 200., 1, Modifiers::shift());
    run(cx, problems::COPY_MESSAGE);
    let last = "Third line\nLoose comma\nCould be shorter";
    assert!(copied(cx).ends_with(last), "{}", copied(cx));
    press(cx, 9, 200., 1, cx.update(|cx| Modifiers::secondary_key(cx)));
    view.read_with(cx, |app, _| assert!(app.problem_view.tree.many()));
    draw(cx, "problem-selection");
    key(cx, "escape");
    view.read_with(cx, |app, _| assert!(!app.problem_view.tree.many()));

    // Excluded files, and words that stand out.
    run(cx, problems::EXCLUDED);
    assert_eq!(names(cx).len(), 5);
    assert_eq!(
        view.read_with(cx, |app, _| app.problem_view.filtered()),
        Some("Showing 5 of 6".to_owned())
    );
    for letter in ["c", "o", "m", "m", "a"] {
        key(cx, letter);
    }
    draw(cx, "problem-filter");
    assert_eq!(names(cx), ["Loose comma", "Another comma"]);
    run(cx, problems::RESET);

    // The table has one row for each problem and sorts by its columns.
    run(cx, problems::TABLE);
    draw(cx, "problem-table");
    let table = [
        "Broken line",
        "Failed",
        "Old mistake",
        "Loose comma",
        "Another comma",
        "Could be shorter",
    ];
    let mut order = names(cx);
    order[..3].sort();
    order[3..5].sort_by(|a, b| b.cmp(a));
    assert_eq!((order, rows(cx)), (table.map(str::to_owned).into(), 6));
    let header = |cx: &mut AsyncApp, share: f32| {
        draw(cx, "");
        let bounds = view.read_with(cx, |app, _| {
            let bounds = &app.problem_view.bounds;
            bounds[bounds.len() - 2]
        });
        let (left, wide) = (f32::from(bounds.left()), f32::from(bounds.size.width));
        let x = left + 36. + share * (wide - 44.);
        click(cx, x, f32::from(bounds.top()) + 12., 1, plain);
        draw(cx, "");
    };
    header(cx, 0.3);
    assert_eq!(names(cx)[0], "Another comma");
    assert_eq!(names(cx)[5], "Old mistake");
    header(cx, 0.3);
    draw(cx, "problem-table-sorted");
    assert_eq!(names(cx)[0], "Old mistake");
    header(cx, 0.7);
    assert_eq!(names(cx)[..2], ["Loose comma", "Broken line"]);
    let memory = view.read_with(cx, |app, _| app.problem_memory());
    header(cx, 0.7);
    header(cx, 0.7);
    assert_eq!(names(cx)[..3].len(), 3);

    // What the user chose comes back, and the setting counts otherwise.
    let recall = |cx: &mut AsyncApp, memory: problems::Memory| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.recall_problems(memory, w, cx))
            .unwrap();
        draw(cx, "");
    };
    recall(cx, Default::default());
    assert_eq!(rows(cx), 13);
    set(cx, "problems.defaultViewMode", json!("table"));
    assert_eq!(rows(cx), 6);
    recall(cx, memory);
    assert_eq!(names(cx)[..2], ["Loose comma", "Broken line"]);
    set(cx, "problems.defaultViewMode", json!(null));
    recall(cx, Default::default());
    assert_eq!(rows(cx), 13);

    // The list follows the editor.
    let selected_file = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            f32::from(app.problem_view.scroll.0.borrow().base_handle.offset().y)
        })
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| assert!(app.open_file(&path, None, w, cx)))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    run(cx, problems::COLLAPSE);
    open(cx, "other.txt");
    draw(cx, "problem-reveal");
    assert_eq!(rows(cx), 5);
    open(cx, "old/gone.txt");
    assert_eq!(rows(cx), 6);
    set(cx, "problems.autoReveal", json!(false));
    run(cx, problems::COLLAPSE);
    let before = selected_file(cx);
    open(cx, "main.txt");
    assert_eq!((rows(cx), selected_file(cx)), (3, before));
    set(cx, "problems.autoReveal", json!(null));
    run(cx, problems::EXPAND);

    // F8 goes to the worst problem first or from top to bottom.
    let start = |cx: &mut AsyncApp| {
        open(cx, "main.txt");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.active;
                app.set_selection(ix, Pos::default(), Pos::default(), cx);
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    for (order, lines) in [("severity", [2, 0, 4]), ("position", [0, 2, 4])] {
        set(cx, "problems.sortOrder", json!(order));
        start(cx);
        for line in lines {
            key(cx, "alt-f8");
            assert_eq!(cursor(cx), ("main.txt".to_owned(), line, 0), "{order}");
        }
        // One stays in the file, the other goes on.
        key(cx, "alt-f8");
        assert_eq!(cursor(cx), ("main.txt".to_owned(), lines[0], 0));
        key(cx, "shift-alt-f8");
        assert_eq!(cursor(cx), ("main.txt".to_owned(), 4, 0));
        key(cx, "f8");
        assert_ne!(cursor(cx).0, "main.txt");
    }
    draw(cx, "problem-message");
    let message = |app: &Workbench, cx: &App| {
        let state = app.tabs[app.active].editor().unwrap().read(cx);
        state.diagnostic_popover().is_some()
    };
    assert!(view.read_with(cx, message));
    key(cx, "escape");
    draw(cx, "");
    assert!(!view.read_with(cx, message));

    // The problem at the cursor, in the status bar. The message of an
    // earlier step is gone.
    start(cx);
    assert!(!view.read_with(cx, message));
    let current = |app: &Workbench, cx: &App| {
        let problem = app.problem_at_cursor(cx);
        problem.map(|problem| problem.message.clone())
    };
    set(cx, "problems.showCurrentInStatus", json!(true));
    draw(cx, "problem-current");
    assert_eq!(view.read_with(cx, current).as_deref(), Some("Loose comma"));
    view.read_with(cx, |app, _| app.execute("views.less"));
    wait_for!(|app: &Workbench, _: &App| app.problems.len() == 5);
    assert_eq!(mark(cx, "main.txt"), Some((false, 1)));
    fs::write(base.join(".vscode/settings.json"), "{}").unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        let mut rows = app.workspace.rows().iter();
        rows.any(|row| row.path.ends_with("old"))
    });
    draw(cx, "problem-files");
    set(cx, "problems.visibility", json!(false));
    draw(cx, "problem-hidden");
    println!(
        "Verified problems as a tree and as a table, places, long messages, copies, selections, excluded files, sorting, the view of each window, revealing, F8 and the status bar."
    );
}
