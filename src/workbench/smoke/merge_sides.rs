//! The editors of a merge have sizes, wrap their lines beside each other and
//! can be searched, **Ignore** can be undone, and the merge is there again
//! after a restart.
use super::merge_editor_probe::{count_level, front};
use super::*;
use gpui::{
    AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, PlatformInput, Point, point,
};
use source_control::merge;

const LEFT: usize = 0;
const RIGHT: usize = 1;
const RESULT: usize = 2;
const BASE: usize = 3;

fn assert_level(app: &Workbench, editors: &[usize], cx: &App) {
    let seen = count_level(app, editors, cx);
    assert!(seen > 2, "{seen}");
}

/// The base, the incoming and the current text. Some lines are long.
fn texts() -> [String; 3] {
    let long = |words: &str| format!("    // {}\n", [words; 6].join(" "));
    let text = |side: usize| {
        let line = |n: usize| match (n, side) {
            (8, 0) => "    let price = net * rate;\n".to_owned(),
            (8, 1) => long("the incoming side explains the price") + "    let price = gross;\n",
            (8, _) => "    let price = net * factor;\n".to_owned(),
            (12 | 45, _) => long("a long remark that nobody has changed"),
            (20, 1) => long("only the incoming side has this"),
            (30, 2) => long("only the current side has this"),
            (40, 1) => "    check_incoming();\n    report();\n".to_owned(),
            (40, 2) => "    check_current();\n".to_owned(),
            (50, 1) => String::new(),
            _ => format!("    step_{n}(input);\n"),
        };
        (0..70).map(line).collect::<String>()
    };
    [text(0), text(1), text(2)]
}

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    super::merge_editor_probe::launch_with(root, file, &texts())
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    file: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        // Scrolling of one editor moves the others in the next frame.
        for _ in 0..4 {
            draw(cx, "");
        }
    };
    let result = |cx: &AsyncApp| {
        view.read_with(cx, |app, _| {
            app.tabs[app.active].doc().unwrap().text.to_string()
        })
    };
    let handled = |cx: &AsyncApp, ix: usize| view.read_with(cx, |app, _| front(app).handled(ix));
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    view.update(cx, |app, cx| app.refresh_git(cx));
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.git.changes.iter().any(|c| c.conflict)
    });

    // Without the merge editor a click opens the file, which has a button.
    let open_change = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let mut changes = app.git.changes.iter();
                let change = changes.find(|c| c.conflict && c.path == file).cloned();
                app.compare_change(change.unwrap(), false, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    set(cx, "git.mergeEditor", json!(false));
    open_change(cx);
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_path(), Some(file));
        assert!(app.active_merge().is_none());
    });
    draw(cx, "merge-offer");
    let found = screen_reader_probe::read(view, cx, &draw).await;
    found.find("Button", "Resolve in Merge Editor");
    let corner = view.downgrade().update_in(cx, |_, w, _| {
        let size = w.viewport_size();
        [size.width, size.height].map(f32::from)
    });
    let [right, bottom] = corner.unwrap();
    click(cx, right - 90., bottom - 22. - 18. - 10.);
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .active_merge()
        .is_some());
    for _ in 0..4 {
        draw(cx, "");
    }
    draw(cx, "merge-sizes");

    // The mouse makes one editor larger, and a double click makes them equal.
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    w.dispatch_event(event, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let mouse = |at: Point<Pixels>, count: usize, down: bool| {
        let button = MouseButton::Left;
        match down {
            true => PlatformInput::MouseDown(MouseDownEvent {
                button,
                position: at,
                click_count: count,
                ..Default::default()
            }),
            false => PlatformInput::MouseUp(gpui::MouseUpEvent {
                button,
                position: at,
                click_count: count,
                ..Default::default()
            }),
        }
    };
    let size = |cx: &AsyncApp, ix: usize| {
        view.read_with(cx, |app, cx| {
            let bounds = front(app).editor(ix).read(cx).input_bounds();
            [bounds.size.width, bounds.size.height].map(f32::from)
        })
    };
    let near = |a: f32, b: f32| assert!((a - b).abs() < 2.5, "{a} {b}");
    let edge = |cx: &AsyncApp, rows: bool, ix: usize| {
        view.read_with(cx, |app, _| front(app).edge_at(rows, ix))
    };
    let drag = |cx: &mut AsyncApp, from: Point<Pixels>, x: f32, y: f32| {
        let to = from + point(px(x), px(y));
        send(cx, mouse(from, 1, true));
        for position in [from + point(px(x / 2.), px(y / 2.)), to] {
            let event = MouseMoveEvent {
                position,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            };
            send(cx, PlatformInput::MouseMove(event));
        }
        send(cx, mouse(to, 1, false));
        draw(cx, "");
    };
    let start = size(cx, LEFT);
    near(start[0], size(cx, RIGHT)[0]);
    let from = edge(cx, false, 0);
    drag(cx, from, 90., 0.);
    near(size(cx, LEFT)[0], start[0] + 90.);
    near(size(cx, RIGHT)[0], start[0] - 90.);
    let below = size(cx, RESULT);
    let from = edge(cx, true, 0);
    drag(cx, from, 0., -60.);
    near(size(cx, LEFT)[1], start[1] - 60.);
    near(size(cx, RESULT)[1], below[1] + 60.);
    draw(cx, "merge-dragged");
    // No editor gets smaller than this.
    let from = edge(cx, false, 0);
    drag(cx, from, 330., 0.);
    view.read_with(cx, |app, _| {
        let [left, right] = [front(app).part(false, 0), front(app).part(false, 1)];
        assert!((right - 220.).abs() < 1. && left > right, "{left} {right}");
    });
    let at = edge(cx, false, 0);
    send(cx, mouse(at, 1, true));
    send(cx, mouse(at, 1, false));
    send(cx, mouse(at, 2, true));
    send(cx, mouse(at, 2, false));
    draw(cx, "");
    near(size(cx, LEFT)[0], start[0]);

    // Lines that wrap are beside each other in every layout.
    let start = result(cx);
    let from = edge(cx, true, 0);
    drag(cx, from, 0., 280.);
    run(cx, word_wrap::COMMAND);
    let wraps = |cx: &AsyncApp, ix: usize| {
        view.read_with(cx, |app, cx| {
            let state = front(app).editor(ix).read(cx);
            let map = state.display_map();
            map.wrap_row_count() > map.buffer_line_count()
        })
    };
    for ix in [LEFT, RIGHT, RESULT] {
        assert!(wraps(cx, ix), "{ix}");
    }
    view.read_with(cx, |app, cx| assert_level(app, &[LEFT, RIGHT], cx));
    draw(cx, "merge-wrapped");
    let scroll = |cx: &mut AsyncApp, ix: usize, lines: f32| {
        let position = view.read_with(cx, |app, cx| {
            front(app).editor(ix).read(cx).input_bounds().center()
        });
        let event = gpui::ScrollEvent {
            position,
            delta: gpui::ScrollDelta::Lines(point(0., lines)),
            ..Default::default()
        };
        send(cx, PlatformInput::Scroll(event));
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    scroll(cx, RIGHT, -14.);
    view.read_with(cx, |app, cx| assert_level(app, &[LEFT, RIGHT], cx));
    draw(cx, "merge-wrapped-below");
    run(cx, merge::BASE_CENTER);
    view.read_with(cx, |app, cx| assert_level(app, &[LEFT, BASE, RIGHT], cx));
    draw(cx, "merge-wrapped-base");
    run(cx, merge::COLUMNS);
    view.read_with(cx, |app, cx| assert_level(app, &[LEFT, RESULT, RIGHT], cx));
    draw(cx, "merge-wrapped-columns");
    // Other widths wrap in other places.
    let from = edge(cx, false, 1);
    drag(cx, from, -80., 0.);
    draw(cx, "");
    view.read_with(cx, |app, cx| assert_level(app, &[LEFT, RESULT, RIGHT], cx));
    draw(cx, "merge-wrapped-narrow");
    run(cx, merge::BASE);
    run(cx, merge::MIXED);
    run(cx, word_wrap::COMMAND);
    for ix in [LEFT, RIGHT, RESULT] {
        assert!(!wraps(cx, ix), "{ix}");
    }

    // Find looks through the text that was used last.
    let found = |cx: &AsyncApp, ix: usize| {
        view.read_with(cx, |app, cx| {
            let editor = front(app).editor(ix);
            let finder = finder::of(editor.entity_id(), cx)?;
            let finder = finder.read(cx);
            finder.shown_text()?;
            Some((finder.count(), finder.is_editable(cx)))
        })
    };
    let chosen = |cx: &AsyncApp, ix: usize| {
        view.read_with(cx, |app, cx| {
            let state = front(app).editor(ix).read(cx);
            state.value()[state.selected_range()].to_owned()
        })
    };
    let go = |cx: &mut AsyncApp, ix: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let focus = front(app).editor(ix).focus_handle(cx);
                w.focus(&focus, cx);
            })
            .unwrap();
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    let focused = |cx: &AsyncApp, ix: usize| {
        let editor = view.read_with(cx, |app, _| front(app).editor(ix).clone());
        view.downgrade()
            .update_in(&mut cx.clone(), |_, w, cx| {
                editor.focus_handle(cx).is_focused(w)
            })
            .unwrap()
    };
    go(cx, LEFT);
    key(cx, "cmd-f");
    for letter in ["r", "e", "p", "o", "r", "t"] {
        key(cx, letter);
    }
    for _ in 0..3 {
        draw(cx, "");
    }
    wait_until!(view, cx, |app: &Workbench, cx: &App| {
        let editor = front(app).editor(LEFT);
        finder::of(editor.entity_id(), cx).is_some_and(|finder| finder.read(cx).count() == 1)
    });
    assert_eq!(found(cx, LEFT), Some((1, false)));
    assert_eq!(
        (found(cx, RESULT), chosen(cx, LEFT)),
        (None, "report".into())
    );
    view.read_with(cx, |app, cx| assert_level(app, &[LEFT, RIGHT], cx));
    draw(cx, "merge-find-side");
    key(cx, "escape");
    draw(cx, "");
    assert!(focused(cx, LEFT) && found(cx, LEFT).is_none());
    // At the start the box has room above the first line, in all of them.
    go(cx, RIGHT);
    key(cx, "cmd-home");
    key(cx, "cmd-f");
    for _ in 0..4 {
        draw(cx, "");
    }
    assert!(found(cx, RIGHT).is_some());
    view.read_with(cx, |app, cx| assert_level(app, &[LEFT, RIGHT], cx));
    draw(cx, "merge-find-above");
    go(cx, RESULT);
    for _ in 0..3 {
        draw(cx, "");
    }
    assert!(found(cx, RIGHT).is_none() && found(cx, RESULT).is_some_and(|found| found.1));
    view.read_with(cx, |app, cx| assert_level(app, &[LEFT, RIGHT], cx));
    draw(cx, "merge-find-result");
    key(cx, "escape");
    draw(cx, "");
    view.read_with(cx, |app, cx| assert_level(app, &[LEFT, RIGHT], cx));
    run(cx, merge::BASE);
    go(cx, BASE);
    key(cx, "cmd-f");
    for _ in 0..4 {
        draw(cx, "");
    }
    assert!(found(cx, BASE).is_some());
    view.read_with(cx, |app, cx| {
        assert_level(app, &[LEFT, BASE, RIGHT], cx);
    });
    draw(cx, "merge-find-base");
    key(cx, "escape");
    run(cx, merge::BASE);
    assert!(focused(cx, RESULT), "the base is hidden");
    assert_eq!(result(cx), start);

    // Undo takes back what was ignored, in the right order.
    let accept = |cx: &mut AsyncApp| {
        let at = view.read_with(cx, |app, cx| {
            let merge = front(app);
            assert_eq!(merge.actions(RIGHT, 0)[0], "Accept Current");
            merge.action_at(RIGHT, 0, cx)
        });
        click(cx, f32::from(at.x), f32::from(at.y));
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    go(cx, RESULT);
    key(cx, "cmd-home");
    run(cx, merge::NEXT_OPEN);
    assert_eq!(handled(cx, 0), [false; 2]);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let last = front(app).actions(LEFT, 0).pop();
            assert_eq!(last.as_deref(), Some("Ignore"));
            app.ignore_in_front(0, LEFT, w, cx);
        })
        .unwrap();
    draw(cx, "");
    assert_eq!(handled(cx, 0), [true, false]);
    accept(cx);
    assert!(result(cx).contains("net * factor") && handled(cx, 0) == [true; 2]);
    for (undo, side, taken) in [
        ("cmd-z", [true, false], false),
        ("cmd-z", [false, false], false),
        ("cmd-shift-z", [true, false], false),
        ("cmd-shift-z", [true, true], true),
        ("cmd-z", [true, false], false),
    ] {
        key(cx, undo);
        draw(cx, "");
        assert_eq!(handled(cx, 0), side);
        assert_eq!(result(cx).contains("net * factor"), taken);
    }
    // The key means the result while a side has the cursor.
    go(cx, LEFT);
    key(cx, "cmd-z");
    draw(cx, "");
    assert_eq!((handled(cx, 0), focused(cx, RESULT)), ([false; 2], true));
    key(cx, "cmd-shift-z");
    draw(cx, "");
    assert_eq!((handled(cx, 0), result(cx)), ([true, false], start.clone()));

    // A restart brings the merge back, with and without changes.
    macro_rules! restart {
        () => {{
            view.downgrade()
                .update_in(cx, |app, w, cx| app.restart_editors(w, cx))
                .unwrap();
            view.read_with(cx, |app, _| {
                assert!(app.active_merge().is_none());
                assert_eq!(app.tabs[app.active].title(), "Merging: notes.txt");
            });
            draw(cx, "");
            wait_until!(view, cx, |app: &Workbench, _: &App| app
                .active_merge()
                .is_some());
            for _ in 0..4 {
                draw(cx, "");
            }
        }};
    }
    let same = |cx: &AsyncApp| view.read_with(cx, |app, _| !app.tabs[app.active].dirty());
    let from = edge(cx, true, 0);
    drag(cx, from, 0., 90.);
    let kept = size(cx, RESULT);
    restart!();
    assert_eq!((handled(cx, 0), result(cx)), ([true, false], start.clone()));
    assert!(same(cx));
    assert_eq!(size(cx, RESULT), kept);
    accept(cx);
    let changed = result(cx);
    restart!();
    assert_eq!((handled(cx, 0), result(cx)), ([true; 2], changed.clone()));
    assert!(!same(cx));
    view.read_with(cx, |app, cx| {
        assert_level(app, &[LEFT, RIGHT], cx);
        assert_eq!(front(app).open_conflicts(), 1);
        assert_eq!(front(app).actions(RESULT, 0)[0], "Current");
    });
    draw(cx, "merge-restarted");
    // Without a conflict only the text is left.
    source_control::git_fixture::run(root, &["add", "--all"]);
    view.update(cx, |app, cx| app.refresh_git(cx));
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        !app.git.changes.iter().any(|c| c.conflict)
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.restart_editors(w, cx))
        .unwrap();
    draw(cx, "");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let mut shown = app.notices.list.items().iter();
        shown.any(|notice| (notice.text.shown).contains("It has no conflict any more."))
    });
    assert_eq!(result(cx), changed);
    draw(cx, "merge-without-conflict");
    println!(
        "Verified sizes of the editors of a merge, lines that wrap beside each other, Find in every text of it, undo of Ignore, a merge after a restart and a file with conflicts in an editor of its own."
    );
}
