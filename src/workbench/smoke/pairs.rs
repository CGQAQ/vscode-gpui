//! Brackets and quotes that close themselves at every cursor, and the keys that
//! type over them or delete them.
use super::*;
use document::Ranges;
use gpui::{AsyncApp, InputHandler as _};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("pairs");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("main.js"), "start\n").unwrap();
    fs::write(base.join("main.rs"), "start\n").unwrap();
    fs::write(base.join("book.cells"), "start").unwrap();
    let extension = root.with_file_name("pairs-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"pairs","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"notebooks":[
            {"type":"cells","displayName":"Cells","selector":[{"filenamePattern":"*.cells"}]}
        ]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { commands, window, workspace, NotebookCellData, NotebookCellKind, NotebookData } = require('vscode');
exports.activate = context => {
  let changes;
  context.subscriptions.push(
    workspace.onDidChangeTextDocument(event => {
      if (event.contentChanges.length) changes = event.contentChanges.map(change => [change.rangeOffset, change.rangeLength, change.text]);
    }),
    workspace.registerNotebookSerializer('cells', {
      deserializeNotebook: bytes => new NotebookData(
        [new NotebookCellData(NotebookCellKind.Code, Buffer.from(bytes).toString(), 'javascript')]),
      serializeNotebook: data => Buffer.from(data.cells[0].value),
    }),
    commands.registerCommand('pairs.ready', () => window.showInformationMessage('ready')),
    commands.registerCommand('pairs.changes', () => window.showInformationMessage(JSON.stringify(changes))),
    commands.registerCommand('pairs.type', async () => {
      await commands.executeCommand('type', { text: 'f(a, [1], "x")' });
      window.showInformationMessage('typed');
    }));
};
"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.js").into()],
        extensions: vec![extension],
    }
}

pub(super) fn editor(app: &Workbench) -> &Entity<EditorState> {
    app.tabs[app.active].editor().unwrap()
}

pub(super) fn shown(state: &EditorState) -> String {
    let mut text = state.text().to_string();
    let mut ranges = state.selections();
    ranges.sort_by_key(|(range, _)| range.start);
    for (range, _) in ranges.into_iter().rev() {
        if range.is_empty() {
            text.insert(range.start, '|');
        } else {
            text.insert(range.end, '›');
            text.insert(range.start, '‹');
        }
    }
    text
}

/// Text with cursors as `|` and selections as `‹…›`.
pub(super) fn parse(marked: &str) -> (String, Ranges) {
    let (mut text, mut ranges) = (String::new(), vec![]);
    for c in marked.chars() {
        match c {
            '|' | '‹' => ranges.push((text.len()..text.len(), false)),
            '›' => ranges.last_mut().unwrap().0.end = text.len(),
            c => text.push(c),
        }
    }
    (text, ranges)
}

/// Let an input method show some text and end with another one.
pub(super) fn compose(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp, &str),
    preview: &'static str,
    end: Option<&'static str>,
) {
    for step in 0..2 {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = editor(app).clone();
                let mut input = typing::interceptor(&editor, cx.weak_entity(), Default::default());
                w.defer(cx, move |w, cx| match (step, end) {
                    (0, _) => input.replace_and_mark_text_in_range(None, preview, None, w, cx),
                    (_, Some(end)) => input.replace_text_in_range(None, end, w, cx),
                    (_, None) => input.unmark_text(w, cx),
                });
            })
            .unwrap();
        draw(cx, "");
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
    macro_rules! ask {
        ($id:literal) => {{
            view.update(cx, |app, _| {
                app.toast = None;
                app.send(json!({"type":"command","id":$id,"args":[]}));
            });
            wait_for!(|app: &Workbench, _: &App| app.toast.is_some());
            draw(cx, "");
            view.read_with(cx, |app, _| app.toast.clone().unwrap().1)
        }};
    }
    let base = root.with_file_name("pairs");
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, marked: &str| {
        let (text, ranges) = parse(marked);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                editor(app).clone().update(cx, |state, cx| {
                    state.replace_all(text, w, cx);
                    state.set_selections(ranges, cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let look = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| shown(editor(app).read(cx)));
    let keys = |cx: &mut AsyncApp, list: &[&'static str]| {
        for name in list {
            key(cx, name);
        }
        draw(cx, "");
    };
    let check = |cx: &mut AsyncApp, before: &str, list: &[&'static str], after: &str| {
        write(cx, before);
        keys(cx, list);
        assert_eq!(look(cx), after, "{before:?} {list:?}");
    };

    wait_for!(|app: &Workbench, cx: &App| app.is_loaded("fixture.pairs")
        && app
            .active_path()
            .is_some_and(|path| path.ends_with("main.js"))
        && editor(app).read(cx).text().len() == 6);
    run(cx, "workbench.action.focusActiveEditorGroup");
    // The extension only hears of changes after its start.
    assert_eq!(ask!("pairs.ready"), "ready");

    // Every cursor gets a closing bracket and can type over it.
    check(cx, "a|\nb|\nc|", &["("], "a(|)\nb(|)\nc(|)");
    assert_eq!(
        ask!("pairs.changes"),
        r#"[[5,0,"()"],[3,0,"()"],[1,0,"()"]]"#
    );
    keys(cx, &["x"]);
    assert_eq!(look(cx), "a(x|)\nb(x|)\nc(x|)");
    draw(cx, "pairs");
    keys(cx, &["cmd-z"]);
    assert_eq!(look(cx), "a(|)\nb(|)\nc(|)");
    keys(cx, &["cmd-z"]);
    assert_eq!(look(cx), "a|\nb|\nc|");
    keys(cx, &["cmd-shift-z"]);
    assert_eq!(look(cx), "a(|)\nb(|)\nc(|)");
    check(cx, "a|\nb|", &["(", "x", ")", ";"], "a(x);|\nb(x);|");
    check(cx, "|", &["[", "{", "x", "}", "]"], "[{x}]|");
    // Undoing something inside a pair does not make the editor forget it.
    check(cx, "a|\nb|", &["(", "x", "cmd-z", ")"], "a()|\nb()|");
    check(cx, "a|", &["(", "x", "cmd-z", "backspace"], "a|");
    check(cx, "a|", &["(", "backspace", "cmd-z", "x"], "a(x|)");
    // One cursor in front of a word keeps the others from getting a pair.
    check(cx, "|\n|a", &["("], "(|\n(|a");
    // The editor forgets a bracket that the cursor has left.
    check(cx, "|", &["(", "right", "left", ")"], "()|)");
    check(cx, "|", &["(", "right", "left", "backspace"], "|)");
    // Deleting the first half takes the other one along.
    check(cx, "a|\nb|", &["(", "backspace"], "a|\nb|");
    check(
        cx,
        "a|\nb|",
        &["(", "x", "backspace", "backspace"],
        "a|\nb|",
    );
    keys(cx, &["cmd-z"]);
    assert_eq!(look(cx), "a(|)\nb(|)");
    write(cx, "a |");
    keys(cx, &["("]);
    run(cx, "deleteWordLeft");
    assert_eq!(look(cx), "a |");

    // Quotes, comments and code inside strings.
    check(cx, "x = |;", &["'", "a", "'"], "x = 'a'|;");
    check(cx, "don|", &["'"], "don'|");
    check(cx, "x = \"abc|", &["\""], "x = \"abc\"|");
    check(cx, "// |", &["'"], "// '|");
    check(cx, "`$|`", &["{"], "`${|}`");
    check(cx, "|", &["/", "*", "*"], "/**| */");
    keys(cx, &["cmd-z"]);
    assert_eq!(look(cx), "/**|");
    // The indentation of a closing bracket's line does not suffer.
    check(cx, "{\n    |\n    |", &["}"], "{\n}|\n}|");

    // Text that an extension types gets no doubled brackets.
    write(cx, "|\n|");
    assert_eq!(ask!("pairs.type"), "typed");
    assert_eq!(look(cx), "f(a, [1], \"x\")|\nf(a, [1], \"x\")|");

    // Overtype mode still adds pairs. Other keys also replace a bracket.
    run(cx, typing::OVERTYPE);
    check(cx, "|abc", &["(", "x"], "(x|c");
    check(cx, "| bc", &["("], "(|) bc");
    check(cx, "| bc", &["(", ")", "x"], "()x|bc");
    check(cx, "| bc", &["(", "x"], "(x| bc");
    run(cx, typing::OVERTYPE);

    // What an input method ends with counts as typed.
    write(cx, "a |");
    compose(view, cx, &draw, "´", Some("'"));
    assert_eq!(look(cx), "a '|'");
    compose(view, cx, &draw, "'", None);
    assert_eq!(look(cx), "a ''|");
    compose(view, cx, &draw, "´", Some("é"));
    assert_eq!(look(cx), "a ''é|");

    // The settings, also for one language.
    set(cx, "editor.autoClosingOvertype", json!("always"));
    check(cx, "f(|)", &[")"], "f()|");
    check(cx, "'a\\|'", &["'"], "'a\\'|'");
    set(cx, "editor.autoClosingOvertype", json!("never"));
    check(cx, "|", &["(", ")"], "()|)");
    set(cx, "editor.autoClosingOvertype", json!("auto"));
    set(cx, "editor.autoClosingDelete", json!("always"));
    check(cx, "f(|)", &["backspace"], "f|");
    set(cx, "editor.autoClosingDelete", json!("never"));
    check(cx, "|", &["(", "backspace"], "|)");
    set(cx, "editor.autoClosingDelete", json!("auto"));
    set(
        cx,
        "[javascript]",
        json!({"editor.autoClosingBrackets": "never", "editor.autoClosingQuotes": "beforeWhitespace"}),
    );
    check(cx, "|", &["(", "'"], "('|'");
    check(cx, "|;", &["'"], "'|;");
    let path = base.join("main.rs");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, cx: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("main.rs"))
        && editor(app).read(cx).text().len() == 6);
    draw(cx, "");
    check(cx, "|\n|;", &["(", "\""], "(\"|\")\n(\"|\");");

    // An untitled file and a separate window have the same rules.
    run(cx, "new");
    wait_for!(|app: &Workbench, _: &App| app.active_path().is_none());
    draw(cx, "");
    check(cx, "|\n|", &["(", "x", ")"], "(x)|\n(x)|");
    let path = base.join("main.rs");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("main.rs")));
    write(cx, "|\n|");
    run(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    let press = |cx: &mut AsyncApp, name: &'static str| {
        window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(keystroke(name, cx), cx);
            })
            .unwrap();
    };
    let carets = vec![(0..0, false), (1..1, false)];
    input.update(cx, |state, cx| state.set_selections(carets, cx));
    for (name, after) in [
        ("(", "(|)\n(|)"),
        ("x", "(x|)\n(x|)"),
        ("backspace", "(|)\n(|)"),
        ("backspace", "|\n|"),
        ("[", "[|]\n[|]"),
        ("]", "[]|\n[]|"),
    ] {
        press(cx, name);
        assert_eq!(
            input.read_with(cx, |state, _| shown(state)),
            after,
            "{name}"
        );
    }
    wait_for!(|app: &Workbench, _: &App| app
        .tabs
        .iter()
        .filter_map(Tab::doc)
        .any(|doc| &*doc.text == "[]\n[]"));
    // Overtype mode is the same for all editors, also when pasting.
    run(cx, typing::OVERTYPE);
    input.update(cx, |state, cx| {
        state.set_selections(vec![(0..0, false)], cx)
    });
    cx.update(|cx| clipboard::put(gpui::ClipboardItem::new_string("cd".into()), cx));
    press(cx, "a");
    assert_eq!(input.read_with(cx, |state, _| shown(state)), "a|]\n[]");
    press(cx, "home");
    press(cx, "cmd-v");
    assert_eq!(input.read_with(cx, |state, _| shown(state)), "cd|\n[]");
    run(cx, typing::OVERTYPE);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(auxiliary::RESTORE), w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_none());

    // So does a cell of a notebook, which also indents its lines.
    set(cx, "[javascript]", json!({"editor.tabSize": 3}));
    let cell = |app: &Workbench| match app.tabs.get(app.active) {
        Some(Tab::Notebook(book)) => book.code().next().map(|(editor, _)| editor.clone()),
        _ => None,
    };
    let path = base.join("book.cells");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| cell(app).is_some());
    draw(cx, "");
    let cell = view.read_with(cx, |app, _| cell(app).unwrap());
    let place = |cx: &mut AsyncApp, marked: &str| {
        let (text, ranges) = parse(marked);
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.focus(&cell.focus_handle(cx), cx);
                cell.update(cx, |state, cx| {
                    state.replace_all(text, w, cx);
                    state.set_selections(ranges, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    for (before, list, after) in [
        ("a|\nb|", &["(", "x", ")"][..], "a(x)|\nb(x)|"),
        ("a|\nb|", &["(", "backspace"], "a|\nb|"),
        ("a|\nb|", &["(", "x", "cmd-z", "cmd-z"], "a|\nb|"),
        ("don|", &["'"], "don'|"),
        ("if (a) |", &["{", "enter", "b"], "if (a) {\n   b|\n}"),
        ("if (a) {\n   |", &["}"], "if (a) {\n}|"),
        ("|", &["tab", "x"], "   x|"),
    ] {
        place(cx, before);
        keys(cx, list);
        let shown = cell.read_with(cx, |state, _| shown(state));
        assert_eq!(shown, after, "{before:?} {list:?}");
    }
    draw(cx, "pairs-cell");
    println!(
        "Verified brackets, quotes and comments that close at every cursor, typing over them, deleting them, their settings, input methods, separate windows and notebook cells."
    );
}
