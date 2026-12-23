//! Real Code - OSS diagnostic publications and Quick Fixes in a disposable workspace.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let extension = root.with_file_name("problems-fixture");
    fs::create_dir(&extension).unwrap();
    fs::write(file, "😀 wrong target\n").unwrap();
    fs::write(root.join("a.txt"), "other issue\n").unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"problems","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"commands":[
            {"command":"problemsFixture.more","title":"Add marker"},
            {"command":"problemsFixture.bulk","title":"Publish many markers"},
            {"command":"problemsFixture.clear","title":"Clear markers"}
        ]}
    }"#,
    )
    .unwrap();
    fs::write(extension.join("extension.cjs"), r#"
const vscode = require('vscode');
exports.activate = async context => {
  const root = vscode.workspace.workspaceFolders[0].uri;
  const file = name => vscode.Uri.joinPath(root, name);
  const notes = await vscode.workspace.openTextDocument(file('notes.txt'));
  const diagnostics = vscode.languages.createDiagnosticCollection('fixture');
  let warningCount = 48;
  function mark(start, end, message, severity, source, line = 0) {
    const d = new vscode.Diagnostic(new vscode.Range(line, start, line, end), message, severity);
    d.source = source;
    return d;
  }
  function word(text, message, severity, source) {
    const offset = notes.getText().indexOf(text);
    if (offset < 0) throw new Error('Missing fixture word ' + text);
    const { line, character } = notes.positionAt(offset);
    return mark(character, character + text.length, message, severity, source, line);
  }
  const level = vscode.DiagnosticSeverity;
  const warnings = [
    mark(0, 5, 'Unused reference', level.Warning, 'lint'),
    mark(6, 11, 'Consider a shorter name', level.Information, 'indexer')
  ];
  diagnostics.set([
    [file('notes.txt'), [
      word('wrong', 'Wrong spelling', level.Error, 'lint rules'),
      word('target', 'Reference to target', level.Information, 'indexer')
    ]],
    [file('a.txt'), warnings]
  ]);
  context.subscriptions.push(diagnostics,
    vscode.commands.registerCommand('problemsFixture.more', () => {
      diagnostics.set(file('a.txt'), [...warnings, mark(6, 11, 'Additional error', level.Error, 'lint')]);
    }),
    vscode.commands.registerCommand('problemsFixture.bulk', () => {
      diagnostics.set(file('a.txt'), Array.from({ length: warningCount++ }, (_, i) =>
        mark(0, 5, 'Warning ' + i, level.Warning, 'lint')));
    }),
    vscode.commands.registerCommand('problemsFixture.clear', () => diagnostics.clear()),
    vscode.languages.registerCodeActionsProvider('plaintext', {
      provideCodeActions(doc, range) {
        if (doc.getText(range) !== 'wrong') return [];
        const fix = new vscode.CodeAction('Correct selected word', vscode.CodeActionKind.QuickFix);
        fix.edit = new vscode.WorkspaceEdit();
        fix.edit.replace(doc.uri, range, 'fixed');
        return [fix];
      }
    }));
};
"#).unwrap();
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![file.to_owned().into()],
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let count =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.problem_view.rows.indices.len());
    let file = root.join("notes.txt");
    let other = root.join("a.txt");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.problems.len() == 4);
    key(cx, "cmd-shift-m");
    draw(cx, "problems");
    view.read_with(cx, |app, _| {
        assert!(app.bottom_visible && app.bottom == Bottom::Problems);
        assert_eq!(app.problem_view.rows.counts, [1, 1, 2]);
        assert_eq!(app.problem_view.tree.selected, Some(1));
        let tree = &app.problem_view.tree;
        assert_eq!(tree.rows.len(), 6);
        for row in [0, 3] {
            assert!(matches!(
                tree.rows[row],
                problems::Row::File {
                    count: 2,
                    expanded: true,
                    ..
                }
            ));
        }
        let error = &app.problems[tree.marker(1).unwrap()];
        assert_eq!(
            error.model_version_id,
            Some(app.tabs[0].doc().unwrap().version)
        );
    });
    // File headers can be selected without opening a document. A stale
    // marker click must not be retargeted at the row exposed by a collapse.
    let before_fold = view.read_with(cx, |app, _| app.problem_view.generation);
    key(cx, "left");
    key(cx, "left");
    draw(cx, "problems-collapsed");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let panel = &app.problem_view;
            assert_eq!(panel.tree.selected, Some(0));
            assert_eq!(panel.tree.rows.len(), 4);
            assert_eq!((panel.rows.total(), panel.filtered()), (4, None));
            app.run_on_problem(before_fold, 1, problems::OPEN, w, cx);
            assert_eq!(app.problem_view.tree.rows.len(), 4);
        })
        .unwrap();
    key(cx, "cmd-.");
    assert!(view.read_with(cx, |app, _| app.picker.is_none()));
    // F8 starts at the cursor of the editor, whatever the list shows.
    let selected = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let editor = app.tabs[app.active].editor().unwrap().read(cx);
            let path = app.active_path().unwrap().to_owned();
            (path, editor.selected_text().to_string())
        })
    };
    for (path, text) in [(&file, "wrong"), (&file, "target"), (&other, "other")] {
        key(cx, "f8");
        assert_eq!(selected(cx), (path.clone(), text.to_owned()));
    }
    command(cx, "problems");
    command(cx, problems::COLLAPSE);
    key(cx, "f8");
    assert_eq!(selected(cx), (other.clone(), "issue".to_owned()));
    let rows = view.read_with(cx, |app, _| app.problem_view.tree.rows.len());
    assert_eq!(rows, 2);
    command(cx, "problems");
    key(cx, "home");
    key(cx, "right");
    key(cx, "right");
    key(cx, "enter");
    assert_eq!(
        view.read_with(cx, |app, _| app.active_path().map(Path::to_owned)),
        Some(file.clone())
    );
    command(cx, problems::EXPAND);
    key(cx, "cmd-f");
    view.downgrade()
        .update_in(cx, |app, w, cx| assert_eq!(app.binding_focus(w, cx), 1))
        .unwrap();
    key(cx, "z");
    assert_eq!(count(cx), 0);
    draw(cx, "problems-empty");
    key(cx, "escape");
    assert_eq!(count(cx), 4);
    key(cx, "w");
    key(cx, "r");
    assert_eq!(count(cx), 1);
    let old = view.read_with(cx, |app, cx| {
        assert!(matches!(
            app.problem_view.tree.rows[0],
            problems::Row::File { count: 1, .. }
        ));
        let filtered = app.problem_view.filtered();
        assert_eq!(filtered.as_deref(), Some("Showing 1 of 4"));
        assert_eq!(
            app.tabs[0]
                .editor()
                .unwrap()
                .read(cx)
                .diagnostics()
                .unwrap()
                .len(),
            2
        );
        app.problem_view.generation
    });
    key(cx, "down");
    command(cx, problems::ERRORS);
    assert_eq!(count(cx), 0);
    command(cx, problems::RESET);
    command(cx, problems::ACTIVE);
    assert_eq!(count(cx), 2);
    command(cx, problems::INFO);
    assert_eq!(count(cx), 1);
    draw(cx, "problems-active");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.run_on_problem(old, 1, problems::OPEN, w, cx);
            assert!(app.problem_view.focus.is_focused(w));
            assert!(app.open_file(&other, None, w, cx));
            assert_eq!(app.problem_view.rows.indices.len(), 1);
            let shown = &app.problems[app.problem_view.rows.indices[0]];
            assert_eq!(shown.severity, "warn");
            assert_eq!(shown.path, other);
            app.activate(app.index(&file).unwrap(), w, cx);
        })
        .unwrap();
    command(cx, problems::RESET);
    command(cx, "problems");
    view.read_with(cx, |app, _| app.execute("problemsFixture.more"));
    wait_until!(view, cx, |app: &Workbench, _: &App| app.problems.len() == 5);
    assert_eq!(
        view.read_with(cx, |app, _| app.problem_view.tree.selected),
        Some(5)
    );
    key(cx, "home");
    key(cx, "right");
    key(cx, "down");
    key(cx, "enter");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.active_path(), Some(other.as_path()));
        assert_eq!(
            app.tabs[app.active]
                .editor()
                .unwrap()
                .read(cx)
                .selected_text(),
            "other"
        );
    });
    // The worst problem of a file comes first, so the way back leads to the
    // end of the last file.
    for expected in ["target", "wrong"] {
        key(cx, "shift-f8");
        assert_eq!(selected(cx), (file.clone(), expected.to_owned()));
    }
    command(cx, "problems");
    draw(cx, "problems-updated");
    let list = view.read_with(cx, |app, _| *app.problem_view.bounds.last().unwrap());
    click(
        cx,
        f32::from(list.left()) + 70.,
        f32::from(list.top()) + 11.,
    );
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_path(), Some(file.as_path()));
        assert_eq!(app.problem_view.tree.rows.len(), 4);
    });
    key(cx, "enter");
    draw(cx, "");
    click(
        cx,
        f32::from(list.left()) + 70.,
        f32::from(list.top()) + 33.,
    );
    assert_eq!(
        view.read_with(cx, |app, _| app.active_path().map(Path::to_owned)),
        Some(other)
    );
    key(cx, "end");
    key(cx, "up");
    key(cx, "cmd-.");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.picker.is_some()
        && app
            .choices
            .first()
            .is_some_and(|choice| choice.title == "Correct selected word"));
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs[0]
        .doc()
        .is_some_and(
            |doc| doc.dirty() && doc.text.as_ref() == "😀 fixed target\n"
        ));
    assert_eq!(fs::read_to_string(&file).unwrap(), "😀 wrong target\n");
    // The old marker still round-trips after the same-length replacement.
    // It must no longer trigger a provider request against the new text.
    command(cx, "problems");
    view.read_with(cx, |app, _| {
        let panel = &app.problem_view;
        let marker = &app.problems[panel.tree.marker(panel.tree.selected.unwrap()).unwrap()];
        assert_eq!(marker.message, "Wrong spelling");
        assert_ne!(
            marker.model_version_id.unwrap(),
            app.tabs[0].doc().unwrap().version
        );
    });
    key(cx, "cmd-.");
    view.read_with(cx, |app, _| {
        assert!(app.picker.is_none());
        assert!(
            app.toast
                .as_ref()
                .is_some_and(|(level, text)| level == "warn" && text.contains("out of date"))
        );
        app.execute("problemsFixture.bulk");
    });

    // Scrolling away from the current selection must survive a real publication.
    wait_until!(view, cx, |app: &Workbench, _: &App| app.problems.len()
        == 50);
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert_eq!(app.problem_view.tree.selected, Some(1));
        app.problem_view
            .scroll
            .scroll_to_item(40, ScrollStrategy::Bottom);
    });
    draw(cx, "");
    let offset = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.problem_view.scroll.0.borrow().base_handle.offset().y
        })
    };
    let previous = offset(cx);
    assert!(previous < px(0.));
    view.read_with(cx, |app, _| app.execute("problemsFixture.bulk"));
    wait_until!(view, cx, |app: &Workbench, _: &App| app.problems.len()
        == 51);
    draw(cx, "");
    assert_eq!(offset(cx), previous);

    view.read_with(cx, |app, _| app.execute("problemsFixture.clear"));
    wait_until!(view, cx, |app: &Workbench, _: &App| app.problems.is_empty());
    view.read_with(cx, |app, cx| {
        assert!(
            app.problem_view.rows.indices.is_empty()
                && app.problem_view.tree.rows.is_empty()
                && app.problem_view.tree.selected.is_none()
        );
        assert!(
            app.tabs[0]
                .editor()
                .unwrap()
                .read(cx)
                .diagnostics()
                .unwrap()
                .is_empty()
        );
    });
    println!(
        "Verified file groups, collapse and expansion, filtered Problems, active-file updates, keyboard and mouse navigation, selection and scrolling across publications, versioned Quick Fixes and provider cleanup."
    );
}
