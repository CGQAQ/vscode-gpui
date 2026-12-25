//! An interactive window: its box and its keys, what ran before, windows that
//! close with and without a question, and one that comes back after a restart.
use super::{pairs_probe::shown, *};
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("interactive");
    fs::create_dir_all(&base).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            here.join("examples/notebook-extension"),
            here.join("host/test/interactive-fixture"),
        ],
    }
}

fn front(app: &Workbench) -> Option<&notebook::Notebook> {
    match app.tabs.get(app.active) {
        Some(Tab::Notebook(book)) => Some(book),
        _ => None,
    }
}

fn book(app: &Workbench) -> &notebook::Notebook {
    front(app).expect("No notebook is in front")
}

/// The cells without what they have printed.
fn cells(app: &Workbench) -> Vec<String> {
    let cells = book(app).sketch().into_iter();
    cells
        .map(|cell| cell.split(" =").next().unwrap().to_owned())
        .collect()
}

/// What the cells have printed.
fn printed(app: &Workbench) -> Vec<String> {
    let book = book(app);
    let cells = 0..book.sketch().len();
    cells.map(|ix| book.parts_of(ix, app).concat()).collect()
}

fn written(app: &Workbench, cx: &App) -> String {
    let texts: Vec<_> = book(app).texts().collect();
    shown(texts.last().unwrap().editor.read(cx))
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..100 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
            draw(cx, "");
        }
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
    };
    let ask = |cx: &mut AsyncApp, args: Value| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":"test.interactive","args":args}));
        });
    };
    let state = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.notebook_state(w, cx).unwrap())
            .unwrap()
    };
    let sketch = |cx: &mut AsyncApp| view.read_with(cx, |app, _| cells(app));
    let text = |cx: &mut AsyncApp| view.read_with(cx, written);
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };

    // The extension host reads the settings on its own.
    macro_rules! ask_to_save {
        ($value:literal) => {{
            set(cx, "interactiveWindow.promptToSaveOnClose", json!($value));
            let heard = json!({"asks": $value}).to_string();
            for _ in 0..100 {
                ask(cx, json!(["asks"]));
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
                if view.read_with(cx, |app, _| app.output.back() == Some(&heard)) {
                    break;
                }
            }
            view.read_with(cx, |app, _| assert_eq!(app.output.back(), Some(&heard)));
        }};
    }

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.interactive-fixture"));
    ask(cx, json!(["open", null, "adder", "Numbers"]));
    wait_for!(|app: &Workbench, _: &App| front(app).is_some_and(|book| book.is_interactive()));
    draw(cx, "interactive-empty");
    let now = state(cx);
    assert!(now.asks && now.interactive && !now.list && !now.text);
    assert_eq!(text(cx), "|");
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs[app.active].title(), "Numbers")
    });

    // Enter runs, and the box is empty again. The kernel is busy with a cell
    // while the next ones wait for it.
    press(cx, &["1", "+", "2", "enter"]);
    wait_for!(|app: &Workbench, _: &App| printed(app) == ["text: sum 3"]);
    assert_eq!(text(cx), "|");
    assert!(state(cx).asks);
    press(cx, &["w", "a", "i", "t", "enter", "4", "enter"]);
    wait_for!(|app: &Workbench, _: &App| printed(app)[2] == "text: sum 4");
    assert_eq!(view.read_with(cx, |app, _| printed(app)[1].clone()), "");
    draw(cx, "interactive-running");
    ask(cx, json!(["release"]));
    wait_for!(|app: &Workbench, _: &App| printed(app)[1] == "text: waited");
    view.read_with(cx, |app, _| assert!(!app.tabs[app.active].dirty()));

    // What ran before, and what was being written.
    press(cx, &["5", "up"]);
    assert_eq!(text(cx), "|5");
    press(cx, &["up"]);
    assert_eq!(text(cx), "|4");
    press(cx, &["up", "up", "up"]);
    assert_eq!(text(cx), "|1+2");
    press(cx, &["down"]);
    assert_eq!(text(cx), "1+2|");
    press(cx, &["down"]);
    assert_eq!(text(cx), "|wait");
    press(cx, &["down", "down", "down", "down"]);
    assert_eq!(text(cx), "|5");
    run(cx, "interactive.input.clear");
    assert_eq!(text(cx), "|");
    press(cx, &["cmd-z"]);
    assert!(text(cx).contains('5'));
    run(cx, "interactive.input.clear");

    // Suggestions keep their keys.
    press(cx, &["4"]);
    press(cx, &["ctrl-space"]);
    wait_for!(|app: &Workbench, _: &App| suggested(app) == ["40+2", "4000+2"]);
    draw(cx, "interactive-suggestions");
    press(cx, &["down", "enter"]);
    wait_for!(|app: &Workbench, cx: &App| written(app, cx) == "4000+2|");
    press(cx, &["cmd-enter"]);
    wait_for!(|app: &Workbench, _: &App| printed(app).last().unwrap() == "text: sum 4002");

    // The cells can be read, copied and deleted, but not written.
    if cfg!(target_os = "macos") {
        run(cx, "interactive.history.focus");
    } else {
        press(cx, &["ctrl-up"]);
    }
    assert!(state(cx).list);
    let ran = ["code 1+2", "code wait", "code 4", "code 4000+2"];
    let marked = |at: usize| -> Vec<String> {
        let mark = |(ix, text)| format!("{} {text}", if ix == at { ">" } else { " " });
        ran.into_iter().enumerate().map(mark).collect()
    };
    assert_eq!(sketch(cx), marked(3));
    press(cx, &["up", "enter", "7", "backspace", "enter"]);
    assert_eq!(sketch(cx), marked(2));
    assert!(state(cx).text && !state(cx).asks);
    press(cx, &["escape", "b", "a", "x", "shift-enter"]);
    assert_eq!(sketch(cx), marked(2));
    press(cx, &["d", "d"]);
    assert_eq!(sketch(cx).len(), 3);
    press(cx, &["cmd-z"]);
    assert_eq!(sketch(cx), marked(2));
    run(cx, "interactive.input.focus");
    assert!(state(cx).asks);

    // Code of an extension is collapsed at first, that of the user is not.
    ask(cx, json!(["add", "6"]));
    wait_for!(|app: &Workbench, _: &App| book(app).sketch().len() == 5);
    assert_eq!(sketch(cx)[4], "  code -in 6");
    set(
        cx,
        "interactiveWindow.collapseCellInputCode",
        json!("always"),
    );
    press(cx, &["7", "enter"]);
    wait_for!(|app: &Workbench, _: &App| printed(app).last().unwrap() == "text: sum 7");
    assert_eq!(sketch(cx)[5], "> code -in 7");
    set(
        cx,
        "interactiveWindow.collapseCellInputCode",
        json!("never"),
    );
    ask(cx, json!(["add", "8"]));
    wait_for!(|app: &Workbench, _: &App| book(app).sketch().len() == 7);
    assert_eq!(sketch(cx)[6], "  code 8");
    draw(cx, "interactive-collapsed");

    // Enter starts a line where Shift+Enter runs.
    set(cx, "interactiveWindow.executeWithShiftEnter", json!(true));
    draw(cx, "interactive-shift");
    press(cx, &["9", "enter", "+", "1"]);
    assert_eq!(text(cx), "9\n+1|");
    draw(cx, "interactive-lines");
    press(cx, &["shift-enter"]);
    wait_for!(|app: &Workbench, _: &App| printed(app).last().unwrap() == "text: sum 10");
    set(cx, "interactiveWindow.executeWithShiftEnter", json!(false));

    // The end stays on the screen, and the keys go to both ends.
    for _ in 0..6 {
        let count = sketch(cx).len();
        press(cx, &["1", "enter"]);
        wait_for!(
            move |app: &Workbench, _: &App| printed(app).len() == count + 1
                && printed(app)[count] == "text: sum 1"
        );
    }
    draw(cx, "");
    draw(cx, "interactive-end");
    let ends = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).ends());
    assert_eq!(ends(cx), (false, true));
    let to = |cx: &mut AsyncApp, name: &'static str, id: &'static str| {
        if cfg!(target_os = "macos") {
            run(cx, id);
        } else {
            press(cx, &[name]);
        }
    };
    to(cx, "cmd-home", "interactive.scrollToTop");
    assert_eq!(ends(cx), (true, false));
    set(cx, "interactiveWindow.alwaysScrollOnNewCell", json!(false));
    ask(cx, json!(["add", "11"]));
    wait_for!(|app: &Workbench, _: &App| book(app).sketch().len() == 15);
    draw(cx, "");
    assert_eq!(ends(cx), (true, false));
    to(cx, "cmd-end", "interactive.scrollToBottom");
    assert_eq!(ends(cx), (false, true));
    ask(cx, json!(["add", "12"]));
    wait_for!(|app: &Workbench, _: &App| book(app).sketch().len() == 16);
    draw(cx, "");
    draw(cx, "");
    assert_eq!(ends(cx), (false, true));

    // It closes without a question, unless a setting asks for one.
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| front(app).is_none());
    ask_to_save!(true);
    ask(cx, json!(["open", null, "adder", "Sums"]));
    wait_for!(|app: &Workbench, _: &App| front(app).is_some());
    press(cx, &["2", "enter"]);
    wait_for!(|app: &Workbench, _: &App| printed(app) == ["text: sum 2"]);
    view.read_with(cx, |app, _| assert!(app.tabs[app.active].dirty()));
    expect(
        cx,
        "Do you want to save the changes you made to Sums?",
        "Cancel",
    );
    run(cx, "close");
    wait_until!(view, cx, |_: &Workbench, cx: &App| answers::done(cx));
    assert_eq!(sketch(cx), ["> code 2"]);

    // Saved, it is a notebook like others.
    let path = workspace::canonicalize(root.with_file_name("interactive"))
        .unwrap()
        .join("sums.gpnb");
    let target = path.clone();
    view.update(cx, |app, _| {
        app.save_notebook_as(app.active, target, false).unwrap();
    });
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
    view.read_with(cx, |app, _| {
        assert!(!book(app).is_interactive() && !app.tabs[app.active].dirty());
        assert_eq!(app.tabs.iter().filter(|tab| tab.has_box()).count(), 0);
        assert_eq!(printed(app), ["text: sum 2"]);
    });
    draw(cx, "interactive-saved");

    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| front(app).is_none());

    // The next extension host has the windows of the last one, with the cells,
    // the box and the kernel.
    ask_to_save!(false);
    ask(cx, json!(["open", null, "adder", "Numbers"]));
    wait_for!(|app: &Workbench, _: &App| front(app).is_some_and(|book| book.is_interactive()));
    press(cx, &["1", "+", "2", "enter"]);
    wait_for!(|app: &Workbench, _: &App| printed(app) == ["text: sum 3"]);
    press(cx, &["1", "2", "3"]);
    let backup = view.read_with(cx, |app, _| {
        app.tabs[app.active].notebook_path().unwrap().to_owned()
    });
    let keeps = |text: &str| -> bool {
        let kept = fs::read_to_string(&backup).unwrap_or_default();
        kept.contains(&json!(text).to_string())
    };
    wait_for!(|_: &Workbench, _: &App| keeps("123"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.start_host(w, cx));
            assert!(front(app).is_none() && app.awaits_notebooks());
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| front(app).is_some_and(|book| book.is_interactive()));
    assert_eq!(text(cx).replace('|', ""), "123");
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.interactive-fixture"));
    press(cx, &["cmd-enter"]);
    wait_for!(|app: &Workbench, _: &App| printed(app) == ["text: sum 3", "text: sum 123"]);

    // They are also there after the editor quits.
    press(cx, &["9", "8"]);
    wait_for!(|_: &Workbench, _: &App| keeps("98"));
    let again = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            app.finish_session(false).unwrap();
            app.host_task = None;
            app.clear_host(w, cx);
            app.session.take();
            cx.new(|cx| Workbench::new(launch(root), w, cx))
        })
        .unwrap();
    wait_until!(again, cx, |app: &Workbench, _: &App| front(app)
        .is_some_and(|book| book.is_interactive()));
    again.read_with(cx, |app, cx| {
        assert_eq!(app.tabs[app.active].title(), "Numbers");
        assert_eq!(cells(app), ["  code 1+2", "> code 123"]);
        assert_eq!(printed(app), ["text: sum 3", "text: sum 123"]);
        assert_eq!(written(app, cx).replace('|', ""), "98");
        assert!(!app.awaits_notebooks());
    });
    println!(
        "Verified interactive windows: the box with its keys, history and suggestions, cells that only grow, scrolling, collapsed code, a question, a save and a restart."
    );
}
