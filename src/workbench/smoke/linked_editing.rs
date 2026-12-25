//! Tag names that change together while typing, in files with and without the
//! setting.
use super::{pairs_probe::*, *};
use gpui::AsyncApp;

const PAGE: &str = "<section>\n  <p>Hi</p>\n</section>\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("linked-names");
    fs::create_dir_all(&base).unwrap();
    let file = base.join("page.html");
    fs::write(&file, PAGE).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let press = |cx: &mut AsyncApp, names: &[&'static str]| {
        for name in names {
            key(cx, name);
        }
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let place = |cx: &mut AsyncApp, marked: &str| {
        let (text, ranges) = parse(marked);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.cancel_completion(cx);
                app.focus_editor(w, cx);
                let editor = editor(app).clone();
                editor.update(cx, |state, cx| {
                    if state.value() != text {
                        state.replace_all(text, w, cx);
                    }
                    state.set_selections(ranges, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let text = |cx: &mut AsyncApp| view.read_with(cx, |app, cx| shown(editor(app).read(cx)));
    // The names, once the first of them is the one with the cursor.
    let names = |app: &Workbench, cx: &App| {
        let editor = editor(app);
        let state = editor.read(cx);
        let (text, caret) = (state.value(), state.cursor());
        let names = app.linked_names(editor);
        let has_caret = |name: &std::ops::Range<usize>| name.start <= caret && caret <= name.end;
        if !names.first().is_some_and(has_caret) {
            return vec![];
        }
        let names = names.iter().map(|name| text[name.clone()].to_owned());
        names.collect::<Vec<_>>()
    };
    let has_menu = |app: &Workbench| {
        let menu = app.completion.menu();
        menu.is_some_and(|menu| menu.state == completions::State::Open)
    };

    wait_for!(|app: &Workbench, _: &App| app.active_path().is_some() && app.linked_editing.enabled);

    // Nothing is linked before the setting or the command asks for it.
    place(cx, "<section|>\n  <p>Hi</p>\n</section>\n");
    press(cx, &["s"]);
    assert_eq!(text(cx), "<sections|>\n  <p>Hi</p>\n</section>\n");
    press(cx, &["backspace"]);
    set(cx, "editor.quickSuggestions", json!(false));
    set(cx, "editor.linkedEditing", json!(true));
    wait_for!(|app: &Workbench, cx: &App| names(app, cx) == ["section"; 2]);
    draw(cx, "linked-names");
    press(cx, &["s", "-", "a", "backspace", "b"]);
    assert_eq!(text(cx), "<sections-b|>\n  <p>Hi</p>\n</sections-b>\n");
    draw(cx, "linked-names-typed");

    // Everything typed and everything deleted is one step each.
    press(cx, &["cmd-z"]);
    assert_eq!(text(cx), "<sections-|>\n  <p>Hi</p>\n</sections->\n");
    press(cx, &["cmd-z"]);
    assert_eq!(text(cx), "<sections-a|>\n  <p>Hi</p>\n</sections-a>\n");
    press(cx, &["cmd-z"]);
    assert_eq!(text(cx), "<section|>\n  <p>Hi</p>\n</section>\n");
    let redo = if cfg!(target_os = "macos") {
        "cmd-shift-z"
    } else {
        "ctrl-y"
    };
    press(cx, &[redo]);
    assert_eq!(text(cx), "<sections-a|>\n  <p>Hi</p>\n</sections-a>\n");
    press(cx, &["cmd-z"]);

    // The closing tag changes the opening one. An input method does so when
    // it is done.
    wait_for!(|app: &Workbench, cx: &App| names(app, cx) == ["section"; 2]);
    place(cx, "<section>\n  <p>Hi</p>\n</sec|tion>\n");
    wait_for!(|app: &Workbench, cx: &App| names(app, cx) == ["section"; 2]);
    compose(view, cx, &draw, "e", Some("é"));
    assert_eq!(text(cx), "<secétion>\n  <p>Hi</p>\n</secé|tion>\n");
    press(cx, &["cmd-z"]);
    assert_eq!(text(cx), "<section>\n  <p>Hi</p>\n</sec|tion>\n");

    // A name can go away completely and come back. A space ends it.
    place(cx, "<section>\n  <|p>Hi</p>\n</section>\n");
    wait_for!(|app: &Workbench, cx: &App| names(app, cx) == ["p"; 2]);
    press(cx, &["delete"]);
    assert_eq!(text(cx), "<section>\n  <|>Hi</>\n</section>\n");
    draw(cx, "linked-names-empty");
    press(cx, &["b"]);
    assert_eq!(text(cx), "<section>\n  <b|>Hi</b>\n</section>\n");
    wait_for!(|app: &Workbench, cx: &App| names(app, cx) == ["b"; 2]);
    press(cx, &["space", "i", "d"]);
    assert_eq!(text(cx), "<section>\n  <b id|>Hi</b>\n</section>\n");
    view.read_with(cx, |app, cx| assert!(names(app, cx).is_empty()));

    // Suggestions stay open, and one of them changes both names.
    place(cx, "<section>\n  <b|>Hi</b>\n</section>\n");
    set(cx, "editor.quickSuggestions", json!(true));
    wait_for!(|app: &Workbench, cx: &App| names(app, cx) == ["b"; 2]);
    press(cx, &["u"]);
    wait_for!(|app: &Workbench, _: &App| has_menu(app) && suggested(app).contains(&"button"));
    assert_eq!(text(cx), "<section>\n  <bu|>Hi</bu>\n</section>\n");
    press(cx, &["t"]);
    view.read_with(cx, |app, _| {
        assert!(has_menu(app));
        assert_eq!(suggested(app).first(), Some(&"button"));
    });
    draw(cx, "linked-names-suggestions");
    press(cx, &["enter"]);
    cx.background_executor().timer(Duration::from_secs(1)).await;
    assert_eq!(text(cx), "<section>\n  <button|>Hi</button>\n</section>\n");
    press(cx, &["cmd-z"]);
    assert_eq!(text(cx), "<section>\n  <but|>Hi</but>\n</section>\n");
    press(cx, &["cmd-z"]);
    assert_eq!(text(cx), "<section>\n  <b|>Hi</b>\n</section>\n");
    set(cx, "editor.quickSuggestions", json!(false));

    // Several cursors and other text have no linked names.
    place(cx, "<section|>\n  <b|>Hi</b>\n</section>\n");
    wait_for!(|app: &Workbench, cx: &App| names(app, cx).is_empty());
    press(cx, &["x"]);
    assert_eq!(text(cx), "<sectionx|>\n  <bx|>Hi</b>\n</section>\n");

    // Without the setting the command does the same, until the cursor leaves
    // the name or Escape ends it.
    set(cx, "editor.linkedEditing", json!(false));
    place(cx, "<section|>\n  <p>Hi</p>\n</section>\n");
    press(cx, &["cmd-shift-f2"]);
    wait_for!(|app: &Workbench, cx: &App| names(app, cx) == ["section"; 2]);
    press(cx, &["s", "s"]);
    assert_eq!(text(cx), "<sectionss|>\n  <p>Hi</p>\n</sectionss>\n");
    wait_for!(|app: &Workbench, cx: &App| names(app, cx) == ["sectionss"; 2]);
    press(cx, &["left", "x"]);
    assert_eq!(text(cx), "<sectionsx|s>\n  <p>Hi</p>\n</sectionsxs>\n");
    press(cx, &["escape", "y"]);
    assert_eq!(text(cx), "<sectionsxy|s>\n  <p>Hi</p>\n</sectionsxs>\n");
    place(cx, "<section|>\n  <p>Hi</p>\n</section>\n");
    press(cx, &["cmd-shift-f2"]);
    wait_for!(|app: &Workbench, cx: &App| names(app, cx) == ["section"; 2]);
    press(cx, &["down"]);
    wait_for!(|app: &Workbench, cx: &App| names(app, cx).is_empty());
    place(cx, "<section>\n  <p>H|i</p>\n</section>\n");
    press(cx, &["cmd-shift-f2"]);
    wait_for!(|app: &Workbench, _: &App| app
        .toast
        .as_ref()
        .is_some_and(|(_, text)| text.contains("No linked ranges")));

    // The same in a window of its own.
    set(cx, "editor.linkedEditing", json!(true));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(crate::workbench::auxiliary::MOVE), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        let windows = app.auxiliary_windows();
        windows.len() == 1 && windows[0].window.is_some()
    });
    let other = view.read_with(cx, |app, _| app.auxiliary_windows()[0].window.unwrap());
    place(cx, "<section|>\n  <p>Hi</p>\n</section>\n");
    editor_windows_probe::picture(cx, other, "");
    wait_for!(|app: &Workbench, cx: &App| names(app, cx) == ["section"; 2]);
    for name in ["s", "-", "a", "backspace"] {
        editor_windows_probe::strike(cx, other, name);
    }
    editor_windows_probe::picture(cx, other, "linked-names-window");
    assert_eq!(text(cx), "<sections-|>\n  <p>Hi</p>\n</sections->\n");
    editor_windows_probe::strike(cx, other, "cmd-z");
    assert_eq!(text(cx), "<sections-a|>\n  <p>Hi</p>\n</sections-a>\n");
    editor_windows_probe::strike(cx, other, "cmd-z");
    assert_eq!(text(cx), "<section|>\n  <p>Hi</p>\n</section>\n");
    println!(
        "Verified tag names that change together while typing, their undo steps, suggestions, input methods, the command, Escape and another window."
    );
}
