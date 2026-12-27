//! Code lenses in comparisons, and one column that shows changed words in the
//! line that they are in.
use super::*;
use crate::workbench::diff::probe::Spot;
use gpui::AsyncApp;

const BEFORE: &str = "let one\nuse one\nsame\nlet old\nsame too\n\tsee one and two\nend\n";
const AFTER: &str =
    "let one\nuse one\nuse one\nsame\nlet new\nsame too\n\tsee one or two\nend\nlet more\n";

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("diff-words")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("before.notes"), BEFORE).unwrap();
    fs::write(base.join("after.notes"), AFTER).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("host/test/texts-fixture")],
    }
}

fn diff(app: &Workbench) -> &diff::DiffEditor {
    match app.front_tab() {
        Some(Tab::Diff(editor, _)) => editor,
        _ => panic!("no comparison"),
    }
}

/// The lines of both sides below a row with code lenses.
fn lenses(app: &Workbench) -> Vec<[Option<usize>; 2]> {
    diff(app).lens_lines()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize),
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
    let base = folder(root);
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
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    // New settings make the host ask for all code lenses again, so one of them
    // can be gone for a moment.
    let press = async |cx: &mut AsyncApp, line: usize, old: bool| {
        view.update(cx, |app, _| app.toast = None);
        for _ in 0..40 {
            let at = view.read_with(cx, |app, _| diff(app).spot(Spot::Lens(line, old)));
            if let Some((x, y)) = at {
                click(cx, x, y, 1);
            }
            let pause = Duration::from_millis(100);
            cx.background_executor().timer(pause).await;
            draw(cx, "");
            let toast = view.update(cx, |app, _| app.toast.take());
            if let Some((_, text)) = toast {
                assert!(text.contains("before.notes"), "{text}");
                return;
            }
        }
        panic!("no answer to a click above line {line}");
    };
    let rows = |cx: &mut AsyncApp| view.read_with(cx, |app, _| diff(app).shown().rows);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.texts"));
    run(cx, "sidebar");
    // First the texts are only to be read.
    view.update(cx, |app, _| app.read_comparisons_only(true));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let files = ["before.notes", "after.notes"].map(|name| base.join(name));
            let [old, new] = files;
            app.compare_files(old, new, w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        let is_diff = matches!(app.front_tab(), Some(Tab::Diff(..)));
        is_diff && diff(app).known() == [true, true]
    });

    // Only the setting of comparisons counts here.
    view.read_with(cx, |app, _| assert!(lenses(app).is_empty()));
    assert_eq!(rows(cx), 9);
    set(cx, "editor.codeLens", json!(false));
    set(cx, "diffEditor.codeLens", json!(true));
    let both = [
        [Some(0), Some(0)],
        [Some(3), Some(4)],
        // Nothing is on the other side.
        [None, Some(8)],
    ];
    wait_for!(|app: &Workbench, _: &App| lenses(app) == both);
    assert_eq!(rows(cx), 12);
    draw(cx, "diff-lenses");
    press(cx, 0, true).await;
    press(cx, 4, false).await;

    // One column has those of the modified text.
    run(cx, diff::commands::INLINE);
    let one = [0, 4, 8].map(|line| [None, Some(line)]);
    wait_for!(|app: &Workbench, _: &App| lenses(app) == one);
    // Two lines have their old text in a row above.
    assert_eq!(rows(cx), 11 + 3);
    draw(cx, "diff-lenses-inline");
    press(cx, 8, false).await;
    set(cx, "diffEditor.codeLens", json!(false));
    wait_for!(|app: &Workbench, _: &App| lenses(app).is_empty());
    assert_eq!(rows(cx), 11);

    // Changed words are in one line, with the old ones struck through.
    set(cx, "diffEditor.experimental.useTrueInlineView", json!(true));
    wait_for!(|app: &Workbench, _: &App| !diff(app).shown().busy && diff(app).shown().rows == 9);
    draw(cx, "diff-words");
    let struck = |cx: &mut AsyncApp, line| view.read_with(cx, |app, _| diff(app).struck(line));
    assert_eq!(struck(cx, 0), [""; 0]);
    assert_eq!(struck(cx, 4), ["old"]);
    assert_eq!(struck(cx, 6), ["and"]);
    // The mouse finds the letters behind these words, and the cursor its place.
    let letter = |cx: &mut AsyncApp, line, byte| {
        let place = view.read_with(cx, |app, _| diff(app).letter(false, line, byte));
        place.expect("in view")
    };
    let at = letter(cx, 6, 12);
    let before = letter(cx, 6, 6);
    // Six letters are between the two, and "and".
    assert!((at.x - before.x) > gpui::px(6.5 * 9.));
    click(cx, at.x.into(), at.y.into(), 1);
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        let (old, at) = diff(app).cursor(cx);
        assert_eq!((old, at.line), (false, 6));
        assert!((12..=13).contains(&at.character), "{at:?}");
    });
    // Wrapped lines, changes and two columns are as before.
    run(cx, "wrap");
    draw(cx, "diff-words-wrapped");
    assert_eq!(rows(cx), 9);
    run(cx, "wrap");
    let changes = view.read_with(cx, |app, _| diff(app).shown().changes);
    assert_eq!(changes, 4);
    key(cx, "alt-f5");
    draw(cx, "");
    set(cx, "diffEditor.renderSideBySide", json!(true));
    assert_eq!(rows(cx), 9);
    assert_eq!(struck(cx, 4), [""; 0]);

    // An editor on the right has room above its lines for code lenses, and
    // both texts in lines of their own.
    view.update(cx, |app, _| app.read_comparisons_only(false));
    wait_for!(|app: &Workbench, _: &App| diff(app).is_live());
    set(cx, "diffEditor.codeLens", json!(true));
    // The empty line at the end is a row, too.
    wait_for!(|app: &Workbench, _: &App| lenses(app) == both && diff(app).shown().rows == 13);
    draw(cx, "diff-lenses-editor");
    let beside = |cx: &mut AsyncApp, pairs: &[(usize, usize)]| {
        view.read_with(cx, |app, cx| {
            let editor = diff(app).right_editor().unwrap().read(cx);
            for &(old, new) in pairs {
                let own = editor.row_bounds(new).unwrap().center().y;
                let other = diff(app).letter(true, old, 0).unwrap().y;
                assert!((own - other).abs() < gpui::px(1.), "{old} and {new}");
            }
        });
    };
    beside(cx, &[(0, 0), (1, 2), (3, 4), (5, 6), (6, 7)]);
    press(cx, 0, true).await;
    press(cx, 4, false).await;
    // The rows stay while the editor goes to the other side and back.
    let on_left = |app: &Workbench, _: &App| diff(app).letter(true, 0, 0).is_none();
    let mut is_left = view.read_with(cx, on_left);
    for _ in 0..2 {
        run(cx, "diffEditor.switchSide");
        is_left = !is_left;
        for _ in 0..100 {
            view.read_with(cx, |app, _| assert_eq!(lenses(app), both));
            if view.read_with(cx, on_left) == is_left {
                break;
            }
            draw(cx, "");
            let pause = Duration::from_millis(20);
            cx.background_executor().timer(pause).await;
        }
        assert_eq!(view.read_with(cx, on_left), is_left);
        view.read_with(cx, |app, _| assert_eq!(lenses(app), both));
    }
    // A click on the text brings the editor there, too, if the code lenses
    // had no commands just then.
    if is_left {
        run(cx, "diffEditor.switchSide");
    }
    wait_for!(|app: &Workbench, cx: &App| !on_left(app, cx));
    // The rows stay while someone types, until there are other lenses.
    let typed = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = diff(app).right_editor().unwrap().clone();
                editor.update(cx, |state, cx| {
                    let end = state.text().len();
                    state.set_selected_range_with_direction(end..end, false, cx);
                    state.insert(text, w, cx);
                });
            })
            .unwrap();
        for _ in 0..3 {
            draw(cx, "");
        }
    };
    typed(cx, "e");
    view.read_with(cx, |app, _| assert_eq!(lenses(app), both));
    beside(cx, &[(0, 0), (6, 7)]);
    typed(cx, "\nlet last");
    wait_for!(|app: &Workbench, _: &App| lenses(app).last() == Some(&[None, Some(10)]));
    run(cx, diff::commands::INLINE);
    let one = [0, 4, 8, 10].map(|line| [None, Some(line)]);
    wait_for!(|app: &Workbench, _: &App| lenses(app) == one && !diff(app).shown().busy);
    assert_eq!(struck(cx, 4), [""; 0]);
    draw(cx, "diff-lenses-editor-inline");
    press(cx, 4, false).await;
    // Without its setting the comparison has none, whatever others have.
    set(cx, "diffEditor.codeLens", json!(false));
    set(cx, "editor.codeLens", json!(true));
    wait_for!(|app: &Workbench, _: &App| lenses(app).is_empty());
    view.read_with(cx, |app, cx| {
        let editor = diff(app).right_editor().unwrap().read(cx);
        assert!(!editor.display_map().is_spacer_row(0));
    });
    println!(
        "Verified code lenses on both sides of a comparison and in one column, their setting, clicks on them, and changed words in the line that they are in."
    );
}
