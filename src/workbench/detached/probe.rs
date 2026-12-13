//! The two windows share a single disposable workspace and recovery store.
use super::*;
use gpui::{AsyncApp, EntityInputHandler};

async fn open(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
) -> (u64, AnyWindowHandle, Entity<EditorState>) {
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(MOVE), w, cx))
        .unwrap();
    for _ in 0..200 {
        if let Some((id, handle, input)) = view.read_with(cx, |app, _| {
            app.detached
                .live
                .as_ref()
                .map(|link| (link.id, link.window, link.input.clone()))
        }) {
            handle
                .update(cx, |_, w, cx| {
                    w.draw(cx).clear(cx);
                    assert!(input.focus_handle(cx).is_focused(w));
                })
                .unwrap();
            return (id, handle, input);
        }
        cx.background_executor()
            .timer(Duration::from_millis(25))
            .await;
    }
    panic!("Editor window did not attach")
}

pub(in crate::workbench) async fn exercise(
    view: &Entity<Workbench>,
    file: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let owner = view.downgrade();
    let original = std::fs::read_to_string(file).unwrap();
    let source = owner
        .update_in(cx, |app, w, cx| {
            let editor = app.tabs[app.active].editor().unwrap().clone();
            editor.update(cx, |editor, cx| {
                editor.replace_all("draft", w, cx);
                editor.set_selected_range(5..5, cx);
            });
            app.changed(app.active, w, cx);
            assert!(app.tabs[app.active].dirty());
            app.command(&Cmd(MOVE), w, cx);
            assert!(app.detached.opening.is_some());
            app.command(&Cmd(RETURN), w, cx);
            assert!(!app.detached.busy());
            editor
        })
        .unwrap();

    let (first, child, input) = open(view, cx).await;
    draw(cx, "");
    owner
        .update_in(cx, |app, w, cx| {
            assert_ne!(child.window_id(), w.window_handle().window_id());
            assert!(app.detached_tab(app.active));
            assert_eq!(app.tabs.len(), 1);
            assert_eq!(app.tabs[app.active].editor(), Some(&source));
            assert_ne!(source, input);
            assert_eq!(input.read(cx).value().as_ref(), "draft");
            assert_eq!(input.read(cx).selected_range(), 5..5);
            app.assert_recovery_draft(file, Some("draft"));
        })
        .unwrap();

    child
        .update(cx, |_, w, cx| {
            input.update(cx, |state, cx| {
                state.replace_text_in_range(None, " 😀", w, cx);
            })
        })
        .unwrap();
    view.read_with(cx, |app, cx| {
        assert_eq!(source.read(cx).value().as_ref(), "draft 😀");
        assert!(!app.detached_unsynced(app.active, cx));
        app.assert_recovery_draft(file, Some("draft 😀"));
    });

    child
        .update(cx, |_, w, cx| {
            input.update(cx, |state, cx| {
                state.replace_and_mark_text_in_range(None, "文", Some(1..1), w, cx);
            })
        })
        .unwrap();
    owner
        .update_in(cx, |app, w, cx| {
            assert!(input.read(cx).is_composing());
            assert!(app.detached_unsynced(app.active, cx));
            assert!(!app.should_close(w, cx));
            assert!(app.save(app.active, None, w, cx).is_err());
            app.request_save(app.active, saving::Reason::Manual, w, cx);
            app.assert_recovery_draft(file, Some("draft 😀"));
        })
        .unwrap();
    assert_eq!(std::fs::read_to_string(file).unwrap(), original);
    child
        .update(cx, |_, w, cx| {
            input.update(cx, |state, cx| state.unmark_text(w, cx))
        })
        .unwrap();
    view.read_with(cx, |app, _| {
        app.assert_recovery_draft(file, Some("draft 😀文"))
    });

    let press = |handle: AnyWindowHandle, key, cx: &mut AsyncApp| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(smoke::keystroke(key), cx);
            })
            .unwrap();
    };
    press(child, "cmd-s", cx);
    assert_eq!(std::fs::read_to_string(file).unwrap(), "draft 😀文");
    view.read_with(cx, |app, _| app.assert_recovery_draft(file, None));

    // Simulate a formatter or workspace edit arriving in the original model.
    owner
        .update_in(cx, |app, w, cx| {
            source.update(cx, |state, cx| state.replace_all("formatted", w, cx));
            app.changed(app.active, w, cx);
        })
        .unwrap();
    child
        .update(cx, |_, w, cx| {
            assert_eq!(input.read(cx).value().as_ref(), "formatted");
            input.update(cx, |state, cx| {
                state.set_selected_range(9..9, cx);
                state.replace_text_in_range(None, "!", w, cx);
            });
        })
        .unwrap();
    press(child, "cmd-w", cx);
    draw(cx, "");
    owner
        .update_in(cx, |app, w, cx| {
            assert!(!app.detached.busy());
            assert_eq!(app.tabs.len(), 1);
            assert!(source.focus_handle(cx).is_focused(w));
            assert_eq!(source.read(cx).selected_range(), 10..10);
            app.assert_recovery_draft(file, Some("formatted!"));
        })
        .unwrap();
    assert!(child.update(cx, |_, _, _| ()).is_err());

    let (second, child, input) = open(view, cx).await;
    assert_ne!(first, second);
    owner
        .update_in(cx, |app, w, cx| {
            assert!(app.pull_input(first, w, cx).is_none());
            assert!(app.detached.get(second).is_some());
            app.command(&Cmd(RETURN), w, cx);
            assert!(!app.detached.busy());
            assert_eq!(source.read(cx).value(), input.read(cx).value());
        })
        .unwrap();
    assert!(child.update(cx, |_, _, _| ()).is_err());
    assert_eq!(std::fs::read_to_string(file).unwrap(), "draft 😀文");
    // A formatter races the user's marked text. Keep both drafts, without
    // applying either change to disk or reviving callbacks from the old view.
    let (_, child, input) = open(view, cx).await;
    child
        .update(cx, |_, w, cx| {
            input.update(cx, |state, cx| {
                state.set_selected_range(10..10, cx);
                state.replace_and_mark_text_in_range(None, "中", Some(1..1), w, cx);
            })
        })
        .unwrap();
    owner
        .update_in(cx, |app, w, cx| {
            source.update(cx, |state, cx| state.replace_all("external edit", w, cx));
            app.changed(app.active, w, cx);
        })
        .unwrap();
    child
        .update(cx, |_, w, cx| {
            input.update(cx, |state, cx| state.unmark_text(w, cx))
        })
        .unwrap();
    view.read_with(cx, |app, cx| {
        assert!(!app.detached.busy());
        assert_eq!(app.tabs.len(), 2);
        assert_eq!(source.read(cx).value().as_ref(), "external edit");
        app.assert_recovery_draft(file, Some("external edit"));
        let recovered = app.tabs[app.active].doc().unwrap();
        assert!(recovered.path.is_none() && recovered.dirty());
        assert_eq!(recovered.text.as_ref(), "formatted!中");
    });
    assert_eq!(std::fs::read_to_string(file).unwrap(), "draft 😀文");
    eprintln!("Detached editor focus, IME, save, recovery, return and stale update checks passed");
}
