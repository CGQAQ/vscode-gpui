//! Copied code brings its colors along, and what is selected is ready for the
//! middle mouse button where the system has that.
use super::*;
use gpui::{AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, point};
use gpui_kit::component::input;
use std::ops::Range;

const SOURCE: &str = "fn main() {\n\tlet a = \"<b>\"; // see Thing here\n}\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("colored-copy");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("main.rs"), SOURCE).unwrap();
    fs::write(base.join("other.rs"), SOURCE.replace("Thing", "nothing")).unwrap();
    fs::write(base.join("plain.txt"), "fn main() {}\n").unwrap();
    fs::write(base.join("book.cells"), "x = 'one'").unwrap();
    let extension = root.with_file_name("colored-copy-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"colored","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"notebooks":[
            {"type":"cells","displayName":"Cells","selector":[{"filenamePattern":"*.cells"}]}
        ]}
    }"#,
    )
    .unwrap();
    // The grammar takes the word for a part of the comment.
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, languages, workspace, NotebookCellData, NotebookCellKind, NotebookData, SemanticTokens,
  SemanticTokensLegend } = require('vscode');
let pause = 0;
exports.activate = context => context.subscriptions.push(
  commands.registerCommand('colored.pause', time => { pause = time; }),
  languages.registerDocumentSemanticTokensProvider('rust', {
    async provideDocumentSemanticTokens(doc) {
      await new Promise(done => setTimeout(done, pause));
      const at = doc.positionAt(doc.getText().indexOf('Thing'));
      return new SemanticTokens(new Uint32Array(at.line ? [at.line, at.character, 5, 0, 0] : []));
    },
  }, new SemanticTokensLegend(['class'])),
  workspace.registerNotebookSerializer('cells', {
    deserializeNotebook: bytes => new NotebookData(
      [new NotebookCellData(NotebookCellKind.Code, Buffer.from(bytes).toString(), 'python')]),
    serializeNotebook: data => Buffer.from(data.cells[0].value),
  }));
",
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

/// The style of the piece of a page that has exactly this text.
fn style<'a>(page: &'a str, text: &str) -> Option<&'a str> {
    let (before, _) = page.split_once(&format!("\">{text}</span>"))?;
    Some(before.rsplit_once("<span style=\"")?.1)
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
    macro_rules! wait {
        ($time:expr) => {
            cx.background_executor()
                .timer(Duration::from_millis($time))
                .await
        };
    }
    let base = root.with_file_name("colored-copy");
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
    let open = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&base.join(name), None, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let select = |cx: &mut AsyncApp, range: Range<usize>| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                editor(app).clone().update(cx, |state, cx| {
                    state.focus(w, cx);
                    state.set_selections(vec![(range, false)], cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let page = |cx: &mut AsyncApp| cx.update(|cx| clipboard::page(cx));
    let has_page = |_: &Workbench, cx: &App| clipboard::page(cx).is_some();
    let text = |cx: &mut AsyncApp| {
        let item = cx.update(|cx| clipboard::get(cx)).unwrap();
        item.text().unwrap().replace("\r\n", "\n")
    };
    let forget = |cx: &mut AsyncApp| {
        let item = gpui::ClipboardItem::new_string("other".into());
        cx.update(|cx| clipboard::put(item, cx));
    };
    let pause = |cx: &mut AsyncApp, time: u64| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":"colored.pause","args":[time]}));
        });
    };

    wait_for!(|app: &Workbench, cx: &App| app.is_loaded("fixture.colored")
        && app
            .active_path()
            .is_some_and(|path| path.ends_with("main.rs"))
        && editor(app).read(cx).text().len() == SOURCE.len());
    run(cx, "workbench.action.focusActiveEditorGroup");

    // The text is there at once, and its colors follow. A tab becomes spaces.
    select(cx, 0..SOURCE.len());
    key(cx, "cmd-c");
    assert_eq!(text(cx), SOURCE);
    wait_for!(has_page);
    // The extension can still be starting.
    let mut all = page(cx).unwrap();
    for _ in 0..50 {
        if style(&all, "Thing").is_some() {
            break;
        }
        key(cx, "cmd-c");
        wait_for!(has_page);
        wait!(100);
        all = page(cx).unwrap();
    }
    assert!(all.starts_with("<div style=\"color: #"), "{all}");
    assert!(all.contains("&lt;b&gt;") && !all.contains('\t'), "{all}");
    let plain = &all["<div style=\"".len()..][.."color: #000000;".len()];
    let word = style(&all, "fn").unwrap();
    assert_ne!(word, plain, "{all}");
    // An extension says that this word is a type.
    assert_ne!(style(&all, "Thing"), None, "{all}");
    draw(cx, "colored-copy");
    fs::create_dir_all("target/smoke").unwrap();
    fs::write("target/smoke/colored-copy.html", &all).unwrap();

    // Without a selection, the line of the cursor is there.
    select(cx, 3..3);
    key(cx, "cmd-c");
    assert_eq!(text(cx), "fn main() {\n");
    wait_for!(has_page);
    let line = page(cx).unwrap();
    assert!(
        style(&line, "fn").is_some() && !line.contains("let"),
        "{line}"
    );

    // What somebody copies later stays as it is.
    pause(cx, 300);
    wait!(100);
    select(cx, 0..2);
    key(cx, "cmd-c");
    forget(cx);
    wait!(700);
    assert_eq!((page(cx), text(cx).as_str()), (None, "other"));
    pause(cx, 0);
    wait!(100);

    // Several cursors, plain text and the setting: only text.
    view.downgrade()
        .update_in(cx, |app, _, cx| {
            editor(app).clone().update(cx, |state, cx| {
                state.set_selections(vec![(0..2, false), (12..16, false)], cx);
            });
        })
        .unwrap();
    key(cx, "cmd-c");
    assert_ne!(text(cx), "other");
    wait!(300);
    assert_eq!(page(cx), None);
    set(cx, "editor.copyWithSyntaxHighlighting", json!(false));
    select(cx, 0..2);
    key(cx, "cmd-c");
    wait!(300);
    assert_eq!((page(cx), text(cx).as_str()), (None, "fn"));
    // The command does it anyway.
    run(cx, clipboard::colored::COPY);
    wait_for!(has_page);
    key(cx, "cmd-c");
    wait!(300);
    assert_eq!(page(cx), None);
    set(cx, "editor.copyWithSyntaxHighlighting", json!(true));
    open(cx, "plain.txt");
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("plain.txt")));
    select(cx, 0..2);
    key(cx, "cmd-c");
    wait!(300);
    assert_eq!((page(cx), text(cx).as_str()), (None, "fn"));

    // A comparison, a cell and a separate window have colors too.
    forget(cx);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.compare_files(base.join("other.rs"), base.join("main.rs"), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.compared().is_some());
    draw(cx, "");
    draw(cx, "");
    run(cx, "workbench.action.focusActiveEditorGroup");
    draw(cx, "");
    run(cx, "editor.action.selectAll");
    run(cx, clipboard::colored::COPY);
    assert_eq!(text(cx), SOURCE);
    wait_for!(has_page);
    assert_eq!(style(&page(cx).unwrap(), "fn"), Some(word));

    let path = base.join("book.cells");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    let cell = |app: &Workbench| match &app.tabs[app.active] {
        Tab::Notebook(book) => book.code().next().map(|(editor, _)| editor.clone()),
        _ => None,
    };
    wait_for!(|app: &Workbench, _: &App| cell(app).is_some());
    draw(cx, "");
    let input = view.read_with(cx, |app, _| cell(app).unwrap());
    let focus = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                input.update(cx, |state, cx| {
                    state.set_selections(vec![(0..9, false)], cx);
                    state.focus(w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    focus(cx);
    forget(cx);
    set(cx, "editor.copyWithSyntaxHighlighting", json!(false));
    focus(cx);
    run(cx, clipboard::colored::COPY);
    draw(cx, "");
    assert_eq!(text(cx), "x = 'one'");
    wait_for!(has_page);
    assert_ne!(style(&page(cx).unwrap(), "'one'"), None);
    set(cx, "editor.copyWithSyntaxHighlighting", json!(true));

    open(cx, "main.rs");
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("main.rs")));
    draw(cx, "");
    run(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    window
        .update(cx, |_, w, cx| {
            input.update(cx, |state, cx| {
                state.set_selections(vec![(0..2, false)], cx);
                state.focus(w, cx);
            });
            w.draw(cx).clear(cx);
            w.dispatch_action(Box::new(input::Copy), cx);
        })
        .unwrap();
    window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    assert_eq!(text(cx), "fn");
    wait_for!(has_page);
    assert_eq!(style(&page(cx).unwrap(), "fn"), Some(word));
    run(cx, auxiliary::RETURN);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_none());

    // The middle mouse button pastes what is selected in any program.
    open(cx, "plain.txt");
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("plain.txt")));
    draw(cx, "");
    cx.update(|cx| clipboard::selected::pretend("far\r\naway ", cx));
    let content = |cx: &mut AsyncApp| cx.update(|cx| clipboard::selected::content(cx));
    let now =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| editor(app).read(cx).text().to_string());
    let middle = |cx: &mut AsyncApp, at: usize| {
        let position = view.read_with(cx, |app, cx| {
            let area = editor(app).read(cx).range_to_bounds(&(at..at + 1));
            let area = area.unwrap();
            point(area.left() + px(1.), area.center().y)
        });
        let (button, modifiers) = (MouseButton::Middle, Modifiers::default());
        let down = MouseDownEvent {
            position,
            button,
            modifiers,
            click_count: 1,
            first_mouse: false,
        };
        let up = MouseUpEvent {
            position,
            button,
            modifiers,
            click_count: 1,
        };
        for event in [PlatformInput::MouseDown(down), PlatformInput::MouseUp(up)] {
            view.downgrade()
                .update_in(cx, |_, w, cx| {
                    w.defer(cx, move |w, cx| {
                        w.dispatch_event(event, cx);
                    });
                })
                .unwrap();
            draw(cx, "");
        }
        draw(cx, "");
    };
    middle(cx, 3);
    assert_eq!(now(cx), "fn far\naway main() {}\n");
    draw(cx, "colored-copy-middle");
    select(cx, 0..0);
    wait!(200);
    assert_eq!(content(cx).as_deref(), Some("far\r\naway "));
    key(cx, "shift-right");
    key(cx, "shift-right");
    draw(cx, "");
    wait!(200);
    assert_eq!(content(cx).as_deref(), Some("fn"));
    select(cx, 3..3);
    run(cx, clipboard::selected::PASTE);
    assert_eq!(now(cx), "fn fnfar\naway main() {}\n");
    set(cx, clipboard::selected::SETTING, json!(false));
    select(cx, 0..5);
    wait!(200);
    assert_eq!(content(cx).as_deref(), Some("fn"));
    let before = now(cx);
    middle(cx, 1);
    assert_eq!(now(cx), before);

    println!(
        "Verified the colors of copied code from editors, comparisons, cells and separate windows, and pasting what is selected with the middle mouse button."
    );
}
