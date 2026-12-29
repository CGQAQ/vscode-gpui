//! Small things that belong together only because nobody had them: brackets of
//! a language with a grammar, editors of extensions for new texts, words in
//! comparisons, and terminals and large videos in other windows.
use super::*;
use crate::workbench::auxiliary;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use editor_windows_probe::picture;
use gpui::{AnyWindowHandle, AsyncApp, point};
use terminal_windows_probe::{drag, drop_at, free, place};

const LOCALES: &str = "editor.wordSegmenterLocales";

/// The second string is code in spite of its name, and `[>` an operator.
const NUT: &str = "( << ) >> )\n'(' note: )\n[> ( # )\n))\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("small");
    fs::create_dir_all(&base).unwrap();
    let write = |name: &str, text: &str| fs::write(base.join(name), text).unwrap();
    write("a.nut", NUT);
    write("old.txt", "これはテストです\n");
    write("new.txt", "これはテストです。\n");
    let clip = include_str!("clip.txt").replace('\n', "");
    fs::write(base.join("clip.webm"), STANDARD.decode(clip).unwrap()).unwrap();
    let profile = root.with_file_name("small-profile");
    fs::create_dir(&profile).unwrap();
    // A shell that keeps no history.
    let shell = match cfg!(windows) {
        true => json!({"path": std::env::var("ComSpec").unwrap(), "args": ["/d", "/q"]}),
        false => json!({"path": "/bin/sh"}),
    };
    let key = |name: &str| {
        let system = match std::env::consts::OS {
            "macos" => "osx",
            other => other,
        };
        format!("terminal.integrated.{name}.{system}")
    };
    let settings = json!({
        (key("defaultProfile")): "Plain",
        (key("profiles")): {"Plain": shell},
    });
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    terminals::profiles::probe::PROFILE.set(profile).unwrap();
    let project = Path::new(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("a.nut").into()],
        extensions: vec![
            project.join("host/test/bracket-fixture"),
            project.join("examples/custom-editors"),
        ],
    }
}

/// Where the brackets of the active text open and close.
fn pairs(app: &Workbench, cx: &App) -> Vec<(usize, Option<usize>)> {
    let editor = app.tabs[app.active].editor().map(Entity::entity_id);
    let found = editor.and_then(|id| app.brackets.of(id));
    let pairs = found.map(|item| item.read(cx).found.pairs.iter());
    pairs
        .into_iter()
        .flatten()
        .map(|pair| {
            (
                pair.open.start,
                pair.close.as_ref().map(|range| range.start),
            )
        })
        .collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let base = workspace::canonicalize(root.with_file_name("small")).unwrap();
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_here(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_here(cx, |app, w, cx| {
                let editor = app.tabs[app.active].editor().unwrap().clone();
                editor.update(cx, |state, cx| state.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };

    // The grammar knows which brackets count, after the first edit as before.
    wait_for!(|app: &Workbench, cx: &App| {
        pairs(app, cx) == [(0, Some(10)), (13, Some(34)), (27, Some(33))]
    });
    draw(cx, "small-rest-brackets");
    write(cx, "<< ( >> ( ) # (\n");
    wait_for!(|app: &Workbench, cx: &App| pairs(app, cx) == [(8, Some(10))]);
    write(cx, NUT);
    wait_for!(|app: &Workbench, cx: &App| pairs(app, cx).len() == 3);

    // A new text gets the page of an extension, and keeps it under a name for
    // which the page is the usual editor.
    run(cx, "new");
    write(cx, "- [ ] First\n- [x] Second\n");
    let (at, key) = view.read_with(cx, |app, _| {
        let key = app.text_key(app.active).unwrap().to_owned();
        assert_eq!(key, Path::new("untitled:Untitled-1"));
        app.send(json!({"type":"openEditor","path":key,"viewType":"sample.tasks"}));
        (app.active, key)
    });
    let page = move |app: &Workbench| match &app.tabs[at] {
        Tab::Custom(page) => page.document.as_ref()?.key().map(Path::to_owned),
        _ => None,
    };
    wait_for!(|app: &Workbench, _: &App| page(app).as_ref() == Some(&key));
    draw(cx, "small-rest-new-text");
    let save = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_here(cx, |app, w, cx| {
                app.save(at, Some(path.clone()), w, cx).unwrap();
            })
            .unwrap();
        path
    };
    let list = save(cx, "list.checklist");
    assert!(fs::read_to_string(&list).unwrap().contains("Second"));
    wait_for!(|app: &Workbench, _: &App| page(app).as_ref() == Some(&list));
    view.read_with(cx, |app, _| assert!(!app.tabs[at].dirty()));
    draw(cx, "small-rest-named-text");
    // Another name has another usual editor.
    save(cx, "list.txt");
    cx.background_executor()
        .timer(Duration::from_millis(700))
        .await;
    draw(cx, "");
    view.read_with(cx, |app, _| assert!(matches!(app.tabs[at], Tab::Doc(_))));

    // Words without spaces between them in a comparison.
    view.update(cx, |app, cx| {
        app.write_preference(false, LOCALES, json!(["ja"]), cx)
            .unwrap();
        app.apply_settings(cx);
        app.read_comparisons_only(true);
        cx.notify();
    });
    view.downgrade()
        .update_here(cx, |app, w, cx| {
            app.compare_files(base.join("old.txt"), base.join("new.txt"), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.compared().is_some());
    let go = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_here(cx, |app, w, cx| {
                assert!(app.editor_command(id, &Value::Null, false, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let column = |app: &Workbench, cx: &App| app.compared().unwrap().cursor(cx).1.character;
    go(cx, "cursorTop");
    // The first ones wait for the words, and keep their order.
    go(cx, "cursorWordEndRight");
    go(cx, "cursorWordEndRight");
    wait_for!(|app: &Workbench, cx: &App| column(app, cx) == 3);
    go(cx, "cursorWordEndRight");
    wait_for!(|app: &Workbench, cx: &App| column(app, cx) == 6);
    go(cx, "cursorWordEndRightSelect");
    wait_for!(|app: &Workbench, cx: &App| {
        app.compared().unwrap().selected_text(cx).1 == "です"
    });
    draw(cx, "small-rest-words");

    // A terminal goes from the list into the editors of another window.
    run(cx, closing::ALL_GROUPS);
    run(cx, auxiliary::EMPTY);
    wait_for!(|app: &Workbench, _: &App| {
        let windows = app.auxiliary_windows();
        windows.first().is_some_and(|found| found.window.is_some())
    });
    let window: AnyWindowHandle =
        view.read_with(cx, |app, _| app.auxiliary_windows()[0].window.unwrap());
    let main = view
        .downgrade()
        .update_here(cx, |app, w, cx| {
            app.focus_group_at(0, w, cx);
            w.window_handle()
        })
        .unwrap();
    run(cx, "terminalNew");
    run(cx, "terminalNew");
    let made = view.read_with(cx, |app, _| app.terminal_ids());
    assert_eq!(made.len(), 2);
    let inside = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let rows = app.terminal_ids();
            let there = (0..app.tabs.len()).filter(|ix| app.window_of_tab(*ix) != groups::MAIN);
            let tabs = there.filter_map(|ix| app.tab_terminal(ix));
            (rows, tabs.collect::<Vec<_>>())
        })
    };
    let row = view.read_with(cx, |app, _| app.terminal_list_area().origin);
    let row = row + point(px(24.), px(33.));
    // The desktop takes nothing.
    let away = point(px(-2000.), px(-2000.));
    drag(cx, main, row, away);
    drop_at(cx, main, away);
    assert_eq!(inside(cx), (made.clone(), vec![]));
    // It opened in front of the other one, and now it is wider.
    let wide = gpui::size(px(1500.), px(620.));
    (window.update(cx, |_, w, _| w.resize(wide))).unwrap();
    while place(cx, window).1.width <= place(cx, main).1.width {
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    picture(cx, window, "small-rest-wide");
    let there = free(cx, window, &[main], true) - place(cx, main).0;
    drag(cx, main, row, there);
    view.read_with(cx, |app, _| assert!(app.drop_target.is_some()));
    picture(cx, window, "small-rest-row-over");
    drop_at(cx, main, there);
    draw(cx, "");
    assert_eq!(inside(cx), (vec![made[0]], vec![made[1]]));
    picture(cx, window, "small-rest-terminal");
    draw(cx, "small-rest-main");

    #[cfg(drawn_pages)]
    video(view, cx, window, &base, &draw).await;
    println!(
        "Verified brackets with a grammar, editors of extensions for new texts, words in a comparison, a terminal that goes into another window, and a large video there."
    );
}

/// The player of a video fills the window that it is in.
#[cfg(drawn_pages)]
async fn video(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    window: AnyWindowHandle,
    base: &Path,
    draw: &impl Fn(&mut AsyncApp, &str),
) {
    let path = base.join("clip.webm");
    window
        .update(cx, |_, w, cx| {
            view.update(cx, |app, cx| {
                // A terminal locks the group that it is the first in.
                app.lock_group(1, false, cx);
                app.focus_group_at(1, w, cx);
                app.open_file(&path, None, w, cx);
            });
        })
        .unwrap();
    let show = |cx: &mut AsyncApp, name: &str| {
        draw(cx, "");
        picture(cx, window, name);
    };
    show(cx, "");
    let ix = view.read_with(cx, |app, _| {
        let ix = app.tabs.iter().position(|tab| matches!(tab, Tab::Image(_)));
        ix.unwrap()
    });
    let ask = async |cx: &mut AsyncApp, js: &str| {
        let reply = view.read_with(cx, |app, cx| {
            let player = app.tabs[ix].player(cx)?.read(cx);
            let run = json!({"expression": js, "userGesture": true, "awaitPromise": true});
            Some(player.panel()?.devtools("Runtime.evaluate", &run).unwrap())
        });
        match reply {
            Some(reply) => reply.recv().await.unwrap_or_default(),
            None => String::new(),
        }
    };
    let large = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.has_large_video());
    for (name, js, wanted) in [
        ("small-rest-video", modal_editor_probe::GROW, true),
        ("small-rest-video-back", modal_editor_probe::LEAVE, false),
    ] {
        let mut told = String::new();
        for _ in 0..200 {
            if large(cx) == wanted {
                break;
            }
            told = ask(cx, js).await;
            show(cx, "");
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
        }
        assert_eq!(large(cx), wanted, "{name}: {told}");
        show(cx, name);
        view.read_with(cx, |app, _| {
            assert!(app.modal_video().is_none() && app.groups.above().is_none());
        });
    }
}
