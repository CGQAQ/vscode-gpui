//! The Comments view, and commands for many threads at once: filtering,
//! sorting, keys, collapsing with and without a question, and hiding.
use super::*;
use crate::workbench::comment_threads::{self as threads, Pick, Row};
use gpui::AsyncApp;
use host::review_comments::{Key, Thread};

const APP: &str =
    "const rate = 3;\nlet value = 0;\nfor (const item of items) {\n  value += item.price;\n}\n";

pub(super) fn launch(root: &Path) -> Launch {
    let filler: String = (6..80).map(|line| format!("call({line});\n")).collect();
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(root.join("src/app.js"), format!("{APP}{filler}")).unwrap();
    fs::write(root.join("notes.md"), "Notes\n\nNothing yet.\n").unwrap();
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![root.join("notes.md").into(), root.join("src/app.js").into()],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/comments-view-fixture"),
        ],
    }
}

fn thread(app: &Workbench, key: Key) -> &Thread {
    app.comments.thread(key).unwrap()
}

/// The rows of the view, as short text.
fn rows(app: &Workbench) -> Vec<String> {
    (app.comments.list.rows.iter())
        .map(|row| match row {
            Row::File { first, .. } => threads::file_name(thread(app, *first)),
            Row::Thread(key) => {
                let note = &thread(app, *key).comments[0];
                format!("  {}: {}", note.author, note.body)
            }
            Row::Replies(key) => format!("  +{}", thread(app, *key).comments.len() - 1),
        })
        .collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    cx.update(answers::install);
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap()
        });
    };
    let find = |cx: &mut AsyncApp, text: &str| {
        view.read_with(cx, |app, _| {
            let threads = app.comments.data.threads.iter();
            let mut found = threads.filter(|t| t.comments[0].body.contains(text));
            found.next().unwrap().key()
        })
    };
    let open = |app: &Workbench| -> Vec<Key> {
        let threads = app.comments.data.threads.iter();
        threads.filter(|t| t.expanded).map(Thread::key).collect()
    };
    let editor = |app: &Workbench| app.tabs[app.active].editor().unwrap().clone();
    // The rows that the threads of the active editor take.
    let blocks = |app: &Workbench, cx: &App| app.comment_blocks(&editor(app), cx);

    // Opening a file with comments opens the view. Files come first, then
    // their threads by line.
    wait_for!(|app: &Workbench, _: &App| app.comments.list.total == 4);
    let all = [
        "notes.md",
        "  Ada: Add a title.",
        "  +5",
        "app.js",
        "  Ada: Please **rename** this value.",
        "  +2",
        "  Lin: Fixed with the last change.",
        "  Bo: Is this still used?",
    ];
    wait_for!(|app: &Workbench, _: &App| app.bottom_visible && app.bottom == Bottom::Comments);
    view.read_with(cx, |app, cx| {
        assert_eq!(rows(app), all);
        assert!(app.comment_command_available(threads::EXPAND_ALL, cx));
        assert!(!app.comment_command_available(threads::COLLAPSE_VISIBLE, cx));
    });
    let [rename, fixed, used, title] =
        ["rename", "Fixed", "still used", "Add a title"].map(|text| find(cx, text));
    draw(cx, "comments-view");

    // The keys walk over the replies, close files and open a thread.
    command(cx, "workbench.panel.comments");
    for step in ["end", "up", "up"] {
        key(cx, step);
    }
    view.read_with(cx, |app, _| {
        assert_eq!(app.comments.list.selected, Some(Pick::Thread(rename)))
    });
    for step in ["left", "left"] {
        key(cx, step);
    }
    view.read_with(cx, |app, _| assert_eq!(rows(app), all[..4]));
    // So do the commands of all lists.
    for id in [
        "list.expand",
        "list.focusLast",
        "list.focusParent",
        "list.collapseAll",
    ] {
        command(cx, id);
    }
    view.read_with(cx, |app, _| assert_eq!(rows(app), ["notes.md", "app.js"]));
    for id in ["list.focusFirst", "list.expand", "list.focusLast"] {
        command(cx, id);
    }
    for step in ["right", "end", "enter"] {
        key(cx, step);
    }
    wait_for!(|app: &Workbench, cx: &App| {
        thread(app, used).expanded
            && app.comments.focused == Some(used)
            && editor(app).read(cx).cursor_position().line == 60
    });
    draw(cx, "comments-thread");

    // The filter finds text, authors and replies. Escape clears it.
    command(cx, threads::FILTER);
    for letter in ["l", "i", "n"] {
        key(cx, letter);
    }
    wait_for!(|app: &Workbench, _: &App| app.comments.list.shown == 3);
    key(cx, "backspace");
    for letter in ["n", "backspace", "backspace", "backspace", "b", "o"] {
        key(cx, letter);
    }
    view.read_with(cx, |app, _| {
        assert_eq!(rows(app), ["app.js", "  Bo: Is this still used?"]);
        assert_eq!((app.comments.list.shown, app.comments.list.total), (1, 4));
    });
    draw(cx, "comments-filter");
    // The filter comes back with the window.
    let saved = view.read_with(cx, |app, _| app.saved_session());
    key(cx, "escape");
    view.read_with(cx, |app, _| assert_eq!(rows(app), all));
    let memory: threads::Memory = serde_json::from_value(saved["comments"].clone()).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| app.recall_comments(memory, w, cx))
        .unwrap();
    view.read_with(cx, |app, cx| {
        assert_eq!(app.comments.query.read(cx).value(), "bo");
        assert_eq!(app.comments.list.shown, 1);
    });
    key(cx, "escape");
    view.read_with(cx, |app, _| assert_eq!(rows(app), all));

    // Escape goes on to the list and the editor, and Ctrl+F comes back.
    let focused = |cx: &mut AsyncApp| {
        let window = view.downgrade();
        window
            .update_in(cx, |app, w, cx| {
                let comments = &app.comments;
                (
                    comments.query.focus_handle(cx).is_focused(w),
                    comments.focus.is_focused(w),
                    editor(app).focus_handle(cx).is_focused(w),
                )
            })
            .unwrap()
    };
    key(cx, "escape");
    assert_eq!(focused(cx), (false, true, false));
    key(cx, "cmd-f");
    assert_eq!(focused(cx), (true, false, false));
    key(cx, "down");
    assert_eq!(focused(cx), (false, true, false));
    key(cx, "escape");
    assert_eq!(focused(cx), (false, false, true));

    // Threads without a state stay when both states are hidden.
    command(cx, threads::RESOLVED);
    view.read_with(cx, |app, _| {
        assert_eq!(rows(app)[..6], all[..6]);
        assert_eq!(rows(app)[6], all[7]);
    });
    command(cx, threads::UNRESOLVED);
    view.read_with(cx, |app, _| assert_eq!(rows(app), all[..3]));
    command(cx, threads::UNRESOLVED);
    command(cx, threads::RESOLVED);
    command(cx, threads::BY_TIME);
    view.read_with(cx, |app, _| {
        let newest = [
            all[0], all[1], all[2], all[3], all[7], all[4], all[5], all[6],
        ];
        assert_eq!(rows(app), newest);
        // The order stays with the window.
        let saved = app.saved_session();
        assert_eq!(
            saved["comments"],
            json!({"filter": "", "hideResolved": false,
            "hideUnresolved": false, "newest": true})
        );
    });
    command(cx, threads::BY_PLACE);

    // A click on the first file closes it, and the button closes the others.
    draw(cx, "");
    let (x, y) = view.read_with(cx, |app, cx| {
        let area = editor(app).read(cx).input_bounds();
        (f32::from(area.left()) + 60., f32::from(area.bottom()))
    });
    click(cx, x, y + 35. + 45.);
    view.read_with(cx, |app, _| assert_eq!(rows(app).len(), 6));
    command(cx, threads::COLLAPSE);
    view.read_with(cx, |app, _| assert_eq!(rows(app), ["notes.md", "app.js"]));
    command(cx, threads::EXPAND);
    view.read_with(cx, |app, _| assert_eq!(rows(app), all));

    // Reply writes into the thread that is chosen, which opens.
    view.update(cx, |app, _| {
        app.comments.list.selected = Some(Pick::Thread(rename));
    });
    draw(cx, "comments-reply-button");
    command(cx, threads::REPLY);
    wait_for!(|app: &Workbench, _: &App| {
        thread(app, rename).expanded && app.comments.focused == Some(rename)
    });
    draw(cx, "");
    let form = view.downgrade().update_in(cx, |app, w, cx| {
        let input = app.comments.forms.get(&(rename.0, rename.1, None));
        input.is_some_and(|input| input.focus_handle(cx).is_focused(w))
    });
    assert!(form.unwrap());
    command(cx, threads::COLLAPSE_ALL);
    wait_for!(|app: &Workbench, _: &App| open(app).is_empty());

    // Many threads at once.
    command(cx, threads::EXPAND_ALL);
    wait_for!(|app: &Workbench, _: &App| open(app).len() == 4);
    command(cx, threads::EXPAND_UNRESOLVED);
    wait_for!(|app: &Workbench, _: &App| open(app) == [rename, used]);
    let top = Pos {
        line: 0,
        character: 5,
    };
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.set_selection(app.active, top, top, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "comments-unresolved");
    let text = |app: &Workbench, cx: &App| editor(app).read(cx).value().to_string();
    let before = view.read_with(cx, text);
    // The key only collapses what the editor shows.
    let hide = if cfg!(windows) {
        "alt-backspace"
    } else {
        "cmd-escape"
    };
    key(cx, hide);
    wait_for!(|app: &Workbench, _: &App| open(app) == [used]);
    assert_eq!(view.read_with(cx, text), before);
    command(cx, threads::COLLAPSE_ALL);
    wait_for!(|app: &Workbench, _: &App| open(app).is_empty());

    // Without coverage the key goes from one thread to the next.
    key(cx, "alt-f9");
    wait_for!(
        |app: &Workbench, _: &App| app.comments.focused == Some(rename) && open(app) == [rename]
    );
    key(cx, "alt-f9");
    wait_for!(|app: &Workbench, _: &App| app.comments.focused == Some(fixed));
    command(cx, threads::COLLAPSE_ALL);
    wait_for!(|app: &Workbench, _: &App| open(app).is_empty());

    // Text that was not sent is kept until the user agrees to lose it.
    let reply = |app: &Workbench, cx: &App, thread: Key| {
        let input = app.comments.forms.get(&(thread.0, thread.1, None));
        input.map(|input| input.read(cx).value().to_string())
    };
    let write = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let input = app.comments.forms[&(rename.0, rename.1, None)].clone();
                w.focus(&input.focus_handle(cx), cx);
            })
            .unwrap();
        key(cx, "h");
    };
    command(cx, "editor.action.previousCommentThreadAction");
    wait_for!(|app: &Workbench, cx: &App| reply(app, cx, rename).is_some()
        && app.comments.focused == Some(rename));
    write(cx);
    draw(cx, "comments-reply");
    let ask = |cx: &mut AsyncApp, button| {
        cx.update(|cx| answers::expect(cx, threads::QUESTION, button));
    };
    let asked = |_: &Workbench, cx: &App| answers::done(cx);
    ask(cx, "Cancel");
    key(cx, "escape");
    wait_for!(asked);
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        assert_eq!(open(app), [rename]);
        assert_eq!(reply(app, cx, rename).as_deref(), Some("h"));
    });
    ask(cx, "Discard");
    command(cx, threads::COLLAPSE_ALL);
    wait_for!(|app: &Workbench, cx: &App| asked(app, cx) && open(app).is_empty());
    // A thread that was never sent goes away, and only asks if it has text.
    for text in [None, Some("h")] {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.set_selection(app.active, top, top, cx);
                app.focus_editor(w, cx);
            })
            .unwrap();
        wait_for!(|app: &Workbench, cx: &App| app.can_comment(false, cx));
        command(cx, "workbench.action.addComment");
        wait_for!(|app: &Workbench, _: &App| {
            let draft = app
                .comments
                .focused
                .and_then(|key| app.comments.thread(key));
            draft.is_some_and(|t| t.draft && t.expanded)
        });
        if let Some(text) = text {
            key(cx, text);
            ask(cx, "Discard");
        }
        key(cx, "escape");
        wait_for!(|app: &Workbench, cx: &App| {
            asked(app, cx) && app.comments.data.threads.len() == 4
        });
    }
    command(cx, threads::EXPAND_ALL);
    wait_for!(|app: &Workbench, cx: &App| {
        open(app).len() == 4 && reply(app, cx, rename).as_deref() == Some("")
    });
    write(cx);
    ask(cx, "Discard and Don’t Ask Again");
    command(cx, threads::COLLAPSE_ALL);
    wait_for!(|app: &Workbench, cx: &App| {
        asked(app, cx)
            && open(app).is_empty()
            && app.settings.user["comments.thread.confirmOnCollapse"] == "never"
    });
    // Now nothing asks, and the text is still there afterwards.
    command(cx, threads::EXPAND_ALL);
    wait_for!(|app: &Workbench, cx: &App| {
        open(app).len() == 4 && reply(app, cx, rename).as_deref() == Some("")
    });
    write(cx);
    command(cx, threads::COLLAPSE_ALL);
    wait_for!(|app: &Workbench, _: &App| open(app).is_empty());
    view.read_with(cx, |app, cx| {
        assert_eq!(reply(app, cx, rename).as_deref(), Some("h"));
    });

    // Hiding comments leaves them in the view, and opening one shows all.
    command(cx, threads::EXPAND_UNRESOLVED);
    wait_for!(|app: &Workbench, cx: &App| blocks(app, cx).len() == 2);
    command(cx, threads::TOGGLE);
    let hidden = |app: &Workbench, cx: &App| {
        !app.commenting()
            && blocks(app, cx).is_empty()
            && app.review_gutter_rows(&editor(app), cx).is_none()
    };
    view.read_with(cx, |app, cx| {
        assert!(hidden(app, cx) && !app.can_comment(false, cx));
        assert_eq!(rows(app), all);
    });
    draw(cx, "comments-hidden");
    command(cx, threads::TOGGLE);
    view.read_with(cx, |app, cx| assert_eq!(blocks(app, cx).len(), 2));
    set(cx, "comments.visible", json!(false));
    wait_for!(hidden);
    command(cx, "editor.action.nextCommentThreadAction");
    wait_for!(|app: &Workbench, cx: &App| !blocks(app, cx).is_empty());
    set(cx, "comments.visible", json!(true));
    // Zen Mode has no comments until they are wanted.
    command(cx, zen::TOGGLE);
    wait_for!(hidden);
    command(cx, threads::TOGGLE);
    view.read_with(cx, |app, cx| assert!(!blocks(app, cx).is_empty()));
    command(cx, zen::TOGGLE);
    command(cx, zen::TOGGLE);
    wait_for!(hidden);
    command(cx, zen::TOGGLE);
    view.read_with(cx, |app, _| assert!(app.commenting()));

    // A long discussion scrolls, or takes the room that it needs.
    command(cx, threads::COLLAPSE_ALL);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_comment_row(Pick::Thread(title), w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, cx: &App| {
        app.comments.focused == Some(title) && blocks(app, cx).len() == 1
    });
    command(cx, "workbench.action.closePanel");
    let hidden_part = |app: &Workbench| f32::from(app.comments.scroll[&title].max_offset().y);
    draw(cx, "comments-scroll");
    let (low, rest) = view.read_with(cx, |app, cx| (blocks(app, cx)[0].1, hidden_part(app)));
    assert!(rest > 20., "{rest}");
    set(cx, "comments.maxHeight", json!(false));
    for _ in 0..4 {
        draw(cx, "");
    }
    draw(cx, "comments-expanded");
    view.read_with(cx, |app, cx| {
        let high = blocks(app, cx)[0].1;
        assert!(high > low, "{low} {high}");
        assert!(hidden_part(app) < 1., "{}", hidden_part(app));
    });

    // The older setting says when the view opens by itself.
    let restart = |cx: &mut AsyncApp, setting: &str| {
        set(cx, "comments.openPanel", json!(setting));
        view.update(cx, |app, cx| {
            app.execute("discuss.stop");
            app.bottom_visible = false;
            app.comments.opened = false;
            cx.notify();
        });
    };
    restart(cx, "neverOpen");
    wait_for!(|app: &Workbench, _: &App| app.comments.data.controllers.is_empty());
    view.read_with(cx, |app, _| app.execute("discuss.start"));
    wait_for!(|app: &Workbench, _: &App| app.comments.list.total == 4);
    view.read_with(cx, |app, _| assert!(!app.bottom_visible));
    restart(cx, "openOnSessionStart");
    wait_for!(|app: &Workbench, _: &App| app.comments.data.controllers.is_empty());
    draw(cx, "comments-none");
    view.read_with(cx, |app, _| app.execute("discuss.start"));
    wait_for!(|app: &Workbench, _: &App| app.bottom_visible && app.bottom == Bottom::Comments);
    println!(
        "Verified the Comments view with its filter, order and keys, many threads at once, unsent text, the height of threads and hidden comments."
    );
}
