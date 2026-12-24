//! The changes of several repositories in one list: their fields and buttons,
//! the ones that somebody chooses, and the graph for one of them.
use super::*;
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::{
    changes::{self, Key, together},
    git_fixture::{put, run},
    graph,
    repositories::Id,
    staging,
};

const NAMES: [&str; 3] = ["api", "web", "docs"];

fn base(root: &Path) -> PathBuf {
    root.with_file_name("together")
}

pub(super) fn launch(root: &Path) -> Launch {
    let folders = NAMES.map(|name| base(root).join(name));
    for (folder, name) in folders.iter().zip(NAMES) {
        fs::create_dir_all(folder.join("src")).unwrap();
        run(folder, &["init", "--template=", "-b", "main"]);
        for (key, value) in [
            ("core.autocrlf", "false"),
            ("commit.gpgsign", "false"),
            ("user.name", "Test"),
            ("user.email", "test@example.invalid"),
        ] {
            run(folder, &["config", key, value]);
        }
        put(folder, "a.txt", "one\n");
        put(folder, "src/b.txt", "one\n");
        run(folder, &["add", "--all"]);
        run(folder, &["commit", "-m", &format!("Start of {name}")]);
    }
    put(&folders[0], "a.txt", "two\n");
    put(&folders[0], "src/b.txt", "two\n");
    put(&folders[1], "a.txt", "two\n");
    let mut args = vec!["--disable-extensions".into()];
    args.extend(folders.map(PathBuf::into_os_string));
    Launch::from_args(args).unwrap()
}

/// All rows. A field with its button is one of them, however high it is.
fn shown(app: &Workbench) -> String {
    let rows = app.changes.rows.iter().filter_map(|row| match &row.key {
        Key::Repository => Some(format!("[{}]", row.names)),
        Key::Message(0) => Some("message".into()),
        Key::Message(_) => None,
        Key::Group(group) => Some(app.change_group(*group).0),
        Key::Folder(..) => Some(row.names.clone()),
        Key::File(_, path) => Some(path.file_name()?.to_string_lossy().into_owned()),
    });
    rows.collect::<Vec<_>>().join(" ")
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let base = workspace::canonicalize(base(root)).unwrap();
    let git = |name: &str, args: &[&str]| run(&base.join(name), args);
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..250 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
            }
            view.read_with(cx, |app, cx| {
                assert!(
                    ($condition)(app, cx),
                    "{}: {:?} in {:?}, {:?}",
                    stringify!($condition),
                    shown(app),
                    app.git_root(),
                    app.toast.as_ref().map(|toast| &toast.1)
                );
            });
            draw(cx, "");
        }};
    }
    macro_rules! shows {
        ($rows:expr) => {
            wait_for!(|app: &Workbench, _: &App| shown(app) == $rows)
        };
    }
    macro_rules! is_in {
        ($name:expr) => {
            wait_for!(
                |app: &Workbench, _: &App| app.git_root() == base.join($name)
                    && app.scm.active.is_none()
                    && app.git_update.is_none()
            )
        };
    }
    let press = |cx: &mut AsyncApp, keys: &'static str| {
        for name in keys.split(' ') {
            key(cx, name);
            draw(cx, "");
        }
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        handle
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.settings.user[name] = value;
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let id = |cx: &mut AsyncApp, name: &str| {
        view.read_with(cx, |app, _| {
            let mut repos = app.all_repositories().into_iter();
            repos.find(|repo| repo.name == name).unwrap().id
        })
    };
    // The middle of a row in the list of changes.
    let place = |cx: &mut AsyncApp, name: &str, wanted: &Key| {
        let id = id(cx, name);
        view.read_with(cx, |app, _| {
            let mut rows = app.changes.rows.iter();
            let row = rows.position(|row| row.repo == Some(id) && row.key == *wanted);
            let row = row.unwrap_or_else(|| panic!("{wanted:?} of {name}"));
            let scroll = app.changes.scroll.0.borrow();
            let (area, offset) = (scroll.base_handle.bounds(), scroll.base_handle.offset());
            let top = f32::from(area.top() + offset.y);
            (f32::from(area.left()) + 60., top + 22. * row as f32 + 11.)
        })
    };
    let file = |name: &str, path: &str| {
        Key::File(source_control::groups::CHANGES, base.join(name).join(path))
    };
    let select = |cx: &mut AsyncApp, name: &str, wanted: &Key| {
        let id = id(cx, name);
        view.update(cx, |app, cx| {
            let mut rows = app.changes.rows.iter();
            let row = rows.position(|row| row.repo == Some(id) && row.key == *wanted);
            app.changes.select(row.unwrap());
            cx.notify();
        });
    };
    let choose = |cx: &mut AsyncApp, name: &str, mods: gpui::Modifiers| {
        let id = id(cx, name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.choose_repository(id, mods, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let input = app.git_commit.input.clone();
                input.update(cx, |input, cx| input.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let message = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            app.git_commit.input.read(cx).value().to_string()
        })
    };
    let is_writing = |app: &Workbench, w: &Window, cx: &App| {
        let input = app.git_commit.input.read(cx);
        input.focus_handle(cx).is_focused(w)
    };

    set(cx, "git.enableSmartCommit", json!(true));
    set(cx, "scm.providerCountBadge", json!("auto"));
    // All changes have room above the graph.
    view.update(cx, |app, _| app.graph.memory.height = Some(88.));
    press(cx, "ctrl-shift-g");
    let all = "[api] message Changes a.txt b.txt [web] message Changes a.txt [docs] message";
    shows!(all);
    draw(cx, "git-together");

    // A click goes to the repository of its row, and the graph follows it.
    is_in!("api");
    let (x, y) = place(cx, "web", &file("web", "a.txt"));
    click(cx, x, y);
    is_in!("web");
    wait_for!(|app: &Workbench, _: &App| app.active_multi_diff().is_none()
        && matches!(app.tabs.get(app.active), Some(Tab::Diff(..))));
    let subject = |app: &Workbench| {
        let node = app.graph.nodes.first();
        node.map(|node| node.commit.subject.clone())
            .unwrap_or_default()
    };
    wait_for!(|app: &Workbench, _: &App| subject(app) == "Start of web");
    shows!(all);

    // Each one has a field of its own, and a commit is about that one.
    let (x, y) = place(cx, "api", &Key::Message(0));
    click(cx, x, y + 4.);
    is_in!("api");
    assert!(
        handle
            .update(cx, |_, w, cx| is_writing(view.read(cx), w, cx))
            .unwrap()
    );
    write(cx, "Second of api");
    command(cx, changes::NEXT_INPUT);
    is_in!("web");
    assert_eq!(message(cx), "");
    write(cx, "Second of web");
    command(cx, changes::NEXT_INPUT);
    is_in!("docs");
    command(cx, changes::NEXT_INPUT);
    is_in!("api");
    assert_eq!(message(cx), "Second of api");
    draw(cx, "git-together-fields");
    command(cx, changes::ACCEPT);
    let rest = "[api] message [web] message Changes a.txt [docs] message";
    shows!(rest);
    is_in!("api");
    assert_eq!(git("api", &["log", "-1", "--format=%s"]), "Second of api");
    assert_eq!(git("web", &["log", "-1", "--format=%s"]), "Start of web");
    assert_eq!(message(cx), "");
    command(cx, changes::PREVIOUS_INPUT);
    command(cx, changes::PREVIOUS_INPUT);
    is_in!("web");
    assert_eq!(message(cx), "Second of web");

    // Keys pass the fields, and close and open a repository.
    let (x, y) = place(cx, "api", &Key::Repository);
    click(cx, x, y);
    is_in!("api");
    shows!("[api] [web] message Changes a.txt [docs] message");
    press(cx, "right");
    shows!(rest);
    press(cx, "down");
    is_in!("web");
    let at = |app: &Workbench| {
        let row = app.changes.position()?;
        Some((
            app.changes.rows[row].key.clone(),
            app.changes.rows[row].repo,
        ))
    };
    let web = id(cx, "web");
    view.read_with(cx, |app, _| {
        assert_eq!(at(app), Some((Key::Repository, Some(web))));
    });
    press(cx, "down");
    view.read_with(cx, |app, _| {
        assert_eq!(
            at(app),
            Some((Key::Group(source_control::groups::CHANGES), Some(web)))
        );
    });
    command(cx, together::COLLAPSE_ALL);
    shows!("[api] [web] [docs]");
    view.read_with(cx, |app, _| {
        assert_eq!(app.changes.together.folds(), (true, true))
    });
    draw(cx, "git-together-closed");
    command(cx, together::EXPAND_ALL);
    shows!(rest);

    // A command for the file in the editor goes to its repository too.
    let (x, y) = place(cx, "docs", &Key::Message(0));
    click(cx, x, y + 4.);
    is_in!("docs");
    view.read_with(cx, |app, _| {
        assert!(matches!(app.tabs.get(app.active), Some(Tab::Diff(..))));
        assert!(app.partial_available("git.diff.stageHunk"));
    });
    command(cx, "git.diff.stageHunk");
    let staged = "[api] message [web] message Staged Changes a.txt [docs] message";
    shows!(staged);
    is_in!("web");
    git("web", &["reset", "-q"]);
    command(cx, "git.refresh");
    shows!(rest);

    // A command for a row works in its repository, whichever is active.
    let (x, y) = place(cx, "docs", &Key::Message(0));
    click(cx, x, y + 4.);
    is_in!("docs");
    select(cx, "web", &file("web", "a.txt"));
    command(cx, staging::ROW_STAGE);
    shows!(staged);
    is_in!("web");
    assert_eq!(git("web", &["diff", "--cached", "--name-only"]), "a.txt");

    // Only some of them, in the order in which they were chosen.
    let more = cx.update(|cx| gpui::Modifiers::secondary_key(cx));
    choose(cx, "web", Default::default());
    shows!("message Staged Changes a.txt");
    draw(cx, "git-together-one");
    choose(cx, "api", more);
    shows!("[web] message Staged Changes a.txt [api] message");
    let memory = view.read_with(cx, |app, _| app.changes.memory());
    let memory = serde_json::to_string(&memory).unwrap();
    assert!(memory.contains("\"hidden\":[[\"Git\""), "{memory}");
    choose(cx, "web", more);
    shows!("message");
    is_in!("api");
    // The choice goes on from the last one.
    choose(cx, "docs", gpui::Modifiers::shift());
    shows!("[web] message Staged Changes a.txt [docs] message");
    choose(cx, "api", more);
    choose(cx, "web", Default::default());
    choose(cx, "docs", more);
    choose(cx, "api", more);
    let order = view.read_with(cx, |app, _| {
        let chosen = app.chosen_repositories().into_iter();
        chosen.map(|repo| repo.name).collect::<Vec<_>>()
    });
    assert_eq!(order, ["web", "docs", "api"]);
    choose(cx, "api", Default::default());
    choose(cx, "docs", gpui::Modifiers::shift());
    shows!(staged);

    // The keys do the same in the list of repositories.
    let at = id(cx, "web");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.repositories.at = Some(at);
            w.focus(&app.repositories.focus, cx);
        })
        .unwrap();
    press(cx, "secondary-shift-enter");
    shows!("[api] message [docs] message");
    press(cx, "secondary-shift-enter");
    shows!("[api] message [docs] message [web] message Staged Changes a.txt");
    press(cx, "enter");
    shows!("message Staged Changes a.txt");

    // With one at a time, the first one stays.
    choose(cx, "web", Default::default());
    choose(cx, "api", more);
    command(cx, together::SINGLE);
    shows!("Staged Changes a.txt");
    view.read_with(cx, |app, _| {
        assert_eq!(app.settings.user[together::MODE], "single");
        assert_eq!(app.git_root(), base.join("web"));
    });
    command(cx, together::MULTIPLE);
    shows!(staged);

    // The graph can stay with one repository.
    command(cx, graph::REPOSITORY);
    view.read_with(cx, |app, _| {
        let titles: Vec<_> = app.choices.iter().map(|choice| &*choice.title).collect();
        assert_eq!(titles, ["Auto", "api", "web", "docs"]);
    });
    draw(cx, "git-together-picker");
    press(cx, "down down down enter");
    wait_for!(|app: &Workbench, _: &App| subject(app) == "Start of docs");
    is_in!("web");
    view.update(cx, |app, cx| {
        let commit = app.graph.nodes[0].commit.id.clone();
        app.graph.selected = Some((commit, graph::Place::Commit));
        cx.notify();
    });
    press(cx, "right");
    let place = |app: &Workbench| {
        let row = app.graph.rows.get(1)?;
        Some(row.place.clone())
    };
    let own = base.join("docs").join("a.txt");
    wait_for!(|app: &Workbench, _: &App| place(app) == Some(graph::Place::File(own.clone())));
    press(cx, "down");
    command(cx, graph::FILE);
    let commit = git("docs", &["rev-parse", "HEAD"]);
    let title = format!("a.txt ({})", &commit[..7]);
    wait_for!(|app: &Workbench, _: &App| {
        let tab = app.tabs.get(app.active);
        tab.is_some_and(|tab| matches!(tab, Tab::Virtual(_)) && *tab.title() == title)
    });
    draw(cx, "git-together-file");
    // A command for one of its commits goes to that repository.
    command(cx, "git.graph.checkoutDetached");
    is_in!("docs");
    wait_for!(|app: &Workbench, _: &App| app.git.own_branch().is_none());
    command(cx, graph::REPOSITORY);
    press(cx, "enter");
    select(cx, "web", &Key::Repository);
    is_in!("web");
    wait_for!(|app: &Workbench, _: &App| subject(app) == "Start of web");
    assert!(matches!(id(cx, "web"), Id::Git(_)));
    println!(
        "Verified the changes of several repositories in one list, their fields and buttons, the ones that somebody chooses, and the graph for one of them."
    );
}
