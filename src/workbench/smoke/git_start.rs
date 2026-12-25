//! A folder that becomes a repository, the commands for its files, worktrees,
//! a clone beside it, and Git turned off.
use super::{answers, *};
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::{
    git_fixture::{run, seed},
    start::INIT_HERE,
};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.parent().unwrap();
    seed(base);
    let own = base.join("plain");
    fs::create_dir(&own).unwrap();
    for name in ["one", "two"] {
        fs::write(own.join(format!("{name}.txt")), format!("{name}\n")).unwrap();
    }
    Launch {
        project: workspace::Project::open(vec![own]).unwrap(),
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
    let [own, remote, clones] = ["plain", "bare.git", "clones"].map(|name| base.join(name));
    let [one, two, odd, moved] =
        ["one.txt", "two.txt", "[id].txt", "2.txt"].map(|name| own.join(name));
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
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.settings.user[name] = value;
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let toast = |cx: &mut AsyncApp| {
        let toast = view.update(cx, |app, _| app.toast.take());
        toast.map(|(_, text)| text).unwrap_or_default()
    };
    let show = |cx: &mut AsyncApp, path: &Path| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(path, None, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let is_open = |cx: &mut AsyncApp, path: &Path| {
        view.read_with(cx, |app, _| {
            app.tabs.iter().any(|tab| tab.path() == Some(path))
        })
    };
    // Wait for a list or a field with this text in it, type, and press Enter.
    // Without a text the one that is there stays.
    macro_rules! answer {
        ($placeholder:expr, $typed:expr, $picture:expr) => {{
            wait_for!(|app: &Workbench, _: &App| {
                app.picker
                    .as_ref()
                    .is_some_and(|p| p.prompt() == $placeholder)
            });
            let typed: Option<String> = $typed;
            if let Some(typed) = typed {
                view.downgrade()
                    .update_in(cx, |app, w, cx| {
                        let query = app.query.clone();
                        query.update(cx, |query, cx| query.replace_all(typed, w, cx));
                    })
                    .unwrap();
            }
            draw(cx, "");
            draw(cx, $picture);
            let shown = view.read_with(cx, |app, cx| {
                let query = app.query.read(cx);
                (query.value().to_string(), query.selected_text().to_string())
            });
            key(cx, "enter");
            draw(cx, "");
            shown
        }};
    }
    let typed = |text: &str| Some(text.to_owned());

    // A folder without a repository offers to make one.
    set(cx, "git.defaultBranchName", json!("my trunk"));
    key(cx, "ctrl-shift-g");
    let link = format!("command:{INIT_HERE}");
    wait_for!(|app: &Workbench, _: &App| app.empty_views.links.borrow().contains_key(&link));
    draw(cx, "git-no-repository");
    let at = view.read_with(cx, |app, _| app.empty_views.links.borrow()[&link].center());
    click(cx, f32::from(at.x), f32::from(at.y));
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 2);
    assert_eq!(git(&["symbolic-ref", "--short", "HEAD"]), "my-trunk");
    git(&["add", "--all"]);
    git(&["commit", "-m", "first"]);

    // The commands for the file in the editor.
    fs::write(&one, "one\nmore\n").unwrap();
    fs::write(&odd, "new\n").unwrap();
    command(cx, "git.refresh");
    wait_for!(|app: &Workbench, _: &App| app.git.changes.iter().any(|change| change.path == odd));
    show(cx, &one);
    command(cx, "git.openChange");
    wait_for!(|app: &Workbench, _: &App| {
        matches!(app.front_tab(), Some(Tab::Diff(editor, _)) if editor.git.is_some())
    });
    command(cx, "git.openHEADFile");
    wait_for!(|app: &Workbench, _: &App| {
        (app.tabs.get(app.active)).is_some_and(|tab| tab.title() == "one.txt (HEAD)")
    });
    draw(cx, "git-head");
    view.read_with(cx, |app, _| {
        let tab = &app.tabs[app.active];
        assert!(matches!(tab, Tab::Virtual(doc) if doc.text.as_ref() == "one\n"));
    });
    command(cx, "git.closeAllDiffEditors");
    wait_for!(|app: &Workbench, _: &App| {
        !app.tabs.iter().any(|tab| matches!(tab, Tab::Diff(..)))
    });
    show(cx, &two);
    command(cx, "git.openAllChanges");
    assert!(is_open(cx, &odd) && is_open(cx, &one) && is_open(cx, &two));
    command(cx, "git.closeAllUnmodifiedEditors");
    done!();
    assert!(is_open(cx, &odd) && is_open(cx, &one) && !is_open(cx, &two));

    // Signs in a name are no patterns.
    show(cx, &odd);
    command(cx, "git.ignore");
    done!();
    let list = fs::read_to_string(own.join(".gitignore")).unwrap();
    assert_eq!(list.trim_end(), "\\[id].txt");
    wait_for!(|app: &Workbench, _: &App| {
        app.git.changes.len() == 2 && app.git.changes.iter().all(|change| change.path != odd)
    });
    draw(cx, "git-ignored");

    show(cx, &two);
    command(cx, "git.rename");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "git-rename");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let query = app.query.clone();
            assert_eq!(query.read(cx).value().to_string(), "two.txt");
            query.update(cx, |query, cx| query.replace_all("2.txt", w, cx));
        })
        .unwrap();
    draw(cx, "");
    key(cx, "enter");
    done!();
    assert!(moved.is_file() && !two.exists());
    assert!(is_open(cx, &moved) && !is_open(cx, &two));
    command(cx, "git.delete");
    done!();
    let text = "Git: Delete can only be performed on committed files without uncommitted changes.";
    assert_eq!(toast(cx), text);
    git(&["add", "--all"]);
    git(&["commit", "-m", "second"]);
    fs::write(&one, "one\nmore\nand more\n").unwrap();
    command(cx, "git.refresh");
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 1);
    show(cx, &one);
    command(cx, "git.openHEADFile");
    wait_for!(|app: &Workbench, _: &App| {
        matches!(&app.tabs[app.active], Tab::Virtual(doc) if doc.text.as_ref() == "one\nmore\n")
    });
    git(&["commit", "-a", "-m", "third"]);
    show(cx, &moved);
    command(cx, "git.refresh");
    wait_for!(|app: &Workbench, _: &App| app.git.changes.is_empty());
    command(cx, "git.delete");
    done!();
    assert!(!moved.exists() && !is_open(cx, &moved));
    assert_eq!(git(&["status", "--porcelain"]), "D  2.txt");

    // Another folder for another branch. It gets what Git ignores, and a task.
    let place = base.join("plain.worktrees").join("fix-it");
    fs::write(
        own.join(".git/info/exclude"),
        ".env\nnode_modules/\n.vscode/\n",
    )
    .unwrap();
    fs::write(own.join(".env"), "KEY=1\n").unwrap();
    for folder in ["node_modules/left", ".vscode"] {
        fs::create_dir_all(own.join(folder)).unwrap();
    }
    let shared = own.join("node_modules/left/index.js");
    fs::write(&shared, "left\n").unwrap();
    fs::write(
        own.join(".vscode/tasks.json"),
        json!({"version": "2.0.0", "tasks": [{
            "label": "Set up", "type": "process", "command": "git", "args": ["init", "-q", "made"],
            "runOptions": {"runOn": "worktreeCreated"},
        }]})
        .to_string(),
    )
    .unwrap();
    set(cx, "git.worktreeIncludeFiles", json!([".env"]));
    set(cx, "git.worktreeSymlinkFolders", json!(["node_modules/"]));
    command(cx, "git.createWorktree");
    let source = "Select a branch or tag to create the new worktree from";
    answer!(source, typed("Create new branch"), "git-worktree");
    answer!("Branch name", typed("fix/it"), "");
    let (path, selected) = answer!("Worktree path", None, "git-worktree-path");
    assert_eq!(
        (Path::new(&path), selected.as_str()),
        (place.as_path(), "fix-it")
    );
    done!();
    assert!(toast(cx).starts_with("Created a worktree at "));
    assert_eq!(run(&place, &["branch", "--show-current"]), "fix/it");
    wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
    assert_eq!(fs::read_to_string(place.join(".env")).unwrap(), "KEY=1\n");
    let there = place.join("node_modules");
    assert!(there.symlink_metadata().unwrap().file_type().is_symlink());
    assert_eq!(fs::read(there.join("left/index.js")).unwrap(), b"left\n");
    draw(cx, "git-worktree-task");
    view.update(cx, |app, cx| {
        app.answer_task(app.tasks.reviewing().unwrap(), true, cx)
    });
    wait_for!(|app: &Workbench, _: &App| !app.tasks.busy() && place.join("made/.git").exists());
    let taken = format!(
        "Branch \"fix/it\" is already checked out in the worktree at \"{}\".",
        place.display()
    );
    for (id, list) in [
        ("git.createWorktree", source),
        ("git.checkout", "Select a branch or tag to checkout"),
    ] {
        expect(cx, &taken, "Cancel");
        command(cx, id);
        answer!(list, typed("fix/it"), "");
        done!();
    }
    fs::write(place.join("new.txt"), "").unwrap();
    let question =
        "The worktree contains modified or untracked files. Do you want to force delete?";
    expect(cx, question, "Force Delete");
    command(cx, "git.deleteWorktree");
    answer!(
        "Select a worktree to delete",
        typed("fix-it"),
        "git-worktrees"
    );
    done!();
    assert!(!place.exists() && shared.exists());

    // Settings that turn a part of it off, and all of it.
    set(cx, "git.autorefresh", json!(false));
    fs::write(&one, "again\n").unwrap();
    view.update(cx, |app, cx| app.refresh_git(cx));
    cx.background_executor().timer(Duration::from_secs(1)).await;
    let count = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.git.changes.len());
    assert_eq!(count(cx), 1);
    command(cx, "git.refresh");
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 2);
    set(cx, "git.autorefresh", json!(true));
    key(cx, "ctrl-shift-e");
    draw(cx, "git-decorated");
    set(cx, "git.decorations.enabled", json!(false));
    draw(cx, "git-undecorated");
    key(cx, "ctrl-shift-g");
    set(cx, "git.enabled", json!(false));
    wait_for!(|app: &Workbench, _: &App| {
        app.git.branch.is_empty()
            && (app.empty_views.links.borrow()).contains_key("command:settings")
    });
    draw(cx, "git-off");
    view.read_with(cx, |app, _| {
        for id in ["git.commit", "git.clone", "git.refresh"] {
            assert!(!app.git_command_listed(id), "{id}");
        }
    });
    toast(cx);
    command(cx, "git.fetch");
    assert!(toast(cx).starts_with("Git is turned off."));
    set(cx, "git.enabled", json!(true));
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 2);

    // A clone goes where the setting says, and joins the open folder.
    set(cx, "git.defaultCloneDirectory", json!(clones));
    let url = url::Url::from_file_path(&remote).unwrap();
    let question = "Would you like to open the repository, or add it to the current workspace?";
    expect(cx, question, "Add to Workspace");
    view.update(cx, |app, _| app.folder_changes.decisions.push_back(true));
    command(cx, "git.clone");
    answer!(
        "Provide repository URL",
        Some(format!("git clone {url}")),
        "git-clone"
    );
    answer!("Select as Repository Destination", None, "git-clone-folder");
    let folders = |app: &Workbench| app.workspace.project.folders.len();
    let link = format!("command:{INIT_HERE}");
    view.read_with(cx, |app, _| app.empty_views.links.borrow_mut().clear());
    wait_for!(|app: &Workbench, cx: &App| folders(app) == 2 && answers::done(cx));
    assert_eq!(
        fs::read_to_string(clones.join("bare/file")).unwrap(),
        "initial"
    );
    view.read_with(cx, |app, _| assert!(app.progress.is_empty()));
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 2);
    // Nobody offers a new repository before Git has said that there is none.
    view.read_with(cx, |app, _| {
        assert!(!app.empty_views.links.borrow().contains_key(&link));
    });
    draw(cx, "git-cloned");
    // An extension can name the address and the folder.
    expect(cx, question, "Cancel");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let to = clones.display().to_string();
            app.git_call(0, "git.clone".into(), &json!(url.as_str()), Some(to), w, cx);
        })
        .unwrap();
    wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    assert!(clones.join("bare-1/file").is_file());

    // A clone that writes many files can be stopped, and leaves nothing.
    let many = base.join("many");
    fs::create_dir(&many).unwrap();
    run(&many, &["init", "--template=", "-b", "main"]);
    for name in 0..50 {
        fs::write(many.join(name.to_string()), "").unwrap();
    }
    run(&many, &["add", "--all"]);
    let mut tree = run(&many, &["write-tree"]);
    for _ in 0..3 {
        run(&many, &["read-tree", "--empty"]);
        for name in 0..10 {
            run(&many, &["read-tree", &format!("--prefix={name}/"), &tree]);
        }
        tree = run(&many, &["write-tree"]);
    }
    let commit = run(&many, &["commit-tree", &tree, "-m", "many"]);
    run(&many, &["update-ref", "refs/heads/main", &commit]);
    let url = url::Url::from_file_path(&many).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let to = clones.display().to_string();
            app.git_call(0, "git.clone".into(), &json!(url.as_str()), Some(to), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        app.progress
            .values()
            .any(|progress| progress.percent >= Some(60.))
    });
    draw(cx, "git-cloning");
    assert!(clones.join("many").is_dir());
    view.read_with(cx, |app, _| {
        app.cancel_progress(*app.progress.keys().next().unwrap());
    });
    wait_for!(|app: &Workbench, _: &App| app.progress.is_empty());
    assert!(!clones.join("many").exists());
    println!(
        "Verified a new repository in the open folder, commands that compare, ignore, rename and delete its files, worktrees, clones, and Git turned off and on."
    );
}
