//! A file with very many lines: what it goes without, the message about it,
//! its two buttons, and the same file with all features.
use super::{pairs_probe::editor, *};
use gpui::AsyncApp;
use gpui_kit::component::input::RopeExt as _;
use large_files::{FORCE, REOPEN};

const LINES: usize = 300_100;
const SETTING: &str = "editor.largeFileOptimizations";

/// Some code to fold, a line that is wider than the window, and many short ones.
fn source() -> String {
    let long = "wide = wide + 1; ".repeat(60);
    let start = format!("function start() {{\n  let wide = 1;\n  {long}\n  return wide;\n}}\n");
    let mut text = start;
    for line in 5..LINES {
        text.push_str(if line % 2 == 0 { "start();\n" } else { "\n" });
    }
    text
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("large");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("main.js"), "start();\n").unwrap();
    fs::write(base.join("large.js"), source()).unwrap();
    let extension = root.with_file_name("large-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"large","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { CodeLens, DocumentHighlight, Range, languages, window, workspace } = require('vscode');
exports.activate = context => context.subscriptions.push(
  languages.registerCodeLensProvider('javascript', {
    provideCodeLenses: () => [new CodeLens(new Range(0, 0, 0, 1), { title: 'A lens', command: 'large.none' })],
  }),
  languages.registerDocumentHighlightProvider('javascript', {
    provideDocumentHighlights: () => [new DocumentHighlight(new Range(0, 9, 0, 14))],
  }),
  workspace.onDidChangeTextDocument(({ document, contentChanges: [change] }) => {
    if (change) window.showInformationMessage(`${document.lineCount} lines, ${change.text} at ${change.rangeOffset}`);
  }));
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
    let path = root.with_file_name("large").join("large.js");
    let shown = |app: &Workbench| {
        let doc = app.tabs[app.active].doc()?;
        (doc.path.as_ref()?.file_name()? == "large.js").then_some(doc.large)
    };
    // What the messages about large files say.
    let toasts = |app: &Workbench| -> Vec<String> {
        let texts = app.notices.list.toasts().map(|item| &item.text.shown);
        texts
            .filter(|text| text.contains("large") || text.contains("reopen"))
            .cloned()
            .collect()
    };
    let told = |app: &Workbench| {
        let texts = toasts(app);
        texts.len() == 1 && texts[0].starts_with("large.js: tokenization, wrapping, folding")
    };
    let settle = |cx: &mut AsyncApp| (0..3).for_each(|_| draw(cx, ""));
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        settle(cx);
    };
    let open = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| assert!(app.open_file(&path, None, w, cx)))
            .unwrap();
        settle(cx);
    };
    let wraps = |app: &Workbench, cx: &App| {
        let state = editor(app).read(cx);
        state.display_map().display_row_count() > state.text().lines_len()
    };
    let folds = |app: &Workbench, cx: &App| !editor(app).read(cx).fold_candidates().is_empty();
    let marks = |app: &Workbench| {
        let doc = app.tabs[app.active].doc().unwrap();
        doc.occurrences.is_some()
    };
    let has_lens = |app: &Workbench| app.lenses.has_title("A lens");
    // Inside of the function, with its first line above the window.
    let scroll = |cx: &mut AsyncApp| {
        view.update(cx, |app, cx| {
            editor(app).update(cx, |state, cx| {
                let at = state.text().line_start_offset(3);
                state.set_selected_range(at..at, cx);
                let height = state.line_height().unwrap();
                state.set_scroll_offset(gpui::point(gpui::px(0.), -height * 2.), cx);
            });
        });
        settle(cx);
    };
    let sticks = |app: &Workbench| {
        let mut panes = app.sticky.panes.iter();
        panes.any(|pane| !pane.frame.borrow().rows.is_empty())
    };
    let press = |cx: &mut AsyncApp, label: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let found = app.notices.list.toasts().find_map(|toast| {
                    let button = toast.buttons.iter().position(|b| b.label == label)?;
                    Some((toast.id, button))
                });
                let (id, button) = found.unwrap();
                app.press_notice(id, button, w, cx);
            })
            .unwrap();
        settle(cx);
    };

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.large"));
    draw(cx, "");
    view.update(cx, |app, cx| {
        app.write_preference(false, "editor.wordWrap", json!("on"), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    wait_for!(|app: &Workbench, _: &App| has_lens(app));

    open(cx);
    wait_for!(|app: &Workbench, _: &App| shown(app) == Some(true) && told(app));
    draw(cx, "large-file");
    run(cx, "wrap");
    scroll(cx);
    // Give everything that must not come some time.
    cx.background_executor().timer(Duration::from_secs(2)).await;
    settle(cx);
    view.read_with(cx, |app, cx| {
        assert_eq!(app.tabs[app.active].doc().unwrap().language(), "javascript");
        assert!(!wraps(app, cx) && !folds(app, cx) && !marks(app));
        assert!(!has_lens(app) && !sticks(app));
    });

    // Extensions still follow the text.
    key(cx, "cmd-home");
    key(cx, "x");
    let heard = format!("{} lines, x at 0", LINES + 1);
    wait_for!(|app: &Workbench, _: &App| {
        let mut texts = app.notices.list.toasts().map(|item| &item.text.shown);
        texts.any(|text| *text == heard)
    });
    key(cx, "cmd-z");

    // With the button, the next editor of the file has everything.
    press(cx, FORCE);
    view.read_with(cx, |app, _| {
        assert_eq!(app.settings.user[SETTING], false);
        assert_eq!(shown(app), Some(true));
        assert_eq!(toasts(app), [REOPEN]);
    });
    run(cx, "close");
    open(cx);
    wait_for!(|app: &Workbench, cx: &App| shown(app) == Some(false)
        && wraps(app, cx)
        && folds(app, cx)
        && has_lens(app));
    scroll(cx);
    // A hidden window only draws when it is asked.
    for _ in 0..200 {
        if view.read_with(cx, |app, _| marks(app) && sticks(app)) {
            break;
        }
        (cx.background_executor())
            .timer(Duration::from_millis(50))
            .await;
        draw(cx, "");
    }
    view.read_with(cx, |app, _| assert!(marks(app) && sticks(app)));
    draw(cx, "large-file-features");
    view.read_with(cx, |app, _| assert!(!told(app)));
    run(cx, "close");

    // The message can stay away.
    run(cx, "notifications.clearAll");
    view.update(cx, |app, cx| {
        app.write_preference(false, SETTING, json!(true), cx)
            .unwrap();
    });
    open(cx);
    wait_for!(|app: &Workbench, _: &App| shown(app) == Some(true) && told(app));
    press(cx, "Don't Show Again");
    run(cx, "close");
    open(cx);
    view.read_with(cx, |app, _| {
        assert_eq!(shown(app), Some(true));
        assert!(toasts(app).is_empty());
    });
    println!(
        "Verified a file with 300,000 lines without colors, folding, wrapping, lenses, highlights and sticky lines, the message about it, its buttons and the setting."
    );
}
