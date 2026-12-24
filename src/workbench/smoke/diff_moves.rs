//! Moved code in comparisons: the arrows between both sides, the block with
//! the cursor, and the comparison of one block alone.
use super::*;
use crate::workbench::diff::{
    many::{self, Entry, Opening},
    probe::Spot,
};
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point,
    point,
};
use gpui_kit::component::input::RopeExt as _;

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("diff-moves")
}

/// The first block goes down and one of its lines changes. The second one goes
/// up to the start.
fn texts() -> [String; 2] {
    let block = |name: &str, count: usize| {
        let calls = (1..=count).map(|i| format!("  {name}Part{i}();\n"));
        format!("function {name}() {{\n{}}}\n", calls.collect::<String>())
    };
    let rest = (1..=40).map(|i| format!("const name_{i} = {i};\n"));
    let rest = rest.collect::<String>();
    let (load, save) = (block("load", 8), block("save", 6));
    let edited = load.replace("loadPart4", "readPart4");
    let end = (1..=40).map(|i| format!("const other_{i} = {i};\n"));
    let end = end.collect::<String>();
    [
        format!("{load}{rest}{save}{end}"),
        format!("{save}{rest}{edited}{end}"),
    ]
}

/// The first line of the edited block in the modified text.
const PLACE: usize = 48;

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir(&base).unwrap();
    let write = |name: &str, text: &str| fs::write(base.join(name), text).unwrap();
    let [old, new] = texts();
    write("left.ts", &old);
    write("right.ts", &new);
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
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
        draw(cx, "");
    };
    let click = |cx: &mut AsyncApp, position: Point<Pixels>| {
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        let down = PlatformInput::MouseDown(MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        });
        let up = PlatformInput::MouseUp(MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: 1,
        });
        for input in [down, up] {
            handle
                .update(cx, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    w.dispatch_event(input, cx);
                })
                .unwrap();
            draw(cx, "");
        }
        draw(cx, "");
    };
    let spot = |cx: &mut AsyncApp, spot: Spot| {
        let at = view.read_with(cx, |app, _| app.compared().unwrap().spot(spot));
        let (x, y) = at.expect("in sight");
        point(px(x), px(y))
    };
    let letter = |cx: &mut AsyncApp, old: bool, line: usize, byte: usize| {
        view.read_with(cx, |app, cx| {
            let diff = app.compared().unwrap();
            let Some(right) = diff.right_editor().filter(|_| !old) else {
                return diff.letter(old, line, byte);
            };
            let right = right.read(cx);
            let at = right.text().line_start_offset(line) + byte;
            Some(right.range_to_bounds(&(at..at + 1))?.center())
        })
    };
    let cursor = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let (old, at) = app.compared().unwrap().cursor(cx);
            (old, at.line)
        })
    };
    // The block with the cursor, the one that is compared alone, and changes.
    let facts = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let diff = app.compared().unwrap();
            let (active, compared) = diff.moving();
            (active, compared, diff.shown().changes)
        })
    };
    let near = |a: Option<Point<Pixels>>, b: Option<Point<Pixels>>| {
        let (a, b) = (a.expect("in sight"), b.expect("in sight"));
        (a.y - b.y).abs() < px(1.)
    };
    let set = |cx: &mut AsyncApp, key: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, key, value, cx).unwrap();
        });
    };

    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.compare_files(base.join("left.ts"), base.join("right.ts"), w, cx)
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let diff = app.active_comparison();
        diff.is_some_and(|diff| diff.modified.ends_with("right.ts"))
    });
    draw(cx, "");
    run(cx, "sidebar");
    run(cx, diff::commands::SIDE_BY_SIDE);
    let lanes = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.compared().unwrap().lanes());
    assert_eq!(lanes(cx), 0.);
    set(cx, "diffEditor.experimental.showMoves", json!(true));
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.compared().is_some_and(|diff| diff.shown().moves == 2)
    });
    draw(cx, "");
    draw(cx, "");

    // The arrows cross, so they are beside each other. The labels above the
    // first line share a row.
    assert_eq!(lanes(cx), 30.);
    let labels = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let diff = app.compared().unwrap();
            [0, 1].map(|block| [true, false].map(|old| diff.label_row(block, old).unwrap()))
        })
    };
    let all = labels(cx);
    let edited = (0..2).find(|&i| all[i][0] == 0).expect("it is at the top");
    let same = 1 - edited;
    assert_eq!(all[same][1], 0, "{all:?}");
    assert!(all[edited][1] > 40 && all[same][0] > 40, "{all:?}");
    let whole = facts(cx);
    // The cursor begins in the first line of the modified text.
    assert_eq!(whole, (Some(same), None, 2));
    draw(cx, "diff-moves");

    // The one with the cursor has another color, from both sides.
    let at = letter(cx, false, 2, 4).unwrap();
    click(cx, at);
    assert_eq!(facts(cx).0, Some(same));
    let at = letter(cx, true, 3, 4).unwrap();
    click(cx, at);
    assert_eq!(facts(cx).0, Some(edited));
    draw(cx, "diff-moves-active");
    let at = letter(cx, true, 15, 4).unwrap();
    click(cx, at);
    assert_eq!(facts(cx).0, None);

    // Both places of the block are beside each other, and what the user sees
    // stays where it is.
    let before = letter(cx, true, 0, 4);
    let at = spot(cx, Spot::CompareMove(edited, true));
    click(cx, at);
    assert_eq!(facts(cx), (Some(edited), Some(edited), 1));
    assert_eq!(cursor(cx), (true, 0));
    draw(cx, "diff-moves-compare");
    assert!(near(letter(cx, true, 0, 4), before));
    assert!(near(letter(cx, true, 0, 4), letter(cx, false, PLACE, 4)));
    assert!(near(
        letter(cx, true, 9, 0),
        letter(cx, false, PLACE + 9, 0)
    ));
    let reverts =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.compared().unwrap().takes_back());
    assert!(!reverts(cx));
    // The cursor can go to other lines of the block, and to its other side.
    let at = letter(cx, false, PLACE + 5, 4).unwrap();
    click(cx, at);
    press(cx, "down");
    assert_eq!(cursor(cx), (false, PLACE + 6));
    assert_eq!(facts(cx).1, Some(edited));
    let before = letter(cx, false, PLACE + 6, 4);
    press(cx, "escape");
    assert_eq!(facts(cx), (Some(edited), None, whole.2));
    assert_eq!(cursor(cx), (false, PLACE + 6));
    assert!(near(letter(cx, false, PLACE + 6, 4), before));
    assert!(reverts(cx));
    draw(cx, "diff-moves-escape");

    // It also ends where the cursor leaves the block, and with the button.
    let at = spot(cx, Spot::CompareMove(edited, false));
    click(cx, at);
    assert_eq!(facts(cx).1, Some(edited));
    let before = letter(cx, false, PLACE + 10, 4);
    click(cx, before.unwrap());
    assert_eq!(facts(cx), (None, None, whole.2));
    assert_eq!(cursor(cx), (false, PLACE + 10));
    assert!(near(letter(cx, false, PLACE + 10, 4), before));
    let at = spot(cx, Spot::CompareMove(same, true));
    click(cx, at);
    assert_eq!(facts(cx), (Some(same), Some(same), 0));
    draw(cx, "diff-moves-same");
    let at = spot(cx, Spot::CompareMove(same, true));
    click(cx, at);
    assert_eq!(facts(cx), (Some(same), None, whole.2));
    // The next change is one of all changes.
    let at = spot(cx, Spot::CompareMove(same, true));
    click(cx, at);
    assert_eq!(facts(cx).1, Some(same));
    run(cx, diff::commands::NEXT);
    assert_eq!((facts(cx).1, facts(cx).2), (None, whole.2));

    // Hidden lines stay hidden afterwards, and arrows go over them.
    set(cx, "diffEditor.hideUnchangedRegions.enabled", json!(true));
    draw(cx, "");
    draw(cx, "");
    let rows =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.compared().unwrap().shown().rows);
    let few = rows(cx);
    let at = letter(cx, false, 0, 4).unwrap();
    click(cx, at);
    draw(cx, "diff-moves-hidden");
    let at = spot(cx, Spot::CompareMove(edited, true));
    click(cx, at);
    assert!(rows(cx) > few + 10);
    draw(cx, "diff-moves-hidden-compare");
    press(cx, "escape");
    assert_eq!(rows(cx), few);
    set(cx, "diffEditor.hideUnchangedRegions.enabled", json!(false));
    draw(cx, "");
    draw(cx, "");

    // One column has no arrows.
    let at = spot(cx, Spot::CompareMove(edited, true));
    click(cx, at);
    assert_eq!(facts(cx).1, Some(edited));
    run(cx, diff::commands::INLINE);
    assert_eq!((facts(cx), lanes(cx)), ((None, None, whole.2), 0.));
    draw(cx, "diff-moves-column");
    run(cx, diff::commands::SIDE_BY_SIDE);

    // The same in a list of files.
    let uri = |name: &str| String::from(url::Url::from_file_path(base.join(name)).unwrap());
    let entry = |old: &str, new: &str| Entry {
        original: Some(uri(old)),
        modified: Some(uri(new)),
        open: None,
    };
    let files = vec![entry("one.txt", "two.txt"), entry("left.ts", "right.ts")];
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let opening = Opening {
                label: "Review".into(),
                address: Some("test:moves".into()),
                files,
                ..Default::default()
            };
            app.show_multi_diff(opening, Default::default(), w, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.active_multi_diff().is_some_and(|page| {
            let diff = page.text_of("right.ts");
            !page.busy() && diff.is_some_and(|diff| diff.shown().moves == 2)
        })
    });
    draw(cx, "");
    draw(cx, "");
    let button = |cx: &mut AsyncApp, old| {
        view.read_with(cx, |app, _| {
            let page = app.active_multi_diff().unwrap();
            let spot = many::probe::Spot::CompareMove(edited, old);
            let at = page.spot("right.ts", spot, app.multi_diff_look());
            let (x, y) = at.expect("in sight");
            point(px(x), px(y))
        })
    };
    draw(cx, "diff-moves-list");
    let at = button(cx, true);
    click(cx, at);
    draw(cx, "");
    let name = view.read_with(cx, |app, _| app.compared().unwrap().modified.clone());
    assert!(name.ends_with("right.ts"), "{name}");
    assert_eq!(facts(cx), (Some(edited), Some(edited), 1));
    assert!(near(letter(cx, true, 0, 4), letter(cx, false, PLACE, 4)));
    draw(cx, "diff-moves-list-compare");
    press(cx, "escape");
    draw(cx, "");
    assert_eq!(facts(cx), (Some(edited), None, whole.2));
    assert!(letter(cx, true, 0, 4).is_some());

    println!(
        "Verified moved code in comparisons: arrows between both sides, the block with the cursor, comparing one block alone, the ways back, hidden lines, one column, and lists of files."
    );
}
