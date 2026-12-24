//! The branches, stashes, tags and worktrees below a repository in the list.
use super::{answers, *};
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::{
    artifacts::{Group, Part},
    git_fixture::{put, run, seed},
};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.parent().unwrap();
    let (own, ..) = seed(base);
    for name in ["work/two", "work/one", "plain"] {
        run(&own, &["branch", name]);
    }
    run(&own, &["tag", "v1"]);
    put(&own, "file", "aside");
    run(&own, &["stash", "push", "-m", "for later"]);
    let tree = base.join("tree");
    run(
        &own,
        &["worktree", "add", tree.to_str().unwrap(), "-b", "tree"],
    );
    Launch {
        project: workspace::Project::open(vec![own]).unwrap(),
        files: vec![],
        extensions: vec![],
        disable_extensions: true,
    }
}

fn rows(app: &Workbench) -> Vec<String> {
    let lines = app.repository_lines(&app.all_repositories());
    let name =
        |line: &source_control::artifacts::Line| format!("{}{}", " ".repeat(line.depth), line.name);
    lines.iter().map(name).collect()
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
    let [own, tree] = ["first", "tree"].map(|name| base.join(name));
    let git = |args: &[&str]| run(&own, args);
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    macro_rules! done {
        () => {
            wait_for!(|app: &Workbench, cx: &App| app.git_update.is_none() && answers::done(cx))
        };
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
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let copied = |cx: &mut AsyncApp| cx.update(|cx| clipboard::get(cx)?.text());
    // Go to a row with the arrow keys.
    let go_to = |cx: &mut AsyncApp, name: &str| {
        key(cx, "home");
        for _ in 0..30 {
            let found = view.read_with(cx, |app, _| {
                let item = app.artifact().map(|(_, item)| item.name.clone());
                let part = app.repositories.part.clone();
                item.as_deref() == Some(name)
                    || matches!(part, Some(Part::Group(group)) if group.title() == name)
            });
            if found {
                return;
            }
            key(cx, "down");
        }
        panic!(
            "no row {name}: {:?}",
            view.read_with(cx, |app, _| rows(app))
        );
    };

    // This list needs one repository at a time.
    set(cx, "scm.repositories.selectionMode", json!("single"));
    // Without the setting there is nothing below a repository.
    key(cx, "ctrl-shift-g");
    wait_for!(|app: &Workbench, _: &App| app.git.own_branch() == Some("main"));
    view.read_with(cx, |app, _| {
        assert_eq!(rows(app), ["first"]);
        assert!(app.listed_repositories().is_empty());
    });
    set(cx, "scm.repositories.explorer", json!(true));
    let groups = ["first", " Branches", " Stashes", " Tags", " Worktrees"];
    view.read_with(cx, |app, _| assert_eq!(rows(app), groups));

    // Arrows and Enter open the rows. Folders come before other branches.
    let bounds = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.repositories.scroll.0.borrow().base_handle.bounds()
        })
    };
    let area = bounds(cx);
    assert_eq!(f32::from(area.size.height), 110.);
    let (left, top) = (f32::from(area.left()), f32::from(area.top()));
    click(cx, left + 80., top + 11.);
    for name in ["Worktrees", "Tags", "Stashes"] {
        go_to(cx, name);
        key(cx, "right");
    }
    go_to(cx, "Branches");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| rows(app).len() == 13);
    let all = view.read_with(cx, |app, _| rows(app));
    assert_eq!(all[..3], ["first", " Branches", "  work"]);
    assert_eq!(
        all[6..],
        [
            " Stashes",
            "  for later",
            " Tags",
            "  v1",
            " Worktrees",
            "  first",
            "  tree"
        ]
    );
    key(cx, "down");
    key(cx, "right");
    view.read_with(cx, |app, _| {
        let all = rows(app);
        assert_eq!(all[2..5], ["  work", "   one", "   two"]);
        let saved = app.saved_session();
        assert_eq!(saved["repositories"]["open"].as_array().unwrap().len(), 6);
    });
    set(cx, "scm.repositories.visible", json!(0));
    draw(cx, "git-artifacts");
    key(cx, "left");
    key(cx, "left");
    view.read_with(cx, |app, _| {
        assert_eq!(app.repositories.part, Some(Part::Group(Group::Branches)));
    });
    // The arrow beside a name closes its row again.
    click(cx, left + 24., top + 33.);
    assert_eq!(
        view.read_with(cx, |app, _| rows(app))[..3],
        ["first", " Branches", " Stashes"]
    );
    click(cx, left + 24., top + 33.);
    key(cx, "down");
    key(cx, "right");

    // What the rows can do.
    go_to(cx, "work/one");
    command(cx, "git.repositories.copyBranchName");
    assert_eq!(copied(cx).as_deref(), Some("work/one"));
    command(cx, "git.repositories.copyCommitHash");
    assert_eq!(copied(cx), Some(git(&["rev-parse", "work/one"])));
    // Both are at the same commit.
    command(cx, "git.repositories.compareRef");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "");
    key(cx, "enter");
    wait_for!(
        |app: &Workbench, _: &App| app.toast.as_ref().is_some_and(|toast| {
            toast.1.starts_with("There are no changes between")
                && toast.1.ends_with("and \"work/one\".")
        })
    );
    click(cx, left + 80., top + 11.);
    go_to(cx, "work/one");
    command(cx, "git.repositories.checkout");
    done!();
    assert_eq!(git(&["branch", "--show-current"]), "work/one");
    view.read_with(cx, |app, _| {
        let (repo, item) = app.artifact().unwrap();
        assert!(app.is_checked_out(repo, item));
    });
    // Nobody can delete the branch that is checked out.
    command(cx, "git.repositories.deleteBranch");
    draw(cx, "git-artifacts-checkout");
    done!();
    let gone = "This action will permanently remove the";
    let from = "reference from the repository.";
    go_to(cx, "plain");
    let question =
        format!("Are you sure you want to delete branch \"plain\"? {gone} branch {from}");
    expect(cx, &question, "Delete Branch");
    command(cx, "git.repositories.deleteBranch");
    done!();
    let has = |app: &Workbench, name: &str| rows(app).iter().any(|row| row.trim() == name);
    wait_for!(|app: &Workbench, _: &App| !has(app, "plain") && has(app, "one"));
    go_to(cx, "v1");
    let question = format!("Are you sure you want to delete tag \"v1\"? {gone} tag {from}");
    expect(cx, &question, "Delete Tag");
    command(cx, "git.repositories.deleteTag");
    done!();
    wait_for!(|app: &Workbench, _: &App| !has(app, "v1"));
    go_to(cx, "for later");
    command(cx, "git.repositories.stashApply");
    done!();
    assert_eq!(fs::read_to_string(own.join("file")).unwrap(), "aside");
    expect(
        cx,
        "Are you sure you want to drop the stash: for later?",
        "Yes",
    );
    command(cx, "git.repositories.stashDrop");
    done!();
    wait_for!(|app: &Workbench, _: &App| !has(app, "for later"));
    go_to(cx, "tree");
    // The branch of the worktree has the same name.
    key(cx, "end");
    command(cx, "git.repositories.worktreeCopyPath");
    assert_eq!(copied(cx), Some(tree.to_string_lossy().into_owned()));
    command(cx, "git.repositories.deleteWorktree");
    done!();
    assert!(!tree.exists());
    wait_for!(|app: &Workbench, _: &App| { rows(app).last().is_some_and(|row| row == "  first") });

    // The button of a group makes something new, and the list notices it. It
    // shows without the mouse in the row with the focus.
    go_to(cx, "Branches");
    draw(cx, "");
    let area = bounds(cx);
    click(cx, f32::from(area.right()) - 17., top + 33.);
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let query = app.query.clone();
            query.update(cx, |query, cx| query.replace_all("fresh", w, cx));
        })
        .unwrap();
    draw(cx, "");
    key(cx, "enter");
    done!();
    wait_for!(|app: &Workbench, _: &App| has(app, "fresh"));
    git(&["branch", "outside"]);
    command(cx, "git.refresh");
    wait_for!(|app: &Workbench, _: &App| has(app, "outside"));
    draw(cx, "git-artifacts-later");
    set(cx, "scm.repositories.explorer", json!(false));
    view.read_with(cx, |app, _| {
        assert_eq!(rows(app), ["first"]);
        assert!(app.listed_repositories().is_empty());
    });
    println!(
        "Verified the branches, stashes, tags and worktrees below a repository, folders in their names, the keys and buttons of their rows, and changes from outside."
    );
}
