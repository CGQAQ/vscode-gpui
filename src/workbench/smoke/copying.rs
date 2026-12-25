//! Copying lines and columns, and pasting with cursors, indentation and an
//! extension that formats.
use super::*;
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
    point,
};
use gpui_kit::component::input;

const SOURCE: &str = "fn one() {
    start();
}
short
longer
12 one
34 two
56 six
end";
const LINE_END: &str = if cfg!(windows) { "\r\n" } else { "\n" };

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("copying");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("main.rs"), SOURCE).unwrap();
    fs::write(base.join("plain.txt"), "ab\ncd\nef").unwrap();
    fs::write(base.join("book.cells"), "one\ntwo").unwrap();
    let extension = root.with_file_name("copying-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"copying","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"notebooks":[
            {"type":"cells","displayName":"Cells","selector":[{"filenamePattern":"*.cells"}]}
        ]}
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { commands, languages, window, workspace, DocumentPasteEdit, DocumentDropOrPasteEditKind, NotebookCellData, NotebookCellKind,
  NotebookData, TextEdit } = require('vscode');
const kind = DocumentDropOrPasteEditKind.Text.append('loud');
exports.activate = context => context.subscriptions.push(
  languages.registerDocumentRangeFormattingEditProvider('rust', {
    provideDocumentRangeFormattingEdits: (doc, range) =>
      [TextEdit.replace(range, doc.getText(range).replace(/ *= */g, ' = '))],
  }),
  languages.registerDocumentPasteEditProvider('plaintext', {
    async provideDocumentPasteEdits(doc, ranges, data) {
      const text = await data.get('text/plain')?.asString();
      return text === 'loud' ? [new DocumentPasteEdit('LOUD', 'Louder', kind)] : undefined;
    },
  }, { providedPasteEditKinds: [kind], pasteMimeTypes: ['text/plain'] }),
  commands.registerCommand('copying.column', async () => {
    await commands.executeCommand('paste', { text: '1\n2', pasteOnNewLine: false, isBlock: true, multicursorText: null, mode: null });
    window.showInformationMessage('pasted');
  }),
  workspace.registerNotebookSerializer('cells', {
    deserializeNotebook: bytes => new NotebookData(
      [new NotebookCellData(NotebookCellKind.Code, Buffer.from(bytes).toString(), 'rust')]),
    serializeNotebook: data => Buffer.from(data.cells[0].value),
  }));
"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.rs").into()],
        extensions: vec![extension],
    }
}

fn editor(app: &Workbench) -> &Entity<EditorState> {
    app.tabs[app.active].editor().unwrap()
}

fn cell(app: &Workbench) -> Option<Entity<EditorState>> {
    match &app.tabs[app.active] {
        Tab::Notebook(book) => book.code().next().map(|(editor, _)| editor.clone()),
        _ => None,
    }
}

/// Text with its carets and selections.
fn shown(state: &EditorState) -> String {
    let mut text = state.text().to_string();
    let mut ranges = state.selections();
    ranges.sort_by_key(|(range, _)| range.start);
    for (range, _) in ranges.into_iter().rev() {
        if range.is_empty() {
            text.insert(range.start, '|');
        } else {
            text.insert(range.end, ']');
            text.insert(range.start, '[');
        }
    }
    text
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
    let base = root.with_file_name("copying");
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    w.dispatch_event(event, cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    // The whole text, with the places that a mark gives.
    let write = |cx: &mut AsyncApp, marked: &str| {
        let (mut text, mut ranges, mut from) = (String::new(), vec![], None);
        for c in marked.chars() {
            match c {
                '|' => ranges.push((text.len()..text.len(), false)),
                '[' => from = Some(text.len()),
                ']' => ranges.push((from.take().unwrap()..text.len(), false)),
                c => text.push(c),
            }
        }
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
    let copied = |cx: &mut AsyncApp| {
        let item = cx.update(|cx| clipboard::get(cx));
        item.and_then(|item| item.text()).unwrap_or_default()
    };
    let put = |cx: &mut AsyncApp, text: &str| {
        let item = gpui::ClipboardItem::new_string(text.into());
        cx.update(|cx| clipboard::put(item, cx));
    };

    wait_for!(|app: &Workbench, cx: &App| app.is_loaded("fixture.copying")
        && app
            .active_path()
            .is_some_and(|path| path.ends_with("main.rs"))
        && editor(app).read(cx).text().len() == SOURCE.len());
    run(cx, "workbench.action.focusActiveEditorGroup");

    // A caret copies its line, and that line goes above another one.
    write(cx, "one\nt|wo\nthree");
    key(cx, "cmd-c");
    assert_eq!(copied(cx), format!("two{LINE_END}"));
    key(cx, "cmd-v");
    assert_eq!(look(cx), "one\ntwo\nt|wo\nthree");
    key(cx, "cmd-z");
    draw(cx, "");
    key(cx, "cmd-x");
    draw(cx, "");
    assert_eq!(look(cx), "one\n|three");
    write(cx, "one\n[tw]o");
    key(cx, "cmd-v");
    draw(cx, "");
    assert_eq!(look(cx), "one\ntwo\n|o");
    // Without the setting, there is nothing to copy.
    set(cx, "editor.emptySelectionClipboard", json!(false));
    put(cx, "other");
    write(cx, "one\nt|wo");
    key(cx, "cmd-c");
    key(cx, "cmd-x");
    draw(cx, "");
    assert_eq!(copied(cx), "other");
    assert_eq!(look(cx), "one\nt|wo");
    set(cx, "editor.emptySelectionClipboard", json!(true));

    // Every cursor gets its own part back, also with a line break in it.
    write(cx, "[one]\n[two\nthree]");
    key(cx, "cmd-c");
    assert_eq!(copied(cx), format!("one{LINE_END}two{LINE_END}three"));
    write(cx, "a|\nb|");
    key(cx, "cmd-v");
    draw(cx, "");
    assert_eq!(look(cx), "aone|\nbtwo\nthree|");
    // Text from elsewhere has a line for every cursor, if there are as many.
    put(cx, "1\r\n2\r\n");
    write(cx, "a|\nb|");
    key(cx, "cmd-v");
    draw(cx, "");
    assert_eq!(look(cx), "a1|\nb2|");
    set(cx, "editor.multiCursorPaste", json!("full"));
    put(cx, "1\r\n2");
    write(cx, "a|\nb|");
    key(cx, "cmd-v");
    draw(cx, "");
    assert_eq!(look(cx), "a1\n2|\nb1\n2|");
    set(cx, "editor.multiCursorPaste", json!("spread"));

    // Columns stay below each other: from the keys, the mouse and extensions.
    write(cx, "|12 one\n34 two\n5 six\nab\nc\nd");
    for id in [
        "cursorColumnSelectDown",
        "cursorColumnSelectDown",
        "cursorColumnSelectRight",
        "cursorColumnSelectRight",
    ] {
        run(cx, id);
    }
    assert_eq!(look(cx), "[12] one\n[34] two\n[5 ]six\nab\nc\nd");
    key(cx, "cmd-c");
    let end = view.read_with(cx, |app, cx| editor(app).read(cx).text().to_string());
    write(cx, &end.replace("ab", "a|b"));
    key(cx, "cmd-v");
    draw(cx, "copying-columns");
    assert_eq!(look(cx), "12 one\n34 two\n5 six\na12b\nc34\nd5 |");
    // VS Code says it in its own way, and is told in the same way.
    cx.update(clipboard::from_elsewhere);
    write(cx, "a|b\nc\nd");
    key(cx, "cmd-v");
    draw(cx, "");
    assert_eq!(look(cx), "a12b\nc34\nd5 |");
    write(cx, "one\nt|wo");
    key(cx, "cmd-c");
    cx.update(clipboard::from_elsewhere);
    key(cx, "cmd-v");
    draw(cx, "");
    assert_eq!(look(cx), "one\ntwo\nt|wo");
    // A text of a program that says nothing is no line.
    put(cx, "two\r\n");
    key(cx, "cmd-v");
    draw(cx, "");
    assert_eq!(look(cx), "one\ntwo\nttwo\n|wo");
    write(cx, "|12 one\n34 two\nab");
    let place = |cx: &mut AsyncApp, at: usize| {
        view.read_with(cx, |app, cx| {
            let area = editor(app).read(cx).range_to_bounds(&(at..at + 1));
            let area = area.unwrap();
            point(area.left() + gpui::px(1.), area.center().y)
        })
    };
    let (from, to) = (place(cx, 1), place(cx, 11));
    let keys = Modifiers {
        alt: true,
        shift: true,
        ..Default::default()
    };
    let left = MouseButton::Left;
    send(
        cx,
        PlatformInput::MouseDown(MouseDownEvent {
            position: from,
            button: left,
            modifiers: keys,
            click_count: 1,
            first_mouse: false,
        }),
    );
    send(
        cx,
        PlatformInput::MouseMove(MouseMoveEvent {
            position: to,
            pressed_button: Some(left),
            modifiers: keys,
        }),
    );
    send(
        cx,
        PlatformInput::MouseUp(MouseUpEvent {
            position: to,
            button: left,
            modifiers: keys,
            click_count: 1,
        }),
    );
    let boxed = look(cx);
    assert_eq!(boxed, "1[2 o]ne\n3[4 t]wo\nab");
    key(cx, "cmd-c");
    write(cx, "|x\ny");
    key(cx, "cmd-v");
    draw(cx, "");
    assert_eq!(look(cx), "2 ox\n4 t|y");
    // Two selections that were made one by one are no columns.
    write(cx, "[12] one\n[34] two");
    key(cx, "cmd-c");
    write(cx, "|x\ny");
    key(cx, "cmd-v");
    draw(cx, "");
    assert_eq!(look(cx), "12\n34|x\ny");
    write(cx, "a|b\ncd");
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command","id":"copying.column","args":[]}));
    });
    wait_for!(|app: &Workbench, _: &App| app
        .toast
        .as_ref()
        .is_some_and(|(_, text)| text == "pasted"));
    assert_eq!(look(cx), "a1b\nc2|d");

    // Lines from elsewhere get the indentation of their new place.
    let code = "if ready {\r\n    start();\r\n}\r\n";
    put(cx, code);
    write(cx, "fn one() {\n|\n}");
    key(cx, "cmd-v");
    draw(cx, "");
    assert_eq!(look(cx), "fn one() {\nif ready {\n    start();\n}\n|\n}");
    set(cx, "editor.autoIndentOnPaste", json!(true));
    write(cx, "fn one() {\n|\n}");
    key(cx, "cmd-v");
    draw(cx, "copying-indented");
    // Like in VS Code, the cursor stays in front of the new indentation.
    assert_eq!(
        look(cx),
        "fn one() {\n    if ready {\n        start();\n    }\n|    \n}"
    );
    key(cx, "cmd-z");
    key(cx, "cmd-z");
    draw(cx, "");
    assert_eq!(look(cx), "fn one() {\n|\n}");
    set(cx, "editor.autoIndentOnPaste", json!(false));

    // An extension formats what was pasted, and nothing else.
    set(cx, "editor.formatOnPaste", json!(true));
    put(cx, "let b=2;");
    write(cx, "let a=1;\n|");
    key(cx, "cmd-v");
    wait_for!(|app: &Workbench, cx: &App| shown(editor(app).read(cx)) == "let a=1;\nlet b = 2;|");
    set(cx, "editor.formatOnPaste", json!(false));

    // An extension that changes some text leaves columns alone.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.extension_paste.enabled = true;
            app.open_file(&base.join("plain.txt"), None, w, cx);
        })
        .unwrap();
    wait_for!(
        |app: &Workbench, _: &App| app.extension_paste.support.all.can_paste
            && app
                .active_path()
                .is_some_and(|path| path.ends_with("plain.txt"))
    );
    write(cx, "|ab\ncd\nef");
    run(cx, "cursorColumnSelectDown");
    run(cx, "cursorColumnSelectRight");
    key(cx, "cmd-c");
    write(cx, "ab|\ncd\nef");
    cx.background_executor()
        .timer(Duration::from_millis(200))
        .await;
    key(cx, "cmd-v");
    wait_for!(|app: &Workbench, cx: &App| shown(editor(app).read(cx)) == "aba\ncdc|\nef");
    put(cx, "loud");
    key(cx, "cmd-v");
    wait_for!(|app: &Workbench, cx: &App| editor(app).read(cx).text().to_string().contains("LOUD"));

    // A separate window and a cell copy their lines too.
    run(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    let act = |cx: &mut AsyncApp, action: Box<dyn gpui::Action>| {
        window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_action(action, cx);
            })
            .unwrap();
        window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    };
    window
        .update(cx, |_, w, cx| {
            input.update(cx, |state, cx| {
                state.replace_all("one\ntwo", w, cx);
                state.set_selections(vec![(1..1, false)], cx);
                state.focus(w, cx);
            });
        })
        .unwrap();
    act(cx, Box::new(input::Copy));
    assert_eq!(copied(cx), format!("one{LINE_END}"));
    act(cx, Box::new(input::Paste));
    // Extensions are asked first, as in the main window.
    wait_for!(|_: &Workbench, cx: &App| shown(input.read(cx)) == "one\no|ne\ntwo");
    act(cx, Box::new(input::Cut));
    assert_eq!(input.read_with(cx, |state, _| shown(state)), "one\n|two");

    let path = base.join("book.cells");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.turn_home(w, cx);
            app.open_notebook(&path, w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| cell(app).is_some());
    draw(cx, "");
    run(cx, "notebook.cell.edit");
    let cell = view.read_with(cx, |app, _| cell(app).unwrap());
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            cell.update(cx, |state, cx| {
                state.set_selections(vec![(5..5, false)], cx);
                state.focus(w, cx);
            });
        })
        .unwrap();
    draw(cx, "");
    let read = |cx: &mut AsyncApp| cell.read_with(cx, |state, _| shown(state));
    key(cx, "cmd-c");
    assert_eq!(copied(cx), format!("two{LINE_END}"));
    key(cx, "cmd-v");
    draw(cx, "");
    draw(cx, "");
    draw(cx, "copying-cell");
    assert_eq!(read(cx), "one\ntwo\nt|wo");
    // The cell has room for every line.
    cell.read_with(cx, |state, _| {
        let top = state.range_to_bounds(&(0..1)).unwrap().top();
        let last = state.range_to_bounds(&(8..9)).unwrap().bottom();
        let area = state.input_bounds();
        assert!(top >= area.top() && last <= area.bottom() + gpui::px(1.));
    });
    key(cx, "cmd-x");
    draw(cx, "");
    assert_eq!(read(cx), "one\ntwo|");
    // The settings for pasted text count there, too.
    let fill = |cx: &mut AsyncApp, text: &'static str, at: usize| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                cell.update(cx, |state, cx| {
                    state.replace_all(text, w, cx);
                    state.set_selections(vec![(at..at, false)], cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    set(cx, "editor.autoIndentOnPaste", json!(true));
    put(cx, code);
    fill(cx, "fn one() {\n\n}", 11);
    key(cx, "cmd-v");
    draw(cx, "copying-cell-indented");
    assert_eq!(
        read(cx),
        "fn one() {\n    if ready {\n        start();\n    }\n|    \n}"
    );
    set(cx, "editor.autoIndentOnPaste", json!(false));
    set(cx, "editor.formatOnPaste", json!(true));
    put(cx, "let b=2;");
    fill(cx, "let a=1;\n", 9);
    key(cx, "cmd-v");
    wait_for!(|_: &Workbench, cx: &App| shown(cell.read(cx)) == "let a=1;\nlet b = 2;|");

    println!(
        "Verified copying and cutting lines, pasting for every cursor, columns from keys, mouse and extensions, indentation and formatting of pasted text, also in cells."
    );
}
