//! What a screen reader says when something changes away from the keyboard:
//! searches, cursors, breakpoints, a program that stops, and parts that open.
use super::*;

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    base: &Path,
    draw: &impl Fn(&mut AsyncApp, &str),
    key: &impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
        draw(cx, "");
    };
    let said = |cx: &mut AsyncApp| view.update(cx, |app, _| app.signals.said());
    let debug = |cx: &mut AsyncApp, update: Value| {
        let update = serde_json::from_value(update).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| app.handle_debug(update, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let file = base.join("main.steps");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&file, None, w, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    press(cx, &["cmd-home"]);

    // The matches of a search, once for each change.
    press(cx, &["cmd-f", "cmd-a", "d"]);
    wait_for!(|app: &Workbench, cx: &App| {
        app.active_finder(cx)
            .is_some_and(|finder| finder.found().0.len() == 3)
    });
    press(cx, &["enter"]);
    said(cx);
    draw(cx, "");
    assert_eq!(said(cx), [""; 0]);
    press(cx, &["enter"]);
    let texts = said(cx);
    let found = "odd, 3 of 3 found for 'd', at 3:3";
    assert_eq!(texts, [found]);
    draw(cx, "reader-found");
    press(cx, &["cmd-a", "x"]);
    wait_for!(|app: &Workbench, cx: &App| {
        app.active_finder(cx)
            .is_some_and(|finder| finder.found().0.is_empty())
    });
    draw(cx, "");
    assert_eq!(said(cx).last().unwrap(), "No results found for 'x'");
    press(cx, &["escape", "cmd-home"]);

    // Cursors, and an anchor.
    said(cx);
    command(cx, "editor.action.insertCursorBelow");
    assert_eq!(said(cx), ["Cursor added: line 2 column 1"]);
    press(cx, &["escape"]);
    assert_eq!(said(cx), ["Removed secondary cursors"]);
    press(cx, &["cmd-home"]);
    command(cx, "editor.action.setSelectionAnchor");
    assert_eq!(said(cx), ["Anchor set at 1:1"]);
    press(cx, &["escape"]);

    // The line that somebody goes to.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.show_quick(":2", w, cx))
        .unwrap();
    draw(cx, "");
    press(cx, &["enter"]);
    assert_eq!(said(cx).last().unwrap(), "Line 2, column 1: bad");
    press(cx, &["cmd-home"]);

    // Suggestions that aren't there.
    press(cx, &["z", "z"]);
    command(cx, "complete");
    wait_for!(|app: &Workbench, _: &App| {
        let menu = app.completion.menu();
        menu.is_some_and(|menu| menu.state == completions::State::Empty)
    });
    draw(cx, "");
    assert_eq!(said(cx).last().unwrap(), "No suggestions.");
    press(cx, &["escape", "cmd-z", "cmd-z", "cmd-home"]);
    said(cx);

    // Parts of the window, and what Tab does.
    command(cx, "sidebar");
    command(cx, "sidebar");
    command(cx, "editor.action.toggleTabFocusMode");
    command(cx, "editor.action.toggleTabFocusMode");
    let mut texts = said(cx);
    texts[..2].sort();
    assert_eq!(
        texts,
        [
            "Primary Side Bar hidden",
            "Primary Side Bar shown",
            "Pressing Tab will now move focus to the next focusable element",
            "Pressing Tab will now insert the tab character",
        ]
    );

    // Problems with their lines.
    command(cx, "editor.action.marker.nextInFiles");
    let texts = said(cx);
    let text = "bad, Error: A bad step at 2:1";
    assert!(texts.iter().any(|said| said == text), "{texts:?}");
    press(cx, &["escape"]);

    // Breakpoints, and a program that stops at one.
    said(cx);
    for _ in 0..2 {
        view.update(cx, |app, cx| app.toggle_point(file.clone(), 2, cx));
        draw(cx, "");
    }
    let place = format!("breakpoint, line 2, file {}", file.display());
    let expected = ["Added", "Removed"].map(|what| format!("{what} {place}"));
    assert_eq!(said(cx), expected);
    let session = |status: &str| json!([{"id":"steps","name":"Steps","status":status}]);
    let sessions =
        |status| json!({"kind":"sessions","selected":"steps","sessions":session(status)});
    debug(cx, sessions("starting"));
    assert_eq!(said(cx), [""; 0]);
    debug(cx, sessions("running"));
    assert_eq!(said(cx), ["Debugging started."]);
    debug(
        cx,
        json!({"kind":"state", "exception":null, "name":"Steps", "status":"paused", "reason":"breakpoint"}),
    );
    said(cx);
    let frame = json!({"id":1, "name":"walk", "path":file, "line":2, "column":1});
    debug(
        cx,
        json!({"kind":"stack", "context":"stop", "selected":1, "stopped":true, "frames":[frame]}),
    );
    let text = "bad, debugging paused, reason breakpoint, main.steps:2";
    let texts = said(cx);
    assert!(texts.iter().any(|said| said == text), "{texts:?}");
    debug(cx, json!({"kind":"sessions","selected":null,"sessions":[]}));
    assert_eq!(said(cx).last().unwrap(), "Debugging stopped.");
    // The next steps read this stack.
    debug(
        cx,
        json!({"kind":"state", "exception":null, "name":"Steps", "status":"paused", "reason":"step"}),
    );
    let frame = json!({"id":1, "name":"walk", "path":null, "line":1, "column":1});
    debug(
        cx,
        json!({"kind":"stack", "context":"last", "selected":1, "frames":[frame]}),
    );

    // How a search in all files ends.
    for (term, text) in [
        ("odd", "Search returned 1 result in 1 file"),
        ("owl", "No results found. Review your settings"),
    ] {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_side(Sidebar::Search, w, cx);
                let field = app.search.query.clone();
                field.update(cx, |field, cx| field.set_value(term, w, cx));
                app.run_search(cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, _: &App| !app.search.searching);
        draw(cx, "");
        let texts = said(cx);
        assert!(texts.iter().any(|said| said.starts_with(text)), "{texts:?}");
    }

    // The field above the files.
    command(cx, "workbench.files.action.focusFilesExplorer");
    command(cx, "list.find");
    press(cx, &["o", "t", "h", "e", "r"]);
    wait_for!(|app: &Workbench, _: &App| {
        let find = &app.explorer.find;
        !find.searching() && find.query == "other" && find.found.is_some()
    });
    draw(cx, "");
    let count = view.read_with(cx, |app, _| {
        let found = app.explorer.find.found.as_ref();
        found.map_or(0, |found| found.len())
    });
    assert!(count > 0);
    let what = if count == 1 { "result" } else { "results" };
    assert_eq!(said(cx).last().unwrap(), &format!("{count} {what}"));
    press(cx, &["escape"]);
    said(cx);
}
