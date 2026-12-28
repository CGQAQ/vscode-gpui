//! The modified side of a comparison can be a file that an extension keeps,
//! such as the change that an assistant proposes. People edit it there before
//! they accept it.
use super::*;
use gpui::AsyncApp;

const RIGHT: &str = "one\ntwo is new\nthree\nfour\nfive\n";

pub(super) fn launch(root: &Path) -> Launch {
    fs::write(root.join("notes.txt"), "one\ntwo\nthree\nfour\n").unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![root.to_owned()]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("host/test/proposal-fixture")],
    }
}

fn proposal(app: &Workbench) -> Option<(usize, &diff::DiffEditor)> {
    app.tabs.iter().enumerate().find_map(|(ix, tab)| match tab {
        Tab::Diff(diff, _) => Some((ix, &**diff)),
        _ => None,
    })
}

/// The text of the extension, while the user is in it.
fn typed(app: &Workbench) -> Option<&Document> {
    match app.tabs.get(app.active) {
        Some(Tab::Virtual(doc)) if app.groups.is_inner(app.active) => Some(doc),
        _ => None,
    }
}

fn buttons(app: &Workbench, cx: &App) -> Vec<String> {
    let actions = app.editor_title_actions(900., 0, cx);
    let own = |title: &String| title.ends_with("Proposal");
    actions.into_iter().map(|a| a.title).filter(own).collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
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
    let file = workspace::canonicalize(root.join("notes.txt")).unwrap();
    let send = |cx: &mut AsyncApp, id: &str, args: Value| {
        let message = json!({"type":"command", "id":format!("proposal.{id}"), "args":args});
        view.read_with(cx, |app, _| app.send(message));
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let keys = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
    };
    // What the extension says next.
    let heard = std::cell::Cell::new(0);
    macro_rules! says {
        ($start:expr) => {{
            let start: &str = $start;
            let from = heard.get();
            wait_for!(|app: &Workbench, _: &App| {
                app.output
                    .iter()
                    .skip(from)
                    .any(|line| line.contains(start))
            });
            view.read_with(cx, |app, _| {
                let line = app
                    .output
                    .iter()
                    .skip(from)
                    .find(|line| line.contains(start));
                let line = line.unwrap();
                heard.set(app.output.len());
                let text = &line[line.find(['{', '"']).expect("an answer")..];
                serde_json::from_str::<Value>(text).unwrap()
            })
        }};
    }
    macro_rules! report {
        () => {{
            send(cx, "report", json!([file]));
            says!(r#""visible":"#)
        }};
    }
    let show = |cx: &mut AsyncApp, text: &str, options: Value| {
        send(cx, "show", json!([file, text, options]));
    };
    macro_rules! compared {
        () => {
            wait_for!(|app: &Workbench, _: &App| {
                let Some((_, diff)) = proposal(app) else {
                    return false;
                };
                let doc = app.virtual_editor(&diff.modified);
                doc.is_some_and(|doc| diff.compared_with(doc.version, !doc.dirty()))
            });
            draw(cx, "");
        };
    }
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("test.proposal-fixture"));
    run(cx, "sidebar");
    view.update(cx, |app, cx| {
        let solid = json!("solid");
        app.write_preference(false, "editor.cursorBlinking", solid, cx)
            .unwrap();
        app.apply_settings(cx);
    });

    // The editor of the proposal is inside of the comparison.
    show(cx, RIGHT, Value::Null);
    wait_for!(|app: &Workbench, cx: &App| typed(app).is_some() && buttons(app, cx).len() == 2);
    compared!();
    draw(cx, "proposal");
    view.read_with(cx, |app, cx| {
        let (ix, diff) = proposal(app).unwrap();
        assert_eq!(typed(app).unwrap().text, RIGHT);
        assert_eq!(buttons(app, cx), ["Accept Proposal", "Reject Proposal"]);
        assert_eq!(diff.shown().changes, 2);
        assert!(!app.has_changes(ix));
        // The strip has only the comparison.
        assert!(!app.groups.indices(0).contains(&app.active));
    });
    let state = report!();
    assert_eq!(state["text"], RIGHT);
    assert_eq!(
        (&state["dirty"], &state["same"]),
        (&json!(false), &json!(true))
    );
    assert_eq!(state["tab"], json!([false, true]));
    assert_eq!(state["visible"], json!(["_test_proposal", "file"]));
    assert_eq!(state["log"], json!(["open"]));

    // Typing changes the comparison and what the extension knows.
    keys(
        cx,
        &[
            "ctrl-home",
            "down",
            "end",
            "space",
            "b",
            "y",
            "space",
            "h",
            "a",
            "n",
            "d",
        ],
    );
    wait_for!(|app: &Workbench, _: &App| {
        typed(app).is_some_and(|doc| doc.dirty() && doc.text.contains("two is new by hand\n"))
    });
    compared!();
    draw(cx, "proposal-typed");
    view.read_with(cx, |app, cx| {
        assert!(app.has_changes(proposal(app).unwrap().0));
        assert_eq!(buttons(app, cx).len(), 2);
    });
    let state = report!();
    assert_eq!(state["text"], RIGHT.replace("new", "new by hand"));
    assert_eq!((&state["dirty"], &state["line"]), (&json!(true), &json!(1)));
    assert_eq!(state["tab"], json!([true, true]));
    // The extension edits it too, and undo takes back both.
    send(cx, "edit", json!([file, 2, "well, "]));
    assert_eq!(
        says!("applied"),
        json!({"applied":true, "text":"well, three"})
    );
    compared!();
    run(cx, "undo");
    wait_for!(|app: &Workbench, _: &App| {
        typed(app).is_some_and(|doc| doc.text.contains("by hand\nthree\n"))
    });

    // Accepting saves the text of the user into the file system of the
    // extension and closes the comparison without a question.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let actions = app.editor_title_actions(900., 0, cx);
            let accept = actions.iter().find(|a| a.title == "Accept Proposal");
            let command = accept.unwrap().command.pick(Default::default());
            app.run_editor_title(command.unwrap(), w, cx);
        })
        .unwrap();
    let state = says!("accepted");
    assert_eq!(state["accepted"], RIGHT.replace("new", "new by hand"));
    assert_eq!(
        (&state["edited"], &state["saved"]),
        (&json!(true), &json!(true))
    );
    wait_for!(|app: &Workbench, _: &App| {
        let is_text = |tab: &Tab| matches!(tab, Tab::Virtual(_));
        proposal(app).is_none() && !app.tabs.iter().any(is_text)
    });
    let state = report!();
    assert_eq!(
        (&state["text"], &state["visible"]),
        (&Value::Null, &json!([]))
    );
    assert_eq!(state["log"], json!(["write notes.txt", "save", "close"]));

    // A change can go back to the original, and Save writes the rest.
    show(cx, RIGHT, Value::Null);
    wait_for!(|app: &Workbench, cx: &App| typed(app).is_some() && buttons(app, cx).len() == 2);
    compared!();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let version = proposal(app).unwrap().1.version;
            app.revert_comparison_change(version, 0, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        typed(app).is_some_and(|doc| doc.text.starts_with("one\ntwo\nthree\n"))
    });
    compared!();
    draw(cx, "proposal-reverted");
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| typed(app).is_some_and(|doc| !doc.dirty()));
    let state = report!();
    assert_eq!(state["text"], "one\ntwo\nthree\nfour\nfive\n");
    assert_eq!(state["log"], json!(["open", "write notes.txt", "save"]));
    // The extension can propose something else.
    send(
        cx,
        "replace",
        json!([file, "one\ntwo\nthree\nfour\nsix\nseven\n"]),
    );
    wait_for!(|app: &Workbench, _: &App| {
        typed(app).is_some_and(|doc| doc.text.ends_with("six\nseven\n") && !doc.dirty())
    });
    compared!();
    // The same proposal again stays in its tab.
    show(cx, RIGHT, Value::Null);
    says!("shown");
    wait_for!(|app: &Workbench, _: &App| typed(app).is_some_and(|doc| doc.text == RIGHT));
    compared!();
    view.read_with(cx, |app, _| {
        let comparisons = app.tabs.iter().filter(|tab| matches!(tab, Tab::Diff(..)));
        assert_eq!(comparisons.count(), 1);
        assert_eq!(proposal(app).unwrap().1.shown().changes, 2);
    });

    // Closing with changes asks, as for any other text.
    keys(cx, &["ctrl-home", "x"]);
    wait_for!(|app: &Workbench, _: &App| typed(app).is_some_and(|doc| doc.dirty()));
    cx.update(|cx| {
        answers::expect(
            cx,
            "Do you want to save the changes you made to notes.txt?",
            "Don't Save",
        )
    });
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| proposal(app).is_none());
    cx.update(|cx| answers::done(cx));
    let state = report!();
    assert_eq!(state["text"], Value::Null);
    assert_eq!(state["log"], json!(["close"]));

    // The original is a file here. The user can type there and come back.
    show(cx, RIGHT, Value::Null);
    wait_for!(|app: &Workbench, cx: &App| typed(app).is_some() && buttons(app, cx).len() == 2);
    compared!();
    keys(cx, &["ctrl-home", "x"]);
    run(cx, diff::commands::SWITCH);
    wait_for!(|app: &Workbench, _: &App| {
        let tab = app.tabs.get(app.active);
        matches!(tab, Some(Tab::Doc(doc)) if doc.path.as_ref() == Some(&file))
    });
    keys(cx, &["ctrl-home", "y"]);
    draw(cx, "proposal-original");
    let state = report!();
    assert_eq!(state["text"], format!("x{RIGHT}"));
    assert_eq!(
        (&state["dirty"], &state["active"]),
        (&json!(true), &json!("file"))
    );
    run(cx, diff::commands::SWITCH);
    wait_for!(|app: &Workbench, _: &App| typed(app).is_some_and(|doc| doc.dirty()));
    run(cx, "undo");
    wait_for!(|app: &Workbench, _: &App| {
        typed(app).is_some_and(|doc| doc.text == RIGHT && !doc.dirty())
    });
    run(cx, diff::commands::SWITCH);
    run(cx, "undo");
    run(cx, diff::commands::SWITCH);
    wait_for!(|app: &Workbench, _: &App| {
        let (ix, _) = proposal(app).unwrap();
        typed(app).is_some() && !app.has_changes(ix)
    });
    compared!();

    // In a tab of its own it keeps what was typed, and the comparison shows it.
    keys(cx, &["ctrl-home", "z"]);
    wait_for!(|app: &Workbench, _: &App| typed(app).is_some_and(|doc| doc.dirty()));
    send(cx, "open", json!([file, {}]));
    let opened = json!({"opened":format!("z{RIGHT}"), "same":true});
    assert_eq!(says!("opened"), opened);
    wait_for!(|app: &Workbench, _: &App| {
        let is_text = matches!(app.front_tab(), Some(Tab::Virtual(_)));
        is_text && !app.groups.is_inner(app.active) && app.groups.indices(0).len() == 2
    });
    draw(cx, "proposal-own-tab");
    view.read_with(cx, |app, _| {
        let (ix, diff) = proposal(app).unwrap();
        assert!(!app.has_changes(ix) && !diff.types_modified());
    });
    // One that is open already stays where it is.
    run(cx, "undo");
    show(cx, RIGHT, Value::Null);
    says!("shown");
    wait_for!(|app: &Workbench, _: &App| {
        let Some((ix, diff)) = proposal(app) else {
            return false;
        };
        app.front_index() == ix && !diff.types_modified() && diff.shown().changes == 2
    });
    key(cx, "q");
    let state = report!();
    assert_eq!(
        (&state["text"], &state["dirty"]),
        (&json!(RIGHT), &json!(false))
    );
    run(cx, "workbench.action.closeAllEditors");
    wait_for!(|app: &Workbench, _: &App| app.tabs.is_empty() || proposal(app).is_none());
    report!();

    // One in the background has its text at once, too.
    show(cx, RIGHT, json!({"viewColumn":2, "preserveFocus":true}));
    says!("shown");
    send(cx, "edit", json!([file, 0, "zero and "]));
    assert_eq!(
        says!("applied"),
        json!({"applied":true, "text":"zero and one"})
    );
    compared!();
    draw(cx, "proposal-beside");
    view.read_with(cx, |app, _| {
        let (ix, _) = proposal(app).unwrap();
        assert!(app.has_changes(ix) && app.groups.len() == 2);
    });
    println!(
        "Verified an extension's file in a comparison: typing, its edits, undo, reverting, saving, accepting, new contents, closing, the original side, a tab of its own and one beside the editor."
    );
}
