//! The help for fields that find or filter something, the help that
//! extensions bring for their views and editors, and what a filter leaves.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("helps");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("main.txt"), "one\ntwo\nthree\n").unwrap();
    fs::write(base.join("main.board"), "").unwrap();
    let extension = root.with_file_name("helps-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"rows","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "enabledApiProposals":["contribAccessibilityHelpContent"],
        "main":"./extension.cjs","activationEvents":["*"],"contributes":{
            "commands":[{"command":"rows.add","title":"Rows: Add"},{"command":"rows.sort","title":"Rows: Sort"}],
            "keybindings":[{"command":"rows.add","key":"ctrl+alt+b"}],
            "views":{"explorer":[
                {"id":"rows.list","name":"Rows","accessibilityHelpContent":"%list.help%"},
                {"id":"rows.plain","name":"Plain Rows"}]},
            "customEditors":[{"viewType":"rows.board","displayName":"Board",
                "accessibilityHelpContent":"Move a card with the arrow keys.",
                "selector":[{"filenamePattern":"*.board"}]}]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("package.nls.json"),
        r##"{"list.help":"# Rows\nAdd one<keybinding:rows.add>.\n\n## Order\nSort them <keybinding:rows.sort>, or see [more](https://example.com/rows)."}"##,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const vscode = require('vscode');
const { commands, languages, window, workspace, Diagnostic, Range, TreeItem, Uri } = vscode;
exports.activate = context => {
  const rows = { getTreeItem: name => new TreeItem(name), getChildren: name => name ? [] : ['first', 'second'] };
  const problems = languages.createDiagnosticCollection('rows');
  const file = Uri.joinPath(workspace.workspaceFolders[0].uri, 'main.txt');
  problems.set(file, ['Row is odd', 'Row is long', 'Name is odd'].map((text, line) => new Diagnostic(new Range(line, 0, line, 2), text)));
  const output = window.createOutputChannel('Rows');
  output.append('red apple\ngreen apple\nred brick\n');
  context.subscriptions.push(problems, output,
    window.registerTreeDataProvider('rows.list', rows), window.registerTreeDataProvider('rows.plain', rows),
    window.registerCustomEditorProvider('rows.board', {
      resolveCustomTextEditor(document, panel) { panel.webview.html = '<p>Cards</p>'; } }),
    commands.registerCommand('rows.add', () => {}), commands.registerCommand('rows.sort', () => {}),
    commands.registerCommand('rows.output', () => output.show()),
    commands.registerCommand('rows.more', () => output.append('red wine\n')),
    commands.registerCommand('rows.page', () => {
      const panel = window.createWebviewPanel('rows.page', 'Page', 1, { enableFindWidget: true });
      panel.webview.html = '<p>word and word</p>';
    }));
};
",
    )
    .unwrap();
    let file = base.join("main.txt");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![extension],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("helps");
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
            draw(cx, "");
        }
    };
    let execute = |cx: &mut AsyncApp, id: &str| {
        view.read_with(cx, |app, _| app.execute(id));
    };
    let said = |cx: &mut AsyncApp| view.update(cx, |app, _| app.signals.said());
    // The title and the text of what is shown.
    let read = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let shown = app.accessible_view()?;
            Some((shown.title, shown.editor.read(cx).text().to_string()))
        })
    };
    let provider = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| app.accessible_provider().map(str::to_owned))
    };
    let types = |cx: &mut AsyncApp, field: &Entity<InputState>, text: &str| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.focus(&field.focus_handle(cx), cx);
                field.update(cx, |field, cx| field.replace_all(text.to_owned(), w, cx));
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let has_keys = |cx: &mut AsyncApp, field: &Entity<InputState>| {
        view.downgrade()
            .update_in(cx, |_, w, cx| field.focus_handle(cx).is_focused(w))
            .unwrap()
    };
    let help_key = match cfg!(target_os = "macos") {
        true => "⌥F1",
        false => "Alt+F1",
    };
    let hint = |name: &str| format!("{name}. Press {help_key} for help.");

    wait_for!(|app: &Workbench, _: &App| {
        app.is_loaded("fixture.rows") && app.problems.len() == 3 && app.active_path().is_some()
    });
    view.update(cx, |app, cx| {
        app.write_preference(false, signals::READER, json!("on"), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    draw(cx, "");
    said(cx);

    // The help of an extension for its view has the keys that count now.
    let focused = |id: &'static str| {
        move |app: &Workbench, _: &App| {
            let keys = app.view_context().into_iter();
            keys.collect::<Vec<_>>()
                .contains(&("focusedView".into(), id.into()))
        }
    };
    execute(cx, "rows.list.focus");
    wait_for!(focused("rows.list"));
    draw(cx, "");
    assert!(said(cx).contains(&hint("Rows")));
    press(cx, &["alt-f1"]);
    draw(cx, "own-help");
    let (title, help) = read(cx).unwrap();
    assert_eq!(title, "Rows Help");
    assert!(help.starts_with("# Rows\nAdd one ("), "{help}");
    assert!(!help.contains("Add one (no key)"), "{help}");
    assert!(
        help.contains("## Order\nSort them (no key), or see [more](https://example.com/rows)."),
        "{help}"
    );
    assert!(help.contains("- Close it: "), "{help}");
    assert!(!help.contains("No more hints"), "{help}");
    assert_eq!(provider(cx).as_deref(), Some("rows.list"));

    // Its command without a key can get one.
    press(cx, &["alt-k"]);
    let titles = view.read_with(cx, |app, _| {
        let rows = app.choices.iter();
        rows.map(|row| row.title.to_string()).collect::<Vec<_>>()
    });
    assert_eq!(titles, ["Rows: Sort"]);
    press(cx, &["enter"]);
    view.read_with(cx, |app, cx| {
        let Some(Tab::Shortcuts(page)) = app.tabs.get(app.active) else {
            panic!("no page with shortcuts")
        };
        assert_eq!(page.query.read(cx).value(), "@command:rows.sort");
    });
    assert!(read(cx).is_none());
    command(cx, "close");

    // A view without a help has the one of the editor, and who knows the help
    // of a view doesn't hear about it again.
    execute(cx, "rows.plain.focus");
    wait_for!(focused("rows.plain"));
    draw(cx, "");
    said(cx);
    execute(cx, "rows.list.focus");
    wait_for!(focused("rows.list"));
    draw(cx, "");
    let words = said(cx);
    assert!(!words.contains(&hint("Rows")), "{words:?}");

    // The same for an editor.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&base.join("main.board"), None, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        let tab = app.tabs.get(app.active);
        tab.and_then(Tab::custom_editor) == Some("rows.board")
    });
    command(cx, "workbench.action.focusActiveEditorGroup");
    assert!(said(cx).contains(&hint("Board")));
    command(cx, "editor.action.accessibilityHelp");
    let (title, help) = read(cx).unwrap();
    assert_eq!(title, "Board Help");
    assert!(
        help.starts_with("Move a card with the arrow keys.\n\n## This help"),
        "{help}"
    );
    press(cx, &["escape"]);
    command(cx, "close");

    // Find in a page of an extension.
    execute(cx, "rows.page");
    wait_for!(|app: &Workbench, _: &App| {
        let tab = app.tabs.get(app.active);
        tab.and_then(Tab::pane).is_some_and(|pane| pane.searchable)
    });
    draw(cx, "");
    said(cx);
    command(cx, webviews::FIND);
    assert!(said(cx).contains(&hint("Find in the Page")));
    press(cx, &["alt-f1"]);
    assert_eq!(read(cx).unwrap().0, "Find in the Page Help");
    assert_eq!(provider(cx).as_deref(), Some("webviewFindHelp"));
    press(cx, &["escape"]);
    assert!(
        view.downgrade()
            .update_in(cx, |app, w, cx| app.finds_in_page(w, cx))
            .unwrap()
    );
    press(cx, &["escape"]);
    command(cx, "close");

    // The filter of Problems says how many are left.
    command(cx, problems::VIEW);
    said(cx);
    command(cx, problems::FILTER);
    assert!(said(cx).contains(&hint("Filter of Problems")));
    let field = view.read_with(cx, |app, _| app.problem_view.query.clone());
    types(cx, &field, "is odd");
    assert_eq!(said(cx), ["2 results"]);
    types(cx, &field, "!is odd");
    assert_eq!(said(cx), ["1 result"]);
    types(cx, &field, "blue");
    assert_eq!(said(cx), ["No results"]);
    press(cx, &["alt-f1"]);
    draw(cx, "problem-filter-help");
    let (title, help) = read(cx).unwrap();
    assert_eq!(title, "Filter of Problems Help");
    assert!(help.contains("- Go to the list: Ctrl+") || cfg!(target_os = "macos"));
    assert_eq!(provider(cx).as_deref(), Some("problemsFilterHelp"));
    press(cx, &["escape"]);
    assert!(has_keys(cx, &field));
    press(cx, &["escape"]);

    // So does the one of Output, but not for lines that come later.
    execute(cx, "rows.output");
    wait_for!(|app: &Workbench, cx: &App| {
        let editor = app.channels.editor.as_ref();
        editor.is_some_and(|editor| editor.read(cx).text().to_string().contains("brick"))
    });
    draw(cx, "");
    let field = view.read_with(cx, |app, _| app.channels.query.clone());
    said(cx);
    types(cx, &field, "red");
    let words = said(cx);
    assert!(words.contains(&"2 lines".to_owned()), "{words:?}");
    assert!(words.contains(&hint("Filter of Output")), "{words:?}");
    execute(cx, "rows.more");
    wait_for!(|app: &Workbench, cx: &App| {
        let editor = app.channels.editor.as_ref();
        editor.is_some_and(|editor| editor.read(cx).text().to_string().contains("wine"))
    });
    draw(cx, "");
    assert_eq!(said(cx), Vec::<String>::new());
    types(cx, &field, "green");
    assert_eq!(said(cx), ["1 line"]);
    press(cx, &["alt-f1"]);
    assert_eq!(read(cx).unwrap().0, "Filter of Output Help");
    assert_eq!(provider(cx).as_deref(), Some("outputFindHelp"));
    press(cx, &["escape"]);
    assert!(has_keys(cx, &field));
    press(cx, &["escape"]);

    // Find in a terminal. The hints of all these fields have one setting.
    command(cx, "terminalNew");
    wait_for!(|app: &Workbench, _: &App| app.active_terminal().is_some());
    said(cx);
    command(cx, "workbench.action.terminal.focusFind");
    assert!(said(cx).contains(&hint("Find in the Terminal")));
    press(cx, &["alt-f1"]);
    draw(cx, "terminal-find-help");
    assert_eq!(read(cx).unwrap().0, "Find in the Terminal Help");
    assert_eq!(provider(cx).as_deref(), Some("terminalFindHelp"));
    command(cx, "editor.action.accessibleViewDisableHint");
    let find = "accessibility.verbosity.find";
    view.read_with(cx, |app, _| assert_eq!(app.settings.get(find, ""), false));
    press(cx, &["escape"]);
    command(cx, "workbench.action.terminal.hideFind");
    said(cx);
    command(cx, "workbench.action.terminal.focusFind");
    let words = said(cx);
    assert!(!words.contains(&hint("Find in the Terminal")), "{words:?}");

    println!(
        "Verified the help of extensions for their views and editors with its keys, the help for find in pages and terminals and for the filters of Problems and Output, and what a screen reader says about the rows that a filter leaves."
    );
}
