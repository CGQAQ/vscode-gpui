//! Lines that wrap at a column, with the scroll bar, the marks and the empty
//! space beside them. Also words of a language that writes without spaces.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let words = "seven small words that fill a line ".repeat(8);
    let mut text = format!("{words}\n{}\n", "x".repeat(200));
    (0..60).for_each(|line| text += &format!("line {line}\n"));
    fs::write(root.join("long.txt"), text).unwrap();
    fs::write(root.join("notes.md"), format!("{words}\n")).unwrap();
    fs::write(root.join("words.txt"), "これはテストです one-two\nnext\n").unwrap();
    let extension = root.with_file_name("words-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"words","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window } = require('vscode');
const { writeFileSync } = require('node:fs');
const { join } = require('node:path');
exports.activate = context => context.subscriptions.push(
  commands.registerCommand('words.go', async () => {
    const at = [];
    for (let n = 0; n < 3; n++) {
      await commands.executeCommand('cursorWordEndRight');
      at.push(window.activeTextEditor.selection.active.character);
    }
    await commands.executeCommand('deleteWordLeft');
    at.push(window.activeTextEditor.document.lineAt(0).text);
    writeFileSync(join(__dirname, 'told.json'), JSON.stringify(at));
  }));
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![root.to_owned()]).unwrap(),
        disable_extensions: false,
        files: vec![root.join("long.txt").into()],
        extensions: vec![extension],
    }
}

/// How many letters the rows of a line have.
fn rows(state: &EditorState, line: usize) -> Vec<usize> {
    let map = state.display_map();
    let rows = map.buffer_line_to_display_row_range(line).unwrap();
    let start = |row| map.display_row_column_to_offset(row, 0);
    let end = Pos {
        line: line + 1,
        character: 0,
    }
    .byte(state.text())
        - 1;
    rows.clone()
        .map(|row| {
            if row + 1 == rows.end {
                end - start(row)
            } else {
                start(row + 1) - start(row)
            }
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
    let settle = |cx: &mut AsyncApp| (0..4).for_each(|_| draw(cx, ""));
    let set = |cx: &mut AsyncApp, key: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, key, value, cx).unwrap();
            app.apply_settings(cx);
        });
        settle(cx);
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = root.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
        settle(cx);
    };
    let lengths = |cx: &mut AsyncApp, line| {
        view.read_with(cx, |app, cx| {
            rows(app.tabs[app.active].editor().unwrap().read(cx), line)
        })
    };
    let caret = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = app.tabs[app.active].editor().unwrap().read(cx);
            state.cursor()
        })
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.words"));
    settle(cx);
    assert_eq!(lengths(cx, 1), [200]);

    // Exactly as many letters as the setting says.
    set(cx, "editor.wordWrap", json!("wordWrapColumn"));
    assert_eq!(lengths(cx, 1), [80, 80, 40]);
    set(cx, "editor.wordWrapColumn", json!(40));
    assert_eq!(lengths(cx, 1), [40; 5]);
    let words = lengths(cx, 0);
    assert!(
        words.len() > 7 && words.iter().all(|&row| row <= 40),
        "{words:?}"
    );
    // More numbers beside the text leave as much room for it.
    set(cx, "editor.lineNumbersMinChars", json!(12));
    assert_eq!(lengths(cx, 1), [40; 5]);
    set(cx, "editor.lineNumbersMinChars", json!(5));
    assert_eq!(lengths(cx, 1), [40; 5]);

    // A click beside the text goes to the end of the row, here the third.
    let (edge, middle) = view.read_with(cx, |app, cx| {
        let state = app.tabs[app.active].editor().unwrap().read(cx);
        let line = state.row_bounds(1).unwrap();
        (
            f32::from(state.input_bounds().right()),
            f32::from(line.center().y),
        )
    });
    click(cx, edge + 120., middle);
    settle(cx);
    let before: usize = words.iter().sum();
    assert_eq!(caret(cx), before + 1 + 3 * 40);
    view.update(cx, |app, cx| {
        let editor = app.tabs[app.active].editor().unwrap().clone();
        editor.update(cx, |state, cx| {
            state.set_selections(vec![(12..17, false)], cx)
        });
    });
    settle(cx);
    draw(cx, "wrap-column");

    // At the edge if the window is too narrow.
    set(cx, "editor.wordWrap", json!("bounded"));
    set(cx, "editor.wordWrapColumn", json!(150));
    let narrow = lengths(cx, 1);
    assert!(narrow[0] > 40 && narrow[0] < 150, "{narrow:?}");
    draw(cx, "wrap-bounded");
    set(cx, "editor.wordWrapColumn", json!(30));
    assert_eq!(lengths(cx, 1)[0], 30);
    // A choice for one file, and back to the setting.
    key(cx, "alt-z");
    settle(cx);
    assert_eq!(lengths(cx, 1), [200]);
    key(cx, "alt-z");
    settle(cx);
    assert_eq!(lengths(cx, 1)[0], 30);
    // Who turns wrapping on for one file gets the edge.
    set(cx, "editor.wordWrap", json!("off"));
    key(cx, "alt-z");
    settle(cx);
    assert_eq!(lengths(cx, 1), narrow);
    key(cx, "alt-z");
    settle(cx);
    assert_eq!(lengths(cx, 1), [200]);

    // One language can have its own column.
    set(
        cx,
        "[markdown]",
        json!({"editor.wordWrap": "wordWrapColumn", "editor.wordWrapColumn": 50}),
    );
    open(cx, "notes.md");
    let notes = lengths(cx, 0);
    assert!(
        notes[0] > 35 && notes.iter().all(|&row| row <= 50),
        "{notes:?}"
    );

    // Without a language, only the separators end a word.
    open(cx, "words.txt");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    let (right, back) = match cfg!(target_os = "macos") {
        true => ("alt-right", "alt-backspace"),
        false => ("ctrl-right", "ctrl-backspace"),
    };
    let text = "これはテストです";
    key(cx, right);
    assert_eq!(caret(cx), text.len());
    let top = |cx: &mut AsyncApp| {
        view.update(cx, |app, cx| {
            app.set_selection(app.active, Pos::default(), Pos::default(), cx);
        });
        draw(cx, "");
    };
    top(cx);
    set(cx, "editor.wordSegmenterLocales", json!(["ja"]));
    // The first two wait for the words, and keep their order.
    key(cx, right);
    key(cx, right);
    wait_for!(|app: &Workbench, cx: &App| {
        let state = app.tabs[app.active].editor().unwrap().read(cx);
        state.cursor() == "これは".len()
    });
    key(cx, right);
    assert_eq!(caret(cx), "これはテスト".len());
    key(cx, back);
    let line = |app: &Workbench, cx: &App| {
        let state = app.tabs[app.active].editor().unwrap().read(cx);
        state.value().lines().next().unwrap().to_owned()
    };
    wait_for!(|app: &Workbench, cx: &App| line(app, cx) == "これはです one-two");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| line(app, cx) == "これはテストです one-two");

    // An extension gets its answer when the cursor is there.
    top(cx);
    view.read_with(cx, |app, _| app.execute("words.go"));
    let told = root.with_file_name("words-extension").join("told.json");
    wait_for!(|_: &Workbench, _: &App| told.exists());
    settle(cx);
    let told: Value = serde_json::from_str(&fs::read_to_string(&told).unwrap()).unwrap();
    assert_eq!(told, json!([2, 3, 6, "これはです one-two"]));

    // A separate window wraps at the column, too.
    set(cx, "editor.wordWrap", json!("wordWrapColumn"));
    open(cx, "long.txt");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(detached::MOVE), w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.detached.window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.detached.window().unwrap());
    for _ in 0..4 {
        window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    }
    let there = input.read_with(cx, |state, _| rows(state, 1));
    assert_eq!(there, [30, 30, 30, 30, 30, 30, 20]);
    window
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            let image = w.render_to_image().unwrap();
            image.save("target/smoke/wrap-window.png").unwrap();
        })
        .unwrap();
    println!(
        "Verified lines that wrap at a column, the space beside them, a column for one language, and words of a language without spaces."
    );
}
