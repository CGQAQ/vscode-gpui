//! Repositories that the window finds by itself, asks about, closes and opens
//! again. The folder of the window is in no repository of its own.
use super::{answers, *};
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::{
    finding::*,
    git_fixture::{run, seed},
    repositories::*,
};

const AROUND_TEXT: &str = "A git repository was found in the parent folders of the workspace or the open file(s). Would you like to open the repository?";

fn repository(root: &Path) {
    fs::create_dir_all(root).unwrap();
    run(root, &["init", "--template=", "-b", "main"]);
    fs::write(root.join("a.txt"), "one\n").unwrap();
    run(root, &["add", "--all"]);
    run(root, &["commit", "-m", "base"]);
}

/// The repository `outer` holds the folder `work`, and that one has the others.
pub(super) fn launch(root: &Path) -> Launch {
    let base = root.parent().unwrap();
    let (_, _, origin) = seed(base);
    let outer = base.join("outer");
    repository(&outer);
    let work = outer.join("work");
    for name in ["web", "deep/lib", "theirs/box", "node_modules/skipped"] {
        repository(&work.join(name));
    }
    fs::write(work.join("theirs").join(source_control::FOREIGN), "").unwrap();
    let api = work.join("api");
    let origin = origin.to_str().unwrap();
    run(&work, &["clone", origin, "api"]);
    let submodule = ["-c", "protocol.file.allow=always", "submodule", "add"];
    run(&api, &[&submodule[..], &[origin, "parts/sub"]].concat());
    run(&api, &["commit", "-m", "with a part"]);
    fs::write(api.join("new.txt"), "new\n").unwrap();
    let tree = base.join("tree");
    run(
        &api,
        &["worktree", "add", "-b", "side", tree.to_str().unwrap()],
    );
    Launch {
        project: workspace::Project::open(vec![work]).unwrap(),
        files: vec![],
        extensions: vec![],
        disable_extensions: true,
    }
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
    cx.update(answers::install);
    let base = workspace::canonicalize(root.parent().unwrap()).unwrap();
    let outer = base.join("outer");
    let work = outer.join("work");
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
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
    let names = |app: &Workbench| {
        let all = app.all_repositories().into_iter();
        all.map(|repo| repo.name).collect::<Vec<_>>()
    };
    // Choose a row of a list, the first one without a text.
    macro_rules! choose {
        ($placeholder:expr, $typed:expr) => {{
            wait_for!(|app: &Workbench, _: &App| {
                let picker = app.picker.as_ref();
                picker.is_some_and(|picker| picker.prompt() == $placeholder)
            });
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    let query = app.query.clone();
                    query.update(cx, |query, cx| query.replace_all($typed, w, cx));
                })
                .unwrap();
            draw(cx, "");
            key(cx, "enter");
            draw(cx, "");
        }};
    }
    // Act on one row, as its menu does.
    let on_row = |cx: &mut AsyncApp, name: &str, id: &'static str| {
        view.update(cx, |app, _| {
            let mut all = app.all_repositories().into_iter();
            app.repositories.at = Some(all.find(|repo| repo.name == name).unwrap().id);
        });
        command(cx, id);
    };

    // Below the folder there are two, and one of them has a submodule.
    key(cx, "ctrl-shift-g");
    wait_for!(|app: &Workbench, _: &App| names(app) == ["api", "sub", "web"]);
    wait_for!(|app: &Workbench, _: &App| {
        let all = app.repositories.all.iter();
        app.git.changes.len() == 1
            && all
                .map(|known| app.state_of(known))
                .all(|git| !git.branch.is_empty())
    });
    view.read_with(cx, |app, _| {
        assert_eq!(app.git_root(), work.join("api"));
        let inside: Vec<_> = app
            .all_repositories()
            .iter()
            .map(|repo| repo.inside)
            .collect();
        assert_eq!(inside, [false, true, false]);
        // The one around them only opens if somebody wants it.
        assert_eq!(app.repository_note(), Some((Note::Around, AROUND_TEXT)));
    });
    draw(cx, "git-finding");

    // Each one has a message of its own, and its branch in the row.
    let type_message = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let input = app.git_commit.input.clone();
                input.update(cx, |input, cx| input.set_value(text, w, cx));
            })
            .unwrap();
    };
    let message = |app: &Workbench, cx: &App| app.git_commit.input.read(cx).value().to_string();
    type_message(cx, "for api");
    let area = view.read_with(cx, |app, _| {
        app.repositories.scroll.0.borrow().base_handle.bounds()
    });
    assert_eq!(f32::from(area.size.height), 66.);
    let (right, top) = (f32::from(area.right()), f32::from(area.top()));
    // The branch stands before the button with the menu.
    click(cx, right - 60., top + 55.);
    wait_for!(|app: &Workbench, cx: &App| {
        app.git_root() == work.join("web") && app.picker.is_some() && message(app, cx).is_empty()
    });
    draw(cx, "git-finding-branch");
    key(cx, "escape");
    wait_for!(|app: &Workbench, cx: &App| app.picker.is_none() && !app.git_is_busy(cx));
    click(cx, f32::from(area.left()) + 50., top + 11.);
    wait_for!(|app: &Workbench, cx: &App| message(app, cx) == "for api");

    // The settings say where to look, and what to leave out.
    set(cx, "git.ignoredRepositories", json!(["web"]));
    wait_for!(|app: &Workbench, _: &App| names(app) == ["api", "sub"]);
    set(cx, "git.ignoredRepositories", json!([]));
    set(cx, "git.repositoryScanMaxDepth", json!(2));
    wait_for!(|app: &Workbench, _: &App| names(app) == ["api", "sub", "web", "lib"]);
    view.read_with(cx, |app, _| {
        let foreign: Vec<_> = app.repositories.finding.foreign.keys().collect();
        assert_eq!(foreign, [&work.join("theirs/box")]);
    });

    // The one around them is a place that nobody has trusted yet.
    let trust = "You are opening a repository from a location that is not trusted. Do you trust the authors of the files in the repository you are opening?";
    cx.update(|cx| answers::expect(cx, trust, "Trust Folder & Continue"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.answer_repository_note("Yes", w, cx))
        .unwrap();
    choose!("Pick a repository to open", "outer");
    // The question comes with the next picture of the window.
    wait_for!(|app: &Workbench, cx: &App| {
        !app.repositories.finding.unsure.is_empty() || answers::done(cx)
    });
    wait_for!(|app: &Workbench, cx: &App| {
        answers::done(cx) && names(app).contains(&"outer".to_owned())
    });

    // Somebody else's folder opens after a click that calls it safe.
    let config = work.join("theirs").join(source_control::FOREIGN);
    assert_eq!(fs::read_to_string(&config).unwrap(), "");
    command(cx, FOREIGN);
    choose!("Pick a repository to mark as safe and open", "box");
    wait_for!(|app: &Workbench, _: &App| names(app).contains(&"box".to_owned()));
    assert!(fs::read_to_string(&config).unwrap().contains("theirs/box"));
    let known = |app: &Workbench, name: &str| {
        let mut all = app.repositories.all.iter();
        all.any(|known| known.place.root.ends_with(name) && known.git.branch == "main")
    };
    wait_for!(|app: &Workbench, _: &App| known(app, "box") && known(app, "outer"));
    draw(cx, "git-finding-all");

    // A file of a worktree brings it, and then the settings do.
    let tree = base.join("tree");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&tree.join("file"), None, w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.git_root() == tree && app.git.branch == "side");
    view.read_with(cx, |app, _| {
        let all = app.all_repositories();
        let own = all.iter().find(|repo| repo.name == "tree").unwrap();
        assert_eq!((own.kind, own.inside), (Kind::Worktree, true));
        assert!(app.main_of(&tree).is_some());
    });
    draw(cx, "git-finding-worktree");

    // Closed ones stay away, also in the next session, until they open again.
    on_row(cx, "outer", CLOSE_ROW);
    on_row(cx, "api", CLOSE_OTHER_ROWS);
    view.read_with(cx, |app, _| {
        assert_eq!(names(app), ["api"]);
        assert_eq!(app.git_root(), work.join("api"));
        let saved = app.saved_session();
        assert_eq!(saved["repositories"]["closed"].as_array().unwrap().len(), 6);
    });
    command(cx, CLOSE);
    wait_for!(|app: &Workbench, _: &App| {
        app.repositories.all.is_empty() && app.repositories.finding.closed.len() == 7
    });
    view.read_with(cx, |app, _| assert_eq!(app.repository_note(), None));
    draw(cx, "git-finding-closed");
    command(cx, REOPEN);
    choose!("Pick a repository to reopen", "web");
    wait_for!(|app: &Workbench, _: &App| {
        names(app) == ["web"] && app.git.branch == "main" && !app.git_root().ends_with("api")
    });
    command(cx, REOPEN);
    choose!("Pick a repository to reopen", "All Repositories");
    wait_for!(|app: &Workbench, _: &App| {
        app.repositories.finding.closed.is_empty() && app.repositories.all.len() == 7
    });
    println!(
        "Verified repositories below, around and beside the folder, their branches and messages, somebody else's folder, and closed ones that open again."
    );
}
