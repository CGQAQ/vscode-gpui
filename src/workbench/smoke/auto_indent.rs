//! Indentation and brackets while typing: Enter, closing brackets, Tab on a
//! blank line, surrounding, moved lines, Reindent Lines and the rules of an
//! extension that change while it runs.
use super::*;
use gpui::AsyncApp;

pub(super) fn prepare(root: &Path, launch: &mut Launch) {
    launch.extensions =
        vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/language-rules-fixture")];
    fs::write(root.join("block.ts"), "function f() {}\n").unwrap();
    fs::write(root.join("note.gpuirules"), "a open").unwrap();
}

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = root.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&path, Some(Pos::default()), w, cx));
                let editor = app.tabs[app.active].doc().unwrap().editor.clone();
                w.focus(&editor.focus_handle(cx), cx);
                editor
            })
            .unwrap()
    };
    let keys = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
    };
    // The selection is written as "|", or as "<" and ">".
    let shown = |editor: &Entity<EditorState>, cx: &App| {
        let state = editor.read(cx);
        let mut text = state.value().to_string();
        for (range, _) in state.selections().into_iter().rev() {
            if range.is_empty() {
                text.insert(range.start, '|');
            } else {
                text.insert(range.end, '>');
                text.insert(range.start, '<');
            }
        }
        text
    };
    macro_rules! expect {
        ($editor:expr, $text:expr) => {{
            let text: &str = $text;
            for _ in 0..50 {
                if view.read_with(cx, |_, cx| shown(&$editor, cx) == text) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
            }
            assert_eq!(view.read_with(cx, |_, cx| shown(&$editor, cx)), text);
            wait_until!(view, cx, |app: &Workbench, cx: &App| {
                let doc = app.tabs[app.active].doc().unwrap();
                shown(&$editor, cx) == text && doc.text == $editor.read(cx).value()
            });
        }};
    }
    let place = |cx: &mut AsyncApp, from: (usize, usize), to: (usize, usize)| {
        view.update(cx, |app, cx| {
            let at = |(line, character)| Pos { line, character };
            app.set_selection(app.active, at(from), at(to), cx);
        });
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };

    let editor = open(cx, "block.ts");
    place(cx, (0, 14), (0, 14));
    key(cx, "enter");
    expect!(editor, "function f() {\n    |\n}\n");
    keys(cx, &["i", "f", "space", "(", "a"]);
    expect!(editor, "function f() {\n    if (a|)\n}\n");
    keys(cx, &["end", "enter"]);
    expect!(editor, "function f() {\n    if (a)\n        |\n}\n");
    // The bracket belongs to the "if", and Enter then opens the block.
    key(cx, "{");
    expect!(editor, "function f() {\n    if (a)\n    {|}\n}\n");
    key(cx, "enter");
    expect!(
        editor,
        "function f() {\n    if (a)\n    {\n        |\n    }\n}\n"
    );
    keys(cx, &["b", "(", ")", ";", "enter", "backspace"]);
    draw(cx, "auto-indent");
    expect!(
        editor,
        "function f() {\n    if (a)\n    {\n        b();\n    |\n    }\n}\n"
    );

    // Tab on a blank line goes to the indentation of the block.
    place(cx, (4, 0), (4, 4));
    key(cx, "delete");
    key(cx, "tab");
    expect!(
        editor,
        "function f() {\n    if (a)\n    {\n        b();\n        |\n    }\n}\n"
    );
    keys(cx, &["tab"]);
    expect!(
        editor,
        "function f() {\n    if (a)\n    {\n        b();\n            |\n    }\n}\n"
    );
    keys(cx, &["cmd-z", "cmd-z"]);
    expect!(
        editor,
        "function f() {\n    if (a)\n    {\n        b();\n|\n    }\n}\n"
    );

    // A closing bracket lines up with its block, and undoes in two steps.
    keys(cx, &["tab", "}"]);
    expect!(
        editor,
        "function f() {\n    if (a)\n    {\n        b();\n    }|\n    }\n}\n"
    );
    keys(cx, &["cmd-z", "cmd-z"]);
    expect!(
        editor,
        "function f() {\n    if (a)\n    {\n        b();\n        |\n    }\n}\n"
    );

    // Comments continue on the next line.
    keys(cx, &["/", "*", "*"]);
    expect!(
        editor,
        "function f() {\n    if (a)\n    {\n        b();\n        /**| */\n    }\n}\n"
    );
    key(cx, "enter");
    expect!(
        editor,
        "function f() {\n    if (a)\n    {\n        b();\n        /**\n         * |\n         */\n    }\n}\n"
    );

    // Typing a bracket or quote surrounds what is selected.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            editor.update(cx, |state, cx| {
                state.replace_all("let a = b;\n{\n}\n", w, cx);
            });
            app.changed(app.active, w, cx);
        })
        .unwrap();
    place(cx, (0, 8), (0, 9));
    key(cx, "(");
    expect!(editor, "let a = (<b>);\n{\n}\n");
    key(cx, "'");
    expect!(editor, "let a = ('<b>');\n{\n}\n");

    // A moved line takes the indentation of the block it enters or leaves.
    place(cx, (0, 0), (0, 0));
    key(cx, "alt-down");
    expect!(editor, "{\n    |let a = ('b');\n}\n");
    key(cx, "alt-up");
    expect!(editor, "|let a = ('b');\n{\n}\n");

    view.downgrade()
        .update_in(cx, |app, w, cx| {
            editor.update(cx, |state, cx| {
                state.replace_all("if (a) {\nb();\n  if (c) {\nd();\n}\n}\n", w, cx);
            });
            app.changed(app.active, w, cx);
        })
        .unwrap();
    place(cx, (3, 1), (3, 1));
    command(cx, "editor.action.reindentselectedlines");
    expect!(editor, "if (a) {\nb();\n  if (c) {\n    d|();\n}\n}\n");
    command(cx, "editor.action.reindentlines");
    expect!(
        editor,
        "if (a) {\n    b();\n    if (c) {\n        d|();\n    }\n}\n"
    );
    key(cx, "cmd-enter");
    expect!(
        editor,
        "if (a) {\n    b();\n    if (c) {\n        d();\n        |\n    }\n}\n"
    );
    key(cx, "cmd-s");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.tabs[app.active]
        .dirty());

    // Settings apply to the next key.
    let settings = root.join(".vscode/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(
        &settings,
        r#"{"editor.autoIndent": "keep", "editor.autoClosingBrackets": "never", "editor.autoSurround": "quotes"}"#,
    )
    .unwrap();
    let set = |mode: &'static str| {
        move |app: &Workbench, _: &App| {
            app.settings.at(None, "editor.autoIndent", "typescript") == mode
        }
    };
    wait_until!(view, cx, set("keep"));
    place(cx, (0, 8), (0, 8));
    // This also empties the line that was added before.
    key(cx, "enter");
    expect!(
        editor,
        "if (a) {\n|\n    b();\n    if (c) {\n        d();\n\n    }\n}\n"
    );
    keys(cx, &["("]);
    expect!(
        editor,
        "if (a) {\n(|\n    b();\n    if (c) {\n        d();\n\n    }\n}\n"
    );
    keys(cx, &["cmd-z", "cmd-z"]);
    fs::write(&settings, "{}").unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app.settings.at(
        None,
        "editor.autoIndent",
        "typescript"
    ) != "keep");
    key(cx, "cmd-s");

    // The view follows the caret when Enter leaves the last visible line.
    for _ in 0..60 {
        key(cx, "enter");
    }
    draw(cx, "");
    let (row, rows) = view.read_with(cx, |_, cx| {
        let state = editor.read(cx);
        let row = Pos::at(state.text(), state.cursor()).line;
        (row, state.visible_row_range())
    });
    assert!(
        row >= 60 && rows.as_ref().is_some_and(|rows| rows.contains(&row)),
        "line {row} in {rows:?}"
    );
    command(cx, "undo");

    // The rules of an extension arrive with it and change while it runs.
    let note = open(cx, "note.gpuirules");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("gpui-test.language-rules-fixture")
        && app.tabs[app.active].doc().unwrap().language() == "gpui-rules");
    keys(cx, &["end", "enter"]);
    expect!(note, "a open\n    |");
    keys(cx, &["c", "l", "o", "s"]);
    expect!(note, "a open\n    clos|");
    key(cx, "e");
    expect!(note, "a open\nclose|");
    keys(cx, &["enter", ">", ">", "space", "x", "enter"]);
    expect!(note, "a open\nclose\n>> x\n>> |");
    keys(cx, &["<", "<"]);
    expect!(note, "a open\nclose\n>> x\n>> <<|>>");
    let ask = |cx: &mut AsyncApp, name: &str| {
        view.update(cx, |app, _| {
            app.output.clear();
            app.send(json!({"type":"command","id":"test.languageRules","args":[name]}));
        });
    };
    for name in ["indent", "pairs"] {
        ask(cx, name);
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .output
            .iter()
            .any(|line| line.contains(name)));
    }
    keys(cx, &["cmd-a", "a", ":", "enter"]);
    expect!(note, "a:\n    |");
    keys(cx, &["[", "(", "backspace", "]", "enter"]);
    expect!(note, "a:\n    []\n    |");
    keys(cx, &["s", "t", "o", "p"]);
    draw(cx, "auto-indent-extension");
    expect!(note, "a:\n    []\nstop|");

    println!(
        "Verified indentation after Enter, closing brackets, Tab, moved lines and Reindent Lines, surrounded selections, closing pairs, their settings and the rules of a running extension."
    );
}
