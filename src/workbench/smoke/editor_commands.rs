//! The core editing commands from the keyboard and from an extension, and
//! built-in workbench commands that an extension runs by their VS Code names.
use super::*;
use gpui::AsyncApp;

const WORD: &str = if cfg!(target_os = "macos") {
    "alt-backspace"
} else {
    "cmd-backspace"
};

pub(super) fn text() -> String {
    let lines = (3..=200).map(|n| format!("line {n}\n")).collect::<String>();
    format!("one two_three 😀\n    four five\n{lines}")
}

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    file: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let saved = text();
    let editor = view.read_with(cx, |app, _| {
        app.tabs[app.active].doc().unwrap().editor.clone()
    });
    let place = |cx: &mut AsyncApp, line, character| {
        view.update(cx, |app, cx| {
            let caret = Pos { line, character };
            app.set_selection(app.active, caret, caret, cx);
        });
    };
    let first = |cx: &App| {
        let text = editor.read(cx).value();
        text.lines().next().unwrap_or_default().to_owned()
    };
    let selected = |cx: &App| {
        let state = editor.read(cx);
        let ranges = state.selections();
        assert_eq!(ranges.len(), 1);
        state.value()[ranges[0].0.clone()].to_owned()
    };
    let caret = |cx: &App| editor.read(cx).selections()[0].0.clone();
    let anchor = |app: &Workbench| app.tabs[app.active].doc().and_then(|doc| doc.marks.anchor);

    // Deletion stops where Code OSS does, and each one undoes on its own.
    place(cx, 0, 16);
    key(cx, WORD);
    wait_until!(view, cx, |_: &Workbench, cx: &App| first(cx)
        == "one two_three ");
    key(cx, WORD);
    wait_until!(view, cx, |_: &Workbench, cx: &App| first(cx) == "one ");
    key(cx, "cmd-z");
    wait_until!(view, cx, |_: &Workbench, cx: &App| first(cx)
        == "one two_three ");
    key(cx, "cmd-z");
    wait_until!(view, cx, |_: &Workbench, cx: &App| first(cx)
        == "one two_three 😀");

    // Cursor Undo returns to earlier carets without changing the text.
    place(cx, 0, 0);
    key(cx, "right");
    key(cx, "down");
    wait_until!(view, cx, |_: &Workbench, cx: &App| caret(cx) == (20..20));
    key(cx, "cmd-u");
    wait_until!(view, cx, |_: &Workbench, cx: &App| caret(cx) == (1..1));
    key(cx, "cmd-u");
    wait_until!(view, cx, |_: &Workbench, cx: &App| caret(cx) == (0..0));

    key(cx, "cmd-l");
    wait_until!(view, cx, |_: &Workbench, cx: &App| selected(cx)
        == "one two_three 😀\n");
    key(cx, "cmd-l");
    wait_until!(view, cx, |_: &Workbench, cx: &App| selected(cx)
        == "one two_three 😀\n    four five\n");

    // The anchor follows edits before it.
    place(cx, 1, 4);
    for shortcut in ["cmd-k", "cmd-b"] {
        key(cx, shortcut);
    }
    wait_until!(view, cx, |app: &Workbench, _: &App| anchor(app) == Some(23));
    place(cx, 0, 0);
    key(cx, "x");
    wait_until!(view, cx, |app: &Workbench, cx: &App| anchor(app)
        == Some(24)
        && first(cx) == "xone two_three 😀");
    key(cx, "cmd-z");
    wait_until!(view, cx, |app: &Workbench, cx: &App| anchor(app)
        == Some(23)
        && first(cx) == "one two_three 😀");
    place(cx, 1, 8);
    draw(cx, "selection-anchor");
    for shortcut in ["cmd-k", "cmd-k"] {
        key(cx, shortcut);
    }
    wait_until!(view, cx, |app: &Workbench, cx: &App| selected(cx) == "four"
        && anchor(app).is_none());
    for shortcut in ["cmd-k", "cmd-b"] {
        key(cx, shortcut);
    }
    wait_until!(view, cx, |app: &Workbench, _: &App| anchor(app).is_some());
    draw(cx, "");
    key(cx, "escape");
    wait_until!(view, cx, |app: &Workbench, _: &App| anchor(app).is_none());

    // An extension drives the same editor. Each call resolves once it is done.
    let ask = |cx: &mut AsyncApp, args: Value| {
        view.update(cx, |app, _| {
            app.output.clear();
            app.send(json!({"type":"command","id":"test.cursorCommands","args":args}));
        });
    };
    let done = |app: &Workbench| app.output.iter().any(|s| s.contains(r#"{"ok":true}"#));
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("test.multi-cursor-fixture"));
    place(cx, 0, 3);
    ask(cx, json!(["type", {"text": " and"}]));
    wait_until!(view, cx, |app: &Workbench, cx: &App| done(app)
        && first(cx) == "one and two_three 😀");
    ask(
        cx,
        json!(["paste", {"text": "\n", "multicursorText": null}]),
    );
    wait_until!(view, cx, |app: &Workbench, cx: &App| done(app)
        && first(cx) == "one and");
    place(cx, 3, 6);
    ask(cx, json!(["type", {"text": "\n("}]));
    wait_until!(view, cx, |app: &Workbench, cx: &App| done(app)
        && editor.read(cx).value().contains("\nline 3\n("));
    while view.read_with(cx, |_, cx| editor.read(cx).value().as_str() != saved) {
        ask(cx, json!(["undo"]));
        wait_until!(view, cx, |app: &Workbench, _: &App| done(app));
    }
    assert!(view.read_with(cx, |_, cx| editor.read(cx).value().as_str() == saved));

    let top = |cx: &App| editor.read(cx).visible_row_range().map(|rows| rows.start);
    ask(
        cx,
        json!(["editorScroll", {"to": "down", "by": "line", "value": 5}]),
    );
    draw(cx, "");
    wait_until!(view, cx, |app: &Workbench, cx: &App| done(app)
        && top(cx).is_some_and(|row| (4..=5).contains(&row)));
    ask(cx, json!(["revealLine", {"lineNumber": 119, "at": "top"}]));
    for _ in 0..3 {
        draw(cx, "");
    }
    wait_until!(view, cx, |app: &Workbench, cx: &App| done(app)
        && top(cx).is_some_and(|row| (110..=119).contains(&row)));
    draw(cx, "extension-scroll");

    // Workbench commands take the same route as their shortcuts.
    let sidebar = view.read_with(cx, |app, _| app.sidebar_visible);
    for shown in [!sidebar, sidebar] {
        ask(cx, json!(["workbench.action.toggleSidebarVisibility"]));
        wait_until!(view, cx, |app: &Workbench, _: &App| done(app)
            && app.sidebar_visible == shown);
    }
    ask(
        cx,
        json!(["workbench.action.findInFiles", {
            "query": "line 1(3|4)$", "isRegex": true, "filesToInclude": "*.py"
        }]),
    );
    wait_until!(view, cx, |app: &Workbench, cx: &App| done(app)
        && app.side_visible(Sidebar::Search)
        && app.search.regex
        && app.search.query.read(cx).value().as_str() == "line 1(3|4)$"
        && app.search.include.read(cx).value().as_str() == "*.py");
    ask(
        cx,
        json!(["workbench.action.openSettings", "editor.tabSize"]),
    );
    wait_until!(view, cx, |app: &Workbench, cx: &App| done(app)
        && matches!(&app.tabs[app.active], Tab::Settings(page)
            if page.filter.read(cx).value().as_str() == "editor.tabSize"));
    let tabs = view.read_with(cx, |app, _| app.tabs.len());
    ask(cx, json!(["workbench.action.closeActiveEditor"]));
    wait_until!(view, cx, |app: &Workbench, _: &App| done(app)
        && app.tabs.len() == tabs - 1);
    ask(cx, json!(["workbench.action.files.newUntitledFile"]));
    wait_until!(view, cx, |app: &Workbench, _: &App| done(app)
        && app.tabs.len() == tabs
        && app.active_path().is_none());
    ask(cx, json!(["workbench.action.closeActiveEditor"]));
    wait_until!(view, cx, |app: &Workbench, _: &App| done(app)
        && app.tabs.len() == tabs - 1);

    assert_eq!(fs::read_to_string(file).unwrap(), saved);
    println!(
        "Verified word deletion, cursor undo, line selection, the selection anchor, extension typing and scrolling, and built-in workbench commands run by an extension."
    );
}
