//! Interactive windows and REPLs in several editors: one box and one history,
//! but places of their own. An output that looks different in two editors.
use super::{pairs_probe::shown, *};
use gpui::{AsyncApp, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, point, px};
use notebook::Notebook;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-windows");
    fs::create_dir_all(&base).unwrap();
    let coded = |text| base64::Engine::encode(&base64::prelude::BASE64_STANDARD, text);
    let output = json!([
        {"mime": "text/html", "base64": coded("<table border=1><tr><td>1<td>2</table>")},
        {"mime": "text/markdown", "base64": coded("**one** two")},
        {"mime": "text/plain", "base64": coded("1  2")},
    ]);
    let cells = json!({"cells": [
        {"language": "plaintext", "text": "table", "outputs": [output, output]},
    ]});
    fs::write(base.join("forms.gpnb"), cells.to_string()).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            here.join("examples/notebook-extension"),
            here.join("host/test/interactive-fixture"),
            here.join("host/test/repl-fixture"),
        ],
    }
}

/// The notebook on the screen in a group.
fn book(app: &Workbench, group: usize) -> &Notebook {
    let ix = app.groups.selected(group).expect("An empty group");
    app.tabs[ix].book().expect("No notebook is in the group")
}

/// Both groups show the same window.
fn is_split(app: &Workbench) -> bool {
    let has_box = |group| {
        let ix = app.groups.selected(group);
        ix.is_some_and(|ix| app.tabs[ix].has_box())
    };
    app.groups.len() == 2 && [0, 1].into_iter().all(has_box)
}

/// The cells without what they have printed.
fn cells(app: &Workbench) -> [Vec<String>; 2] {
    [0, 1].map(|group| {
        let cells = book(app, group).sketch().into_iter();
        cells
            .map(|cell| cell.split(" =").next().unwrap().to_owned())
            .collect()
    })
}

fn last(app: &Workbench) -> [String; 2] {
    [0, 1].map(|group| {
        let book = book(app, group);
        let cell = book.sketch().len().checked_sub(1);
        cell.map(|cell| book.parts_of(cell, app).concat())
            .unwrap_or_default()
    })
}

/// The texts of the boxes with their cursors.
fn boxes(app: &Workbench, cx: &App) -> [String; 2] {
    [0, 1].map(|group| {
        let text = book(app, group).texts().last().unwrap();
        shown(text.editor.read(cx))
    })
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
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
    let ask = |cx: &mut AsyncApp, id: &str, args: Value| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":id,"args":args}));
        });
    };
    let state = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.notebook_state(w, cx).unwrap())
            .unwrap()
    };
    let shape = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            (app.groups.len(), app.groups.focused(), app.tabs.len())
        })
    };
    let ends = |cx: &mut AsyncApp| {
        draw(cx, "");
        draw(cx, "");
        view.read_with(cx, |app, _| [0, 1].map(|group| book(app, group).ends()))
    };
    let sketch = |cx: &mut AsyncApp| view.read_with(cx, |app, _| cells(app));
    let text = |cx: &mut AsyncApp| view.read_with(cx, boxes);
    const FIRST: &str = "workbench.action.focusFirstEditorGroup";
    const SECOND: &str = "workbench.action.focusSecondEditorGroup";
    const SPLIT: &str = "workbench.action.splitEditor";
    const WINDOW: &str = "test.interactive";

    // A second editor has the same box, and both have what is typed in one.
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.interactive-fixture"));
    ask(cx, WINDOW, json!(["open", null, "adder", "Numbers"]));
    wait_for!(|app: &Workbench, _: &App| app.tabs.iter().any(Tab::has_box));
    press(cx, &["1", "+", "2", "enter", "4", "5"]);
    run(cx, SPLIT);
    assert_eq!(shape(cx), (2, 1, 2));
    wait_for!(|app: &Workbench, _: &App| last(app) == ["text: sum 3"; 2]);
    assert_eq!(text(cx), ["45|"; 2]);
    assert!(state(cx).asks);
    press(cx, &["left", "6"]);
    assert_eq!(text(cx), ["465|", "46|5"]);
    draw(cx, "notebook-windows-split");

    // A click puts the cursor into the other box.
    let place = view.read_with(cx, |app, cx| {
        let editor = &book(app, 0).texts().last().unwrap().editor;
        editor.read(cx).range_to_bounds(&(0..1)).unwrap()
    });
    let position = point(place.left() + px(1.), place.center().y);
    let button = MouseButton::Left;
    for down in [true, false] {
        let input = match down {
            true => PlatformInput::MouseDown(MouseDownEvent {
                position,
                button,
                click_count: 1,
                ..Default::default()
            }),
            false => PlatformInput::MouseUp(MouseUpEvent {
                position,
                button,
                click_count: 1,
                ..Default::default()
            }),
        };
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(input, cx);
            })
            .unwrap();
        draw(cx, "");
    }
    assert_eq!(shape(cx), (2, 0, 2));
    assert!(state(cx).asks);
    press(cx, &["1"]);
    assert_eq!(text(cx), ["1|465", "146|5"]);

    // What ran is in both, and so is the history. Only this editor selects
    // the new cell.
    press(cx, &["enter"]);
    wait_for!(|app: &Workbench, _: &App| last(app) == ["text: sum 1465"; 2]);
    assert_eq!(text(cx), ["|"; 2]);
    assert_eq!(
        sketch(cx),
        [["  code 1+2", "> code 1465"], ["> code 1+2", "  code 1465"]]
    );
    run(cx, SECOND);
    assert!(state(cx).asks);
    press(cx, &["up", "up"]);
    assert_eq!(text(cx)[1], "|1+2");
    run(cx, "interactive.input.clear");

    // The code that an extension runs is hidden in both.
    ask(cx, WINDOW, json!(["add", "8"]));
    wait_for!(|app: &Workbench, _: &App| cells(app)[0].len() == 3);
    draw(cx, "");
    assert_eq!(
        sketch(cx).map(|cells| cells[2].clone()),
        ["  code -in 8"; 2]
    );
    draw(cx, "notebook-windows-code");

    // Each scrolls on its own, and goes to the end if it was there.
    for _ in 0..12 {
        let count = sketch(cx)[1].len();
        press(cx, &["1", "enter"]);
        wait_for!(
            move |app: &Workbench, _: &App| cells(app)[0].len() == count + 1
                && last(app) == ["text: sum 1"; 2]
        );
    }
    assert_eq!(ends(cx), [(false, true); 2]);
    set(cx, "interactiveWindow.alwaysScrollOnNewCell", json!(false));
    run(cx, "interactive.scrollToTop");
    assert_eq!(ends(cx), [(false, true), (true, false)]);
    run(cx, FIRST);
    press(cx, &["2", "enter"]);
    wait_for!(|app: &Workbench, _: &App| last(app) == ["text: sum 2"; 2]);
    assert_eq!(ends(cx), [(false, true), (true, false)]);
    draw(cx, "notebook-windows-ends");
    set(cx, "interactiveWindow.alwaysScrollOnNewCell", json!(true));
    press(cx, &["3", "enter"]);
    wait_for!(|app: &Workbench, _: &App| last(app) == ["text: sum 3"; 2]);
    assert_eq!(ends(cx), [(false, true); 2]);

    // An extension gets the window, and no third editor of it.
    ask(cx, WINDOW, json!(["show", {"viewColumn": 1}]));
    wait_for!(|app: &Workbench, _: &App| {
        app.output.iter().any(|line| line.contains(r#""column":1"#))
    });
    assert_eq!(shape(cx), (2, 0, 2));

    // The next extension host has the window in both editors.
    press(cx, &["9", "8", "left"]);
    let backup = view.read_with(cx, |app, _| {
        app.tabs[app.active].notebook_path().unwrap().to_owned()
    });
    wait_for!(|_: &Workbench, _: &App| {
        let kept = fs::read_to_string(&backup).unwrap_or_default();
        kept.contains("\"98\"")
    });
    let before = sketch(cx);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.start_host(w, cx));
            assert!(app.awaits_notebooks() && !app.tabs.iter().any(Tab::has_box));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| is_split(app));
    assert_eq!(shape(cx), (2, 0, 2));
    assert_eq!(text(cx), ["9|8", "98|"]);
    assert_eq!(sketch(cx), before);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.interactive-fixture"));
    press(cx, &["7", "cmd-enter"]);
    wait_for!(|app: &Workbench, _: &App| last(app) == ["text: sum 978"; 2]);
    draw(cx, "notebook-windows-again");

    // The window stays while one of its editors does.
    run(cx, "close");
    assert_eq!(shape(cx), (1, 0, 1));
    press(cx, &["up"]);
    let left = view.read_with(cx, |app, cx| {
        shown(book(app, 0).texts().last().unwrap().editor.read(cx))
    });
    assert_eq!(left, "|978");
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| app.tabs.is_empty());

    // A REPL has its last cell as the box in all of them.
    ask(cx, "test.repl", json!(["open", "Sum REPL"]));
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs.iter().any(Tab::has_box)
            && app.output.iter().any(|line| line.contains("appendIndex"))
    });
    press(cx, &["6", "enter"]);
    wait_for!(|app: &Workbench, _: &App| book(app, 0).has_output("sum 6"));
    press(cx, &["7"]);
    run(cx, SPLIT);
    assert!(view.read_with(cx, |app, _| is_split(app)));
    press(cx, &["0"]);
    ask(cx, "test.repl", json!(["append", "10+5"]));
    wait_for!(|app: &Workbench, _: &App| last(app) == ["text: sum 15"; 2]);
    assert_eq!(text(cx), ["70|", "70|"]);
    assert_eq!(sketch(cx)[0], sketch(cx)[1]);
    press(cx, &["enter"]);
    wait_for!(|app: &Workbench, _: &App| last(app) == ["text: sum 70"; 2]);
    view.read_with(cx, |app, _| {
        for tab in &app.tabs {
            assert_eq!(tab.title(), "Sum REPL");
            assert!(tab.book().unwrap().is_repl() && !tab.dirty());
        }
    });
    run(cx, notices::CLEAR_ALL);
    draw(cx, "notebook-windows-repl");
    run(cx, "close");
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| app.tabs.is_empty());

    // Another form of an output only shows in the editor where it was chosen.
    let base = workspace::canonicalize(root.with_file_name("notebook-windows")).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_notebook(&base.join("forms.gpnb"), w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.tabs.iter().any(|tab| tab.book().is_some()));
    run(cx, SPLIT);
    let forms = |app: &Workbench| {
        [0, 1].map(|group| {
            let parts = book(app, group).parts_of(0, app).into_iter();
            let short = |part: String| {
                let kind = part.trim_end_matches(", choices");
                let words: Vec<_> = kind.split(' ').take(2).collect();
                words.join(" ")
            };
            parts.map(short).collect::<Vec<_>>()
        })
    };
    let page = "page text/html";
    wait_for!(|app: &Workbench, _: &App| forms(app) == [[page, page], [page, page]]);
    let choose = |cx: &mut AsyncApp, form: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let rows = app.choices.iter();
                let mut rows = rows.map(|row| row.title.as_str());
                let at = rows.position(|row| row == form).unwrap();
                app.choose(at, w, cx);
            })
            .unwrap();
    };
    macro_rules! pick {
        ($output:literal, $form:literal) => {
            view.update(cx, |app, cx| app.click_output(0, $output, cx));
            run(cx, "notebook.output.pickMimetype");
            wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
            choose(cx, $form);
        };
    }
    pick!(0, "text/plain");
    wait_for!(|app: &Workbench, _: &App| forms(app) == [[page, page], ["text: 1", page]]);
    run(cx, FIRST);
    pick!(0, "text/markdown");
    wait_for!(|app: &Workbench, _: &App| forms(app) == [["markdown", page], ["text: 1", page]]);
    for _ in 0..200 {
        draw(cx, "");
        let is_there = |app: &Workbench, _: &App| {
            [0, 1]
                .into_iter()
                .all(|group| book(app, group).parts_of(0, app)[1].contains(" shown "))
        };
        if view.read_with(cx, is_there) {
            break;
        }
        let pause = Duration::from_millis(40);
        cx.background_executor().timer(pause).await;
    }
    draw(cx, "notebook-windows-forms");

    // A third editor starts like the one next to it, and copies what it shows.
    let copied = |cx: &mut AsyncApp| cx.update(|cx| clipboard::get(cx)?.text());
    run(cx, SECOND);
    run(cx, SPLIT);
    for (group, words) in [(FIRST, "**one** two"), (SECOND, "1  2")] {
        run(cx, group);
        view.update(cx, |app, cx| app.click_output(0, 0, cx));
        run(cx, "notebook.cellOutput.copy");
        for _ in 0..100 {
            if copied(cx).as_deref() == Some(words) {
                break;
            }
            let pause = Duration::from_millis(20);
            cx.background_executor().timer(pause).await;
        }
        assert_eq!(copied(cx).as_deref(), Some(words));
    }
    let third = view.read_with(cx, |app, _| book(app, 2).parts_of(0, app)[0].clone());
    assert!(third.starts_with("text: 1  2"), "{third}");
    for _ in 0..3 {
        run(cx, "close");
    }
    wait_for!(|app: &Workbench, _: &App| app.tabs.is_empty());

    // Both editors of a window are there after the app quits.
    ask(cx, WINDOW, json!(["open", null, "adder", "Numbers"]));
    wait_for!(|app: &Workbench, _: &App| app.tabs.iter().any(Tab::has_box));
    press(cx, &["1", "+", "2", "enter"]);
    run(cx, SPLIT);
    wait_for!(|app: &Workbench, _: &App| last(app) == ["text: sum 3"; 2]);
    press(cx, &["9", "8", "left"]);
    let backup = view.read_with(cx, |app, _| {
        app.tabs[app.active].notebook_path().unwrap().to_owned()
    });
    wait_for!(|_: &Workbench, _: &App| {
        let kept = fs::read_to_string(&backup).unwrap_or_default();
        kept.contains("\"98\"")
    });
    let (cells_before, boxes_before) = (sketch(cx), text(cx));
    assert_eq!(boxes_before, ["98|", "9|8"]);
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
    wait_until!(again, cx, |app: &Workbench, _: &App| is_split(app));
    again.read_with(cx, |app, cx| {
        assert_eq!((app.groups.focused(), app.tabs.len()), (1, 2));
        assert_eq!(cells(app), cells_before);
        assert_eq!(last(app), ["text: sum 3"; 2]);
        assert_eq!(boxes(app, cx), boxes_before);
    });
    println!(
        "Verified interactive windows and REPLs in several editors with one box, one history and places of their own, also after a restart, and outputs that look different in two editors."
    );
}
