//! The editors of a merge, in both layouts and with the base: their lines are
//! next to each other, they scroll together, and conflicts are resolved with
//! the mouse, commands and keys.
use super::*;
use gpui::{AsyncApp, PlatformInput, PromptButton, ScrollDelta, ScrollEvent, point};
use source_control::{git_fixture::run, merge};

const LEFT: usize = 0;
const RIGHT: usize = 1;
const RESULT: usize = 2;
const BASE: usize = 3;
/// A second file with a conflict.
const MORE: &str = "more.txt";

/// The base, the incoming and the current text.
pub(super) fn texts() -> [String; 3] {
    let line = |n: usize| format!("    step_{n}(input);\n");
    let text = |side: usize| {
        let pick = |texts: [&str; 3]| texts[side].to_owned();
        (0..100)
            .map(|n| match n {
                8 => pick([
                    "    let price = net * rate;\n",
                    "    let price = gross * rate;\n",
                    "    let price = net * factor;\n",
                ]),
                20 => pick([
                    "    old_way();\n",
                    "    new_way();\n    // Only the incoming side has this.\n",
                    "    old_way();\n",
                ]),
                40 => {
                    line(n)
                        + &pick([
                            "",
                            "    check_incoming();\n    report(\"incoming\");\n    finish();\n",
                            "    check_current();\n",
                        ])
                }
                60 => pick(["    slow();\n", "    slow();\n", "    fast();\n"]),
                80 => pick([
                    "    remove_me();\n    and_me();\n",
                    "",
                    "    remove_me(\"later\");\n    and_me();\n",
                ]),
                _ => line(n),
            })
            .collect::<String>()
    };
    [text(0), text(1), text(2)]
}

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    launch_with(root, file, &texts())
}

/// A merge of these versions stops with conflicts.
pub(super) fn launch_with(root: &Path, file: &Path, texts: &[String; 3]) -> Launch {
    run(root, &["init", "--template=", "-b", "main"]);
    run(root, &["config", "core.autocrlf", "false"]);
    for (side, text) in ["base", "other", "main"].into_iter().zip(texts) {
        match side {
            "other" => drop(run(root, &["checkout", "-b", "other"])),
            "main" => drop(run(root, &["checkout", "main"])),
            _ => {}
        }
        fs::write(file, text).unwrap();
        fs::write(root.join(MORE), format!("{side}\n")).unwrap();
        run(root, &["add", "--all"]);
        run(root, &["commit", "-m", side]);
    }
    let merge = std::process::Command::new("git")
        .current_dir(root)
        .args(["-c", "user.name=Synthetic"])
        .args(["-c", "user.email=test@example.invalid"])
        .args(["merge", "--no-edit", "other"])
        .output()
        .unwrap();
    assert_eq!(merge.status.code(), Some(1));
    Launch::from_args([
        "--disable-extensions".into(),
        root.as_os_str().into(),
        file.as_os_str().into(),
    ])
    .unwrap()
}

/// The answers to the questions, in the order in which they are asked.
pub(super) fn answer(n: usize, text: &str, detail: &str, buttons: &[PromptButton]) -> usize {
    const SAVE: &str = "Do you want to save the changes you made to notes.txt?";
    const CLOSE: &str = "Do you want to close the merge editor for notes.txt?";
    const COMPLETE: &str = "Do you want to complete the merge of notes.txt?";
    const MANY: &str = "Do you want to save the changes you made to 2 files?";
    let (question, button, answer) = [
        (SAVE, "Save with Conflicts", 1),
        (SAVE, "Save with Conflicts", 0),
        (CLOSE, "Close with Conflicts", 1),
        (CLOSE, "Close with Conflicts", 0),
        (SAVE, "Save with Conflicts", 2),
        (CLOSE, "Close with Conflicts", 2),
        (CLOSE, "Close with Conflicts", 1),
        (MANY, "Save", 0),
        (COMPLETE, "Complete with Conflicts", 0),
        (COMPLETE, "Complete with Conflicts", 1),
    ][n];
    assert_eq!(text, question, "{n}");
    let open = detail.contains("The file contains unhandled conflicts.");
    assert_eq!(open, question != MANY);
    if question == MANY {
        assert!(detail.contains("notes.txt") && detail.contains(MORE));
    }
    let first = usize::from(question == COMPLETE);
    assert_eq!(buttons[first], PromptButton::new(button));
    assert!(buttons[1 - first].is_cancel());
    answer
}

pub(super) fn front(app: &Workbench) -> &merge::MergeEditor {
    app.active_merge().unwrap()
}

/// The same lines are at the same height in these editors.
fn assert_level(app: &Workbench, editors: &[usize], cx: &App) {
    let seen = count_level(app, editors, cx);
    assert!(seen > 5, "{seen}");
}

/// How many lines are in sight in all of these editors, at the same height.
pub(super) fn count_level(app: &Workbench, editors: &[usize], cx: &App) -> usize {
    let merge = front(app);
    let mut seen = 0;
    let texts = editors.iter().map(|&ix| merge.editor(ix).read(cx).value());
    let texts: Vec<_> = texts.collect();
    for n in 0..100 {
        let name = format!("step_{n}(");
        let mut tops = Vec::new();
        for (&ix, text) in editors.iter().zip(&texts) {
            let Some(line) = text.lines().position(|line| line.contains(&name)) else {
                continue;
            };
            let [own, real] = merge.line_top(ix, line, cx);
            if let Some(real) = real {
                assert!((own.unwrap() - real).abs() < px(0.6), "{own:?} {real:?}");
                tops.push(real);
            }
        }
        if tops.len() == editors.len() {
            seen += 1;
            let first = tops[0];
            assert!(
                tops.iter().all(|top| (*top - first).abs() < px(1.)),
                "{name} {tops:?}"
            );
        }
    }
    seen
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
    cx.update(modal::install);
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        // Scrolling of one editor moves the others in the next frame.
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    let result = |cx: &AsyncApp| {
        view.read_with(cx, |app, _| {
            app.tabs[app.active].doc().unwrap().text.to_string()
        })
    };
    let open = |cx: &AsyncApp| view.read_with(cx, |app, _| front(app).open_conflicts());
    view.update(cx, |app, cx| app.refresh_git(cx));
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.git.changes.iter().any(|c| c.conflict)
    });
    command(cx, merge::OPEN);
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .active_merge()
        .is_some());
    for _ in 0..4 {
        draw(cx, "");
    }
    draw(cx, "merge-mixed");
    let found = screen_reader_probe::read(view, cx, &draw).await;
    for side in ["Incoming", "Current", "Result"] {
        found.find("MultilineTextInput", &format!("{side}, notes.txt"));
    }
    found.find("Button", "Accept Incoming");
    found.find("Button", "3 Conflicts Remaining");
    found.find("Paragraph", "No Changes Accepted");
    // Extensions know what is on both sides.
    view.read_with(cx, |app, cx| {
        let tab = app.tab_context(app.active, cx).unwrap();
        let file: String = url::Url::from_file_path(file).unwrap().into();
        let in_git = |scheme| file.replacen("file:", scheme, 1);
        let texts = [
            in_git("code-gpui-merge-base:"),
            in_git("code-gpui-merge-right:"),
            in_git("code-gpui-merge-left:"),
            file.clone(),
        ];
        assert_eq!(tab["merge"], json!(texts));
    });
    // Everything without a conflict is in the result, and that is no change yet.
    let start = result(cx);
    assert!(start.contains("new_way") && start.contains("fast();"));
    assert!(start.contains("let price = net * rate;"));
    view.read_with(cx, |app, cx| {
        assert!(!app.tabs[app.active].dirty());
        assert_eq!(front(app).active_place(), Some(0));
        assert_level(app, &[LEFT, RIGHT], cx);
    });
    assert_eq!(open(cx), 3);

    // The mouse takes one side, and undo brings the conflict back.
    let press = |cx: &mut AsyncApp, editor: usize, ix: usize, text: &str| {
        draw(cx, "");
        let at = view.read_with(cx, |app, cx| {
            let merge = front(app);
            assert_eq!(merge.actions(editor, ix)[0], text);
            merge.action_at(editor, ix, cx)
        });
        click(cx, f32::from(at.x), f32::from(at.y));
        draw(cx, "");
    };
    press(cx, LEFT, 0, "Accept Incoming");
    assert!(result(cx).contains("let price = gross * rate;"));
    assert_eq!(open(cx), 2);
    key(cx, "cmd-z");
    assert_eq!((result(cx), open(cx)), (start.clone(), 3));
    key(cx, "cmd-shift-z");
    assert_eq!(open(cx), 2);
    press(cx, RIGHT, 0, "Accept Current");
    let both = "    let price = gross * rate;\n    let price = net * factor;\n";
    assert!(result(cx).contains(both));
    view.read_with(cx, |app, _| {
        let texts = front(app).actions(RESULT, 0);
        assert_eq!(texts[0], "Incoming + Current");
    });

    // The wheel over one side moves everything.
    let wheel = |cx: &mut AsyncApp, editor: usize, lines: f32| {
        let position = view.read_with(cx, |app, cx| {
            front(app).editor(editor).read(cx).input_bounds().center()
        });
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    let event = ScrollEvent {
                        position,
                        delta: ScrollDelta::Lines(point(0., lines)),
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::Scroll(event), cx);
                });
            })
            .unwrap();
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    let first_line = |cx: &AsyncApp, editor: usize| {
        view.read_with(cx, |app, cx| {
            let state = front(app).editor(editor).read(cx);
            let height = f64::from(f32::from(state.line_height().unwrap()));
            let row = (-state.scroll_y_f64() / height) as usize;
            state.display_map().display_row_to_buffer_line(row)
        })
    };
    let words = |cx: &AsyncApp, editor: usize| {
        let line = first_line(cx, editor);
        view.read_with(cx, |app, cx| {
            let text = front(app).editor(editor).read(cx).value();
            text.lines().nth(line).unwrap().to_owned()
        })
    };
    wheel(cx, LEFT, -10.);
    let (left, below) = (words(cx, LEFT), words(cx, RESULT));
    assert!(left.contains("step_") && left == below, "{left} {below}");
    wheel(cx, RESULT, -20.);
    let (left, below) = (words(cx, LEFT), words(cx, RESULT));
    assert!(left.contains("step_") && left == below, "{left} {below}");
    view.read_with(cx, |app, cx| assert_level(app, &[LEFT, RIGHT], cx));
    draw(cx, "merge-scrolled");

    // Commands go from conflict to conflict, and the key too.
    let active = |cx: &AsyncApp| view.read_with(cx, |app, _| front(app).active_place());
    command(cx, merge::NEXT_OPEN);
    assert_eq!(active(cx), Some(2));
    key(cx, "f7");
    assert_eq!(active(cx), Some(4));
    key(cx, "f7");
    assert_eq!(active(cx), Some(2));
    command(cx, merge::PREVIOUS_OPEN);
    assert_eq!(active(cx), Some(4));
    command(cx, merge::PREVIOUS_OPEN);
    assert_eq!(active(cx), Some(2));

    // Both sides next to the base, and the result between them.
    command(cx, merge::BASE_CENTER);
    view.read_with(cx, |app, cx| assert_level(app, &[LEFT, BASE, RIGHT], cx));
    draw(cx, "merge-base-center");
    command(cx, merge::COLUMNS);
    view.read_with(cx, |app, cx| assert_level(app, &[LEFT, RESULT, RIGHT], cx));
    draw(cx, "merge-columns-base");
    wheel(cx, RIGHT, -12.);
    view.read_with(cx, |app, cx| assert_level(app, &[LEFT, RESULT, RIGHT], cx));
    command(cx, merge::BASE);
    command(cx, merge::NEXT_OPEN);
    command(cx, merge::PREVIOUS_OPEN);
    assert_eq!(active(cx), Some(2));
    draw(cx, "merge-columns");
    command(cx, merge::MIXED);
    command(cx, merge::BASE_TOP);
    command(cx, merge::ALL_CHANGES);
    view.read_with(cx, |app, cx| {
        assert_level(app, &[LEFT, RIGHT], cx);
        assert_eq!(
            front(app).actions(RESULT, 1),
            ["Incoming", "Remove Incoming"]
        );
    });
    draw(cx, "merge-base-top");

    // Take a side and leave it again, in both editors of the sides.
    command(cx, merge::TOGGLE_RIGHT);
    let both = "    check_current();\n    check_incoming();\n";
    assert!(result(cx).contains("check_current();\n    step_41") && open(cx) == 1);
    command(cx, merge::TOGGLE_LEFT);
    assert!(result(cx).contains(both));
    command(cx, merge::TOGGLE_RIGHT);
    command(cx, merge::TOGGLE_LEFT);
    assert!(!result(cx).contains("check_"));
    let count = open(cx);
    // The shortcut opens a closed editor again in other places.
    key(cx, "cmd-shift-t");
    draw(cx, "");
    let focused = |cx: &AsyncApp| {
        let editors = view.read_with(cx, |app, _| {
            [LEFT, RIGHT, RESULT, BASE].map(|ix| front(app).editor(ix).clone())
        });
        view.downgrade()
            .update_in(&mut cx.clone(), |_, w, cx| {
                editors.map(|editor| editor.focus_handle(cx).is_focused(w))
            })
            .unwrap()
    };
    assert_eq!(focused(cx), [true, false, false, false]);
    key(cx, "cmd-shift-t");
    draw(cx, "");
    assert_eq!(focused(cx), [false, true, false, false]);
    draw(cx, "");
    assert_eq!(view.read_with(cx, |app, _| front(app).last()), RIGHT);
    command(cx, merge::NEXT_OPEN);
    assert_eq!((focused(cx)[RIGHT], active(cx)), (true, Some(4)));
    draw(cx, "merge-side");
    // Its lines cannot be changed.
    key(cx, "x");
    assert_eq!(open(cx), count);

    command(cx, merge::ALL_LEFT);
    let taken = result(cx);
    assert!(taken.contains("gross * rate") && taken.contains("check_incoming"));
    assert_eq!(open(cx), 0);
    command(cx, merge::RESET);
    assert_eq!((result(cx), open(cx)), (start.clone(), 3));
    command(cx, merge::ALL_COMBINED);
    draw(cx, "merge-combined");
    let combined = result(cx);
    assert!(combined.contains("gross * factor"), "{combined}");
    command(cx, merge::RESET);
    command(cx, merge::ALL_RIGHT);
    let taken = result(cx);
    assert!(taken.contains("net * factor") && taken.contains("remove_me(\"later\")"));
    command(cx, merge::RESET);
    assert_eq!((result(cx), open(cx)), (start.clone(), 3));

    // A comparison of one input with the base.
    command(cx, merge::COMPARE_LEFT);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        matches!(app.front_tab(), Some(Tab::Diff(diff, _))
            if diff.title == "notes.txt (Base ↔ Incoming)")
    });
    draw(cx, "merge-compare");
    key(cx, "cmd-w");
    draw(cx, "");
    assert!(view.read_with(cx, |app, _| app.active_merge().is_some()));

    // Typing at a place resolves it by hand.
    command(cx, merge::NEXT_OPEN);
    command(cx, merge::PREVIOUS_OPEN);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = front(app).editor(RESULT).clone();
            w.focus(&editor.focus_handle(cx), cx);
            let at = editor.read(cx).value().find("net * rate").unwrap();
            editor.update(cx, |state, cx| state.set_selected_range(at..at + 3, cx));
        })
        .unwrap();
    for letter in ["o", "w", "n"] {
        key(cx, letter);
    }
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert_eq!(front(app).open_conflicts(), 2);
        assert_eq!(front(app).active_place(), Some(0));
        assert_eq!(front(app).actions(RESULT, 0)[0], "Manual Resolution");
    });
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        front(app).place(RESULT, 0) == (8..9) && front(app).compared()
    });
    draw(cx, "merge-typed");
    let expected = result(cx);
    assert!(expected.contains("let price = own * rate;"));

    // Another merge has the same layout.
    let stored = |cx: &AsyncApp, name: &str| {
        view.read_with(cx, |_, _| {
            let file = settings::profile().unwrap().join("merge-editor.json");
            let stored: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
            stored[name].clone()
        })
    };
    assert_eq!(stored(cx, "showBase"), json!(true));
    assert_eq!(stored(cx, "columns"), json!(false));
    assert_eq!(stored(cx, "showNonConflictingChanges"), json!(true));

    // The settings change the open merge, and what is done stays done.
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
        });
    };
    for name in ["legacy", "advanced"] {
        set(cx, "mergeEditor.diffAlgorithm", json!(name));
        wait_until!(view, cx, |app: &Workbench, _: &App| {
            front(app).advanced() == (name == "advanced")
        });
        assert_eq!((open(cx), result(cx)), (2, expected.clone()));
        command(cx, merge::NEXT_OPEN);
        command(cx, merge::NEXT_OPEN);
        draw(cx, if name == "legacy" { "merge-legacy" } else { "" });
    }
    set(cx, "mergeEditor.showDeletionMarkers", json!(false));
    draw(cx, "merge-no-deletion-markers");
    set(cx, "mergeEditor.showDeletionMarkers", json!(true));
    draw(cx, "merge-deletion-markers");

    // The base and the file open in editors of their own.
    for host in [false, true] {
        if host {
            let start = |app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>| {
                assert!(app.start_host(w, cx));
            };
            view.downgrade().update_in(cx, start).unwrap();
        }
        command(cx, merge::OPEN_BASE);
        wait_until!(view, cx, |app: &Workbench, _: &App| {
            matches!(&app.tabs[app.active], Tab::Virtual(doc) if doc.title == "notes.txt (Base)")
        });
        draw(cx, "merge-base-file");
        key(cx, "x");
        view.read_with(cx, |app, _| {
            let Tab::Virtual(doc) = &app.tabs[app.active] else {
                unreachable!()
            };
            assert!(doc.text.as_ref() == texts()[0] && !doc.writable);
        });
        key(cx, "cmd-w");
        draw(cx, "");
        command(cx, merge::OPEN);
    }
    let markers = fs::read_to_string(file).unwrap();
    command(cx, merge::OPEN_RESULT);
    view.read_with(cx, |app, _| {
        let doc = app.tabs[app.active].doc().unwrap();
        assert_eq!(doc.path.as_deref(), Some(file));
        assert!(doc.text.as_ref() == markers && markers.contains("<<<<<<<"));
    });

    // Closing asks about changes and about conflicts, until it must not.
    let reopen = |cx: &mut AsyncApp| command(cx, merge::OPEN);
    macro_rules! close {
        ($count:expr, $stays:expr) => {{
            key(cx, "cmd-w");
            wait_until!(view, cx, |app: &Workbench, cx: &App| {
                modal::prompt_count(cx) == $count
                    && app.git_update.is_none()
                    && app.active_merge().is_some() == $stays
            });
        }};
    }
    macro_rules! opened {
        () => {{
            reopen(cx);
            wait_until!(view, cx, |app: &Workbench, _: &App| {
                app.active_merge().is_some()
            });
            draw(cx, "");
        }};
    }
    let unresolved = run(root, &["ls-files", "-u"]);
    opened!();
    close!(1, true);
    assert_eq!(fs::read_to_string(file).unwrap(), markers);
    close!(2, false);
    assert_eq!(fs::read_to_string(file).unwrap(), expected);
    assert_eq!(run(root, &["ls-files", "-u"]), unresolved);
    draw(cx, "merge-saved");
    // The merge goes on with the text of the file.
    opened!();
    assert_eq!((result(cx), open(cx)), (expected.clone(), 3));
    close!(3, true);
    close!(4, false);
    opened!();
    command(cx, merge::ALL_LEFT);
    command(cx, merge::RESET);
    close!(5, false);
    assert_eq!(fs::read_to_string(file).unwrap(), expected);
    opened!();
    close!(6, false);
    assert_eq!(stored(cx, "closeWithConflicts"), json!(true));
    assert_eq!(stored(cx, "showBase"), json!(true));
    opened!();
    close!(6, false);
    view.read_with(cx, |app, _| assert!(app.merge_available(merge::ASK_AGAIN)));
    command(cx, merge::ASK_AGAIN);
    assert_eq!(stored(cx, "closeWithConflicts"), json!(false));
    opened!();
    close!(7, true);

    // One question is for all merges, and all are saved.
    let show = |cx: &mut AsyncApp, path: &Path| {
        view.downgrade()
            .update_in(cx, |app, w, cx| assert!(app.open_file(path, None, w, cx)))
            .unwrap();
        command(cx, merge::OPEN);
    };
    command(cx, merge::ALL_LEFT);
    let taken = result(cx);
    let more = root.join(MORE);
    show(cx, &more);
    wait_until!(view, cx, |app: &Workbench, cx: &App| {
        app.active_merge().is_some()
            && app.tabs[app.active].editor().unwrap().read(cx).value() == "base\n"
    });
    command(cx, merge::ALL_LEFT);
    command(cx, closing::ALL);
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs.is_empty());
    view.read_with(cx, |_, cx| assert_eq!(modal::prompt_count(cx), 8));
    assert_eq!(fs::read_to_string(file).unwrap(), taken);
    assert_eq!(fs::read_to_string(&more).unwrap(), "other\n");
    assert_eq!(run(root, &["ls-files", "-u"]), unresolved);
    fs::write(file, &expected).unwrap();
    show(cx, file);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.active_merge().is_some()
    });
    assert_eq!((result(cx), open(cx)), (expected.clone(), 3));

    // Conflicts are left. That is asked about, and then it is done.
    for done in [false, true] {
        key(cx, "cmd-enter");
        wait_until!(view, cx, |app: &Workbench, _: &App| {
            app.git_update.is_none() && app.active_merge().is_none() == done
        });
    }
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        !app.git.changes.iter().any(|c| c.conflict && c.path == file)
    });
    view.read_with(cx, |_, cx| assert_eq!(modal::prompt_count(cx), 10));
    assert_eq!(fs::read_to_string(file).unwrap(), expected);
    assert!(run(root, &["ls-files", "-u", "notes.txt"]).is_empty());
    println!(
        "Verified layouts of the merge editor, aligned lines, common scrolling, actions at conflicts, their commands and keys, undo, both algorithms, the base and the file in editors, closing and completing with conflicts."
    );
}
