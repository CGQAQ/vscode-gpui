//! What can be done with a commit in the graph, comparisons of branches, a
//! stash in a tab, and changes that move out of a worktree.
use super::{answers, *};
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::{
    git_fixture::{put, run},
    graph::{Place, acts::OnCommit, seed},
    repositories::Id,
};

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("compare")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    seed(&base);
    let git = |args: &[&str]| run(&base, args);
    git(&["config", "user.name", "Synthetic"]);
    git(&["config", "user.email", "test@example.invalid"]);
    // The current branch comes from an old one, and a commit has two names.
    git(&["update-ref", "refs/remotes/origin/old", "old"]);
    git(&["config", "branch.main.vscode-merge-base", "origin/old"]);
    git(&["branch", "spare", "v1"]);
    put(&base, "topic.txt", "aside\n");
    git(&["stash", "push", "-m", "for later"]);
    let tree = root.with_file_name("tree");
    let tree = tree.to_string_lossy();
    git(&["worktree", "add", &tree, "-b", "tree", "topic"]);
    let empty = ["commit", "--allow-empty", "-m", "Side"];
    run(Path::new(&*tree), &empty);
    Launch::from_args(["--disable-extensions".into(), base.into_os_string()]).unwrap()
}

fn title(app: &Workbench) -> String {
    let tab = app.tabs.get(app.active);
    tab.map(|tab| tab.title().to_string()).unwrap_or_default()
}

/// Every file in the tab with what happened to it.
fn files(app: &Workbench) -> Vec<String> {
    let page = app.active_multi_diff();
    page.map(|page| page.all()).unwrap_or_default()
}

fn said(app: &Workbench) -> &str {
    app.toast.as_ref().map_or("", |toast| &toast.1)
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    _: impl Fn(&mut AsyncApp, f32, f32),
) {
    cx.update(answers::install);
    let own = workspace::canonicalize(folder(root)).unwrap();
    let tree = workspace::canonicalize(root.with_file_name("tree")).unwrap();
    let git = |args: &[&str]| run(&own, args);
    let read = |name: &str| fs::read_to_string(own.join(name)).unwrap();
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
                    "{}: {:?} {:?} {:?}",
                    stringify!($condition),
                    title(app),
                    files(app),
                    said(app)
                );
            });
            draw(cx, "");
        }};
    }
    macro_rules! done {
        () => {
            wait_for!(|app: &Workbench, cx: &App| app.git_update.is_none()
                && answers::done(cx)
                && !app.graph.loading())
        };
    }
    macro_rules! shows {
        ($title:expr, $files:expr) => {
            wait_for!(
                |app: &Workbench, _: &App| title(app).starts_with($title) && files(app) == $files
            )
        };
    }
    let command = |cx: &mut AsyncApp, id: &'static str| {
        handle
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    // Type into what asks above the window, and accept it.
    macro_rules! answer {
        ($placeholder:expr, $text:expr) => {{
            wait_for!(|app: &Workbench, _: &App| matches!(
                &app.picker,
                Some(Picker::Extension { placeholder: Some(text), .. }) if text == $placeholder
            ));
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    let query = app.query.clone();
                    query.update(cx, |query, cx| query.replace_all($text, w, cx));
                })
                .unwrap();
            draw(cx, "");
            draw(cx, "");
            key(cx, "enter");
        }};
    }
    // Select a commit as a click on its row does.
    let choose = |cx: &mut AsyncApp, subject: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let mut nodes = app.graph.nodes.iter();
                let node = nodes.find(|node| node.commit.subject == subject);
                let id = node.expect(subject).commit.id.clone();
                app.graph.selected = Some((id, Place::Commit));
                w.focus(&app.graph.focus, cx);
                cx.notify();
            })
            .unwrap();
        draw(cx, "");
    };
    // An entry of the menu for a commit.
    let act = |cx: &mut AsyncApp, subject: &str, id: &'static str| {
        let commit = git(&["log", "--all", "-1", "--format=%H", "--grep", subject]);
        let action = OnCommit::new(id, &commit);
        handle
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(action), cx))
            .unwrap();
        draw(cx, "");
        commit
    };

    key(cx, "ctrl-shift-g");
    wait_for!(|app: &Workbench, _: &App| app.graph.refs().remote.is_some());
    done!();
    // All branches show, whatever is checked out.
    command(cx, source_control::graph::NAMES);
    for name in ["space", "enter"] {
        key(cx, name);
        draw(cx, "");
    }
    done!();

    // What the current branch has and others lack.
    choose(cx, "Local work");
    let local = ["Added one.md", "Renamed rows.rs", "Deleted a.txt"];
    command(cx, "git.graph.compareWithRemote");
    wait_for!(|app: &Workbench, _: &App| title(app).starts_with("origin/main ↔ main"));
    let found = view.read_with(cx, |app, _| {
        let page = app.active_multi_diff().unwrap();
        assert!(
            page.address.starts_with("git-ref-compare:"),
            "{}",
            page.address
        );
        files(app)
    });
    let there = local.iter().all(|file| found.iter().any(|one| one == file));
    assert!(there && found.len() == local.len(), "{found:?}");
    draw(cx, "git-compare-remote");
    choose(cx, "Topic");
    command(cx, "git.graph.compareWithMergeBase");
    shows!("origin/old ↔ topic", ["Added topic.txt"]);
    choose(cx, "Topic");
    command(cx, "git.graph.compareRef");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "git-compare-choose");
    answer!("Select a reference to compare with", "origin/main");
    // Everything in it is in the other one already.
    wait_for!(|app: &Workbench, _: &App| said(app)
        == "There are no changes between \"origin/main\" and \"topic\".");
    done!();
    choose(cx, "Remote work");
    command(cx, "git.graph.compareRef");
    answer!("Select a reference to compare with", "topic");
    shows!(
        "topic ↔ origin/main",
        ["Modified a.txt", "Added remote.txt"]
    );
    draw(cx, "git-compare-refs");

    // Check out what a commit is, and change its names.
    choose(cx, "Topic");
    command(cx, "git.graph.checkout");
    wait_for!(|app: &Workbench, _: &App| app.git.own_branch() == Some("topic"));
    done!();
    choose(cx, "Topic");
    command(cx, "git.graph.deleteBranch");
    wait_for!(|app: &Workbench, _: &App| said(app) == "The active branch cannot be deleted.");
    done!();
    choose(cx, "Between");
    command(cx, "git.graph.checkoutDetached");
    wait_for!(|app: &Workbench, _: &App| app.git.own_branch().is_none());
    done!();
    choose(cx, "Start");
    command(cx, "git.graph.checkout");
    answer!("Select a branch or tag to checkout", "old");
    wait_for!(|app: &Workbench, _: &App| app.git.own_branch() == Some("old"));
    done!();
    choose(cx, "Topic");
    command(cx, "git.graph.cherryPick");
    wait_for!(|_: &Workbench, _: &App| own.join("topic.txt").exists());
    done!();
    assert_eq!(git(&["log", "-1", "--format=%s"]), "Topic");
    let between = act(cx, "Between", "git.createTag");
    answer!("Tag name", "v0");
    answer!("Message", "A name for later");
    done!();
    assert_eq!(git(&["rev-parse", "v0^{commit}"]), between);
    act(cx, "Between", "git.branch");
    answer!("Branch name", "between");
    wait_for!(|app: &Workbench, _: &App| app.git.own_branch() == Some("between"));
    done!();
    assert_eq!(git(&["rev-parse", "HEAD"]), between);
    draw(cx, "git-compare-names");
    choose(cx, "Merge topic");
    command(cx, "git.graph.deleteTag");
    done!();
    assert_eq!(git(&["tag"]), "v0");
    choose(cx, "Merge topic");
    let question = "The branch \"spare\" is not fully merged. Delete anyway?";
    expect(cx, question, "Delete Branch");
    command(cx, "git.graph.deleteBranch");
    done!();
    assert!(!git(&["branch"]).contains("spare"));
    git(&["checkout", "main"]);
    command(cx, "git.refresh");
    wait_for!(|app: &Workbench, _: &App| app.git.own_branch() == Some("main"));

    // A row of the Timeline shows all of its commit.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&own.join("docs/guide/one.md"), None, w, cx);
            app.command(&Cmd("timeline.focus"), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.timeline_commit(0).is_some());
    key(cx, "home");
    command(cx, "git.timeline.viewCommit");
    let start = git(&["rev-parse", "main"])[..7].to_owned() + " - Local work";
    wait_for!(|app: &Workbench, _: &App| title(app).starts_with(&start));

    // The tab of a stash can bring it back or drop it.
    let stash = "Git Stash #0: for later";
    let view_stash = |cx: &mut AsyncApp| command(cx, "git.stashView");
    view_stash(cx);
    answer!("Pick a stash to view", "");
    shows!(stash, ["Modified topic.txt"]);
    done!();
    draw(cx, "git-compare-stash");
    command(cx, "git.stashApplyEditor");
    wait_for!(|app: &Workbench, _: &App| !title(app).starts_with(stash));
    done!();
    assert_eq!(read("topic.txt"), "aside\n");
    // The changed file is easy to find elsewhere.
    key(cx, "ctrl-shift-g");
    wait_for!(|app: &Workbench, _: &App| app.changes.rows.len() == 2);
    view.update(cx, |app, cx| {
        app.changes.selected = Some(app.changes.rows[1].key.clone());
        cx.notify();
    });
    command(cx, "git.revealInExplorer");
    view.read_with(cx, |app, _| {
        assert!(app.sidebar == Sidebar::Explorer);
        assert_eq!(app.explorer.selection.cursor, Some(own.join("topic.txt")));
    });
    git(&["checkout", "--", "topic.txt"]);
    key(cx, "ctrl-shift-g");
    command(cx, "git.refresh");
    wait_for!(|app: &Workbench, _: &App| app.git.changes.is_empty());
    view_stash(cx);
    answer!("Pick a stash to view", "");
    shows!(stash, ["Modified topic.txt"]);
    done!();
    let question = "Are you sure you want to drop the stash: for later?";
    expect(cx, question, "Yes");
    command(cx, "git.stashDropEditor");
    wait_for!(|app: &Workbench, _: &App| !title(app).starts_with(stash));
    done!();
    assert_eq!(git(&["stash", "list"]), "");

    // Changes of a worktree come to the folder that it belongs to.
    command(cx, "git.migrateWorktreeChanges");
    let none = "There are no changes in the selected worktree to migrate.";
    wait_for!(|app: &Workbench, _: &App| said(app) == none);
    done!();
    put(&tree, "topic.txt", "tree\n");
    put(&tree, "more.txt", "more\n");
    expect(
        cx,
        "Proceed with migrating changes to the current repository?",
        "Proceed",
    );
    command(cx, "git.migrateWorktreeChanges");
    done!();
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 2);
    assert_eq!(
        (&*read("topic.txt"), &*read("more.txt")),
        ("tree\n", "more\n")
    );
    assert_eq!(run(&tree, &["status", "--porcelain"]), "");
    draw(cx, "git-compare-migrated");

    // The main repository deletes a worktree that is on screen.
    view.update(cx, |app, cx| {
        app.settings.user["git.detectWorktrees"] = json!(true);
        app.apply_settings(cx);
    });
    wait_for!(|app: &Workbench, _: &App| app.repositories.all.len() == 2);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let mut all = app.repositories.all.iter();
            let found = all
                .find(|known| known.place.root == tree)
                .map(|known| known.id);
            app.show_repository(Id::Git(found.expect("the worktree")), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.git.own_branch() == Some("tree"));
    command(cx, "git.deleteWorktree2");
    wait_for!(|app: &Workbench, _: &App| app.git.own_branch() == Some("main"));
    done!();
    assert!(!tree.exists());
    println!(
        "Verified comparisons of branches and commits, the commands for a commit of the graph, a commit from the Timeline, the stash in a tab, and changes that move out of a worktree."
    );
}
