//! Parts that someone chose to fold: they follow the text, win over those of
//! the language or of an extension, and come back with the file. Also the way
//! from one fold to another.
use super::*;
use gpui::AsyncApp;

const RUST: &str = "fn one() {\n    a();\n    b();\n    c();\n}\n\nfn two() {\n    if c() {\n        d();\n    }\n}\n\nfn three() {\n    e();\n}\n";

pub(super) fn launch(root: &Path) -> Launch {
    fs::write(root.join("parts.rs"), RUST).unwrap();
    fs::write(
        root.join("notes.txt"),
        "one\ntwo\nthree\nfour\nfive\nsix\nseven\n",
    )
    .unwrap();
    let extension = root.with_file_name("own-folds-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"folds","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { languages, FoldingRange } = require('vscode');
exports.activate = context => context.subscriptions.push(
  languages.registerFoldingRangeProvider('plaintext', {
    provideFoldingRanges: () => [new FoldingRange(0, 2), new FoldingRange(3, 5)],
  }));
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![root.to_owned()]).unwrap(),
        disable_extensions: false,
        files: vec![root.join("parts.rs").into()],
        extensions: vec![extension],
    }
}

/// The line and the character where a selection starts and ends.
type Part = ((usize, usize), (usize, usize));

/// The parts that can be folded, without those that are folded, and these.
fn folds(app: &Workbench, cx: &App) -> (Vec<(usize, usize)>, Vec<usize>) {
    let state = app.tabs[app.active].editor().unwrap().read(cx);
    let all = state.fold_candidates().iter();
    let folded = state.display_map().folded_ranges().iter();
    (
        all.map(|fold| (fold.start_line, fold.end_line)).collect(),
        folded.map(|fold| fold.start_line).collect(),
    )
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    // Draws until it is true, as only that keeps the parts in place.
    macro_rules! wait_for {
        ($condition:expr) => {{
            let mut done = false;
            for _ in 0..150 {
                draw(cx, "");
                done = view.read_with(cx, $condition);
                if done {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(80))
                    .await;
            }
            if !done {
                draw(cx, "own-folds-failed");
                view.read_with(cx, |app, cx| eprintln!("{:?}", folds(app, cx)));
            }
            assert!(done, "waited for {}", stringify!($condition));
        }};
    }
    let open = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&root.join(name), None, w, cx)
            })
            .unwrap();
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let select = |cx: &mut AsyncApp, parts: &[Part]| {
        view.update(cx, |app, cx| {
            let editor = app.tabs[app.active].editor().unwrap().clone();
            editor.update(cx, |state, cx| {
                let at = |(line, character)| Pos { line, character }.byte(state.text());
                let ranges = parts.iter().map(|&(a, b)| (at(a)..at(b), false));
                state.set_selections(ranges.collect(), cx);
            });
        });
        draw(cx, "");
    };
    let caret = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = app.tabs[app.active].editor().unwrap().read(cx);
            let at = Pos::at(state.text(), state.cursor());
            (at.line, at.character)
        })
    };
    let go = |cx: &mut AsyncApp, id: &'static str, line: usize| {
        run(cx, id);
        assert_eq!(caret(cx), (line, 0), "{id}");
    };
    let syntax = [(0, 4), (6, 10), (7, 9), (12, 14)];

    wait_for!(|app: &Workbench, cx: &App| folds(app, cx) == (syntax.to_vec(), vec![]));

    // Lines two to four, as the selection ends at the start of the next one.
    select(cx, &[((1, 2), (4, 0))]);
    key(cx, "cmd-k");
    key(cx, "cmd-,");
    let mine = [(0, 4), (1, 4), (6, 10), (7, 9), (12, 14)];
    wait_for!(|app: &Workbench, cx: &App| folds(app, cx) == (mine.to_vec(), vec![1]));
    assert_eq!(caret(cx), (1, 0));
    draw(cx, "own-folds-created");

    // It is still there when it is open, and new lines move it.
    run(cx, "editor.unfold");
    wait_for!(|app: &Workbench, cx: &App| folds(app, cx) == (mine.to_vec(), vec![]));
    select(cx, &[((0, 0), (0, 0))]);
    key(cx, "enter");
    let moved = [(1, 5), (2, 5), (7, 11), (8, 10), (13, 15)];
    wait_for!(|app: &Workbench, cx: &App| folds(app, cx) == (moved.to_vec(), vec![]));
    // A line more in the part makes it longer.
    select(cx, &[((3, 8), (3, 8))]);
    key(cx, "enter");
    let longer = [(1, 6), (2, 6), (8, 12), (9, 11), (14, 16)];
    wait_for!(|app: &Workbench, cx: &App| folds(app, cx) == (longer.to_vec(), vec![]));
    go(cx, "editor.gotoParentFold", 2);
    go(cx, "editor.gotoParentFold", 1);
    go(cx, "editor.gotoNextFold", 8);
    select(cx, &[((3, 8), (3, 8))]);
    run(cx, "editor.fold");
    wait_for!(|app: &Workbench, cx: &App| folds(app, cx).1 == [2]);

    // One that crosses others takes their place.
    select(cx, &[((9, 0), (12, 1))]);
    run(cx, "editor.createFoldingRangeFromSelection");
    let crossed = [(1, 6), (2, 6), (9, 13), (14, 16)];
    wait_for!(|app: &Workbench, cx: &App| folds(app, cx) == (crossed.to_vec(), vec![2, 9]));
    draw(cx, "own-folds-crossed");

    // From fold to fold.
    go(cx, "editor.gotoNextFold", 14);
    go(cx, "editor.gotoPreviousFold", 9);
    go(cx, "editor.gotoPreviousFold", 1);
    go(cx, "editor.gotoParentFold", 1);
    go(cx, "editor.gotoNextFold", 9);

    // The file comes back with them.
    key(cx, "cmd-s");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    key(cx, "cmd-w");
    wait_for!(|app: &Workbench, _: &App| app.tabs.is_empty());
    open(cx, "parts.rs");
    wait_for!(|app: &Workbench, cx: &App| folds(app, cx) == (crossed.to_vec(), vec![2, 9]));

    // A cursor in one of them takes this one back, and one outside all.
    select(cx, &[((9, 0), (9, 0))]);
    key(cx, "cmd-k");
    key(cx, "cmd-.");
    wait_for!(|app: &Workbench, cx: &App| folds(app, cx) == (longer.to_vec(), vec![2]));
    select(cx, &[((14, 0), (14, 0))]);
    run(cx, "editor.removeManualFoldingRanges");
    let syntax = [(1, 6), (8, 12), (9, 11), (14, 16)];
    wait_for!(|app: &Workbench, cx: &App| folds(app, cx) == (syntax.to_vec(), vec![]));

    // The same with the parts of an extension.
    open(cx, "notes.txt");
    wait_for!(|app: &Workbench, cx: &App| folds(app, cx).0 == [(0, 3), (3, 6)]);
    select(cx, &[((1, 0), (3, 2)), ((5, 0), (6, 1))]);
    run(cx, "editor.createFoldingRangeFromSelection");
    wait_for!(|app: &Workbench, cx: &App| { folds(app, cx) == (vec![(1, 4), (5, 7)], vec![1, 5]) });
    run(cx, "editor.unfoldAll");
    select(cx, &[((0, 0), (6, 1))]);
    run(cx, "editor.removeManualFoldingRanges");
    wait_for!(|app: &Workbench, cx: &App| { folds(app, cx) == (vec![(0, 3), (3, 6)], vec![]) });
    println!(
        "Verified parts that someone chose to fold: creating, following the text, winning over others, coming back with the file, removing, and going from fold to fold."
    );
}
