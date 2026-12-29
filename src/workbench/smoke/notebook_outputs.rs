//! All outputs of a cell at once, those that are empty, one in a tab of its
//! own, and the places where cells failed.
use super::*;
use gpui::AsyncApp;

const FIRST: &str = "first\n\n<p id=two>second</p>\n\nthird";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-outputs");
    fs::create_dir_all(&base).unwrap();
    let cells = json!([
        {"language": "markdown", "text": "# Outputs"},
        {"language": "plaintext", "text": "outputs"},
        {"language": "plaintext", "text": "one\ntwo bad words"},
        {"language": "plaintext", "text": "plain"},
    ]);
    let book = json!({ "cells": cells }).to_string();
    fs::write(base.join("outputs.gpnb"), book).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            here.join("examples/notebook-extension"),
            here.join("host/test/notebook-failure-fixture"),
        ],
    }
}

fn book(app: &Workbench) -> &notebook::Notebook {
    let book = app.tabs.iter().find_map(|tab| match tab {
        Tab::Notebook(book) => Some(book),
        _ => None,
    });
    book.expect("The notebook is open")
}

fn failures(app: &Workbench) -> usize {
    let own = |problem: &&host::Problem| problem.owner == "workbench.notebook.cellDiagnostics";
    app.problems.iter().filter(own).count()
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
    let base = workspace::canonicalize(root.with_file_name("notebook-outputs")).unwrap();
    let path = base.join("outputs.gpnb");
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    let select = |cx: &mut AsyncApp, index: usize| {
        run(cx, "notebook.focusTop");
        for _ in 0..index {
            run(cx, "notebook.focusNextEditor");
        }
        press(cx, "escape");
        view.read_with(cx, |app, _| assert_eq!(book(app).selection.focus, index));
    };
    let chosen = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).whole_output(1).1);
    let is_true = |cx: &mut AsyncApp, name: &str| {
        let state = view
            .downgrade()
            .update_in(cx, |app, w, cx| app.notebook_state(w, cx))
            .unwrap();
        notebook::State::get(state.as_ref(), name) == Some("true")
    };
    // Waits until a script in the page of the second cell says yes.
    let asks = async |cx: &mut AsyncApp, script: &str| {
        for _ in 0..200 {
            let (tx, rx) = std::sync::mpsc::channel();
            view.read_with(cx, |app, _| book(app).ask_page(1, script, tx));
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
            draw(cx, "");
            if rx.try_recv().is_ok_and(|answer| answer == "true") {
                return;
            }
        }
        panic!("The page never said yes to {script}");
    };

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.notebook-failures"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));

    // The toolbar can clear outputs, once there are some.
    let tool = |cx: &mut AsyncApp, id: &str| {
        draw(cx, "");
        let bars = view.read_with(cx, |app, _| app.parts.links.bars.like("notebook-tools-"));
        assert_eq!(bars.len(), 1, "{bars:?}");
        bars[0].1.iter().any(|name| name.ends_with(id))
    };
    let clears = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).clears_outputs(app));
    const TO_FAILED: &str = "notebook.revealLastFailedCell";
    assert_eq!(clears(cx), Some(false));
    assert!(!tool(cx, TO_FAILED));
    // The menu of a cell is also in the one of its text.
    select(cx, 1);
    press(cx, "enter");
    let entries = view.downgrade().update_in(cx, |app, w, cx| {
        let mut items = app.text_entries(w, cx);
        let of_cell = items.inner("Notebook Cell").map(std::mem::take).unwrap();
        (items.titles(), of_cell.titles())
    });
    let (all, of_cell) = entries.unwrap();
    assert!(
        all.iter().any(|title| title == "Command Palette…"),
        "{all:?}"
    );
    for title in [
        "Cut Cell",
        "Split Cell",
        "Insert Cell",
        "Collapse Cell Input",
        "Delete Cell",
    ] {
        assert!(
            of_cell.iter().any(|entry| entry == title),
            "{title}: {of_cell:?}"
        );
    }
    press(cx, "escape");

    // Outputs without anything to see take no place, also those with a page.
    select(cx, 1);
    press(cx, "ctrl-enter");
    wait_for!(|app: &Workbench, _: &App| book(app).parts_of(1, app).len() == 5);
    assert_eq!(clears(cx), Some(true));
    let named = Some("Failing Text");
    wait_for!(|app: &Workbench, _: &App| book(app).kernel.label.as_deref() == named);
    for _ in 0..200 {
        draw(cx, "");
        if view.read_with(cx, |app, _| book(app).whole_output(1).0 == [1, 3]) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    // The titles of the entries.
    const SHOW: &str = "Show Empty Outputs";
    const PREVIEW: &str = "Open in Output Preview";
    let has = |menu: &[String], title: &str| menu.iter().any(|entry| entry == title);
    view.read_with(cx, |app, _| {
        assert_eq!(
            book(app).whole_output(1).0,
            [1, 3],
            "{:?}",
            book(app).parts_of(1, app)
        );
        let menu = book(app).output_menu(1, 0, app);
        assert!(has(&menu, SHOW) && !has(&menu, PREVIEW), "{menu:?}");
    });
    draw(cx, "notebook-outputs-hidden");

    // Everything is selected as long as the keyboard is there.
    asks(cx, "document.body.innerText.trim() === 'second'").await;
    run(cx, "notebook.cell.output.selectAll");
    assert!(!chosen(cx), "The list has the keyboard");
    press(
        cx,
        if cfg!(target_os = "macos") {
            "ctrl-cmd-down"
        } else {
            "cmd-shift-down"
        },
    );
    assert!(is_true(cx, "notebookOutputFocused"));
    press(cx, "cmd-a");
    // A page that has the keyboard says so a moment later.
    wait_for!(|app: &Workbench, _: &App| book(app).whole_output(1).1);
    draw(cx, "notebook-outputs-selected");
    asks(cx, "getSelection().toString().trim() === 'second'").await;
    cx.update(|cx| clipboard::put(gpui::ClipboardItem::new_string("-".into()), cx));
    press(cx, "cmd-c");
    let copied = |cx: &mut AsyncApp| cx.update(|cx| clipboard::get(cx)?.text());
    for _ in 0..100 {
        if copied(cx).as_deref() == Some(FIRST) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    assert_eq!(copied(cx).as_deref(), Some(FIRST));
    press(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| !book(app).whole_output(1).1);
    asks(cx, "getSelection().toString() === ''").await;
    // The page tells the workbench about its own keys.
    run(cx, "notebook.cell.focusInOutput");
    asks(
        cx,
        "(() => { const mac = /^Mac/.test(navigator.platform); \
            return !dispatchEvent(new KeyboardEvent('keydown', { key: 'a', cancelable: true, \
            ctrlKey: !mac, metaKey: mac })); })()",
    )
    .await;
    wait_for!(|app: &Workbench, _: &App| book(app).whole_output(1).1);
    press(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| !book(app).whole_output(1).1);

    run(cx, "notebook.cellOuput.showEmptyOutputs");
    draw(cx, "notebook-outputs-all");
    view.read_with(cx, |app, _| {
        assert_eq!(book(app).whole_output(1).0, [] as [usize; 0]);
        let menu = book(app).output_menu(1, 0, app);
        assert!(!has(&menu, SHOW), "{menu:?}");
    });

    // One output in a tab beside the notebook, and another one in its place.
    set(
        cx,
        "notebook.output.openInPreviewEditor.enabled",
        json!(true),
    );
    view.read_with(cx, |app, _| {
        let menu = book(app).output_menu(1, 2, app);
        assert!(has(&menu, PREVIEW), "{menu:?}");
    });
    let preview = |cx: &mut AsyncApp, index: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.notebook_index(&path).unwrap();
                app.activate(ix, w, cx);
                app.click_output(1, index, cx);
                app.command(&Cmd(notebook::output_preview::OPEN), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    preview(cx, 2);
    for _ in 0..200 {
        draw(cx, "");
        let shown = view.read_with(cx, |app, _| app.output_preview());
        if shown.as_deref() == Some("page text/html shown") {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    view.read_with(cx, |app, _| {
        assert_eq!(
            app.output_preview().as_deref(),
            Some("page text/html shown")
        );
        assert!(app.groups.split());
        assert_ne!(app.notebook_index(&path), Some(app.active));
    });
    draw(cx, "notebook-outputs-page");
    let tabs = view.read_with(cx, |app, _| app.tabs.len());
    preview(cx, 0);
    wait_for!(|app: &Workbench, _: &App| app.output_preview().as_deref() == Some("text: first"));
    draw(cx, "notebook-outputs-text");
    view.read_with(cx, |app, _| assert_eq!(app.tabs.len(), tabs));
    run(cx, "close");
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs.len(), tabs - 1);
        assert_eq!(app.notebook_index(&path), Some(app.active));
    });

    // The place where a cell failed is marked, and extensions have a fix.
    let text = |app: &Workbench| book(app).texts().nth(2).unwrap().text.clone();
    select(cx, 2);
    assert!(!is_true(cx, "notebookCellHasErrorDiagnostics"));
    press(cx, "ctrl-enter");
    wait_for!(|app: &Workbench, _: &App| failures(app) == 1);
    assert!(is_true(cx, "notebookCellHasErrorDiagnostics"));
    // A button leads to the cell that failed.
    select(cx, 0);
    assert!(tool(cx, TO_FAILED));
    run(cx, TO_FAILED);
    draw(cx, "notebook-outputs-tools");
    run(cx, "problems");
    draw(cx, "notebook-outputs-failure");
    run(cx, "problems");
    select(cx, 2);
    press(cx, "cmd-.");
    wait_for!(|app: &Workbench, _: &App| app.action_list.is_about("Quick Fix"));
    draw(cx, "notebook-outputs-fix");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| text(app).contains("two good words"));
    wait_for!(|app: &Workbench, _: &App| failures(app) == 0);

    // It leaves with the setting too.
    press(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| text(app).contains("two bad words"));
    press(cx, "escape");
    press(cx, "ctrl-enter");
    wait_for!(|app: &Workbench, _: &App| failures(app) == 1);
    set(cx, "notebook.cellFailureDiagnostics", json!(false));
    wait_for!(|app: &Workbench, _: &App| failures(app) == 0);

    // The button leaves after a run without a mistake.
    assert!(tool(cx, TO_FAILED));
    select(cx, 3);
    press(cx, "ctrl-enter");
    wait_for!(
        |app: &Workbench, _: &App| !app.parts.links.bars.like("notebook-tools-")[0]
            .1
            .iter()
            .any(|name| name.ends_with(TO_FAILED))
    );
    run(cx, "notebook.clearAllCellsOutputs");
    wait_for!(|app: &Workbench, _: &App| book(app).clears_outputs(app) == Some(false));

    println!(
        "Verified outputs of notebooks: all selected and copied, empty ones, one in a tab of its own, and the places where cells failed with their fixes."
    );
}
