//! A notebook in several editors: what they share, what each has for itself,
//! web pages in both, closing, and the places after a restart.
use super::*;
use gpui::{AsyncApp, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, point, px};
use notebook::Notebook;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-editors");
    fs::create_dir_all(&base).unwrap();
    let page = "<input id=box><p>A page</p>";
    let page = base64::Engine::encode(&base64::prelude::BASE64_STANDARD, page);
    let mut cells = vec![
        json!({"language": "markdown", "text": "# One\nText"}),
        json!({"language": "plaintext", "text": "alpha\nsecond line"}),
        json!({"language": "plaintext", "text": "page",
            "outputs": [[{"mime": "text/html", "base64": page}]]}),
        json!({"language": "markdown", "text": "# Two"}),
        json!({"language": "plaintext", "text": "beta"}),
        json!({"language": "plaintext", "text": "gamma"}),
    ];
    let more = |cell| json!({"language": "plaintext", "text": format!("more {cell}\n\n\nend")});
    cells.extend((1..=12).map(more));
    fs::write(
        base.join("plan.gpnb"),
        json!({ "cells": cells }).to_string(),
    )
    .unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            here.join("examples/notebook-extension"),
            here.join("host/test/notebook-editors-fixture"),
        ],
    }
}

/// The notebook on the screen in a group.
fn book(app: &Workbench, group: usize) -> &Notebook {
    let ix = app.groups.selected(group).expect("An empty group");
    app.tabs[ix].book().expect("No notebook is in the group")
}

fn twins(app: &Workbench) -> usize {
    let is = |tab: &&Tab| matches!(tab, Tab::Twin(_));
    app.tabs.iter().filter(is).count()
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
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = workspace::canonicalize(root.with_file_name("notebook-editors")).unwrap();
    let path = base.join("plan.gpnb");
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
    // The first cells of a group, without what kind they are.
    let cells = |cx: &mut AsyncApp, group: usize| {
        let sketch = view.read_with(cx, |app, _| book(app, group).sketch());
        let lines = sketch.into_iter().take(6);
        let lines = lines.map(|line| {
            let line = line.split(" =").next().unwrap();
            line.replace("code ", "").replace("md ", "")
        });
        lines.collect::<Vec<_>>()
    };
    let focus = |cx: &mut AsyncApp, group: usize| {
        view.read_with(cx, |app, _| book(app, group).selection.focus)
    };
    let select = |cx: &mut AsyncApp, index: usize| {
        run(cx, "notebook.focusTop");
        for _ in 0..index {
            run(cx, "notebook.focusNextEditor");
        }
        press(cx, &["escape"]);
    };
    let click = |cx: &mut AsyncApp, position| {
        for down in [true, false] {
            let button = MouseButton::Left;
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
    };
    cx.update(answers::install);

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.notebook-editors"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));

    // A second editor starts at the same place. From there on, each has its
    // own cells selected, folded and collapsed.
    select(cx, 4);
    run(cx, "workbench.action.splitEditor");
    let shape = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            (app.groups.len(), app.groups.focused(), twins(app))
        })
    };
    assert_eq!(shape(cx), (2, 1, 1));
    assert_eq!((focus(cx, 0), focus(cx, 1)), (4, 4));
    select(cx, 1);
    run(cx, "notebook.cell.collapseCellInput");
    press(cx, &["down", "down"]);
    run(cx, "notebook.fold");
    press(cx, &["up", "up", "up"]);
    assert_eq!(cells(cx, 0)[4], "> beta");
    assert_eq!(
        cells(cx, 1),
        [
            "> # One",
            "  -in alpha",
            "  page",
            "  # Two",
            "  hidden beta",
            "  hidden gamma"
        ]
    );
    draw(cx, "notebook-editors");

    // Each has the web page of the output.
    let page = |app: &Workbench, group: usize| book(app, group).parts_of(2, app)[0].clone();
    let mut pages = [String::new(), String::new()];
    for _ in 0..200 {
        draw(cx, "");
        pages = view.read_with(cx, |app, _| [0, 1].map(|group| page(app, group)));
        if pages.iter().all(|page| page.contains(" shown ")) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(40))
            .await;
    }
    assert!(
        pages.iter().all(|page| page.contains(" shown ")),
        "{pages:?}"
    );
    let ask = |cx: &mut AsyncApp, group: usize, script: &str| {
        let (tx, rx) = std::sync::mpsc::channel();
        view.read_with(cx, |app, _| book(app, group).ask_page(2, script, tx));
        rx
    };
    for (group, script) in [
        (
            0,
            "document.querySelector('#box') && !!(document.querySelector('#box').value = 'left')",
        ),
        (
            1,
            "document.querySelector('#box') && document.querySelector('#box').value === ''",
        ),
        (0, "document.querySelector('#box').value === 'left'"),
    ] {
        let mut told = false;
        for _ in 0..200 {
            let answer = ask(cx, group, script);
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
            draw(cx, "");
            if answer.try_recv().is_ok_and(|text| text == "true") {
                told = true;
                break;
            }
        }
        assert!(told, "{group}: {script}");
    }

    // Both show what is typed in one of them. Undo works in the other one.
    select(cx, 1);
    press(cx, &["enter", "cmd-home", "x"]);
    assert_eq!(cells(cx, 1)[1], "> xalpha");
    assert_eq!(cells(cx, 0)[1], "  xalpha");
    let dirty = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.tabs.iter().map(Tab::dirty).collect::<Vec<_>>()
        })
    };
    assert_eq!(dirty(cx), [true, true]);
    draw(cx, "notebook-editors-typed");
    run(cx, "workbench.action.focusFirstEditorGroup");
    assert_eq!(shape(cx), (2, 0, 1));
    assert_eq!((focus(cx, 0), focus(cx, 1)), (4, 1));
    select(cx, 1);
    press(cx, &["enter", "cmd-z", "escape"]);
    assert_eq!(cells(cx, 0)[1], "> alpha");
    assert_eq!(cells(cx, 1)[1], "> alpha");
    select(cx, 4);

    // A new cell is selected in both, and the runs are the same.
    run(cx, "notebook.cell.insertCodeCellBelow");
    press(cx, &["n", "e", "w", "escape"]);
    assert_eq!((focus(cx, 0), focus(cx, 1)), (5, 5));
    assert_eq!(cells(cx, 0)[5], "> new");
    assert_eq!(cells(cx, 1)[5], "> new");
    press(cx, &["ctrl-enter"]);
    wait_for!(|app: &Workbench, _: &App| book(app, 0).has_output("NEW"));
    draw(cx, "");
    assert!(view.read_with(cx, |app, _| book(app, 1).has_output("NEW")));
    press(cx, &["d", "d"]);
    assert_eq!(cells(cx, 0)[5], "> gamma");
    assert_eq!(cells(cx, 1)[5], "> gamma");

    // A click into the text of the other editor puts the cursor there.
    run(cx, "workbench.action.focusSecondEditorGroup");
    select(cx, 0);
    run(cx, "workbench.action.focusFirstEditorGroup");
    select(cx, 0);
    let text = view.read_with(cx, |app, cx| book(app, 1).bounds_of_text(1, cx));
    click(cx, point(text.left() + px(4.), text.bottom() - px(12.)));
    assert_eq!(shape(cx), (2, 1, 1));
    assert_eq!((focus(cx, 0), focus(cx, 1)), (0, 1));
    let line = view.read_with(cx, |app, cx| {
        document::selections(app.focused_cell().unwrap().read(cx))
            .0
            .1
            .line
    });
    assert_eq!(line, 1);
    press(cx, &["y"]);
    assert_eq!(cells(cx, 0)[1], "  alpha");
    let both = view.read_with(cx, |app, _| {
        [0, 1].map(|group| book(app, group).text_of(1).to_owned())
    });
    assert_eq!(both, ["alpha\nysecond line"; 2]);

    // Closing asks only when no editor of the notebook stays.
    run(cx, "close");
    assert_eq!(shape(cx), (1, 0, 0));
    assert_eq!(dirty(cx), [true]);
    cx.update(|cx| {
        let question = "Do you want to save the changes you made to plan.gpnb?";
        answers::expect(cx, question, "Cancel");
    });
    run(cx, "close");
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    assert_eq!(dirty(cx), [true]);
    press(cx, &["cmd-s"]);
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());

    // An extension opens it beside, and sees both.
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command","id":"test.editorsShow","args":[2, 4]}));
    });
    wait_for!(|app: &Workbench, _: &App| app.groups.len() == 2 && twins(app) == 1);
    draw(cx, "");
    assert_eq!(focus(cx, 1), 4);

    // The chosen cell is the active text editor, and an extension types there.
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command","id":"test.editorsType","args":["?"]}));
    });
    wait_for!(|app: &Workbench, _: &App| book(app, 1).text_of(4) == "beta?");
    draw(cx, "");
    assert_eq!(cells(cx, 0)[4], "  beta?");
    assert_eq!((focus(cx, 0), focus(cx, 1)), (0, 4));
    press(cx, &["enter", "cmd-z", "escape"]);
    assert_eq!(cells(cx, 0)[4], "  beta");

    // A group has one editor of the notebook, also when groups are joined.
    run(cx, "workbench.action.moveEditorToFirstGroup");
    assert_eq!(shape(cx), (1, 0, 0));
    run(cx, "workbench.action.splitEditor");
    run(cx, group_merge::JOIN);
    assert_eq!(shape(cx), (1, 0, 0));

    // After a restart, each editor is where it was.
    select(cx, 3);
    run(cx, "notebook.fold");
    run(cx, "workbench.action.splitEditor");
    run(cx, "notebook.unfold");
    select(cx, 14);
    let places = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            [0, 1].map(|group| {
                let book = book(app, group);
                let (cell, top) = book.top(cx);
                (book.sketch(), cell, top.round())
            })
        })
    };
    draw(cx, "");
    let before = places(cx);
    assert!(before[1].1 > before[0].1, "{before:?}");
    draw(cx, "notebook-editors-places");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.restart_editors(w, cx);
            // A new extension host reads what waits for it.
            app.ask_for_notebooks(cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.tabs.len() == 2 && twins(app) == 1);
    macro_rules! wait_for_places {
        () => {
            for _ in 0..200 {
                draw(cx, "");
                if places(cx) == before {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(20))
                    .await;
            }
            assert_eq!(places(cx), before);
            assert_eq!(shape(cx), (2, 1, 1));
        };
    }
    wait_for_places!();
    draw(cx, "notebook-editors-again");

    // A group knows where its editor was, also after a close.
    let open = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&path, None, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    run(cx, "new");
    run(cx, "workbench.action.openEditorAtIndex1");
    run(cx, "close");
    assert_eq!(shape(cx), (2, 1, 0));
    open(cx);
    wait_for_places!();

    // A new group takes the place of the editor that was used last, or of the
    // one that closed last if groups share their places.
    let beside = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.file_command(file_commands::TO_SIDE, Some(path.clone()), w, cx);
            })
            .unwrap();
        draw(cx, "");
        assert_eq!(shape(cx), (3, 2, 2));
        let found = focus(cx, 2);
        run(cx, "close");
        found
    };
    assert_eq!(beside(cx), 14);
    select(cx, 7);
    run(cx, "close");
    run(cx, "workbench.action.focusFirstEditorGroup");
    assert_eq!(focus(cx, 0), 3);
    run(cx, "workbench.action.focusSecondEditorGroup");
    let shared = |cx: &mut AsyncApp, on: bool| {
        view.update(cx, |app, cx| {
            app.write_preference(false, "workbench.editor.sharedViewState", json!(on), cx)
                .unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    for (on, expected) in [(true, 7), (false, 3)] {
        shared(cx, on);
        run(cx, "workbench.action.newGroupRight");
        open(cx);
        assert_eq!(focus(cx, 2), expected);
        run(cx, "close");
    }
    shared(cx, false);
    run(cx, "workbench.action.focusSecondEditorGroup");
    open(cx);
    assert_eq!(focus(cx, 1), 7);

    // Each has a search of its own.
    run(cx, "actions.find");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            book(app, 1).write_in_find_box("gamma", w, cx);
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "");
    let found = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| [0, 1].map(|group| book(app, group).found(cx)))
    };
    assert_eq!(found(cx), ["", "1 of 1: 5 Text gamma"]);
    draw(cx, "notebook-editors-find");
    press(cx, &["escape"]);

    // Only the editor in front goes to another file. The other one shows the
    // file as it is.
    select(cx, 4);
    press(cx, &["enter", "cmd-home", "z", "escape"]);
    let copy = base.join("copy.gpnb");
    view.update(cx, |app, _| {
        app.save_notebook_as(app.active, copy.clone(), false)
            .unwrap();
    });
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&copy) == Some(app.active));
    wait_for!(|app: &Workbench, _: &App| !app.tabs.iter().any(Tab::dirty));
    draw(cx, "notebook-editors-saved");
    assert_eq!(shape(cx).2, 0);
    view.read_with(cx, |app, _| {
        assert_eq!(app.notebook_index(&path), app.groups.selected(0));
        assert_eq!(book(app, 0).text_of(4), "beta");
        assert_eq!(book(app, 1).text_of(4), "zbeta");
    });

    // A copy of a tab, as when it is dragged with the key for that.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.put_tabs(&[app.active], true, 0, Some(0), w, cx);
        })
        .unwrap();
    draw(cx, "");
    assert_eq!(shape(cx), (2, 0, 1));
    assert_eq!(cells(cx, 0)[4], "> zbeta");
    println!(
        "Verified a notebook in several editors: splitting, own selections and folds, shared texts, runs and undo, web pages in both, closing, extensions, own searches, a new file for one of them, and the places after a restart."
    );
}
