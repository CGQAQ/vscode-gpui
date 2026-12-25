//! Both sides of a comparison are like editors: the letters, lines and tabs,
//! brackets, several cursors, room for Find, and long files.
use super::*;
use crate::workbench::diff::many::{Entry, Opening, probe::Spot};
use diff::COPY;
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point,
};

const LONG: usize = 250_000;

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("compared-sides")
}

/// Every line starts with a tab. Lines 4 and 41 change.
fn texts() -> [String; 2] {
    let line = |at: usize| format!("\tcall_{at}(one, [two]);\n");
    let old: Vec<String> = (1..=60).map(line).collect();
    let mut new = old.clone();
    new[3] = "\tcall_4(one, [two, three]);\n".into();
    new[40] = "\tcall_41(one);\n".into();
    [old.concat(), new.concat()]
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir(&base).unwrap();
    let [left, right] = texts();
    let write = |name: &str, text: &str| fs::write(base.join(name), text).unwrap();
    write("left.ts", &left);
    write("right.ts", &right);
    let long: String = (0..LONG).map(|at| format!("line {at}\n")).collect();
    write("long.txt", &long);
    write("longer.txt", &format!("{long}the end\n"));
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
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
            draw(cx, "");
        }
        draw(cx, "");
    };
    let event = |cx: &mut AsyncApp, input: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(input, cx);
            })
            .unwrap();
        draw(cx, "");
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
    };
    let click = |cx: &mut AsyncApp, at: Point<Pixels>, clicks: usize, modifiers| {
        for click in 1..=clicks {
            down(cx, at, click, modifiers);
            up(cx, at, click);
        }
    };
    let drag = |cx: &mut AsyncApp, from: Point<Pixels>, to: Point<Pixels>, modifiers| {
        down(cx, from, 1, modifiers);
        for position in [(from + to) / 2., to] {
            let moved = MouseMoveEvent {
                position,
                pressed_button: Some(MouseButton::Left),
                modifiers,
            };
            event(cx, PlatformInput::MouseMove(moved));
        }
        up(cx, to, 1);
    };
    let plain = Modifiers::default();
    let alt = Modifiers::alt();
    let columns = Modifiers { shift: true, ..alt };
    let middle = |cx: &AsyncApp, old: bool, line: usize, byte: usize| {
        view.read_with(cx, |app, _| {
            let diff = app.compared().expect("a comparison");
            diff.letter(old, line, byte).unwrap_or_else(|| {
                let sight = (diff.look(), diff.in_sight(old));
                panic!("{old} {line} {byte} is not in {sight:?}")
            })
        })
    };
    // The left half of the letter, so the cursor is before it.
    let before = |cx: &AsyncApp, old: bool, line: usize, byte: usize| {
        middle(cx, old, line, byte) - point(px(2.), px(0.))
    };
    let selected =
        |cx: &AsyncApp| view.read_with(cx, |app, cx| app.compared().unwrap().selected_text(cx));
    let carets = |cx: &AsyncApp| view.read_with(cx, |app, cx| app.compared().unwrap().carets(cx));
    let copied = |cx: &mut AsyncApp| {
        let text = cx.update(|cx| clipboard::get(cx)?.text())?;
        Some(text.replace("\r\n", "\n"))
    };
    macro_rules! compare {
        ($old:expr, $new:expr) => {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    app.compare_files(base.join($old), base.join($new), w, cx)
                })
                .unwrap();
            wait_until!(view, cx, |app: &Workbench, _: &App| {
                app.compared()
                    .is_some_and(|diff| diff.modified.ends_with($new))
            });
            for _ in 0..3 {
                draw(cx, "");
            }
        };
    }
    let look = |cx: &AsyncApp| view.read_with(cx, |app, _| app.compared().unwrap().look());
    // How wide a letter is, and how many of them the tab of a line takes.
    let widths = |cx: &AsyncApp, old: bool| {
        let x = |byte| f32::from(middle(cx, old, 1, byte).x);
        let cell = x(2) - x(1);
        (cell, ((x(1) - x(0)) / cell - 0.5) * 2.)
    };
    let near = |a: f32, b: f32| assert!((a - b).abs() < 0.2, "{a} {b}");

    view.update(cx, |app, cx| {
        app.read_comparisons_only(true);
        cx.notify();
    });
    // Letters, lines and tabs are those of the editors.
    compare!("left.ts", "right.ts");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("sidebar"), w, cx))
        .unwrap();
    draw(cx, "");
    // Without the side bar there is room for both sides.
    draw(cx, "");
    assert_eq!(look(cx), (13., 20., 4));
    let (small, tab) = widths(cx, true);
    near(tab, 4.);
    set(cx, "editor.fontSize", json!(20));
    set(cx, "editor.lineHeight", json!(34));
    set(cx, "editor.tabSize", json!(8));
    assert_eq!(look(cx), (20., 34., 8));
    for old in [true, false] {
        let (large, tab) = widths(cx, old);
        near(large, small * 20. / 13.);
        near(tab, 8.);
        let lines = middle(cx, old, 2, 1).y - middle(cx, old, 1, 1).y;
        near(lines.into(), 34.);
    }
    draw(cx, "compared-large");
    set(cx, "editor.fontSize", json!(13));
    set(cx, "editor.lineHeight", json!(0));
    set(cx, "editor.tabSize", json!(4));

    // Brackets have their colors in both sides, and a pair has a frame.
    wait_until!(view, cx, |app: &Workbench, cx: &App| {
        let diff = app.compared().unwrap();
        [true, false].map(|old| diff.brackets(old, 1, cx).0) == [4, 4]
    });
    let last = middle(cx, true, 1, 19);
    let at = before(cx, true, 1, 7);
    click(cx, at, 1, plain);
    wait_until!(view, cx, |app: &Workbench, cx: &App| {
        let diff = app.compared().unwrap();
        [true, false].map(|old| diff.brackets(old, 1, cx).1) == [vec![7..8, 18..19], vec![]]
    });
    draw(cx, "compared-brackets");
    // The frame and the cursor move no letters.
    assert_eq!(middle(cx, true, 1, 19), last);

    // Several cursors, to copy from many lines.
    let at = before(cx, false, 1, 1);
    click(cx, at, 1, plain);
    let at = before(cx, false, 2, 1);
    click(cx, at, 1, alt);
    assert_eq!(carets(cx), [(2, 1), (1, 1)]);
    press(cx, &["shift-end"]);
    assert_eq!(
        selected(cx),
        (false, "call_3(one, [two]);|call_2(one, [two]);".into())
    );
    draw(cx, "compared-cursors");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(COPY), w, cx))
        .unwrap();
    assert_eq!(
        copied(cx).as_deref(),
        Some("call_2(one, [two]);\ncall_3(one, [two]);")
    );
    // The same place again takes one away, and Escape all but the first.
    press(cx, &["home"]);
    let at = before(cx, false, 5, 1);
    click(cx, at, 1, alt);
    assert_eq!(carets(cx).len(), 3);
    click(cx, at, 1, alt);
    assert_eq!(carets(cx).len(), 2);
    press(cx, &["escape"]);
    assert_eq!(carets(cx).len(), 1);
    // A double click adds a word.
    let at = before(cx, true, 1, 10);
    click(cx, at, 2, plain);
    let at = before(cx, true, 2, 15);
    click(cx, at, 2, alt);
    assert_eq!(selected(cx), (true, "two|one".into()));
    press(cx, &["escape", "escape"]);
    // The commands of the editors select more of the same.
    let at = before(cx, true, 1, 10);
    click(cx, at, 2, plain);
    press(cx, &["cmd-d", "cmd-d"]);
    assert_eq!(selected(cx).1.matches("one").count(), 3);
    press(cx, &["cmd-shift-l"]);
    assert_eq!(carets(cx).len(), 60);
    draw(cx, "compared-same");
    press(cx, &["escape", "escape", "cmd-home"]);
    press(
        cx,
        match cfg!(target_os = "linux") {
            true => &["shift-alt-down", "shift-alt-down"],
            false => &["cmd-alt-down", "cmd-alt-down"],
        },
    );
    assert_eq!(carets(cx).len(), 3);
    press(cx, &["escape"]);
    // The mouse selects the same columns in all lines.
    let (from, to) = (before(cx, false, 0, 1), before(cx, false, 4, 7));
    click(cx, from, 1, plain);
    drag(cx, from, to, columns);
    assert_eq!(
        selected(cx),
        (false, "call_5|call_1|call_2|call_3|call_4".into())
    );
    draw(cx, "compared-columns");
    press(cx, &["escape", "escape"]);

    let top = middle(cx, true, 0, 1).y;
    let label = |cx: &AsyncApp| {
        view.read_with(cx, |app, cx| {
            let doc = app.compared()?.chosen_text()?;
            let finder = finder::of(doc.editor.entity_id(), cx)?.read(cx);
            finder.shown_text().map(|_| finder.label().0)
        })
    };
    macro_rules! find {
        ($count:expr) => {
            press(cx, &["cmd-f"]);
            press(cx, &["t", "h", "r", "e", "e"]);
            wait_until!(view, cx, |app: &Workbench, cx: &App| {
                let doc = app.compared().unwrap().chosen_text().unwrap();
                let finder = finder::of(doc.editor.entity_id(), cx);
                finder.is_some_and(|finder| finder.read(cx).count() == $count)
            });
            for _ in 0..3 {
                draw(cx, "");
            }
        };
    }
    let at = before(cx, false, 0, 1);
    click(cx, at, 1, plain);
    find!(1);
    assert_eq!(label(cx).as_deref(), Some("1 of 1"));
    // The text stays, and the first lines can move out from under the box.
    let moved = |cx: &AsyncApp, by: f32| {
        for old in [true, false] {
            near((middle(cx, old, 0, 1).y - top).into(), by);
        }
    };
    moved(cx, 0.);
    let position = middle(cx, false, 6, 1);
    let wheel = PlatformInput::Scroll(gpui::ScrollEvent {
        position,
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(400.))),
        ..Default::default()
    });
    event(cx, wheel);
    draw(cx, "compared-find");
    moved(cx, 40.);
    press(cx, &["escape"]);
    draw(cx, "");
    assert_eq!(middle(cx, true, 0, 1).y, top);

    // Find also works in the files of a list that cannot be edited.
    let uri = |name: &str| String::from(url::Url::from_file_path(base.join(name)).unwrap());
    let entry = |old: &str, new: &str| Entry {
        original: Some(uri(old)),
        modified: Some(uri(new)),
        open: None,
    };
    let files = vec![entry("left.ts", "right.ts"), entry("right.ts", "left.ts")];
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let opening = Opening {
                label: "Review".into(),
                address: Some("test:sides".into()),
                files,
                ..Default::default()
            };
            app.show_multi_diff(opening, Default::default(), w, cx);
        })
        .unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(diff::many::contents::TOGGLE), w, cx)
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.active_multi_diff().is_some_and(|page| !page.busy())
    });
    draw(cx, "");
    let at = view.read_with(cx, |app, _| {
        let page = app.active_multi_diff().unwrap();
        let at = page.spot("right.ts", Spot::Row(5), app.multi_diff_look());
        at.map(|(x, y)| point(px(x), px(y))).unwrap()
    });
    click(cx, at, 1, plain);
    wait_until!(view, cx, |app: &Workbench, cx: &App| {
        app.compared().unwrap().brackets(false, 1, cx).0 == 4
    });
    find!(1);
    assert_eq!(label(cx).as_deref(), Some("1 of 1"));
    assert_eq!(selected(cx), (false, "three".into()));
    draw(cx, "compared-list-find");
    press(cx, &["escape"]);
    assert_eq!(label(cx), None);
    let at = before(cx, false, 2, 1);
    click(cx, at, 1, alt);
    assert_eq!(carets(cx).len(), 2);
    draw(cx, "compared-list-cursors");

    // Long files are compared to their ends.
    compare!("long.txt", "longer.txt");
    let shown = view.read_with(cx, |app, _| {
        let shown = app.compared().unwrap().shown();
        (shown.changes, shown.rows > LONG, shown.limited)
    });
    assert_eq!(shown, (1, true, false));
    press(cx, &["alt-f5"]);
    for _ in 0..3 {
        draw(cx, "");
    }
    let sight = view.read_with(cx, |app, _| app.compared().unwrap().in_sight(false));
    assert!(sight.0 <= LONG && LONG <= sight.1, "{sight:?}");
    draw(cx, "compared-long");
    println!(
        "Verified that both sides of a comparison have the letters, lines, tabs and brackets of an editor, several cursors, room for Find, also in a list, and long files."
    );
}
