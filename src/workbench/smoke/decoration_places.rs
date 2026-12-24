//! Decorations of extensions in cells of notebooks and in comparisons, and
//! how fast one can type in a file with thousands of them.
use super::*;
use gpui::AsyncApp;
use std::time::Instant;

const TEXT: &str =
    "letters struck\nbox and frame\nwhole\nthe last note\npill picture\ngutter\nthemed\n";
const CELLS: [&str; 2] = ["letters box\nthe note", "gutter\npill picture"];
const SOME: &str = "some words of a file that has many ranges\n";
/// How often this stands in a file with many lines, and in one long line. Each
/// has a word with a decoration and a text at its end.
const LINES: usize = 6_000;
const WORDS: usize = 500;
/// How many keys are pressed to measure one.
const KEYS: usize = 30;

fn base(root: &Path) -> PathBuf {
    root.with_file_name("decoration-places")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = base(root);
    fs::create_dir(&base).unwrap();
    fs::write(base.join("before.txt"), "letters\nbox and frame\n").unwrap();
    fs::write(base.join("after.txt"), TEXT).unwrap();
    fs::write(base.join("long.txt"), SOME.repeat(LINES)).unwrap();
    let wide = SOME.replace('\n', " ").repeat(WORDS);
    fs::write(base.join("wide.txt"), wide).unwrap();
    let cells = CELLS.map(|text| json!({"language": "plaintext", "text": text}));
    let book = json!({"cells": cells.as_slice()});
    fs::write(base.join("plan.gpnb"), book.to_string()).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            here.join("examples/notebook-extension"),
            here.join("host/test/decoration-looks-fixture"),
        ],
    }
}

fn diff(app: &Workbench) -> Option<&diff::DiffEditor> {
    match app.tabs.get(app.active) {
        Some(Tab::Diff(editor, _)) => Some(editor),
        _ => None,
    }
}

/// The texts beside the ranges of an editor, in its order.
fn notes(app: &Workbench, editor: &Entity<EditorState>, cx: &App) -> Vec<String> {
    let mut notes = app.decorations.notes(editor, cx);
    notes.sort();
    notes
        .into_iter()
        .map(|(_, text)| text.trim().to_owned())
        .collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..200 {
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
    let base = base(root);
    let send = |cx: &mut AsyncApp, id: &str, args: Value| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":id,"args":args}));
        });
    };
    let compare = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.compare_files(base.join("before.txt"), base.join("after.txt"), w, cx);
            })
            .unwrap();
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.decoration-looks-test"));

    // The modified side of a comparison is an editor of extensions, also where
    // nobody can type.
    view.update(cx, |app, _| app.read_comparisons_only(true));
    compare(cx);
    wait_for!(|app: &Workbench, _: &App| {
        diff(app).is_some_and(|diff| diff.known() == [true, true])
    });
    let said = |app: &Workbench, cx: &App| {
        let doc = diff(app).and_then(diff::DiffEditor::modified_text);
        doc.map_or_else(Vec::new, |doc| notes(app, &doc.editor, cx))
    };
    let place = |cx: &mut AsyncApp, line: usize, byte: usize| {
        view.read_with(cx, |app, _| {
            let place = diff(app).unwrap().letter(false, line, byte);
            f32::from(place.expect("in view").x)
        })
    };
    let (first, picture) = (place(cx, 0, 0), place(cx, 4, 5));
    send(cx, "looks.everywhere", json!([]));
    let wanted = ["who changed it", "NEW", "dark"];
    wait_for!(|app: &Workbench, cx: &App| said(app, cx) == wanted);
    // The pictures have to be loaded, and the numbers make room for one.
    wait_for!(|app: &Workbench, _: &App| {
        let at = |line, byte| f32::from(diff(app).unwrap().letter(false, line, byte).unwrap().x);
        at(0, 0) > first + 10. && at(4, 5) > picture + 40.
    });
    let loaded = Duration::from_millis(400);
    cx.background_executor().timer(loaded).await;
    draw(cx, "decoration-places-comparison");
    // With both texts side by side, the numbers have a picture, too.
    let toggle = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("sidebar"), w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    toggle(cx);
    draw(cx, "decoration-places-columns");
    toggle(cx);

    // They stay when the files are read again.
    let changed = TEXT.replace(" and ", " with\na big ");
    fs::write(base.join("after.txt"), changed).unwrap();
    let version = view.read_with(cx, |app, _| diff(app).unwrap().version);
    compare(cx);
    wait_for!(|app: &Workbench, _: &App| diff(app).is_some_and(|diff| diff.version > version));
    wait_for!(|app: &Workbench, cx: &App| said(app, cx) == wanted);
    view.read_with(cx, |app, cx| {
        let editor = &diff(app).unwrap().modified_text().unwrap().editor;
        let text = editor.read(cx).text();
        let ranges = app.decorations.all_ranges(editor).into_iter();
        let mut words: Vec<_> = ranges.map(|range| text.slice(range).to_string()).collect();
        words.sort();
        let mut wanted = [
            "letters", "struck", "box", "frame", "whole", "note", "pill", "picture", "gutter",
            "themed",
        ];
        wanted.sort_unstable();
        assert_eq!(words, wanted);
    });
    draw(cx, "decoration-places-again");

    // Every cell on the page is one, too.
    let path = base.join("plan.gpnb");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
    draw(cx, "");
    let cells = |app: &Workbench, cx: &App| {
        let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
            return vec![];
        };
        { book.texts() }
            .map(|doc| notes(app, &doc.editor, cx))
            .collect::<Vec<_>>()
    };
    let wanted = [vec!["who changed it"], vec!["NEW"]];
    for _ in 0..100 {
        // The extension host learns about the cells on the page a bit later.
        send(cx, "looks.everywhere", json!([]));
        draw(cx, "");
        let pause = Duration::from_millis(100);
        cx.background_executor().timer(pause).await;
        if view.read_with(cx, |app, cx| cells(app, cx) == wanted) {
            break;
        }
    }
    wait_for!(|app: &Workbench, cx: &App| cells(app, cx) == wanted);
    for _ in 0..5 {
        let pause = Duration::from_millis(100);
        cx.background_executor().timer(pause).await;
        draw(cx, "");
    }
    draw(cx, "decoration-places-cells");

    // Typing in a file with many lines and in one with a long line, without
    // and with ranges.
    let mut pace = vec![];
    for (name, count) in [("wide.txt", WORDS), ("long.txt", LINES)] {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(&*path));
        let editor = view.read_with(cx, |app, _| app.tabs[app.active].editor().unwrap().clone());
        let at = count / 2 * SOME.len() + 4;
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                editor.update(cx, |state, cx| {
                    state.set_selections(vec![(at..at, false)], cx);
                });
            })
            .unwrap();
        for ranges in [0, 2 * count] {
            if ranges > 0 {
                send(cx, "looks.many", json!([]));
                wait_for!(|app: &Workbench, _: &App| {
                    app.decorations.all_ranges(&editor).len() == ranges
                });
            }
            let pause = Duration::from_millis(600);
            cx.background_executor().timer(pause).await;
            draw(cx, "");
            let start = Instant::now();
            for _ in 0..KEYS {
                key(cx, "x");
                draw(cx, "");
            }
            let each = start.elapsed().as_secs_f64() * 1000. / KEYS as f64;
            // What takes room between the letters is measured a moment later.
            let mut worst = Duration::ZERO;
            for _ in 0..KEYS {
                let start = Instant::now();
                let pause = Duration::from_millis(10);
                cx.background_executor().timer(pause).await;
                draw(cx, "");
                worst = worst.max(start.elapsed());
            }
            let rest = worst.as_millis();
            pace.push(format!(
                "{name} with {ranges} ranges: {each:.1} ms a key, {rest} ms afterwards"
            ));
        }
        draw(cx, &format!("decoration-places-{}", &name[..4]));
    }
    println!("{}.", pace.join("; "));
    println!(
        "Verified decorations of extensions in comparisons, also after they have changed, in all cells of a page, and with thousands of ranges."
    );
}
