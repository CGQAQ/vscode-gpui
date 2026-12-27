//! Every other kind of editor in a window of its own: a comparison, a merge, a
//! search, a notebook with a page among its outputs, pages of extensions and
//! of the web. A page keeps what is in it when it changes the window.
use super::{
    editor_windows_probe::{picture, press, strike},
    *,
};
use crate::workbench::{auxiliary::Snapshot, groups::MAIN};
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::{git_fixture::run as git, merge};

const EXTENSION: &str = r"
const { window, commands, WorkspaceEdit, workspace, Range } = require('vscode');
const html = `<!DOCTYPE html><input id=field><script>
  const api = acquireVsCodeApi();
  let heard = 0;
  addEventListener('message', event => { heard = event.data.heard; });
  const say = message => api.postMessage(message);
  const keep = value => api.setState({ value });
</script>`;
function fill(panel, answer) {
  panel.webview.options = { enableScripts: true };
  panel.webview.onDidReceiveMessage(answer);
  panel.webview.html = html;
}
let count = 0;
exports.activate = context => context.subscriptions.push(
  window.registerCustomEditorProvider('cards.view', {
    resolveCustomTextEditor(document, panel) {
      fill(panel, text => {
        const edit = new WorkspaceEdit();
        edit.insert(document.uri, document.positionAt(0), text);
        workspace.applyEdit(edit);
      });
    },
  }),
  commands.registerCommand('cards.panel', () => {
    const panel = window.createWebviewPanel('cards.panel', 'Panel', -1);
    fill(panel, () => panel.webview.postMessage({ heard: ++count }));
  }),
  window.registerWebviewPanelSerializer('cards.panel', {
    async deserializeWebviewPanel(panel, state) {
      panel.title = 'Panel ' + state.value;
      fill(panel, () => {});
    },
  }));
";

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("every-window")
}

pub(super) fn launch(root: &Path) -> Launch {
    use base64::prelude::*;
    let extension = root.with_file_name("cards-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"cards","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"commands":[{"command":"cards.panel","title":"Panel"}],
        "customEditors":[{"viewType":"cards.view","displayName":"Card View",
        "selector":[{"filenamePattern":"*.card"}],"priority":"default"}]}}"#,
    )
    .unwrap();
    fs::write(extension.join("extension.cjs"), EXTENSION).unwrap();

    let base = folder(root);
    fs::create_dir(&base).unwrap();
    git(&base, &["init", "--template=", "-b", "main"]);
    git(&base, &["config", "core.autocrlf", "false"]);
    let write = |name: &str, text: &str| fs::write(base.join(name), text).unwrap();
    for side in ["base", "other", "main"] {
        match side {
            "other" => drop(git(&base, &["checkout", "-b", "other"])),
            "main" => drop(git(&base, &["checkout", "main"])),
            _ => {}
        }
        write("both.txt", &format!("first\n{side}\nlast\n"));
        git(&base, &["add", "--all"]);
        git(&base, &["commit", "-m", side]);
    }
    let merge = std::process::Command::new("git")
        .current_dir(&base)
        .args(["-c", "user.name=Synthetic"])
        .args(["-c", "user.email=test@example.invalid"])
        .args(["merge", "--no-edit", "other"])
        .output()
        .unwrap();
    assert_eq!(merge.status.code(), Some(1));
    write("old.txt", "a\nb\nc\nd\n");
    write("new.txt", "a\nB\nc\nD\n");
    write("four.card", "four\n");
    write(
        "page.html",
        "<!doctype html><title>Kept page</title><input id=field><p>Text</p>",
    );
    let data = BASE64_STANDARD.encode(r#"{"title":"Completion","value":70}"#);
    let output = json!([[{"mime": "application/vnd.test.chart", "base64": data}]]);
    let cells = json!([
        {"language": "plaintext", "text": "progress", "outputs": output},
        {"language": "plaintext", "text": "more"},
    ]);
    write("chart.gpnb", &json!({ "cells": cells }).to_string());
    open_folder(root)
}

/// What a script finds in the page of the active editor.
async fn ask(view: &Entity<Workbench>, cx: &mut AsyncApp, script: &str) -> Value {
    #[cfg(windows)]
    {
        let browser = view.read_with(cx, |app, _| match &app.tabs[app.active] {
            Tab::Browser(page) => {
                let query = json!({"expression": script, "returnByValue": true});
                Some(page.browser.devtools("Runtime.evaluate", query))
            }
            _ => None,
        });
        if let Some(found) = browser {
            return found.await.unwrap_or_default()["result"]["value"].clone();
        }
    }
    let (tell, told) = std::sync::mpsc::channel();
    view.read_with(cx, |app, _| match &app.tabs[app.active] {
        Tab::Notebook(book) => book.ask_page(0, script, tell),
        tab => {
            let tell = move |found: String| drop(tell.send(found));
            tab.pane().unwrap().panel.probe(script, tell).unwrap();
        }
    });
    for _ in 0..50 {
        if let Ok(found) = told.try_recv() {
            return serde_json::from_str(&found).unwrap_or_default();
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
    Value::Null
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    let windows = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.auxiliary_windows());
    let names = |cx: &mut AsyncApp| -> Vec<Vec<String>> {
        let windows = windows(cx).into_iter();
        let words = |window: Snapshot| window.groups.iter().map(|names| names.join(" ")).collect();
        windows.map(words).collect()
    };
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..250 {
                draw(cx, "");
                for window in windows(cx).into_iter().filter_map(|found| found.window) {
                    picture(cx, window, "");
                }
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    // Wait until the page of the active editor says yes.
    macro_rules! wait_page {
        ($script:expr) => {{
            let mut found = Value::Null;
            for _ in 0..250 {
                draw(cx, "");
                for window in windows(cx).into_iter().filter_map(|found| found.window) {
                    picture(cx, window, "");
                }
                found = ask(view, cx, $script).await;
                if found == true {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            assert_eq!(found, true, "{}", $script);
        }};
    }
    let count = |count: usize| {
        move |app: &Workbench, _: &App| {
            let windows = app.auxiliary_windows();
            windows.len() == count && windows.iter().all(|found| found.window.is_some())
        }
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.turn_home(w, cx);
                app.command(&Cmd(id), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let dispatch = |cx: &mut AsyncApp, window: AnyWindowHandle, id: &'static str| {
        picture(cx, window, "");
        window
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        // The command may have closed it.
        let open = windows(cx).iter().any(|found| found.window == Some(window));
        if open {
            picture(cx, window, "");
        }
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.turn_home(w, cx);
                app.open_file(&path, None, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let place = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            assert!(app.active < app.tabs.len());
            app.window_of_tab(app.active)
        })
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.cards"));

    // A comparison takes text in its window, and its commands work there.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.compare_files(base.join("old.txt"), base.join("new.txt"), w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.compared().is_some_and(|diff| diff.is_live()));
    run(cx, auxiliary::MOVE);
    wait_for!(count(1));
    let first = windows(cx).remove(0).window.unwrap();
    let focused = |cx: &mut AsyncApp, window: AnyWindowHandle| {
        picture(cx, window, "");
        window
            .update(cx, |_, w, cx| {
                let app = view.read(cx);
                let editor = app.tabs[app.active].editor();
                editor.is_some_and(|editor| editor.focus_handle(cx).is_focused(w))
            })
            .unwrap()
    };
    assert!(focused(cx, first));
    let rows = |app: &Workbench| app.compared().unwrap().shown().rows;
    let before = view.read_with(cx, |app, _| rows(app));
    strike(cx, first, "x");
    strike(cx, first, "enter");
    wait_for!(|app: &Workbench, _: &App| rows(app) > before);
    picture(cx, first, "every-window-comparison");
    strike(cx, first, "cmd-z");
    strike(cx, first, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| rows(app) == before);
    let line = |app: &Workbench, cx: &App| {
        let editor = app.tabs[app.active].editor().unwrap().read(cx);
        Pos::at(editor.text(), editor.cursor()).line
    };
    // It opened at the first change.
    strike(cx, first, "alt-f5");
    wait_for!(move |app: &Workbench, cx: &App| line(app, cx) == 3);
    strike(cx, first, "shift-alt-f5");
    wait_for!(move |app: &Workbench, cx: &App| line(app, cx) == 1);

    // A search goes beside it, and its text fields take the keyboard.
    dispatch(cx, first, search_editor::NEW);
    wait_for!(|app: &Workbench, _: &App| matches!(app.tabs[app.active], Tab::Search(_)));
    assert_ne!(place(cx), MAIN);
    for part in ["l", "a", "s", "t"] {
        strike(cx, first, part);
    }
    strike(cx, first, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        let Tab::Search(page) = &app.tabs[app.active] else {
            return false;
        };
        !page.marks.is_empty()
    });
    picture(cx, first, "every-window-search");
    dispatch(cx, first, "close");

    // A merge opens in the main window and goes to a window with its editors.
    open(cx, "both.txt");
    view.update(cx, |app, cx| app.refresh_git(cx));
    wait_for!(|app: &Workbench, _: &App| app.git.changes.iter().any(|change| change.conflict));
    run(cx, merge::OPEN);
    wait_for!(|app: &Workbench, _: &App| app.active_merge().is_some());
    run(cx, auxiliary::MOVE);
    wait_for!(count(2));
    let second = windows(cx).remove(1).window.unwrap();
    assert!(focused(cx, second));
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_merge().unwrap().open_conflicts(), 1);
    });
    picture(cx, second, "every-window-merge");
    dispatch(cx, second, merge::NEXT);
    dispatch(cx, second, merge::TOGGLE_LEFT);
    wait_for!(|app: &Workbench, _: &App| app.active_merge().unwrap().open_conflicts() == 0);
    dispatch(cx, second, auxiliary::RETURN);
    wait_for!(count(1));
    assert_eq!(place(cx), MAIN);
    // Its steps come along.
    let main = bound::main_window(view.entity_id()).unwrap();
    strike(cx, main, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| app.active_merge().unwrap().open_conflicts() == 1);

    // The page of an output goes along with its notebook.
    let book = base.join("chart.gpnb");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&book, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        app.output
            .iter()
            .any(|line| line.contains("Chart renderer ready"))
    });
    wait_page!("document.body.innerText.includes('70%') && (window.kept = 5) === 5");
    run(cx, auxiliary::MOVE);
    wait_for!(count(2));
    let third = windows(cx).remove(1).window.unwrap();
    wait_page!("window.kept === 5 && document.visibilityState === 'visible'");
    picture(cx, third, "every-window-notebook");
    // Another cell is written in the window.
    strike(cx, third, "down");
    strike(cx, third, "enter");
    strike(cx, third, "z");
    wait_for!(|app: &Workbench, _: &App| {
        let Tab::Notebook(book) = &app.tabs[app.active] else {
            return false;
        };
        book.dirty && book.texts().any(|doc| doc.text.contains('z'))
    });
    strike(cx, third, "cmd-s");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    assert!(fs::read_to_string(&book).unwrap().contains('z'));
    // A second editor of it takes text in a window of its own, too.
    dispatch(cx, third, auxiliary::COPY);
    wait_for!(count(3));
    let copy = windows(cx).remove(2).window.unwrap();
    let alike = |letter: char| {
        move |app: &Workbench, _: &App| {
            let books = app.tabs.iter().filter_map(Tab::book);
            let texts = books.map(|book| book.texts().map(|doc| doc.text.clone()).collect());
            let texts: Vec<Vec<_>> = texts.collect();
            texts.len() == 2
                && texts[0] == texts[1]
                && texts[0].iter().any(|text| text.contains(letter))
        }
    };
    wait_for!(alike('z'));
    wait_page!("document.body.innerText.includes('70%') && document.visibilityState === 'visible'");
    strike(cx, copy, "enter");
    strike(cx, copy, "y");
    wait_for!(alike('y'));
    picture(cx, copy, "every-window-notebook-copy");
    picture(cx, third, "every-window-notebook-first");
    strike(cx, copy, "cmd-s");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    dispatch(cx, copy, "close");
    wait_for!(count(2));
    // The first one goes on.
    dispatch(cx, third, "notebook.focusTop");
    wait_page!("document.visibilityState === 'visible'");

    // An editor of an extension keeps its page and changes its file.
    open(cx, "four.card");
    wait_for!(|app: &Workbench, _: &App| matches!(app.tabs[app.active], Tab::Custom(_)));
    wait_page!("(window.field?.value ?? null) !== null && (window.kept = 6) === 6");
    let _ = ask(view, cx, "field.value = 'typed'; true").await;
    run(cx, auxiliary::MOVE);
    wait_for!(count(3));
    let fourth = windows(cx).remove(2).window.unwrap();
    wait_page!(
        "window.kept === 6 && field.value === 'typed' && document.visibilityState === 'visible'"
    );
    let _ = ask(view, cx, "say('more '); true").await;
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.tabs[app.active].doc().unwrap();
        doc.text.as_ref() == "more four\n" && doc.dirty()
    });
    dispatch(cx, fourth, "save");
    let card = base.join("four.card");
    wait_for!(|_: &Workbench, _: &App| fs::read_to_string(&card).unwrap() == "more four\n");
    // The same text as text, and back.
    dispatch(cx, fourth, editor_types::TOGGLE);
    wait_for!(|app: &Workbench, _: &App| matches!(app.tabs[app.active], Tab::Doc(_)));
    assert!(focused(cx, fourth));
    dispatch(cx, fourth, editor_types::TOGGLE);
    wait_for!(|app: &Workbench, _: &App| matches!(app.tabs[app.active], Tab::Custom(_)));
    assert_ne!(place(cx), MAIN);
    // When its window closes, one that isn't saved goes to the main window.
    wait_page!("(window.field?.value ?? null) !== null && (window.kept = 9) === 9");
    let _ = ask(view, cx, "say('and '); true").await;
    wait_for!(|app: &Workbench, _: &App| app.tabs[app.active].dirty());
    dispatch(cx, fourth, crate::workbench::windows::CLOSE);
    wait_for!(count(2));
    view.read_with(cx, |app, _| {
        let ix = app.index(&card).unwrap();
        assert_eq!(app.window_of_tab(ix), MAIN);
    });
    open(cx, "four.card");
    wait_page!("window.kept === 9 && document.visibilityState === 'visible'");
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    run(cx, auxiliary::MOVE);
    wait_for!(count(3));
    let fourth = windows(cx).remove(2).window.unwrap();

    // A command there opens a page of its own there.
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command","id":"cards.panel","args":[]}));
    });
    wait_for!(|app: &Workbench, _: &App| matches!(app.tabs[app.active], Tab::Web(_)));
    assert_eq!(names(cx)[2], ["four.card Panel"]);
    wait_page!("keep(7); say('hello'); heard === 1 || heard > 1");
    picture(cx, fourth, "every-window-panel");
    dispatch(cx, fourth, auxiliary::MOVE);
    wait_for!(count(4));
    wait_page!("heard > 0 && document.visibilityState === 'visible'");

    // A page of the web keeps what was typed. Its address is a field there.
    open(cx, "page.html");
    run(cx, browsers::OPEN_FILE);
    wait_for!(|app: &Workbench, _: &App| {
        matches!(&app.tabs[app.active], Tab::Browser(page) if page.title == "Kept page")
    });
    wait_page!("field.value = 'typed'; (window.kept = 8) === 8");
    run(cx, auxiliary::MOVE);
    wait_for!(count(5));
    let sixth = windows(cx).remove(4).window.unwrap();
    wait_page!(
        "window.kept === 8 && field.value === 'typed' && document.visibilityState === 'visible'"
    );
    dispatch(cx, sixth, browsers::ADDRESS);
    sixth
        .update(cx, |_, w, cx| {
            let app = view.read(cx);
            let Tab::Browser(page) = &app.tabs[app.active] else {
                panic!("the page is not in front");
            };
            assert!(page.address.focus_handle(cx).is_focused(w));
        })
        .unwrap();
    picture(cx, sixth, "every-window-browser");
    press(cx, sixth, 500., 17.);
    dispatch(cx, sixth, auxiliary::RETURN);
    wait_for!(count(4));
    wait_page!("window.kept === 8 && document.visibilityState === 'visible'");
    run(cx, "close");

    // All that a file or an extension can bring back is there again.
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs.iter().any(|tab| match tab {
            Tab::Web(pane) => pane.panel.state().is_some(),
            _ => false,
        })
    });
    let project = view
        .downgrade()
        .update_in(cx, |app, _, cx| {
            app.finish_session(false).unwrap();
            app.session.take();
            app.auxiliary.release(cx);
            app.workspace.project.clone()
        })
        .unwrap();
    let launch = Launch {
        project,
        ..open_folder(root)
    };
    let options = gpui::WindowOptions {
        show: cfg!(windows),
        focus: false,
        ..Default::default()
    };
    let (last, again) = cx
        .update(|cx| {
            gpui_kit::open_window(options, cx, move |w, cx| {
                cx.new(|cx| Workbench::new(launch, w, cx))
            })
        })
        .await
        .unwrap();
    let view = &again;
    let back = |app: &Workbench, _: &App| {
        let windows = app.auxiliary_windows().into_iter();
        let mut names: Vec<_> = windows
            .map(|found| found.groups.concat().join(" "))
            .collect();
        names.sort();
        names == ["Panel 7", "chart.gpnb", "four.card"]
    };
    for _ in 0..250 {
        let _ = last.update(cx, |_, w, cx| w.draw(cx).clear(cx));
        for found in view.read_with(cx, |app, _| app.auxiliary_windows()) {
            if let Some(window) = found.window {
                picture(cx, window, "");
            }
        }
        if view.read_with(cx, back) {
            break;
        }
        let pause = Duration::from_millis(40);
        cx.background_executor().timer(pause).await;
    }
    let names = view.read_with(cx, |app, _| {
        let windows = app.auxiliary_windows().into_iter();
        windows.map(|found| found.groups).collect::<Vec<_>>()
    });
    assert!(view.read_with(cx, back), "{names:?}");
    view.update(cx, |app, cx| {
        app.finish_session(true).unwrap();
        app.session.take();
        app.auxiliary.release(cx);
    });
    last.update(cx, |_, w, _| w.remove_window()).unwrap();

    println!(
        "Verified comparisons, merges, searches, notebooks, pages of extensions and browser tabs in windows of their own: what they keep on the way, typing, commands and saving there, and their return after a restart."
    );
}

fn open_folder(root: &Path) -> Launch {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![folder(root)]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            root.with_file_name("cards-extension"),
            here.join("examples/notebook-extension"),
            here.join("host/test/notebook-renderer-fixture"),
        ],
    }
}
