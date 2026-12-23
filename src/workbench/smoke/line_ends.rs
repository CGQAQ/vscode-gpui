//! Questions about unusual line ends, and the hint in empty new files.
use super::{pairs_probe::*, *};
use gpui::AsyncApp;

const SOURCE: &str = "let a = 1;\u{2028}let b = 2;\nlet c = \"\u{2029}\";\n";
const CLEAN: &str = "let a = 1;let b = 2;\nlet c = \"\";\n";
const QUESTION: &str = "Detected unusual line terminators";

pub(super) fn launch(root: &Path) -> Launch {
    let launch = pairs_probe::launch(root);
    let base = root.with_file_name("pairs");
    fs::write(base.join("odd.js"), SOURCE).unwrap();
    fs::write(base.join("other.js"), SOURCE).unwrap();
    launch
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let base = root.with_file_name("pairs");
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let set = |cx: &mut AsyncApp, key: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, key, value, cx).unwrap();
        });
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
    };
    let expect =
        |cx: &mut AsyncApp, button: &str| cx.update(|cx| answers::expect(cx, QUESTION, button));
    let asked = |_: &Workbench, cx: &App| answers::done(cx);
    let text = |app: &Workbench| app.tabs[app.active].doc().map(|doc| doc.text.clone());
    let shows = |app: &Workbench, name: &str, content: &str| {
        let path = app.active_path();
        path.is_some_and(|path| path.ends_with(name)) && text(app).as_deref() == Some(content)
    };
    wait_for!(|app: &Workbench, _: &App| {
        !app.tabs.is_empty() && app.is_loaded("fixture.pairs")
    });
    cx.update(answers::install);

    // Ignoring lasts until the file is closed.
    expect(cx, "Ignore");
    open(cx, "odd.js");
    wait_for!(|app: &Workbench, _: &App| shows(app, "odd.js", SOURCE));
    draw(cx, "");
    wait_for!(asked);
    open(cx, "main.js");
    draw(cx, "");
    open(cx, "odd.js");
    draw(cx, "");
    draw(cx, "");

    // Removing them is one step that Undo takes back without a new question.
    expect(cx, "Remove Unusual Line Terminators");
    open(cx, "other.js");
    wait_for!(|app: &Workbench, _: &App| shows(app, "other.js", SOURCE));
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| shows(app, "other.js", CLEAN));
    assert!(cx.update(|cx| answers::done(cx)));
    key(cx, "cmd-z");
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| shows(app, "other.js", SOURCE));
    key(cx, "cmd-shift-z");
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| shows(app, "other.js", CLEAN));

    // An edit that brings one in is a question, too, or not with the setting.
    let editor = view.read_with(cx, |app, _| editor(app).clone());
    let insert = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                editor.update(cx, |state, cx| {
                    state.set_selections(vec![(3..3, false)], cx);
                    state.insert("x\u{2028}", w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    expect(cx, "Remove Unusual Line Terminators");
    insert(cx);
    wait_for!(|app: &Workbench, _: &App| {
        text(app).is_some_and(|text| text.starts_with("letx a"))
    });
    wait_for!(asked);
    set(cx, "editor.unusualLineTerminators", json!("auto"));
    insert(cx);
    wait_for!(|app: &Workbench, _: &App| {
        text(app).is_some_and(|text| text.starts_with("letxx a"))
    });
    set(cx, "editor.unusualLineTerminators", json!("off"));
    insert(cx);
    wait_for!(|app: &Workbench, _: &App| {
        text(app).is_some_and(|text| text.starts_with("letx\u{2028}xx a"))
    });

    // New files say how to choose a language.
    let hints = |app: &Workbench, cx: &App| app.has_empty_hint(editor_of(app), cx);
    let new = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.new_file(w, cx))
            .unwrap();
        draw(cx, "");
    };
    assert!(!view.read_with(cx, hints));
    new(cx);
    assert!(view.read_with(cx, hints));
    draw(cx, "empty-hint");
    key(cx, "a");
    draw(cx, "");
    assert!(!view.read_with(cx, hints));
    key(cx, "backspace");
    draw(cx, "");
    assert!(view.read_with(cx, hints));
    // Escape closes a message first.
    view.update(cx, |app, cx| app.message("info", "Hello", cx));
    key(cx, "escape");
    draw(cx, "");
    assert!(view.read_with(cx, |app, cx| app.toast.is_none() && hints(app, cx)));
    key(cx, "escape");
    draw(cx, "");
    assert!(!view.read_with(cx, hints));
    new(cx);
    assert!(view.read_with(cx, hints));
    let bounds = view.read_with(cx, |app, cx| {
        let state = editor_of(app).read(cx);
        let left = state.input_bounds().left() + state.text_origin_offset().unwrap();
        (
            f32::from(left),
            f32::from(state.row_bounds(0).unwrap().center().y),
        )
    });
    click(cx, bounds.0 + 40., bounds.1);
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "empty-hint-languages");
    view.update(cx, |app, cx| {
        app.picker = None;
        app.stop_empty_hint(cx);
    });
    draw(cx, "");
    assert!(!view.read_with(cx, hints));
    let user = view.read_with(cx, |app, _| app.settings.user.clone());
    assert_eq!(user["workbench.editor.empty.hint"], "hidden");
    // These characters are part of a message to the host, not its end.
    let failed = |app: &Workbench, _: &App| app.output.iter().any(|line| line.contains("JSON"));
    assert!(!view.read_with(cx, failed));
    assert!(cx.update(|cx| answers::done(cx)));
    cx.update(|cx| cx.reset_prompt_builder());
    println!(
        "Verified questions about unusual line ends, their removal with undo and without a question, and the hint in empty new files with its link, key and setting."
    );
}

fn editor_of(app: &Workbench) -> &Entity<EditorState> {
    app.tabs[app.active].editor().unwrap()
}
