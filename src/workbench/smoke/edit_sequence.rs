use super::*;

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    key: impl Fn(&mut gpui::AsyncApp, &'static str),
    cx: &mut gpui::AsyncApp,
) {
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("gpui.edit-sequence"));
    let command = |cx: &mut gpui::AsyncApp, arg: &str| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":"test.sequence","args":[arg]}))
        });
    };
    command(cx, "smoke");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|s| s.contains("Sequence applied hello world!")));
    let check = |app: &Workbench, expected: &str, crlf: bool| {
        app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.text.as_ref() == expected && doc.crlf == crlf)
    };
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let doc = app.tabs[app.active].doc().unwrap();
            let target = host::SequenceTarget::File {
                path: doc.path.clone().unwrap(),
                version: Some(doc.version - 1),
                original: None,
                encoding: Default::default(),
            };
            let steps = ["stale first", "stale second"].map(|text| host::EditStep {
                text: text.to_owned(),
                spans: Vec::new(),
                crlf: false,
                undo_stop_before: true,
                undo_stop_after: true,
            });
            assert!(!app.workspace_edit_sequence(target, steps.into(), w, cx));
            assert!(check(app, "hello world!", false));
            app.focus_editor(w, cx);
        })
        .unwrap();
    for (stroke, text) in [
        ("cmd-z", "hello world"),
        ("cmd-z", "hello"),
        ("cmd-z", ""),
        ("cmd-shift-z", "hello"),
        ("cmd-shift-z", "hello world"),
        ("cmd-shift-z", "hello world!"),
    ] {
        key(cx, stroke);
        wait_until!(view, cx, |app: &Workbench, _: &App| check(app, text, false));
    }
    command(cx, "eol");
    wait_until!(view, cx, |app: &Workbench, _: &App| check(
        app,
        "ä😀!\nhello world!",
        true
    ));
    key(cx, "cmd-z");
    wait_until!(view, cx, |app: &Workbench, _: &App| check(
        app,
        "hello world!",
        false
    ));
    key(cx, "cmd-shift-z");
    wait_until!(view, cx, |app: &Workbench, _: &App| check(
        app,
        "ä😀!\nhello world!",
        true
    ));
    command(cx, "draft");
    let draft = |app: &Workbench, text: &str| matches!(&app.tabs[app.active], Tab::Virtual(doc) if doc.draft.is_some() && doc.text.as_ref() == text);
    wait_until!(view, cx, |app: &Workbench, _: &App| draft(app, "xystart"));
    key(cx, "cmd-z");
    wait_until!(view, cx, |app: &Workbench, _: &App| draft(app, "start"));
    key(cx, "cmd-shift-z");
    wait_until!(view, cx, |app: &Workbench, _: &App| draft(app, "xystart"));
    println!(
        "Verified atomic extension edit sequences, stale version rejection and grouped undo/redo across calls, EOL conversions and hidden drafts."
    );
}
