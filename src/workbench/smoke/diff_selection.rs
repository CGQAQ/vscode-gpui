//! Selecting, copying and finding text in both sides of a comparison, in a
//! list of files and for Git, with the mouse and the keyboard.
use super::*;
use crate::workbench::diff::many::{Entry, Opening, probe::Spot};
use diff::COPY;
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point,
};
use source_control::git_fixture::run as git;

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("diff-selection")
}

/// Lines 2, 3 and 40 change, and line 41 is new.
fn texts() -> [String; 2] {
    let line = |at: usize| format!("const name_{at} = {at};\n");
    let old: Vec<String> = (1..=80).map(line).collect();
    let mut new = old.clone();
    new[1] = "const other_2 = 'two';\n".into();
    new[2] = format!("const long_3 = '{}end';\n", "words and ".repeat(30));
    new[39] = "const other_40 = 'forty';\nconst more = name_1;\n".into();
    [old.concat(), new.concat()]
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir(&base).unwrap();
    let [left, right] = texts();
    let write = |name: &str, text: &str| fs::write(base.join(name), text).unwrap();
    write("left.ts", &left);
    write("right.ts", &right);
    write("kept.txt", "one\ntwo\nthree\nfour\nfive\nsix\n");
    git(&base, &["init", "--template=", "-b", "main"]);
    git(&base, &["add", "kept.txt"]);
    git(&base, &["commit", "-m", "base"]);
    write("kept.txt", "one\n2\n3\nfour\nfive\n6\n");
    Launch::from_args(["--disable-extensions".into(), base.into_os_string()]).unwrap()
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let go = |cx: &mut AsyncApp, id: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.editor_command(id, &Value::Null, false, w, cx));
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
            draw(cx, "");
        }
        draw(cx, "");
    };
    let type_text = |cx: &mut AsyncApp, text: &str| {
        for letter in text.chars() {
            handle
                .update(cx, |_, w, cx| {
                    let stroke = gpui::Keystroke {
                        key: letter.to_string(),
                        key_char: Some(letter.to_string()),
                        ..Default::default()
                    };
                    w.dispatch_keystroke(stroke, cx);
                })
                .unwrap();
        }
        draw(cx, "");
        draw(cx, "");
    };
    let event = |cx: &mut AsyncApp, input: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(input, cx);
            })
            .unwrap();
    };
    let down = |cx: &mut AsyncApp, position, click_count, modifiers| {
        let down = MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers,
            click_count,
            first_mouse: false,
        };
        event(cx, PlatformInput::MouseDown(down));
        draw(cx, "");
    };
    let drag_to = |cx: &mut AsyncApp, position| {
        let moved = MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        };
        event(cx, PlatformInput::MouseMove(moved));
        draw(cx, "");
    };
    let up = |cx: &mut AsyncApp, position, click_count| {
        let up = MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::default(),
            click_count,
        };
        event(cx, PlatformInput::MouseUp(up));
        draw(cx, "");
        draw(cx, "");
    };
    let click = |cx: &mut AsyncApp, at: Point<Pixels>, clicks, modifiers| {
        down(cx, at, clicks, modifiers);
        up(cx, at, clicks);
    };
    let plain = Modifiers::default();
    let shift = Modifiers::shift();
    let letter = |cx: &mut AsyncApp, old: bool, line: usize, byte: usize| {
        view.read_with(cx, |app, _| {
            let diff = app.compared().expect("a comparison");
            // The left half of the letter, so the cursor is before it.
            diff.letter(old, line, byte).expect("in sight") - point(px(2.), px(0.))
        })
    };
    let drag = |cx: &mut AsyncApp, from: Point<Pixels>, to: Point<Pixels>| {
        down(cx, from, 1, plain);
        drag_to(cx, (from + to) / 2.);
        drag_to(cx, to);
        up(cx, to, 1);
    };
    let selected =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| app.compared().unwrap().selected_text(cx));
    let chosen = |old: bool, text: &str| (old, text.to_owned());
    let copied = |cx: &mut AsyncApp| {
        let text = cx.update(|cx| clipboard::get(cx)?.text())?;
        Some(text.replace("\r\n", "\n"))
    };
    let cursor = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let (old, at) = app.compared().unwrap().cursor(cx);
            (old, at.line, at.character)
        })
    };
    let facts = |cx: &mut AsyncApp| {
        let at = view
            .downgrade()
            .update_in(cx, |app, w, cx| {
                (app.compared_side(w, cx), app.compared_selection(cx))
            })
            .unwrap();
        (at.0, at.1.is_some_and(|(_, selects)| selects))
    };
    let compare = |cx: &mut AsyncApp, old: &str, new: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.compare_files(base.join(old), base.join(new), w, cx)
            })
            .unwrap();
    };

    // The modified side is no editor while lines can be hidden.
    let only_read = |cx: &mut AsyncApp, on: bool| {
        view.update(cx, |app, cx| {
            for (name, value) in [
                ("enabled", json!(on)),
                ("minimumLineCount", json!(if on { 99 } else { 3 })),
            ] {
                let name = format!("diffEditor.hideUnchangedRegions.{name}");
                app.write_preference(false, &name, value, cx).unwrap();
            }
            app.apply_settings(cx);
        });
    };
    only_read(cx, true);
    compare(cx, "left.ts", "right.ts");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .compared()
        .is_some());
    draw(cx, "");
    run(cx, "sidebar");

    // The mouse selects over several lines, forward and back.
    let (from, to) = (letter(cx, false, 0, 6), letter(cx, false, 1, 11));
    drag(cx, from, to);
    assert_eq!(selected(cx), chosen(false, "name_1 = 1;\nconst other"));
    assert_eq!(cursor(cx), (false, 1, 11));
    assert_eq!(facts(cx), (Some(false), true));
    draw(cx, "diff-selection");
    press(cx, &["cmd-c"]);
    assert_eq!(copied(cx).as_deref(), Some("name_1 = 1;\nconst other"));
    drag(cx, to, from);
    assert_eq!(cursor(cx), (false, 0, 6));
    // Shift goes on from where the selection began.
    let at = letter(cx, false, 1, 6);
    click(cx, at, 1, shift);
    assert_eq!(selected(cx), chosen(false, "other"));
    // Every other click takes more. Other places with the word have a mark.
    let at = letter(cx, false, 0, 8);
    click(cx, at, 2, plain);
    assert_eq!(selected(cx), chosen(false, "name_1"));
    draw(cx, "diff-selection-word");
    click(cx, at, 3, plain);
    assert_eq!(selected(cx), chosen(false, "const name_1 = 1;\n"));
    click(cx, at, 1, plain);
    assert_eq!(selected(cx), chosen(false, ""));
    assert_eq!(facts(cx), (Some(false), false));

    // The original has a selection of its own.
    let number = view.read_with(cx, |app, _| app.compared().unwrap().number(true, 1));
    let number = number.expect("a number in sight");
    click(cx, number, 1, plain);
    assert_eq!(selected(cx), chosen(true, "const name_2 = 2;\n"));
    assert_eq!(facts(cx), (Some(true), true));
    press(cx, &["cmd-c"]);
    assert_eq!(copied(cx).as_deref(), Some("const name_2 = 2;\n"));
    draw(cx, "diff-selection-original");
    // Without a selection it copies the line, as an editor does.
    let at = letter(cx, true, 4, 3);
    click(cx, at, 1, plain);
    run(cx, COPY);
    assert_eq!(copied(cx).as_deref(), Some("const name_5 = 5;\n"));

    // The keys of an editor move the cursor and select.
    press(cx, &["shift-down", "shift-end"]);
    assert_eq!(
        selected(cx),
        chosen(true, "st name_5 = 5;\nconst name_6 = 6;")
    );
    press(cx, &["right"]);
    assert_eq!(cursor(cx), (true, 5, 17));
    assert_eq!(selected(cx), chosen(true, ""));
    press(cx, &["home", "cmd-shift-right"]);
    #[cfg(not(target_os = "macos"))]
    assert_eq!(selected(cx), chosen(true, "const"));
    press(cx, &["escape"]);
    assert_eq!(selected(cx), chosen(true, ""));
    go(cx, "cursorBottom");
    let sight =
        |cx: &mut AsyncApp, old| view.read_with(cx, |app, _| app.compared().unwrap().in_sight(old));
    assert_eq!(cursor(cx), (true, 80, 0));
    assert_eq!(sight(cx, true).1, 79);
    press(cx, &["up"]);
    assert_eq!(cursor(cx), (true, 79, 0));
    go(cx, "cursorTop");
    assert_eq!(sight(cx, true).0, 0);
    press(cx, &["cmd-a"]);
    let [left, _] = texts();
    assert_eq!(selected(cx), (true, left));
    assert_eq!(sight(cx, true).0, 0, "the text stays where it is");
    // The end of a long line comes into sight.
    let at = letter(cx, false, 2, 3);
    click(cx, at, 1, plain);
    let across = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.compared().unwrap().across());
    assert_eq!(across(cx), 0.);
    press(cx, &["end"]);
    draw(cx, "");
    assert!(across(cx) > 500.);
    draw(cx, "diff-selection-across");
    press(cx, &["home"]);
    draw(cx, "");
    assert_eq!(across(cx), 0.);

    // A drag below the text scrolls on.
    let last = sight(cx, false).1;
    let from = letter(cx, false, 4, 0);
    let bottom = view.read_with(cx, |app, _| app.compared().unwrap().bottom());
    let below = point(from.x, bottom + px(30.));
    down(cx, from, 1, plain);
    drag_to(cx, below);
    for _ in 0..60 {
        let pause = Duration::from_millis(40);
        cx.background_executor().timer(pause).await;
        draw(cx, "");
        if sight(cx, false).1 > last + 5 {
            break;
        }
    }
    up(cx, below, 1);
    let (_, line, _) = cursor(cx);
    assert!(line > last + 3, "{line} after {last}");
    let rest = sight(cx, false).1;
    let pause = Duration::from_millis(200);
    cx.background_executor().timer(pause).await;
    draw(cx, "");
    assert_eq!(sight(cx, false).1, rest, "it ends with the button");

    // Find works in the side with the cursor.
    go(cx, "cursorTop");
    press(cx, &["cmd-f"]);
    type_text(cx, "other_");
    let found = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let doc = app.compared().unwrap().chosen_text().unwrap();
            let finder = finder::of(doc.editor.entity_id(), cx)?;
            let finder = finder.read(cx);
            finder.shown_text().map(|_| finder.label().0)
        })
    };
    wait_until!(view, cx, |app: &Workbench, cx: &App| {
        let doc = app.compared().unwrap().chosen_text().unwrap();
        finder::of(doc.editor.entity_id(), cx).is_some_and(|finder| finder.read(cx).count() == 2)
    });
    draw(cx, "");
    assert_eq!(found(cx).as_deref(), Some("1 of 2"));
    assert_eq!(selected(cx), chosen(false, "other_"));
    draw(cx, "diff-selection-find");
    press(cx, &["enter"]);
    assert_eq!(cursor(cx), (false, 39, 12));
    let (first, last) = sight(cx, false);
    assert!((first..=last).contains(&39));
    assert_eq!(facts(cx).0, None, "the keyboard is in the widget");
    draw(cx, "diff-selection-found");
    press(cx, &["escape"]);
    assert_eq!(found(cx), None);
    assert_eq!(selected(cx), chosen(false, "other_"));
    assert_eq!(facts(cx).0, Some(false), "the keyboard is back");
    press(cx, &["f3"]);
    assert_eq!(cursor(cx), (false, 1, 12));

    // One column shows the texts below each other.
    run(cx, diff::commands::INLINE);
    let (from, to) = (letter(cx, true, 1, 6), letter(cx, true, 2, 10));
    drag(cx, from, to);
    assert_eq!(selected(cx), chosen(true, "name_2 = 2;\nconst name"));
    draw(cx, "diff-selection-column");
    run(cx, diff::commands::SIDE_BY_SIDE);

    // A file in a list is no different.
    only_read(cx, false);
    let uri = |name: &str| String::from(url::Url::from_file_path(base.join(name)).unwrap());
    let entry = |old: &str, new: &str| Entry {
        original: Some(uri(old)),
        modified: Some(uri(new)),
        open: None,
    };
    let files = vec![entry("kept.txt", "left.ts"), entry("left.ts", "right.ts")];
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let opening = Opening {
                label: "Review".into(),
                address: Some("test:selection".into()),
                files,
                ..Default::default()
            };
            app.show_multi_diff(opening, Default::default(), w, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.active_multi_diff().is_some_and(|page| !page.busy())
    });
    draw(cx, "");
    let spot = |cx: &mut AsyncApp, name: &str, spot: Spot| {
        view.read_with(cx, |app, _| {
            let page = app.active_multi_diff().unwrap();
            let at = page.spot(name, spot, app.multi_diff_look());
            at.map(|(x, y)| point(px(x), px(y)))
        })
    };
    let tabs = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.tabs.len());
    let count = tabs(cx);
    let at = spot(cx, "left.ts", Spot::Row(5)).unwrap();
    click(cx, at, 1, plain);
    assert_eq!(facts(cx).0, Some(false));
    let at = letter(cx, false, 5, 8);
    click(cx, at, 2, plain);
    assert_eq!(selected(cx), chosen(false, "name_6"));
    assert_eq!(tabs(cx), count, "no other editor opens");
    draw(cx, "diff-selection-list");
    let colors = view.read_with(cx, |app, cx| {
        let diff = app.compared().unwrap();
        diff.colors(false, 5, cx).len()
    });
    assert!(colors > 0, "a grammar colors it");
    press(cx, &["shift-down", "cmd-c"]);
    assert_eq!(copied(cx).as_deref(), Some("name_6 = 6;\nconst name_7"));
    // The list scrolls with the cursor, and the header has the other keys.
    go(cx, "cursorBottom");
    draw(cx, "");
    assert_eq!(cursor(cx).1, 80);
    assert_eq!(sight(cx, false).1, 79);
    draw(cx, "diff-selection-list-end");
    go(cx, "cursorTop");
    draw(cx, "");
    assert_eq!(sight(cx, false).0, 0);
    let header = spot(cx, "left.ts", Spot::Header).unwrap();
    click(cx, header, 1, plain);
    assert_eq!(facts(cx).0, None);

    // Git stages and unstages the lines with selected text.
    only_read(cx, true);
    view.update(cx, |app, cx| app.refresh_git(cx));
    let kept = base.join("kept.txt");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.git.changes.iter().any(|change| change.path == kept)
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&kept, None, w, cx);
            app.command(&Cmd("git.openChange"), w, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.compared().is_some_and(|diff| diff.partial.is_some())
    });
    draw(cx, "");
    draw(cx, "");
    let version = |app: &Workbench| app.compared().map_or(0, |diff| diff.version);
    let before = view.read_with(cx, |app, _| version(app));
    let (from, to) = (letter(cx, false, 2, 0), letter(cx, false, 5, 0));
    drag(cx, from, to);
    // It ends before line 6, so that line stays as it is.
    assert_eq!(selected(cx), chosen(false, "3\nfour\nfive\n"));
    draw(cx, "diff-selection-git");
    let menu = view.read_with(cx, |app, cx| {
        let groups = app.compared_text_menu(version(app), cx);
        Vec::from_iter(groups.into_iter().flatten())
    });
    assert_eq!(
        menu[..3],
        [
            ("Stage Selected Ranges", "git.stageSelectedRanges"),
            ("Revert Selected Ranges", "git.revertSelectedRanges"),
            ("Copy", COPY),
        ]
    );
    run(cx, "git.stageSelectedRanges");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.git_update.is_none() && version(app) > before
    });
    draw(cx, "");
    let index = || git(&base, &["show", ":kept.txt"]);
    assert_eq!(index(), "one\ntwo\n3\nfour\nfive\nsix");
    let before = view.read_with(cx, |app, _| version(app));
    press(cx, &["cmd-a"]);
    run(cx, "git.stageSelectedRanges");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.git_update.is_none() && version(app) != before
    });
    assert_eq!(index(), "one\n2\n3\nfour\nfive\n6");
    println!(
        "Verified selected text in both sides of a comparison: the mouse, keys and commands, copying, Find, one column, files in a list, and lines for Git."
    );
}
