//! Tab, Shift+Tab and Delete by tab stops, and lines that lose the indentation
//! nobody typed.
use super::{pairs_probe::*, *};
use gpui::AsyncApp;

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("pairs");
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let active = |cx: &mut AsyncApp| view.read_with(cx, |app, _| editor(app).clone());
    let place = |cx: &mut AsyncApp, target: &Entity<EditorState>, marked: &str| {
        let (text, ranges) = parse(marked);
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.focus(&target.focus_handle(cx), cx);
                target.update(cx, |state, cx| {
                    state.replace_all(text, w, cx);
                    state.set_selections(ranges, cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, list: &[&'static str]| {
        for name in list {
            // A name with a dot is a command.
            match name.strip_prefix('.') {
                Some(id) => run(cx, id),
                None => key(cx, name),
            }
        }
        draw(cx, "");
    };
    let check_in = |cx: &mut AsyncApp,
                    target: &Entity<EditorState>,
                    before: &str,
                    steps: &[(&[&'static str], &str)]| {
        place(cx, target, before);
        for (list, after) in steps {
            press(cx, list);
            let text = target.read_with(cx, |state, _| shown(state));
            assert_eq!(text, *after, "{before:?} {list:?}");
        }
    };
    let check = |cx: &mut AsyncApp, before: &str, steps: &[(&[&'static str], &str)]| {
        let target = active(cx);
        check_in(cx, &target, before, steps);
    };

    wait_for!(|app: &Workbench, cx: &App| app.is_loaded("fixture.pairs")
        && app
            .active_path()
            .is_some_and(|path| path.ends_with("main.js"))
        && editor(app).read(cx).text().len() == 6);
    run(cx, "workbench.action.focusActiveEditorGroup");

    // Enter leaves nothing behind on a line without text.
    check(
        cx,
        "    a;|",
        &[
            (&["enter"], "    a;\n    |"),
            (&["enter"], "    a;\n\n    |"),
            (&["enter", "b"], "    a;\n\n\n    b|"),
            (&["enter", "backspace"], "    a;\n\n\n    b\n|"),
        ],
    );
    check(
        cx,
        "    a;|",
        &[
            (&["enter", "enter", "b"], "    a;\n\n    b|"),
            (&["cmd-z"], "    a;\n\n    |"),
            (&["cmd-z"], "    a;\n    |"),
            (&["cmd-z"], "    a;|"),
            (&["cmd-shift-z", "cmd-shift-z"], "    a;\n\n    |"),
        ],
    );
    // So does an edit somewhere else, and both are undone together.
    check(
        cx,
        "    a;|\nb",
        &[
            (&["enter", "down"], "    a;\n    \nb|"),
            (&["c"], "    a;\n\nbc|"),
            (&["d"], "    a;\n\nbcd|"),
            (&["cmd-z"], "    a;\n    \nb|"),
            (&["cmd-shift-z"], "    a;\n\nbcd|"),
            (&["cmd-z", "cmd-z"], "    a;|\nb"),
        ],
    );
    draw(cx, "whitespace");
    check(
        cx,
        "    a;|\nb\nc",
        &[
            (&["enter", "down", "delete"], "    a;\n\nb|c"),
            (&["cmd-z"], "    a;\n    \nb|\nc"),
            (&["cmd-shift-z"], "    a;\n\nb|c"),
        ],
    );
    check(
        cx,
        "    a;|\nbc",
        &[
            (&["enter", "down", "down", "backspace"], "    a;\n\nb|"),
            (&["cmd-z"], "    a;\n    \nbc|"),
            (&["cmd-shift-z"], "    a;\n\nb|"),
        ],
    );
    // A typed bracket, pasted text and line commands do the same.
    check(
        cx,
        "    a;|\nb",
        &[
            (&["enter", "down", "("], "    a;\n\nb(|)"),
            (&["cmd-z"], "    a;\n    \nb|"),
        ],
    );
    cx.update(|cx| clipboard::put(gpui::ClipboardItem::new_string("cd".into()), cx));
    check(
        cx,
        "    a;|\nb",
        &[
            (&["enter", "down", "cmd-v"], "    a;\n\nbcd|"),
            (&["cmd-z"], "    a;\n    \nb|"),
        ],
    );
    check(
        cx,
        "    a;|\nb",
        &[
            (
                &["enter", "down", ".editor.action.copyLinesDownAction"],
                "    a;\n\nb\nb|",
            ),
            (&["cmd-z"], "    a;\n    \nb|"),
        ],
    );
    check(
        cx,
        "    a|;",
        &[
            (&[".editor.action.insertLineAfter"], "    a;\n    |"),
            (&[".editor.action.insertLineAfter"], "    a;\n\n    |"),
            (&["cmd-z"], "    a;\n    |"),
        ],
    );
    let target = active(cx);
    place(cx, &target, "    a;|\nb");
    press(cx, &["enter", "down"]);
    compose(view, cx, &draw, "´", Some("é"));
    assert_eq!(
        target.read_with(cx, |state, _| shown(state)),
        "    a;\n\nbé|"
    );
    // Text that somebody typed stays, and so do lines that a cursor leaves.
    check(
        cx,
        "    a;|\nb",
        &[(&["enter", "space", "down", "c"], "    a;\n     \nbc|")],
    );
    check(
        cx,
        "    a;|\nb",
        &[(&["enter", "down", "up", "c"], "    a;\n    c|\nb")],
    );
    check(
        cx,
        "    a;|\n    b;|",
        &[
            (&["enter"], "    a;\n    |\n    b;\n    |"),
            (&["enter"], "    a;\n\n    |\n    b;\n\n    |"),
            (&["cmd-z"], "    a;\n    |\n    b;\n    |"),
        ],
    );

    // Tab goes to the next tab stop, and first to the indentation of a block.
    check(cx, "a|b", &[(&["tab"], "a   |b"), (&["tab"], "a       |b")]);
    check(cx, "ab|c\n|d", &[(&["tab"], "ab  |c\n    |d")]);
    check(cx, "a‹b›c", &[(&["tab"], "a   |c")]);
    check(
        cx,
        "    a;\n|",
        &[
            (&["tab"], "    a;\n    |"),
            (&["tab"], "    a;\n        |"),
            (&["enter"], "    a;\n\n    |"),
            (&["cmd-z", "cmd-z"], "    a;\n    |"),
        ],
    );
    check(
        cx,
        "‹a\n\n  b›\nc",
        &[
            (&["tab"], "‹    a\n\n    b›\nc"),
            (&["shift-tab"], "‹a\n\nb›\nc"),
            (&["cmd-z", "cmd-z"], "‹a\n\n  b›\nc"),
        ],
    );
    check(cx, "‹  a\n›b", &[(&["cmd-]"], "‹    a\n›b")]);
    check(
        cx,
        "      a|b",
        &[
            (&["shift-tab"], "    a|b"),
            (&["cmd-["], "a|b"),
            (&["shift-tab"], "a|b"),
            (&["cmd-]"], "    a|b"),
        ],
    );
    check(
        cx,
        "  a|\n b|",
        &[
            (&[".editor.action.indentLines"], "    a|\n    b|"),
            (&[".editor.action.outdentLines"], "a|\nb|"),
            (&["tab"], "a   |\nb   |"),
            (&[".outdent"], "a   |\nb   |"),
        ],
    );
    check(
        cx,
        "‹/**\n * a\n */›",
        &[
            (&["tab"], "‹    /**\n     * a\n     */›"),
            (&["shift-tab"], "‹/**\n * a\n */›"),
        ],
    );
    draw(cx, "whitespace-tab");

    // The settings, also for one language.
    check(cx, "a|\n    b", &[(&["delete"], "a|    b")]);
    set(cx, "editor.trimWhitespaceOnDelete", json!(true));
    check(
        cx,
        "a|\n    b|\n\tc",
        &[(&["delete"], "a|b|c"), (&["cmd-z"], "a|\n    b|\n\tc")],
    );
    check(cx, "a|\n\n    b", &[(&["delete"], "a|\n    b")]);
    check(cx, "a|bc\n    d|\n e", &[(&["delete"], "a|c\n    d|e")]);
    check(cx, "a‹b›\n    c", &[(&["delete"], "a|\n    c")]);
    check(cx, "a|\n    b", &[(&[".deleteRight"], "a|b")]);
    set(
        cx,
        "[javascript]",
        json!({"editor.trimAutoWhitespace": false, "editor.useTabStops": false}),
    );
    check(
        cx,
        "    a;|",
        &[(&["enter", "enter"], "    a;\n    \n    |")],
    );
    check(
        cx,
        "  a|",
        &[
            (&["cmd-]"], "      a|"),
            (&["shift-tab"], "  a|"),
            (&["tab"], "  a |"),
        ],
    );
    set(cx, "[javascript]", json!({"editor.insertSpaces": false}));
    let path = base.join("main.rs");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, cx: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("main.rs"))
        && editor(app).read(cx).text().len() == 6);
    draw(cx, "");
    check(
        cx,
        "    a;|\nb",
        &[(&["enter", "enter", "down", "c"], "    a;\n\n\nbc|")],
    );

    // An untitled file, a separate window and a cell have the same rules.
    run(cx, "new");
    wait_for!(|app: &Workbench, _: &App| app.active_path().is_none());
    draw(cx, "");
    check(
        cx,
        "    a|\nb",
        &[
            (&["enter", "down", "c"], "    a\n\nbc|"),
            (&["cmd-z"], "    a\n    \nb|"),
            (&["tab"], "    a\n    \nb   |"),
            (&["shift-tab", "home", "cmd-]"], "    a\n    \n    |b   "),
        ],
    );
    let path = base.join("main.rs");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("main.rs")));
    let target = active(cx);
    place(cx, &target, "    a;|\nb");
    run(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    input.update(cx, |state, cx| {
        state.set_selections(vec![(6..6, false)], cx)
    });
    for (name, after) in [
        ("enter", "    a;\n    |\nb"),
        ("enter", "    a;\n\n    |\nb"),
        ("down", "    a;\n\n    \nb|"),
        ("c", "    a;\n\n\nbc|"),
        ("cmd-z", "    a;\n\n    \nb|"),
        ("cmd-shift-z", "    a;\n\n\nbc|"),
        ("tab", "    a;\n\n\nbc  |"),
        ("cmd-]", "    a;\n\n\n    bc  |"),
        ("shift-tab", "    a;\n\n\nbc  |"),
        ("up", "    a;\n\n|\nbc  "),
        ("up", "    a;\n|\n\nbc  "),
        ("up", "    |a;\n\n\nbc  "),
        ("end", "    a;|\n\n\nbc  "),
        ("delete", "    a;|\n\nbc  "),
        ("delete", "    a;|\nbc  "),
        ("delete", "    a;|bc  "),
    ] {
        if name == "cmd-z" {
            // The main window comes to the front in the same moment.
            view.downgrade()
                .update_in(cx, |app, w, cx| app.turn_home(w, cx))
                .unwrap();
        }
        window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(keystroke(name, cx), cx);
                w.draw(cx).clear(cx);
            })
            .unwrap();
        let text = input.read_with(cx, |state, _| shown(state));
        assert_eq!(text, after, "{name}");
    }
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(auxiliary::RESTORE), w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_none());

    set(cx, "[javascript]", json!({"editor.tabSize": 3}));
    let cell = |app: &Workbench| match app.tabs.get(app.active) {
        Some(Tab::Notebook(book)) => book.code().next().map(|(editor, _)| editor.clone()),
        _ => None,
    };
    let path = base.join("book.cells");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| cell(app).is_some());
    draw(cx, "");
    let cell = view.read_with(cx, |app, _| cell(app).unwrap());
    check_in(
        cx,
        &cell,
        "   a;|\nb",
        &[
            (&["enter", "enter"], "   a;\n\n   |\nb"),
            (&["down", "c"], "   a;\n\n\nbc|"),
            (&["cmd-z"], "   a;\n\n   \nb|"),
            (&["cmd-shift-z"], "   a;\n\n\nbc|"),
            (&["tab"], "   a;\n\n\nbc |"),
            (&["cmd-]"], "   a;\n\n\n   bc |"),
            (&["shift-tab"], "   a;\n\n\nbc |"),
        ],
    );
    check_in(cx, &cell, "a|\n  b", &[(&["delete"], "a|b")]);
    draw(cx, "whitespace-cell");
    println!(
        "Verified that lines lose indentation nobody typed, one Undo for both, tab stops for Tab, Shift+Tab and the indent commands, Delete at the end of a line, separate windows and notebook cells."
    );
}
