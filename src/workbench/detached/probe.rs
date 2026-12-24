//! The two windows share a single disposable workspace and recovery store.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::*;
use gpui::{AsyncApp, EntityInputHandler, WindowOptions};

async fn open(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
) -> (u64, AnyWindowHandle, Entity<EditorState>) {
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(MOVE), w, cx))
        .unwrap();
    attached(view, cx).await
}

pub(in crate::workbench) async fn attached(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
) -> (u64, AnyWindowHandle, Entity<EditorState>) {
    for _ in 0..200 {
        if let Some((id, handle, input)) = view.read_with(cx, |app, _| {
            let link = app.detached.links.last()?;
            let window = app.detached.peer(link.peer)?.window;
            Some((link.id, window, link.input.clone()))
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
            assert!(!app.detached.opening.is_empty());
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
                w.dispatch_keystroke(smoke::keystroke(key, cx), cx);
            })
            .unwrap();
    };
    press(child, "cmd-s", cx);
    assert_eq!(std::fs::read_to_string(file).unwrap(), "draft 😀文");
    view.read_with(cx, |app, _| app.assert_recovery_draft(file, None));

    // Both windows have one zoom.
    if cfg!(windows) {
        let scale = |cx: &mut AsyncApp| child.update(cx, |_, w, _| w.scale_factor()).unwrap();
        let usual = scale(cx);
        for (key, zoom) in [("cmd-=", 1.2), ("cmd--", 1.)] {
            press(child, key, cx);
            for turn in 0.. {
                draw(cx, "");
                child.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
                let main = owner.update_in(cx, |_, w, _| w.scale_factor()).unwrap();
                if (scale(cx) / usual - zoom).abs() < 0.02 && main == scale(cx) {
                    break;
                }
                assert!(turn < 200, "{key}: {main} and {}", scale(cx));
                cx.background_executor()
                    .timer(Duration::from_millis(20))
                    .await;
            }
        }
    }

    // Typing in this window follows the language's indentation too.
    owner
        .update_in(cx, |app, w, cx| {
            source.update(cx, |state, cx| state.replace_all("  f {", w, cx));
            app.changed(app.active, w, cx);
        })
        .unwrap();
    child
        .update(cx, |_, _, cx| {
            input.update(cx, |state, cx| state.set_selected_range(5..5, cx));
        })
        .unwrap();
    let typed = |text: &str, at: usize, cx: &mut AsyncApp| {
        view.read_with(cx, |_, cx| {
            assert_eq!(input.read(cx).value().as_ref(), text);
            assert_eq!(input.read(cx).selected_range(), at..at);
            assert_eq!(source.read(cx).value().as_ref(), text);
        });
    };
    press(child, "enter", cx);
    typed("  f {\n    ", 10, cx);
    press(child, "}", cx);
    typed("  f {\n  }", 9, cx);
    press(child, "enter", cx);
    press(child, "backspace", cx);
    press(child, "tab", cx);
    typed("  f {\n  }\n    ", 14, cx);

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
    exercise_splits(view, file, cx, draw, press).await;
    eprintln!(
        "Detached editor focus, IME, save, recovery, split edits, return and stale update checks passed"
    );
}

pub(in crate::workbench) async fn restore(
    view: &Entity<Workbench>,
    file: &Path,
    cx: &mut AsyncApp,
) {
    let original = std::fs::read_to_string(file).unwrap();
    let owner = view.downgrade();
    owner
        .update_in(cx, |app, w, cx| {
            app.split_editor("workbench.action.splitEditorRight", w, cx);
            assert_eq!(app.groups.focused(), 1);
        })
        .unwrap();
    let (_, child, input) = open(view, cx).await;
    child
        .update(cx, |_, w, cx| {
            w.resize(size(px(650.), px(440.)));
            input.update(cx, |state, cx| {
                state.replace_all("recovered 🌿 text", w, cx);
                state.set_selected_range(0..9, cx);
            });
        })
        .unwrap();
    for _ in 0..100 {
        if child
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                (f32::from(w.viewport_size().width) - 650.).abs() < 3.
            })
            .unwrap()
        {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    let expected = child.update(cx, |_, w, _| w.viewport_size()).unwrap();
    assert!((f32::from(expected.width) - 650.).abs() < 3.);
    let project = owner
        .update_in(cx, |app, w, cx| {
            app.focus_group_at(0, w, cx);
            app.assert_recovery_draft(file, Some("recovered 🌿 text"));
            assert!(app.detached_tab(app.groups.selected(1).unwrap()));
            assert!(app.prepare_detached_quit(w, cx));
            app.finish_session(false).unwrap();
            app.session.take();
            app.detached.release(cx);
            app.workspace.project.clone()
        })
        .unwrap();
    assert!(child.update(cx, |_, _, _| ()).is_err());
    let reopen = |cx: &mut AsyncApp| {
        let launch = Launch {
            project: project.clone(),
            files: vec![],
            extensions: vec![],
            disable_extensions: true,
        };
        cx.update(|cx| {
            gpui_kit::open_window(
                WindowOptions {
                    show: cfg!(windows),
                    focus: false,
                    ..Default::default()
                },
                cx,
                move |w, cx| cx.new(|cx| Workbench::new(launch, w, cx)),
            )
        })
    };
    let (second, recovered) = reopen(cx).await.unwrap();
    let (_, restored, editor) = attached(&recovered, cx).await;
    assert_ne!(restored.window_id(), child.window_id());
    restored
        .update(cx, |_, w, cx| {
            assert_eq!(editor.read(cx).value().as_ref(), "recovered 🌿 text");
            assert_eq!(editor.read(cx).selected_range(), 0..9);
            let actual = w.viewport_size();
            assert!(
                (f32::from(expected.width - actual.width)).abs() < 3.,
                "{expected:?} {actual:?}"
            );
            assert!(
                (f32::from(expected.height - actual.height)).abs() < 3.,
                "{expected:?} {actual:?}"
            );
        })
        .unwrap();
    recovered
        .downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.groups.focused(), 0);
            assert!(!app.detached_tab(app.active));
            assert!(app.detached_tab(app.groups.selected(1).unwrap()));
            app.assert_recovery_draft(file, Some("recovered 🌿 text"));
            app.editor_layout_command("workbench.action.editorLayoutSingle", &Value::Null, w, cx)
                .unwrap();
            assert_eq!(app.groups.len(), 1);
            assert_eq!(app.tabs.len(), 2);
            assert!(app.prepare_detached_quit(w, cx));
            // A dirty prompt in the owner can take focus from the child.
            let prior = app.detached.focused();
            app.detached.windows[0].active = false;
            app.finish_session_with_focus(false, prior).unwrap();
            app.session.take();
            app.detached.release(cx);
        })
        .unwrap();
    second.update(cx, |_, w, _| w.remove_window()).unwrap();
    let (joined_window, joined) = reopen(cx).await.unwrap();
    let (_, _, joined_editor) = attached(&joined, cx).await;
    joined
        .downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.groups.len(), 1);
            assert_eq!(app.tabs.len(), 2);
            assert_eq!(
                (0..app.tabs.len()).filter(|&i| app.detached_tab(i)).count(),
                1
            );
            assert!(!app.detached_tab(app.active));
            assert_eq!(joined_editor.read(cx).selected_range(), 0..9);
            app.assert_recovery_draft(file, Some("recovered 🌿 text"));
            app.command(&Cmd(RETURN), w, cx);
            assert!(!app.detached.busy());
            assert_eq!(app.tabs.len(), 1);
            app.finish_session(false).unwrap();
            app.session.take();
        })
        .unwrap();
    joined_window
        .update(cx, |_, w, _| w.remove_window())
        .unwrap();
    let (third, returned) = reopen(cx).await.unwrap();
    returned.read_with(cx, |app, _| {
        assert!(!app.detached.busy());
        assert_eq!(app.groups.focused(), 0);
        app.assert_recovery_draft(file, Some("recovered 🌿 text"));
        app.finish_session(true).unwrap();
    });
    third.update(cx, |_, w, _| w.remove_window()).unwrap();
    assert_eq!(std::fs::read_to_string(file).unwrap(), original);
    println!(
        "Verified separate window restoration, saved size, split focus, dirty text, selection and explicit return across native workbenches."
    );
}

async fn exercise_splits(
    view: &Entity<Workbench>,
    file: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    press: impl Fn(AnyWindowHandle, &'static str, &mut AsyncApp),
) {
    let owner = view.downgrade();
    let (left, right) = owner
        .update_in(cx, |app, w, cx| {
            // The previous conflict left an untitled recovery editor active.
            let index = app.index(file).unwrap();
            app.activate(index, w, cx);
            let left = app.tabs[index].tab_id();
            app.tabs[index]
                .editor()
                .unwrap()
                .update(cx, |s, cx| s.set_selected_range(1..3, cx));
            app.split_editor("workbench.action.splitEditorRight", w, cx);
            let right = app.tabs[app.active].tab_id();
            app.tabs[app.active]
                .editor()
                .unwrap()
                .update(cx, |s, cx| s.set_selected_range(0..0, cx));
            app.focus_group_at(0, w, cx);
            let ix = app.groups.selected(1).unwrap();
            assert!(matches!(app.tabs[ix], Tab::Linked(_)));
            assert!(app.detachable_file(ix));
            // A context menu can move an inactive, read-only projection.
            app.tab_action(&tabs::TabAction::Window(right.clone(), MOVE), w, cx);
            (left, right)
        })
        .unwrap();
    let (_, child, input) = attached(view, cx).await;
    draw(cx, "");
    owner
        .update_in(cx, |app, w, cx| {
            assert!(app.detached_tab(app.active));
            app.focus_group_at(0, w, cx);
            assert_eq!(app.tabs[app.active].tab_id(), left);
            assert!(!app.detached_tab(app.active));
            assert!(app.detached_tab(app.groups.selected(1).unwrap()));
            assert_eq!(input.read(cx).selected_range(), 0..0);
            assert_eq!(
                app.tabs[app.active]
                    .editor()
                    .unwrap()
                    .read(cx)
                    .selected_range(),
                1..3
            );
        })
        .unwrap();
    child
        .update(cx, |_, w, cx| {
            input.update(cx, |s, cx| s.replace_text_in_range(None, "🦀", w, cx));
        })
        .unwrap();
    owner
        .update_in(cx, |app, w, cx| {
            let doc = app.tabs[app.active].doc().unwrap();
            assert_eq!(doc.text.as_ref(), "🦀external edit");
            assert_eq!(doc.editor.read(cx).selected_range(), 5..7);
            assert_eq!(input.read(cx).selected_range(), 4..4);
            app.assert_recovery_draft(file, Some("🦀external edit"));
            // An incoming sibling edit must move the detached caret and leave
            // the sibling at the end of its own insertion.
            doc.editor.update(cx, |s, cx| {
                s.set_selected_range(0..0, cx);
                s.replace_text_in_range(None, "prefix ", w, cx);
            });
            app.changed(app.active, w, cx);
        })
        .unwrap();
    child
        .update(cx, |_, w, cx| {
            assert_eq!(input.read(cx).value().as_ref(), "prefix 🦀external edit");
            assert_eq!(input.read(cx).selected_range(), 11..11);
            input.update(cx, |s, cx| {
                s.replace_and_mark_text_in_range(None, "文", Some(1..1), w, cx)
            });
        })
        .unwrap();
    owner
        .update_in(cx, |app, w, cx| {
            assert!(app.detached_unsynced(app.active, cx));
            assert!(app.detached_unsynced(app.groups.selected(1).unwrap(), cx));
            assert!(app.save(app.active, None, w, cx).is_err());
            assert!(!app.close_tabs(std::slice::from_ref(&left), false, w, cx));
            app.assert_recovery_draft(file, Some("prefix 🦀external edit"));
        })
        .unwrap();
    assert_eq!(std::fs::read_to_string(file).unwrap(), "draft 😀文");
    child
        .update(cx, |_, w, cx| {
            input.update(cx, |s, cx| s.unmark_text(w, cx));
        })
        .unwrap();
    press(child, "cmd-s", cx);
    assert_eq!(
        std::fs::read_to_string(file).unwrap(),
        "prefix 🦀文external edit"
    );
    view.read_with(cx, |app, cx| {
        app.assert_recovery_draft(file, None);
        assert_eq!(app.tabs[app.active].tab_id(), left);
        assert_eq!(
            app.tabs[app.active]
                .editor()
                .unwrap()
                .read(cx)
                .selected_range(),
            7..7
        );
        assert!(!app.tabs[app.active].dirty());
        assert!(!app.tabs[app.groups.selected(1).unwrap()].dirty());
    });
    press(child, "cmd-w", cx);
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        assert!(!app.detached.busy());
        assert_eq!(app.groups.focused(), 1);
        assert_eq!(app.tabs[app.active].tab_id(), right);
        assert_eq!(
            app.tabs[app.active]
                .editor()
                .unwrap()
                .read(cx)
                .selected_range(),
            14..14
        );
        let sibling = &app.tabs[app.groups.selected(0).unwrap()];
        assert_eq!(sibling.tab_id(), left);
        assert_eq!(sibling.editor().unwrap().read(cx).selected_range(), 7..7);
    });

    // Merging the groups must not discard the placeholder or destroy
    // the peer while it still owns input. On return there is one tab.
    let (_, child, input) = open(view, cx).await;
    owner
        .update_in(cx, |app, w, cx| {
            app.focus_group_at(0, w, cx);
            app.editor_layout_command("workbench.action.editorLayoutSingle", &Value::Null, w, cx)
                .unwrap();
            assert_eq!(app.groups.len(), 1);
            let slot = app.detached.links[0].slot(app).unwrap();
            assert_eq!(app.tabs[slot].tab_id(), right);
            assert_eq!(app.tabs[app.active].tab_id(), left);
        })
        .unwrap();
    child
        .update(cx, |_, w, cx| {
            input.update(cx, |s, cx| s.replace_text_in_range(None, "!", w, cx));
        })
        .unwrap();
    press(child, "cmd-w", cx);
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert!(!app.detached.busy());
        assert_eq!(app.tabs[app.active].tab_id(), right);
        assert_eq!(
            app.tabs.iter().filter(|t| t.path() == Some(file)).count(),
            1
        );
        app.assert_recovery_draft(file, Some("prefix 🦀文!external edit"));
    });
}
