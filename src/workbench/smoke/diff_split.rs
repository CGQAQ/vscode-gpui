//! The line between the sides of a comparison: dragging it, its limits, the
//! double click, wrapped lines, other tabs of the group and lists of files.
use super::*;
use crate::workbench::diff::many::{Entry, Opening};
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point,
};
use gpui_kit::component::input::RopeExt;

/// The middle of a letter of the modified text, also in its editor.
fn modified_letter(
    diff: &diff::DiffEditor,
    line: usize,
    byte: usize,
    cx: &App,
) -> Option<Point<Pixels>> {
    let Some(editor) = diff.right_editor() else {
        return diff.letter(false, line, byte);
    };
    let editor = editor.read(cx);
    let at = editor.text().line_start_offset(line) + byte;
    Some(editor.range_to_bounds(&(at..at + 1))?.center())
}

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("diff-split")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir(&base).unwrap();
    let line = |at: usize| format!("const name_{at} = {at};\n");
    let old: Vec<String> = (1..=30).map(line).collect();
    let mut new = old.clone();
    new[2] = format!("const long_3 = '{}end';\n", "words and ".repeat(20));
    new[9] = "const other_10 = 'ten';\n".into();
    let write = |name: &str, text: &str| fs::write(base.join(name), text).unwrap();
    write("left.ts", &old.concat());
    write("right.ts", &new.concat());
    write("one.txt", "a\nb\nc\n");
    write("two.txt", "a\nB\nc\n");
    Launch::from_args(["--disable-extensions".into(), base.into_os_string()]).unwrap()
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, key: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, key, value, cx).unwrap();
        });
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
        draw(cx, "");
    };
    let down = |cx: &mut AsyncApp, position, click_count| {
        let down = MouseDownEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::default(),
            click_count,
            first_mouse: false,
        };
        event(cx, PlatformInput::MouseDown(down));
    };
    let drag_to = |cx: &mut AsyncApp, position| {
        let moved = MouseMoveEvent {
            position,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        };
        event(cx, PlatformInput::MouseMove(moved));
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
    let click = |cx: &mut AsyncApp, at: Point<Pixels>, clicks| {
        down(cx, at, clicks);
        up(cx, at, clicks);
    };
    let drag = |cx: &mut AsyncApp, from: Point<Pixels>, by: f32| {
        let to = from + point(px(by), px(30.));
        down(cx, from, 1);
        drag_to(cx, (from + to) / 2.);
        drag_to(cx, to);
        up(cx, to, 1);
    };
    let line =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.compared().unwrap().split_line());
    let halves = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.compared().unwrap().halves());
    let even = |[old, new]: [f32; 2]| (old - new).abs() < 1.;
    let rows =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.compared().unwrap().shown().rows);
    let letter = |cx: &mut AsyncApp, old, line, byte| {
        view.read_with(cx, |app, cx| {
            let diff = app.compared().unwrap();
            match old {
                true => diff.letter(true, line, byte),
                false => modified_letter(diff, line, byte, cx),
            }
        })
        .expect("in sight")
    };
    // The same line is at one height in both sides.
    let level = |cx: &mut AsyncApp, line| {
        let [old, new] = [true, false].map(|old| letter(cx, old, line, 0).y);
        let distance = f32::from(old - new).abs();
        assert!(distance < 1., "line {line} is {distance} apart");
    };
    let cursor = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let (old, at) = app.compared().unwrap().cursor(cx);
            (old, at.line, at.character)
        })
    };
    let compare = |cx: &mut AsyncApp, old: &str, new: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.compare_files(base.join(old), base.join(new), w, cx)
            })
            .unwrap();
    };
    let shows = |app: &Workbench, name: &str| {
        let diff = app.active_comparison();
        diff.is_some_and(|diff| diff.modified.ends_with(name))
    };

    compare(cx, "left.ts", "right.ts");
    wait_until!(view, cx, |app: &Workbench, _: &App| shows(app, "right.ts"));
    draw(cx, "");
    run(cx, "sidebar");
    let whole = halves(cx);
    assert!(even(whole), "{whole:?}");

    // The modified side is an editor. Its text follows in the same frame.
    let is_live =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.compared().unwrap().is_live());
    assert!(is_live(cx));
    let at = line(cx);
    let first = letter(cx, false, 0, 6);
    level(cx, 4);
    down(cx, at, 1);
    drag_to(cx, at + point(px(-90.), px(20.)));
    let next = letter(cx, false, 0, 6);
    assert!((f32::from(first.x - next.x) - 90.).abs() < 2., "{next:?}");
    drag_to(cx, at);
    up(cx, at, 1);
    assert_eq!(letter(cx, false, 0, 6), first);

    // The texts go along, and a click still finds the side below it.
    drag(cx, at, -160.);
    let [old, new] = halves(cx);
    assert!((whole[0] - old - 160.).abs() < 1., "{old}");
    assert!((new - whole[1] - 160.).abs() < 1., "{new}");
    let next = letter(cx, false, 0, 6);
    assert!((f32::from(first.x - next.x) - 160.).abs() < 2., "{next:?}");
    let between = letter(cx, false, 4, 8);
    assert!(between.x < at.x, "it was a place of the original");
    click(cx, between, 1);
    assert!(!cursor(cx).0);
    assert_eq!(cursor(cx).1, 4);
    draw(cx, "diff-split");
    // Both sides stay in sight.
    let at = line(cx);
    drag(cx, at, 10. - old);
    assert_eq!(halves(cx)[0], 100.);
    draw(cx, "diff-split-left");
    let at = line(cx);
    drag(cx, at, old + new - 110.);
    let [_, new] = halves(cx);
    assert!((99. ..=100.).contains(&new), "{new}");
    draw(cx, "diff-split-right");
    // The line can be taken again, and a double click brings it back.
    let at = line(cx);
    drag(cx, at, -200.);
    assert!((299. ..=301.).contains(&halves(cx)[1]));
    let at = line(cx);
    click(cx, at, 1);
    click(cx, at, 2);
    assert!(even(halves(cx)));

    // Lines wrap where their side ends.
    set(cx, "diffEditor.wordWrap", json!("on"));
    let usual = rows(cx);
    let at = line(cx);
    drag(cx, at, 260.);
    let more = rows(cx);
    assert!(more > usual, "{more} rows after {usual}");
    level(cx, 4);
    level(cx, 9);
    draw(cx, "diff-split-wrap");
    let at = line(cx);
    drag(cx, at, -520.);
    assert!(rows(cx) < more);
    level(cx, 4);
    level(cx, 9);
    set(cx, "diffEditor.wordWrap", json!("off"));
    let chosen = halves(cx);

    // One column has no line, and two have it where it was.
    run(cx, diff::commands::INLINE);
    draw(cx, "diff-split-column");
    run(cx, diff::commands::SIDE_BY_SIDE);
    assert_eq!(halves(cx), chosen);

    // It is the same without an editor.
    let only_read = |cx: &mut AsyncApp, on: bool| {
        view.update(cx, |app, cx| {
            app.read_comparisons_only(on);
            cx.notify();
        });
        draw(cx, "");
        draw(cx, "");
    };
    only_read(cx, true);
    assert!(!is_live(cx));
    assert_eq!(halves(cx), chosen);
    let at = line(cx);
    let first = letter(cx, false, 0, 6);
    drag(cx, at, 60.);
    let next = letter(cx, false, 0, 6);
    assert!((f32::from(next.x - first.x) - 60.).abs() < 2., "{next:?}");
    level(cx, 4);
    only_read(cx, false);
    assert!(is_live(cx));
    let chosen = halves(cx);

    // The next comparison in this group has it at the same place, but not the
    // one in another group.
    compare(cx, "one.txt", "two.txt");
    wait_until!(view, cx, |app: &Workbench, _: &App| shows(app, "two.txt"));
    draw(cx, "");
    draw(cx, "");
    assert_eq!(halves(cx), chosen);
    run(cx, "split.down");
    compare(cx, "left.ts", "two.txt");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.active_comparison().is_some_and(|diff| {
            diff.original.ends_with("left.ts") && diff.modified.ends_with("two.txt")
        })
    });
    draw(cx, "");
    draw(cx, "");
    assert!(even(halves(cx)), "{:?}", halves(cx));
    draw(cx, "diff-split-groups");

    // In a list of files all lines move together.
    let uri = |name: &str| String::from(url::Url::from_file_path(base.join(name)).unwrap());
    let entry = |old: &str, new: &str| Entry {
        original: Some(uri(old)),
        modified: Some(uri(new)),
        open: None,
    };
    let files = vec![entry("two.txt", "one.txt"), entry("left.ts", "right.ts")];
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let opening = Opening {
                label: "Review".into(),
                address: Some("test:split".into()),
                files,
                ..Default::default()
            };
            app.show_multi_diff(opening, Default::default(), w, cx);
        })
        .unwrap();
    // The changes get the place of the list of files.
    run(cx, diff::many::contents::TOGGLE);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.active_multi_diff().is_some_and(|page| !page.busy())
    });
    draw(cx, "");
    draw(cx, "");
    let listed = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let page = app.active_multi_diff().unwrap();
            ["one.txt", "right.ts"].map(|name| {
                let diff = page.text_of(name).expect("read");
                (diff.split_line(), diff.halves())
            })
        })
    };
    let [first, second] = listed(cx);
    assert!(
        even(first.1) && even(second.1),
        "it is not the one of comparisons"
    );
    drag(cx, first.0, 140.);
    let [first, second] = listed(cx);
    assert!(first.1[0] > first.1[1] + 250.);
    assert_eq!(first.1, second.1);
    draw(cx, "diff-split-list");
    // Each file has its own line without the setting, and begins where it was.
    let synced = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.settings.get("multiDiffEditor.syncSplitView", "") != &json!(false)
        })
    };
    assert!(synced(cx));
    run(cx, diff::commands::SYNC);
    assert!(!synced(cx));
    assert_eq!(listed(cx).map(|(_, halves)| halves), [first.1, second.1]);
    drag(cx, second.0, -280.);
    let [still, moved] = listed(cx);
    assert_eq!(still.1, first.1);
    assert!(moved.1[1] > moved.1[0] + 250.);
    draw(cx, "diff-split-each");
    run(cx, diff::commands::SYNC);
    let [first, second] = listed(cx);
    assert_eq!((first.1, second.1), (moved.1, moved.1));
    click(cx, first.0, 1);
    click(cx, first.0, 2);
    assert!(listed(cx).iter().all(|(_, halves)| even(*halves)));

    println!(
        "Verified the line between the sides of a comparison: dragging it, with and without an editor, its limits, the double click, wrapped lines, the next comparisons of a group, and lists of files."
    );
}
