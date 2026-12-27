//! A comparison of two files that follows its settings, its buttons, its
//! commands and their keys.
use super::*;
use crate::workbench::diff::{
    commands as ids,
    probe::{Shown, Spot},
};
use gpui::AsyncApp;

const MOVED: &str = "function total(list) {\n  let sum = 0;\n  for (const item of list) {\n    sum += item.price * item.count;\n  }\n  return sum;\n}\n";

fn texts() -> [String; 2] {
    let plain = |lines: std::ops::Range<usize>, end: &str| {
        lines
            .map(|n| format!("  step{n}(input, {});{end}\n", n * 7))
            .collect::<String>()
    };
    let words = "a message with many words ".repeat(12);
    let last = |name: &str| format!("const message = '{words}{name} {words}';\n");
    [
        ["const path = folder + name;\n", &plain(0..30, ""), MOVED].concat()
            + &plain(30..60, "")
            + &last("before"),
        ["const path = folder + '/' + name;\n", &plain(0..12, "")].concat()
            + &plain(12..13, "  ")
            + &plain(13..45, "")
            + MOVED
            + &plain(45..60, "")
            + &last("after"),
    ]
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("comparisons");
    fs::create_dir(&base).unwrap();
    let [left, right] = texts();
    fs::write(base.join("left.js"), left).unwrap();
    fs::write(base.join("right.js"), right).unwrap();
    fs::write(base.join("tabs.txt"), "one\n\ttwo\n").unwrap();
    fs::write(base.join("spaces.txt"), "one\n  two\n").unwrap();
    let many = |step: usize| (0..4000).map(move |n| format!("{}\n", n * step % 4001));
    fs::write(base.join("many.txt"), many(7).collect::<String>()).unwrap();
    fs::write(base.join("others.txt"), many(11).collect::<String>()).unwrap();
    Launch::from_args(["--disable-extensions".into(), base.into_os_string()]).unwrap()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize),
) {
    fn diff(app: &Workbench) -> Option<&diff::DiffEditor> {
        match app.front_tab() {
            Some(Tab::Diff(editor, _)) => Some(editor),
            _ => None,
        }
    }
    let [left, right] = texts();
    let base = root.with_file_name("comparisons");
    let new = base.join("right.js");
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
        });
        draw(cx, "");
        draw(cx, "");
    };
    let shown =
        |cx: &mut AsyncApp| -> Shown { view.read_with(cx, |app, _| diff(app).unwrap().shown()) };
    // A comparison with new rules comes from the background.
    macro_rules! settle {
        ($condition:expr) => {{
            let test: fn(&Shown) -> bool = $condition;
            wait_until!(view, cx, |app: &Workbench, _: &App| {
                let shown = diff(app).unwrap().shown();
                !shown.busy && test(&shown)
            });
            draw(cx, "");
            draw(cx, "");
        }};
    }
    let press = |cx: &mut AsyncApp, spot: Spot| {
        let place = view.read_with(cx, |app, _| diff(app).unwrap().spot(spot));
        let (x, y) = place.unwrap_or_else(|| {
            let shown = shown(cx);
            draw(cx, "comparison-out-of-view");
            panic!("not in view: {} of {}", shown.current, shown.changes)
        });
        click(cx, x, y, 1);
        draw(cx, "");
        draw(cx, "");
    };
    let user = |cx: &mut AsyncApp, name: &str| {
        view.read_with(cx, |app, _| app.settings.user[name].clone())
    };
    let toast = |cx: &mut AsyncApp| {
        view.update(cx, |app, _| app.toast.take())
            .map(|(_, text)| text)
    };

    let compare = |cx: &mut AsyncApp, old: &str, new: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.compare_files(base.join(old), base.join(new), w, cx)
            })
            .unwrap();
    };

    // The comparison becomes one column when there is little room.
    compare(cx, "left.js", "right.js");
    wait_until!(view, cx, |app: &Workbench, _: &App| diff(app).is_some());
    draw(cx, "");
    draw(cx, "comparison-narrow");
    let first = shown(cx);
    assert!(!first.split && first.advanced);
    assert_eq!((first.changes, first.current), (4, 0));
    run(cx, "sidebar");
    assert!(shown(cx).split);
    draw(cx, "comparison-wide");
    run(cx, ids::TOGGLE_INLINE);
    assert!(!shown(cx).split);
    assert_eq!(user(cx, "diffEditor.renderSideBySide"), false);
    run(cx, ids::AUTOMATIC);
    assert!(shown(cx).split);
    run(cx, "sidebar");
    assert!(!shown(cx).split);
    run(cx, ids::SIDE_BY_SIDE);
    assert!(shown(cx).split);
    assert_eq!(
        user(cx, "diffEditor.useInlineViewWhenSpaceIsLimited"),
        false
    );
    run(cx, ids::SPACE);
    assert!(!shown(cx).split);
    run(cx, "sidebar");

    // The palette offers what works here, once.
    let titles = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_commands_filtered(text, w, cx);
                let titles: Vec<_> = app.choices.iter().map(|c| c.title.clone()).collect();
                app.dismiss(w, cx);
                titles
            })
            .unwrap()
    };
    let found = titles(cx, "Go to Next Change");
    let same = |title: &&String| title.contains("Go to Next Change");
    assert_eq!(found.iter().filter(same).count(), 1, "{found:?}");
    let found = titles(cx, "Compare: ");
    assert!(found.iter().any(|t| t.contains("Toggle Inline View")));
    assert!(found.iter().any(|t| t.contains("Swap Left and Right")));

    // Keys go through the changes and around the ends.
    key(cx, "alt-f5");
    assert_eq!(shown(cx).current, 1);
    key(cx, "alt-shift-f5");
    key(cx, "alt-shift-f5");
    assert_eq!(shown(cx).current, 3);
    key(cx, "alt-f5");
    assert_eq!(shown(cx).current, 0);

    // Whitespace at the ends of lines counts when the user wants it.
    press(cx, Spot::Tool(2));
    settle!(|shown| shown.changes == 5);
    assert_eq!(user(cx, "diffEditor.ignoreTrimWhitespace"), false);
    run(cx, ids::WHITESPACE);
    settle!(|shown| shown.changes == 4);

    // Unchanged lines go away, and come back piece by piece.
    let all = shown(cx).rows;
    press(cx, Spot::Tool(1));
    let folded = shown(cx);
    let (count, lines) = (folded.hidden.len(), folded.hidden.iter().sum::<usize>());
    assert_eq!(folded.rows, all - lines + count);
    assert_eq!(folded.hidden[0], 30 - 2 * 3);
    draw(cx, "comparison-collapsed");
    press(cx, Spot::Hidden(0, 1));
    assert_eq!(shown(cx).hidden[0], 4);
    press(cx, Spot::Hidden(0, 0));
    assert_eq!(shown(cx).hidden[0], 0);
    press(cx, Spot::Fold(0));
    assert_eq!(shown(cx).hidden, folded.hidden);
    let bar = view.read_with(cx, |app, _| diff(app).unwrap().spot(Spot::Hidden(0, 5)));
    let (x, y) = bar.unwrap();
    click(cx, x, y, 2);
    draw(cx, "");
    assert_eq!(shown(cx).hidden[0], 0);
    run(cx, ids::COLLAPSE_ALL);
    assert_eq!(shown(cx).hidden, folded.hidden);
    run(cx, ids::SHOW_ALL);
    assert_eq!(shown(cx).rows, all);
    set(
        cx,
        "diffEditor.hideUnchangedRegions.revealLineCount",
        json!(2),
    );
    run(cx, ids::COLLAPSE_ALL);
    press(cx, Spot::Hidden(0, 2));
    assert_eq!(shown(cx).hidden[0], 30 - 2 * 3 - 2);
    run(cx, ids::COLLAPSE);
    draw(cx, "");
    assert_eq!(shown(cx).rows, all);

    // Moved lines have a label that leads to their other place.
    run(cx, ids::MOVES);
    settle!(|shown| shown.moves == 1);
    assert_eq!(shown(cx).rows, all + 2);
    key(cx, "alt-f5");
    draw(cx, "");
    draw(cx, "comparison-moved");
    press(cx, Spot::Moved(0, true));
    draw(cx, "");
    let label = |cx: &mut AsyncApp, old| {
        view.read_with(cx, |app, _| diff(app).unwrap().spot(Spot::Moved(0, old)))
    };
    assert!(label(cx, false).is_some());
    run(cx, ids::MOVES);
    settle!(|shown| shown.moves == 0);

    // Long lines wrap like in the other editors, or as the setting says.
    let top = shown(cx).rows;
    run(cx, "wrap");
    assert!(shown(cx).rows > top + 2);
    key(cx, "alt-shift-f5");
    key(cx, "alt-shift-f5");
    draw(cx, "");
    draw(cx, "comparison-wrapped");
    set(cx, "diffEditor.wordWrap", json!("off"));
    assert_eq!(shown(cx).rows, top);
    run(cx, "wrap");
    set(cx, "diffEditor.wordWrap", json!("on"));
    assert!(shown(cx).rows > top + 2);
    set(cx, "diffEditor.wordWrap", json!("inherit"));

    // An arrow takes a change back in the file, and Undo brings it again.
    let text = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let doc = app.tabs[app.index(&new)?].doc()?;
            Some((doc.text.to_string(), doc.dirty()))
        })
    };
    while shown(cx).current != 0 {
        key(cx, "alt-f5");
        draw(cx, "");
    }
    draw(cx, "");
    assert_eq!(text(cx), Some((right.clone(), false)));
    press(cx, Spot::Revert(0));
    let without = right.replacen("folder + '/' + name", "folder + name", 1);
    wait_until!(view, cx, |app: &Workbench, _: &App| diff(app).is_some());
    assert_eq!(shown(cx).changes, 3);
    assert_eq!(text(cx), Some((without.clone(), true)));
    assert_eq!(fs::read_to_string(&new).unwrap(), right);
    draw(cx, "comparison-reverted");
    run(cx, ids::REVERT);
    assert_eq!(shown(cx).changes, 2);
    let more = text(cx).unwrap().0;
    assert_eq!(more.matches("function total").count(), 2);

    // The sides are chosen with commands or the mouse, and open as files.
    assert!(!shown(cx).original_side);
    run(cx, ids::SWITCH);
    assert!(shown(cx).original_side);
    // The cursor came along from a line above both changes.
    for current in 0..2 {
        key(cx, "alt-f5");
        draw(cx, "");
        assert_eq!(shown(cx).current, current);
    }
    press(cx, Spot::Line(1, false));
    assert!(!shown(cx).original_side);
    key(cx, "cmd-k");
    key(cx, "shift-o");
    wait_until!(view, cx, |app: &Workbench, _: &App| diff(app).is_none()
        && (app.active_path())
            .is_some_and(|path| path.ends_with("right.js")));
    draw(cx, "");
    let editor = view.read_with(cx, |app, _| app.tabs[app.active].editor().unwrap().clone());
    view.downgrade()
        .update_in(cx, |_, w, cx| w.focus(&editor.focus_handle(cx), cx))
        .unwrap();
    key(cx, "cmd-z");
    draw(cx, "");
    assert_eq!(text(cx), Some((without, true)));
    key(cx, "cmd-z");
    draw(cx, "");
    assert_eq!(text(cx), Some((right.clone(), false)));
    // The comparison went along. Without an editor in it, it does not see
    // another change, but does not overwrite it either.
    let front = |cx: &mut AsyncApp, compared: bool| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.tabs.iter().enumerate().position(|(ix, tab)| {
                    !app.groups.is_inner(ix) && matches!(tab, Tab::Diff(..)) == compared
                });
                app.activate(ix.unwrap(), w, cx);
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    front(cx, true);
    assert_eq!(shown(cx).changes, 4);
    view.update(cx, |app, _| app.read_comparisons_only(true));
    draw(cx, "");
    front(cx, false);
    key(cx, "cmd-end");
    key(cx, "enter");
    front(cx, true);
    toast(cx);
    let edited = text(cx).unwrap();
    assert!(edited.1);
    run(cx, ids::REVERT);
    assert!(toast(cx).unwrap().contains("changed since"));
    let new = view.read_with(cx, |app, _| diff(app).unwrap().new_text().to_owned());
    assert_eq!(new, edited.0);
    assert_eq!(text(cx), Some(edited));
    front(cx, false);
    key(cx, "cmd-z");
    front(cx, true);
    view.update(cx, |app, _| app.read_comparisons_only(false));
    draw(cx, "");
    draw(cx, "");
    assert_eq!(text(cx), Some((right.clone(), false)));
    assert_eq!(shown(cx).changes, 4);

    // Exchange the sides in the same tab.
    let strip = |app: &Workbench| app.groups.indices(0).len();
    let tabs = view.read_with(cx, |app, _| strip(app));
    run(cx, ids::SWAP);
    view.read_with(cx, |app, _| {
        assert_eq!(strip(app), tabs);
        let diff = diff(app).unwrap();
        assert_eq!(diff.title, "right.js ↔ left.js");
        assert_eq!(diff.new_text(), left);
    });
    run(cx, ids::SWAP);

    // Other algorithms and limits, and a setting for one language.
    set(
        cx,
        "[javascript]",
        json!({"diffEditor.renderSideBySide": true}),
    );
    run(cx, ids::TOGGLE_INLINE);
    assert!(!shown(cx).split);
    let own = json!({"diffEditor.renderSideBySide": false});
    assert_eq!(user(cx, "[javascript]"), own);
    assert_eq!(user(cx, "diffEditor.renderSideBySide"), true);
    draw(cx, "comparison-inline");
    run(cx, ids::TOGGLE_INLINE);
    set(cx, "diffEditor.diffAlgorithm", json!("legacy"));
    settle!(|shown| !shown.advanced && shown.changes == 4);
    set(cx, "diffEditor.maxFileSize", json!(0.001));
    settle!(|shown| shown.too_large && shown.changes == 1);
    draw(cx, "comparison-too-large");

    // Comparisons say why they are empty or less exact.
    set(cx, "diffEditor.maxFileSize", json!(50));
    set(cx, "diffEditor.diffAlgorithm", json!("advanced"));
    compare(cx, "tabs.txt", "spaces.txt");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        diff(app).is_some_and(|diff| diff.title.starts_with("tabs"))
    });
    settle!(|shown| shown.whitespace && shown.changes == 0);
    draw(cx, "comparison-whitespace");
    press(cx, Spot::Link);
    settle!(|shown| !shown.whitespace && shown.changes == 1);
    set(cx, "diffEditor.maxComputationTime", json!(1));
    compare(cx, "many.txt", "others.txt");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        diff(app).is_some_and(|diff| diff.title.starts_with("many"))
    });
    settle!(|shown| shown.timed_out);
    draw(cx, "comparison-stopped");
    println!(
        "Verified comparisons with one or two columns, whitespace, hidden and moved lines, wrapping, taking changes back, swapped sides, algorithms, limits, commands, keys and mouse."
    );
}
