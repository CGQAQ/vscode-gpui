//! Long lines that go on in the next row: the setting, a choice for one
//! file, the places and marks of these rows, and colors in plain text.
use super::*;
use gpui::AsyncApp;
use gpui_kit::component::input::RopeExt;

const WORDS: &str = "seven small words that fill a line ";
const COLORS: &str = "plain #ff6633 text\nand rgb(0, 128, 0) too\n";

fn long() -> String {
    let words = WORDS.repeat(12);
    format!(
        "fn main() {{\n    // {words}\n\tlet a = 1; // {words}\n}}\n{}\n",
        "x".repeat(400)
    )
}

pub(super) fn launch(root: &Path) -> Launch {
    let launch = pairs_probe::launch(root);
    let base = root.with_file_name("pairs");
    fs::write(base.join("long.rs"), long()).unwrap();
    fs::write(base.join("long.txt"), long()).unwrap();
    fs::write(base.join("colors.txt"), COLORS).unwrap();
    launch
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let base = root.with_file_name("pairs");
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let settle = |cx: &mut AsyncApp| (0..3).for_each(|_| draw(cx, ""));
    let set = |cx: &mut AsyncApp, key: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, key, value, cx).unwrap();
            app.apply_settings(cx);
        });
        settle(cx);
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        settle(cx);
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
    };
    let shown = |app: &Workbench, name: &str| {
        let path = app.active_path();
        path.is_some_and(|path| path.ends_with(name)) && app.tabs[app.active].editor().is_some()
    };
    let front = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| app.tabs[app.active].editor().unwrap().clone())
    };
    let wraps = |cx: &mut AsyncApp, editor: &Entity<EditorState>| {
        editor.read_with(cx, |state, _| {
            state.display_map().display_row_count() > state.text().lines_len()
        })
    };
    let front_wraps = |cx: &mut AsyncApp| {
        let editor = front(cx);
        wraps(cx, &editor)
    };
    wait_for!(|app: &Workbench, _: &App| {
        !app.tabs.is_empty() && app.is_loaded("fixture.pairs")
    });

    // The command changes one file, in all its editors, and back.
    open(cx, "long.txt");
    wait_for!(|app: &Workbench, _: &App| shown(app, "long.txt"));
    settle(cx);
    assert!(!front_wraps(cx));
    run(cx, "workbench.action.splitEditorRight");
    let both = |cx: &mut AsyncApp| {
        let editors: Vec<_> = view.read_with(cx, |app, _| {
            let texts = app.tabs.iter().filter(|tab| tab.title() == "long.txt");
            texts.filter_map(Tab::editor).cloned().collect()
        });
        assert_eq!(editors.len(), 2);
        [0, 1].map(|ix| wraps(cx, &editors[ix]))
    };
    key(cx, "alt-z");
    settle(cx);
    assert_eq!(both(cx), [true; 2]);
    draw(cx, "wrap-split");
    key(cx, "alt-z");
    settle(cx);
    assert_eq!(both(cx), [false; 2]);
    key(cx, "alt-z");
    key(cx, "cmd-w");
    settle(cx);
    assert!(front_wraps(cx));
    open(cx, "long.rs");
    wait_for!(|app: &Workbench, _: &App| shown(app, "long.rs"));
    settle(cx);
    assert!(!front_wraps(cx));
    assert_eq!(view.read_with(cx, |app, _| app.active_wraps()), Some(false));
    open(cx, "long.txt");
    settle(cx);
    assert!(front_wraps(cx));

    // The choice ends when the file is closed.
    key(cx, "cmd-w");
    open(cx, "long.txt");
    wait_for!(|app: &Workbench, _: &App| shown(app, "long.txt"));
    settle(cx);
    assert!(!front_wraps(cx));

    // The setting changes open files, and one language can have its own.
    set(cx, "editor.wordWrap", json!("on"));
    assert!(front_wraps(cx));
    set(cx, "[rust]", json!({"editor.wordWrap": "off"}));
    open(cx, "long.rs");
    settle(cx);
    assert!(!front_wraps(cx));
    key(cx, "alt-z");
    settle(cx);
    let code = front(cx);
    assert!(wraps(cx, &code));

    // Where the next rows begin: line 2 has four spaces, line 3 a tab.
    let starts = |cx: &mut AsyncApp, editor: &Entity<EditorState>, line: usize| {
        editor.read_with(cx, |state, _| {
            let map = state.display_map();
            let rows = map.buffer_line_to_display_row_range(line).unwrap();
            assert!(rows.len() > 2, "{rows:?}");
            let left = |row| {
                let at = map.display_row_column_to_offset(row, 0);
                let end = map.display_row_column_to_offset(row, 1);
                f32::from(state.range_to_bounds(&(at..end)).unwrap().left())
            };
            (left(rows.start), left(rows.start + 1))
        })
    };
    let (first, next) = starts(cx, &code, 1);
    assert!(next - first > 20., "{first} {next}");
    set(cx, "editor.wordWrapIndicator", json!(true));
    draw(cx, "wrap-marks");
    set(cx, "editor.wrappingIndent", json!("none"));
    let (first, next) = starts(cx, &code, 1);
    assert!((next - first).abs() < 1., "{first} {next}");
    draw(cx, "wrap-flat");
    set(cx, "editor.wrappingIndent", json!("same"));
    assert!(starts(cx, &code, 1).1 - first > 20.);

    // A separate window has the choice of the file, and can change it.
    run(cx, detached::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.detached.window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.detached.window().unwrap());
    let paint = |cx: &mut AsyncApp| {
        for _ in 0..3 {
            draw(cx, "");
            window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
        }
    };
    paint(cx);
    assert!(wraps(cx, &input));
    window
        .update(cx, |_, w, cx| {
            w.dispatch_keystroke(keystroke("alt-z", cx), cx)
        })
        .unwrap();
    paint(cx);
    assert!(!wraps(cx, &input));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.finish_detached(true, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.detached.window().is_none());
    settle(cx);
    assert!(!front_wraps(cx));

    // Colors in plain text come without an extension for its language.
    open(cx, "colors.txt");
    wait_for!(|app: &Workbench, _: &App| shown(app, "colors.txt"));
    let colors = front(cx);
    let paints = |cx: &mut AsyncApp, id: &str| {
        draw(cx, id);
        let picture = image::open(format!("target/smoke/{id}.png")).unwrap();
        let picture = picture.into_rgb8();
        let scale = picture.width() as f32 / 1180.;
        colors.read_with(cx, |state, _| {
            ["#ff6633", "rgb(0, 128, 0)"].map(|color| {
                let at = COLORS.find(color).unwrap();
                let area = state.range_to_bounds(&(at..at + color.len())).unwrap();
                let at = |x: gpui::Pixels| (f32::from(x) * scale).round() as u32;
                picture.get_pixel(at(area.left()) + 1, at(area.top()) + 3).0
            })
        })
    };
    let expected = [[255, 102, 51], [0, 128, 0]];
    for turn in 0..40 {
        if paints(cx, "wrap-colors") == expected {
            break;
        }
        assert!(turn < 39, "{:?}", paints(cx, "wrap-colors"));
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
    set(cx, "editor.defaultColorDecorators", json!("never"));
    for turn in 0..60 {
        if paints(cx, "wrap-no-colors") != expected {
            break;
        }
        assert!(turn < 59);
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
    println!(
        "Verified wrapped lines with the setting, a language and a choice for one file in all its editors, their indentation and marks, and colors in plain text."
    );
}
