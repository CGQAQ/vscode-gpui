//! The Accessible Diff Viewer in a comparison, in a list of files and in a
//! comparison of Git: its groups, keys and buttons, where it leads back to,
//! and what a screen reader hears.
use super::*;
use crate::workbench::diff::{
    commands as ids,
    many::{Entry, Opening, Page, probe::Spot},
    viewer::{self, probe::Shown},
};
use gpui::AsyncApp;
use source_control::git_fixture::run as git;

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("diff-viewer")
}

fn numbered(count: usize) -> Vec<String> {
    (1..=count).map(|line| format!("line {line}\n")).collect()
}

/// Lines 2, 20 and 70 change.
fn texts() -> [String; 2] {
    let old = numbered(80);
    let mut new = old.clone();
    new[69] = String::new();
    new[19] = "line twenty\n\n".into();
    new[1] = format!("line two {}\n", "and more words ".repeat(20));
    [old.concat(), new.concat()]
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir(&base).unwrap();
    let [left, right] = texts();
    let write = |name: &str, text: &str| fs::write(base.join(name), text).unwrap();
    write("left.txt", &left);
    write("right.txt", &right);
    write("kept.txt", "one\ntwo\nthree\n");
    git(&base, &["init", "--template=", "-b", "main"]);
    git(&base, &["add", "kept.txt"]);
    git(&base, &["commit", "-m", "base"]);
    write("kept.txt", "one\n2\nthree\nfour\n");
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
    let base = workspace::canonicalize(folder(root)).unwrap();
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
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
    let compare = |cx: &mut AsyncApp, old: &str, new: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.compare_files(base.join(old), base.join(new), w, cx)
            })
            .unwrap();
    };
    let shown =
        |cx: &mut AsyncApp| -> Option<Shown> { view.read_with(cx, |app, _| app.viewer_shown()) };
    let header = |cx: &mut AsyncApp| shown(cx).expect("an open viewer").header;
    let words = |cx: &mut AsyncApp| shown(cx).expect("an open viewer").words;
    let said = |cx: &mut AsyncApp| view.update(cx, |app, _| app.signals.said());
    let heard = |cx: &mut AsyncApp| view.update(cx, |app, _| app.signals.heard());
    fn diff(app: &Workbench) -> Option<&diff::DiffEditor> {
        match app.front_tab() {
            Some(Tab::Diff(editor, _)) => Some(editor),
            _ => None,
        }
    }
    // Whether the cursor is on the original side, and its line.
    let cursor = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let (old, at) = diff(app).unwrap().cursor(cx);
            (old, at.line + 1)
        })
    };
    let current =
        |cx: &mut AsyncApp| view.read_with(cx, |app, _| diff(app).unwrap().shown().current);
    let titles = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let titles = COMMANDS.iter().filter(|command| viewer::handles(command.0));
            let titles = titles.filter_map(|(id, title, _)| app.palette_title(id, title, cx));
            titles.collect::<Vec<_>>()
        })
    };

    // A command for comparisons, with keys that belong to others in a text.
    assert_eq!(titles(cx), [""; 0]);
    compare(cx, "left.txt", "right.txt");
    wait_until!(view, cx, |app: &Workbench, _: &App| diff(app).is_some());
    draw(cx, "");
    run(cx, "sidebar");
    assert_eq!(
        titles(cx),
        [
            "Accessible Diff Viewer: Go to Next Difference",
            "Accessible Diff Viewer: Go to Previous Difference"
        ]
    );
    view.update(cx, |app, cx| {
        let on = json!("on");
        (app.write_preference(false, "editor.accessibilitySupport", on, cx)).unwrap();
        app.apply_settings(cx);
    });
    press(cx, &["f7"]);
    let first = shown(cx).unwrap();
    assert_eq!(first.header, "1/3: @@ -2,1 +2,1 @@");
    assert_eq!((first.line, first.count), (0, 7));
    assert_eq!(
        first.words,
        "Difference 1 of 3: original line 2, 1 line changed, modified line 2, 1 line changed"
    );
    draw(cx, "diff-viewer");

    // Line by line, with the numbers of both sides and a sound for each
    // changed line. The cursor of the comparison goes along.
    heard(cx);
    press(cx, &["down"]);
    assert_eq!(words(cx), "line 1 unchanged line 1");
    assert_eq!(heard(cx), [""; 0]);
    press(cx, &["down"]);
    assert_eq!(words(cx), "- line 2 original line 2");
    press(cx, &["ctrl-down"]);
    assert!(words(cx).starts_with("+ line two and more words"));
    assert!(words(cx).ends_with(" modified line 2"));
    assert_eq!(heard(cx), ["diffLineDeleted", "diffLineInserted"]);
    assert_eq!(cursor(cx), (false, 2));
    draw(cx, "diff-viewer-line");
    press(cx, &["down", "down", "down", "down", "alt-down"]);
    assert_eq!(shown(cx).unwrap().line, 6);
    press(cx, &["up", "alt-up"]);
    assert_eq!(shown(cx).unwrap().line, 4);

    // The keys go from one group to the next and begin again.
    press(cx, &["f7"]);
    assert_eq!(header(cx), "2/3: @@ -20,1 +20,2 @@");
    assert_eq!(shown(cx).unwrap().line, 0);
    press(cx, &["f7"]);
    assert_eq!(header(cx), "3/3: @@ -70,1 +71,0 @@");
    press(cx, &["f7"]);
    assert_eq!(header(cx), "1/3: @@ -2,1 +2,1 @@");
    press(cx, &["shift-f7"]);
    assert_eq!(header(cx), "3/3: @@ -70,1 +71,0 @@");
    // So do those for the next change.
    press(cx, &["alt-f5"]);
    assert_eq!(header(cx), "1/3: @@ -2,1 +2,1 @@");
    press(cx, &["alt-shift-f5"]);
    assert_eq!(header(cx), "3/3: @@ -70,1 +71,0 @@");

    // Escape leads to the change, and the viewer begins there again.
    press(cx, &["down", "escape"]);
    assert!(shown(cx).is_none());
    assert_eq!((cursor(cx), current(cx)), ((false, 68), 2));
    // The modified side is an editor. Its keys come back now.
    let text = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            assert!(diff(app).unwrap().is_live() && app.groups.is_inner(app.active));
            app.tabs[app.active].doc().unwrap().text.clone()
        })
    };
    let before = text(cx);
    press(cx, &["x"]);
    assert_eq!(text(cx).len(), before.len() + 1);
    run(cx, "undo");
    assert_eq!(text(cx), before);
    draw(cx, "diff-viewer-closed");
    press(cx, &["f7"]);
    assert_eq!(header(cx), "3/3: @@ -70,1 +71,0 @@");
    press(cx, &["x"]);
    assert_eq!(text(cx), before);
    // Enter takes the side of a removed line.
    press(cx, &["down", "down", "down", "down"]);
    assert_eq!(words(cx), "- line 70 original line 70");
    press(cx, &["enter"]);
    assert!(shown(cx).is_none());
    assert_eq!(cursor(cx), (true, 70));
    // From here the key for the previous one opens the viewer, too.
    press(cx, &["shift-f7"]);
    assert_eq!(header(cx), "2/3: @@ -20,1 +20,2 @@");

    // The mouse chooses a line, and there is a button to close it.
    let place =
        |cx: &mut AsyncApp, line: Option<usize>| view.read_with(cx, |app, _| app.viewer_spot(line));
    let (x, y) = place(cx, Some(6));
    click(cx, x, y, 1);
    draw(cx, "");
    assert_eq!(words(cx), "+ blank modified line 21");
    press(cx, &["down"]);
    assert_eq!(words(cx), "line 21 original line 21 modified line 22");

    // Another tab and back: the viewer still has the keyboard.
    let tab = view.read_with(cx, |app, _| app.active);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&base.join("kept.txt"), None, w, cx));
        })
        .unwrap();
    draw(cx, "");
    assert_eq!(titles(cx), [""; 0]);
    press(cx, &["f7"]);
    assert!(shown(cx).is_none(), "F7 belongs to the text here");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.activate(tab, w, cx))
        .unwrap();
    draw(cx, "");
    press(cx, &["up"]);
    assert_eq!(words(cx), "+ blank modified line 21");

    #[cfg(windows)]
    {
        // A screen reader follows the chosen line.
        view.downgrade()
            .update_in(cx, |_, w, _| signals_probe::ask_for_tree(w))
            .unwrap();
        let mut heard = Value::Null;
        for _ in 0..100 {
            let timer = cx.background_executor().timer(Duration::from_millis(40));
            timer.await;
            draw(cx, "");
            let tree = view.downgrade().update_in(cx, |_, w, _| {
                w.is_a11y_active()
                    .then(|| w.debug_a11y_tree_json().unwrap())
            });
            let Some(tree) = tree.unwrap() else { continue };
            let tree: Value = serde_json::from_str(&tree).unwrap();
            let name = |key: &str| {
                let id = tree[key].as_str().unwrap_or_default();
                tree["nodes"][id]["aria"]["label"].clone()
            };
            heard = json!([name("gpui_focus"), name("active_descendant_focus")]);
            break;
        }
        assert_eq!(
            heard,
            json!([
                "Accessible Diff Viewer. Use arrow up and down to navigate.",
                "+ blank modified line 21"
            ])
        );
    }

    // Commands work with the change of the line, and the viewer stays.
    run(cx, ids::REVERT);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        diff(app).is_some_and(|diff| diff.shown().changes == 2)
    });
    draw(cx, "");
    draw(cx, "");
    let after = shown(cx).unwrap();
    assert_eq!(after.header, "2/2: @@ -70,1 +70,0 @@");
    press(cx, &["down"]);
    assert!(words(cx).contains("line"), "the keyboard is still here");
    let (x, y) = place(cx, None);
    click(cx, x, y, 1);
    draw(cx, "");
    draw(cx, "");
    assert!(shown(cx).is_none());

    // A text that can only be read has the viewer, too.
    let only_read = |cx: &mut AsyncApp, on: bool| {
        view.update(cx, |app, cx| {
            app.read_comparisons_only(on);
            cx.notify();
        });
        draw(cx, "");
        draw(cx, "");
    };
    only_read(cx, true);
    view.read_with(cx, |app, _| assert!(!diff(app).unwrap().is_live()));
    press(cx, &["f7", "down", "down"]);
    assert_eq!(shown(cx).unwrap().line, 2);
    press(cx, &["shift-f7", "escape"]);
    assert!(shown(cx).is_none());
    assert!(!cursor(cx).0);
    only_read(cx, false);
    view.read_with(cx, |app, _| assert!(diff(app).unwrap().is_live()));

    // Without changes there is nothing to open.
    said(cx);
    compare(cx, "left.txt", "left.txt");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        diff(app).is_some_and(|diff| diff.shown().changes == 0)
    });
    draw(cx, "");
    said(cx);
    press(cx, &["f7"]);
    assert!(shown(cx).is_none());
    assert!(said(cx).contains(&"There are no changes.".to_owned()));

    // In a list of files it covers the lines of one file.
    let uri = |name: &str| String::from(url::Url::from_file_path(base.join(name)).unwrap());
    let entry = |old: &str, new: &str| Entry {
        original: Some(uri(old)),
        modified: Some(uri(new)),
        open: None,
    };
    let files = vec![entry("kept.txt", "left.txt"), entry("left.txt", "kept.txt")];
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let opening = Opening {
                label: "Review".into(),
                address: Some("test:viewer".into()),
                files,
                reveal: Some((0, None)),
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
    press(cx, &["f7"]);
    let list = shown(cx).unwrap();
    assert_eq!(list.header, "1/1: @@ -1,4 +1,80 @@");
    assert_eq!(list.count, 1 + 4 + 80);
    draw(cx, "diff-viewer-list");
    // The list scrolls with the chosen line.
    for _ in 0..60 {
        key(cx, "down");
    }
    draw(cx, "");
    draw(cx, "");
    assert_eq!(words(cx), "+ line 56 modified line 56");
    let spot = view.read_with(cx, |app, _| {
        let page = app.active_multi_diff().unwrap();
        page.spot("left.txt", Spot::Viewer(60), app.multi_diff_look())
    });
    assert!(spot.is_some(), "in sight");
    draw(cx, "diff-viewer-list-line");
    press(cx, &["escape"]);
    assert!(shown(cx).is_none());
    let place = |app: &Workbench| app.active_multi_diff().and_then(Page::cursor);
    assert_eq!(
        view.read_with(cx, |app, _| place(app)),
        Some(("left.txt".to_owned(), 0))
    );
    draw(cx, "diff-viewer-list-closed");
    press(cx, &["alt-f5"]);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.active_multi_diff().is_some_and(|page| !page.busy())
    });
    press(cx, &["f7"]);
    assert_eq!(header(cx), "1/1: @@ -1,80 +1,4 @@");
    press(cx, &["enter"]);
    assert!(shown(cx).is_none());

    // Git stages the line at the cursor of the viewer.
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
        diff(app).is_some_and(|diff| diff.partial.is_some())
    });
    draw(cx, "");
    let version = |app: &Workbench| diff(app).map_or(0, |diff| diff.version);
    let before = view.read_with(cx, |app, _| version(app));
    press(cx, &["f7", "down", "down", "down", "down", "down"]);
    assert_eq!(words(cx), "+ four modified line 4");
    draw(cx, "diff-viewer-git");
    run(cx, "git.stageSelectedRanges");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.git_update.is_none() && version(app) > before
    });
    draw(cx, "");
    assert_eq!(git(&base, &["show", ":kept.txt"]), "one\ntwo\nthree\nfour");
    assert_eq!(header(cx), "1/1: @@ -2,1 +2,1 @@");
    press(cx, &["down", "escape"]);
    assert!(shown(cx).is_none());
    // In one column a removed line is one of its own, whatever line the cursor
    // of the editor is in.
    run(cx, ids::INLINE);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        diff(app).is_some_and(|diff| diff.partial.is_some())
    });
    let before = view.read_with(cx, |app, _| version(app));
    press(cx, &["f7", "down", "down"]);
    assert_eq!(words(cx), "- two original line 2");
    run(cx, "git.stageSelectedRanges");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.git_update.is_none() && version(app) > before
    });
    assert_eq!(git(&base, &["show", ":kept.txt"]), "one\nthree\nfour");
    println!(
        "Verified the Accessible Diff Viewer: its groups, lines, keys and buttons, signals and names for a screen reader, the way back to both sides, and lists of files and changes of Git."
    );
}
