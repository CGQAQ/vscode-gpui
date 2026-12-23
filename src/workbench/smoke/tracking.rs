//! Cursors, folds, decorations and the visible lines stay with their text
//! while an extension, a formatter or another program changes it.
use super::*;
use document::{Pos, Ranges};
use gpui::AsyncApp;
use gpui_kit::component::input::RopeExt;

const SHORT: &str = "one\ntwo\nthree";

fn long() -> String {
    (0..90)
        .map(|n| format!("fn f{n}() {{\n    let a=1;\n    let b=2;\n}}\n"))
        .collect()
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("tracking");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("short.rs"), SHORT).unwrap();
    fs::write(base.join("long.rs"), long()).unwrap();
    let extension = root.with_file_name("tracking-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"tracking","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { commands, languages, window, workspace, CompletionItem, Position, Range, SnippetString, TextEdit, WorkspaceEdit } = require('vscode');
const at = (...numbers) => new Range(...numbers);
const lines = text => text.replace(/ *= */g, ' = ');
exports.activate = context => {
  let changes;
  const mark = window.createTextEditorDecorationType({ backgroundColor: '#ff000080' });
  const commandsOf = {
    // Every kind of edit that a builder has.
    edit: () => window.activeTextEditor.edit(edit => {
      edit.insert(new Position(0, 0), '// ');
      edit.insert(new Position(1, 3), '!');
      edit.delete(at(2, 0, 2, 1));
    }),
    replace: () => window.activeTextEditor.edit(edit => {
      edit.replace(at(0, 1, 0, 3), 'NLY');
      edit.replace(at(1, 0, 1, 3), 'to');
    }),
    workspace: () => {
      const edit = new WorkspaceEdit(), { document } = window.activeTextEditor;
      edit.insert(document.uri, new Position(0, 0), 'use std::fs;\nuse std::io;\n');
      edit.replace(document.uri, at(81, 8, 81, 9), 'first');
      edit.replace(document.uri, at(322, 8, 322, 9), 'last');
      return workspace.applyEdit(edit);
    },
    decorate: () => window.activeTextEditor.setDecorations(mark, [at(80, 3, 80, 6), at(200, 3, 200, 6)]),
    changes: () => window.showInformationMessage(JSON.stringify(changes)),
  };
  context.subscriptions.push(mark,
    workspace.onDidChangeTextDocument(event => {
      if (event.contentChanges.length) changes = event.contentChanges.map(change => [change.rangeOffset, change.rangeLength, change.text]);
    }),
    languages.registerDocumentFormattingEditProvider('rust', {
      provideDocumentFormattingEdits(document) {
        const text = document.getText(), all = at(0, 0, document.lineCount, 0);
        return [TextEdit.replace(document.validateRange(all), (text.startsWith('//') ? '' : '// Formatted\n') + lines(text))];
      },
    }),
    languages.registerCompletionItemProvider('rust', {
      provideCompletionItems: () => [Object.assign(new CompletionItem('HashMap'), {
        insertText: new SnippetString('HashMap::from([$1])'),
        additionalTextEdits: [TextEdit.insert(new Position(0, 0), 'use std::collections::HashMap;\n')],
      })],
    }),
    ...Object.entries(commandsOf).map(([name, run]) => commands.registerCommand('tracking.' + name, async () => {
      await run();
      if (name !== 'changes') window.showInformationMessage(name + ' done');
    })));
};
"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("short.rs").into()],
        extensions: vec![extension],
    }
}

fn editor(app: &Workbench) -> &Entity<EditorState> {
    app.tabs[app.active].editor().unwrap()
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

fn parse(marked: &str) -> (String, Ranges) {
    let (mut text, mut ranges, mut from) = (String::new(), vec![], None);
    for c in marked.chars() {
        match c {
            '|' => ranges.push((text.len()..text.len(), false)),
            '[' => from = Some(text.len()),
            ']' => ranges.push((from.take().unwrap()..text.len(), false)),
            c => text.push(c),
        }
    }
    (text, ranges)
}

/// The text of a row, also of the first visible one.
fn row(state: &EditorState, line: usize) -> String {
    state.text().slice_line(line).to_string()
}

fn top(state: &EditorState) -> usize {
    let line = f64::from(f32::from(state.line_height().unwrap()));
    let first = (-state.scroll_y_f64() / line).round() as usize;
    state.display_map().display_row_to_buffer_line(first)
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
            draw(cx, "");
            view.read_with(cx, |app, _| app.toast.clone().unwrap().1)
        }};
    }
    let base = root.with_file_name("tracking");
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

    wait_for!(
        |app: &Workbench, cx: &App| app.is_loaded("fixture.tracking")
            && app
                .active_path()
                .is_some_and(|path| path.ends_with("short.rs"))
            && editor(app).read(cx).text().len() == SHORT.len()
    );
    run(cx, "workbench.action.focusActiveEditorGroup");

    // Every cursor moves with its text, and undoing returns the first one.
    write(cx, "on|e\n[two]\nth|ree");
    assert_eq!(ask!("tracking.edit"), "edit done");
    assert_eq!(look(cx), "// on|e\n[two!]\nh|ree");
    assert_eq!(
        ask!("tracking.changes"),
        r#"[[8,1,""],[7,0,"!"],[0,0,"// "]]"#
    );
    key(cx, "cmd-z");
    draw(cx, "");
    assert_eq!(look(cx), "on|e\n[two]\nth|ree");
    key(cx, "cmd-shift-z");
    draw(cx, "");
    assert_eq!(look(cx), "// on|e\n[two!]\nh|ree");
    // So do the commands of the editor.
    write(cx, "on|e\nt[w]o");
    run(cx, "editor.action.insertLineAfter");
    assert_eq!(look(cx), "one\n|\ntwo\n|");
    key(cx, "cmd-z");
    draw(cx, "");
    assert_eq!(look(cx), "on|e\nt[w]o");
    key(cx, "cmd-shift-z");
    draw(cx, "");
    assert_eq!(look(cx), "one\n|\ntwo\n|");
    // A cursor in replaced text keeps its column where it can.
    write(cx, "on|e\ntwo|\nthree");
    assert_eq!(ask!("tracking.replace"), "replace done");
    assert_eq!(look(cx), "oN|LY\nto|\nthree");
    // Extensions hear about every cursor that types.
    write(cx, "a|\nb|\nc|");
    key(cx, "x");
    draw(cx, "");
    assert_eq!(look(cx), "ax|\nbx|\ncx|");
    assert_eq!(
        ask!("tracking.changes"),
        r#"[[5,0,"x"],[3,0,"x"],[1,0,"x"]]"#
    );

    // So is a key that adds something else at each of them.
    write(cx, "  on|e\n    tw|o");
    key(cx, "enter");
    draw(cx, "");
    assert_eq!(look(cx), "  on\n  |e\n    tw\n    |o");
    assert_eq!(
        ask!("tracking.changes"),
        r#"[[12,0,"\n    "],[4,0,"\n  "]]"#
    );

    // A formatter that returns the whole text changes less than that. A space
    // right at a cursor pushes it away.
    write(cx, "let a=1;\nlet b|=2;\nlet [c]=3;");
    run(cx, "format");
    wait_for!(|app: &Workbench, cx: &App| editor(app)
        .read(cx)
        .text()
        .to_string()
        .starts_with("//"));
    assert_eq!(
        look(cx),
        "// Formatted\nlet a = 1;\nlet b |= 2;\nlet [c ]= 3;"
    );
    set(cx, "editor.formatOnSave", json!(true));
    // The extension host watches the settings file.
    cx.background_executor()
        .timer(Duration::from_millis(800))
        .await;
    write(cx, "// Mine\nlet a=1;\nlet bb=|2;");
    key(cx, "cmd-s");
    wait_for!(|app: &Workbench, cx: &App| {
        !app.tabs[app.active].dirty() && editor(app).read(cx).text().to_string().contains("bb = 2")
    });
    assert_eq!(look(cx), "// Mine\nlet a = 1;\nlet bb = |2;");
    set(cx, "editor.formatOnSave", json!(false));
    // Another program adds a line above and below.
    fs::write(
        base.join("short.rs"),
        "// Theirs\n// Mine\nlet a = 1;\nlet bb = 2;\nlet c = 3;",
    )
    .unwrap();
    wait_for!(|app: &Workbench, cx: &App| {
        editor(app).read(cx).text().to_string().contains("Theirs")
    });
    assert_eq!(
        look(cx),
        "// Theirs\n// Mine\nlet a = 1;\nlet bb = |2;\nlet c = 3;"
    );

    // In a longer file: a fold, decorations, and another view further down.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&base.join("long.rs"), None, w, cx)
        })
        .unwrap();
    draw(cx, "");
    run(cx, "workbench.action.focusActiveEditorGroup");
    run(cx, "workbench.action.splitEditorRight");
    let (left, right) = view.read_with(cx, |app, _| {
        let shown = |group| app.groups.selected(group).unwrap();
        (shown(0), shown(1))
    });
    let show = |cx: &mut AsyncApp, ix: usize, line: usize| {
        view.update(cx, |app, cx| {
            app.tabs[ix]
                .editor()
                .unwrap()
                .clone()
                .update(cx, |state, cx| {
                    let at = state.text().line_start_offset(line + 4);
                    state.set_selected_range(at..at, cx);
                    let height = f64::from(f32::from(state.line_height().unwrap()));
                    state.set_scroll_y_f64(-(line as f64) * height, cx);
                });
        });
        draw(cx, "");
        draw(cx, "");
    };
    show(cx, left, 240);
    show(cx, right, 160);
    wait_for!(|app: &Workbench, cx: &App| editor(app).read(cx).display_map().is_fold_candidate(80));
    view.update(cx, |app, cx| {
        let ok = editor(app)
            .clone()
            .update(cx, |state, cx| state.set_folded(80, true, cx));
        assert!(ok);
    });
    draw(cx, "");
    assert_eq!(ask!("tracking.decorate"), "decorate done");
    show(cx, right, 160);
    let before = view.read_with(cx, |app, cx| {
        let of = |ix: usize| app.tabs[ix].editor().unwrap().read(cx);
        assert_eq!(app.active, right);
        assert_eq!(row(of(left), top(of(left))), "fn f60() {");
        (
            of(right).scroll_y_f64(),
            row(of(right), of(right).cursor_position().line as usize),
        )
    });
    draw(cx, "tracking-before");
    assert_eq!(ask!("tracking.workspace"), "workspace done");
    // The library reads a longer text again a moment later.
    cx.background_executor()
        .timer(Duration::from_millis(900))
        .await;
    draw(cx, "tracking-after");
    let marked = |app: &Workbench, cx: &App| {
        let marks = app.decorations.marks(editor(app), cx);
        let ranges = marks.into_iter().flat_map(|(_, ranges)| ranges);
        let text = editor(app).read(cx).text();
        ranges
            .map(|range| text.slice(range).to_string())
            .collect::<Vec<_>>()
    };
    let check = |cx: &mut AsyncApp, added: usize| {
        view.read_with(cx, |app, cx| {
            let of = |ix: usize| app.tabs[ix].editor().unwrap().read(cx);
            // The view without the focus still shows the same lines.
            assert_eq!(row(of(left), top(of(left))), "fn f60() {");
            assert!(of(right).display_map().is_folded_at(80 + added));
            assert_eq!(marked(app, cx), ["f20", "f50"]);
            for ix in [left, right] {
                let line = row(of(ix), of(ix).cursor_position().line as usize);
                assert!(line.starts_with("fn f"), "{line}");
            }
        })
    };
    check(cx, 2);
    view.read_with(cx, |app, cx| {
        let state = editor(app).read(cx);
        assert_eq!(row(state, 83), "    let first=1;");
        assert_eq!(state.scroll_y_f64(), before.0);
        assert_eq!(row(state, state.cursor_position().line as usize), before.1);
    });
    let after = |name: &str| long().find(name).unwrap() + name.len();
    let (first, last) = (
        after("fn f20() {\n    let "),
        after("fn f80() {\n    let a=1;\n    let "),
    );
    assert_eq!(
        ask!("tracking.changes"),
        json!([
            [last, 1, "last"],
            [first, 1, "first"],
            [0, 0, "use std::fs;\nuse std::io;\n"]
        ])
        .to_string()
    );
    // Formatting keeps the row of the cursor instead.
    let height = |app: &Workbench, cx: &App| {
        let state = editor(app).read(cx);
        let area = state.range_to_bounds(&(state.cursor()..state.cursor() + 1));
        f32::from(area.unwrap().top())
    };
    let place = view.read_with(cx, height);
    run(cx, "format");
    wait_for!(|app: &Workbench, cx: &App| editor(app)
        .read(cx)
        .text()
        .to_string()
        .starts_with("//"));
    draw(cx, "");
    draw(cx, "tracking-formatted");
    check(cx, 3);
    assert_eq!(view.read_with(cx, height), place);
    // Undoing all of it moves everything back.
    for (stroke, added) in [("cmd-z", 2), ("cmd-shift-z", 3), ("cmd-z", 2), ("cmd-z", 0)] {
        key(cx, stroke);
        draw(cx, "");
        check(cx, added);
    }
    view.read_with(cx, |app, cx| {
        let state = editor(app).read(cx);
        assert_eq!(state.text().to_string(), long());
        assert_eq!(row(state, state.cursor_position().line as usize), before.1);
    });

    // A suggestion that adds an import leaves its line where it is.
    run(cx, "workbench.action.focusActiveEditorGroup");
    show(cx, right, 160);
    key(cx, "H");
    wait_for!(|app: &Workbench, _: &App| app.completion.focused().is_some());
    let place = view.read_with(cx, height);
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| editor(app)
        .read(cx)
        .text()
        .to_string()
        .starts_with("use"));
    draw(cx, "");
    draw(cx, "tracking-import");
    view.read_with(cx, |app, cx| {
        let state = editor(app).read(cx);
        let line = row(state, state.cursor_position().line as usize);
        assert_eq!(line, "HashMap::from([])fn f41() {");
        assert_eq!(state.cursor_position().character, 15);
        let of = |ix: usize| app.tabs[ix].editor().unwrap().read(cx);
        assert_eq!(row(of(left), top(of(left))), "fn f60() {");
    });
    assert_eq!(view.read_with(cx, height), place);
    key(cx, "cmd-z");
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        assert_eq!(marked(app, cx), ["f20", "f50"]);
        assert!(editor(app).read(cx).display_map().is_folded_at(80));
        let state = editor(app).read(cx);
        assert_eq!(
            state.text().to_string(),
            long().replace("fn f41", "Hfn f41")
        );
        let typed = state.selections().first().cloned().unwrap().0;
        assert!(typed.is_empty(), "{typed:?}");
        let line = row(state, state.cursor_position().line as usize);
        assert_eq!(
            (line.as_str(), state.cursor_position().character),
            ("Hfn f41() {", 1)
        );
    });
    key(cx, "cmd-z");
    draw(cx, "");

    // A separate window has cursors of its own.
    run(cx, "workbench.action.closeOtherEditors");
    run(cx, "workbench.action.joinAllGroups");
    run(cx, detached::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.detached.live_input().is_some());
    draw(cx, "");
    let input = view.read_with(cx, |app, _| app.detached.live_input().unwrap().clone());
    let line = |state: &EditorState, at| Pos::at(state.text(), at).line;
    input.update(cx, |state, cx| {
        let ranges = [40, 120].map(|line| {
            let at = state.text().line_start_offset(line);
            (at + 3..at + 6, false)
        });
        state.set_selections(ranges.into(), cx);
    });
    draw(cx, "");
    assert_eq!(ask!("tracking.workspace"), "workspace done");
    let places = |state: &EditorState| {
        let ranges = state.selections();
        let words = ranges
            .iter()
            .map(|(range, _)| state.text().slice(range.clone()).to_string());
        assert_eq!(words.collect::<Vec<_>>(), ["f10", "f30"]);
        ranges
            .iter()
            .map(|(range, _)| line(state, range.start))
            .collect::<Vec<_>>()
    };
    assert_eq!(input.read_with(cx, |state, _| places(state)), [42, 122]);
    let window = view.read_with(cx, |app, _| app.detached.live_window().unwrap());
    for (stroke, lines) in [("cmd-z", [40, 120]), ("cmd-shift-z", [42, 122])] {
        window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(keystroke(stroke, cx), cx);
            })
            .unwrap();
        draw(cx, "");
        assert_eq!(input.read_with(cx, |state, _| places(state)), lines);
    }
    run(cx, detached::RETURN);
    println!(
        "Verified that cursors, folds, decorations and visible lines stay with their text when extensions, formatters and other programs change it."
    );
}
