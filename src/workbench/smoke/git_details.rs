//! Lists that are too long, files with new names, what shows while Git
//! works, and the Timeline of a file. Git waits here for files with certain
//! names, so that a check can look at the window in the meantime.
use super::{answers, *};
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::{
    changes::Key,
    git_fixture::{put, run, seed, write},
    groups,
    repositories::Id,
    working::Busy,
};
use std::{cell::RefCell, collections::BTreeSet, rc::Rc};
use timeline::Row;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.parent().unwrap();
    let (own, ..) = seed(base);
    let tree = base.join("tree");
    // It has the next commit as well, which has an older author.
    put(&own, "file", "second");
    put(&own, "long", &"The same line again.\n".repeat(20));
    put(&own, ".gitattributes", "slow* filter=slow\n");
    run(&own, &["add", "--all"]);
    let date = "--date=2001-02-03T04:05:06Z";
    run(&own, &["commit", "-m", "second\n\nMore about it", date]);
    let tree = tree.to_str().unwrap();
    run(&own, &["worktree", "add", tree, "-b", "tree"]);
    let shell = base.to_string_lossy().replace('\\', "/");
    // It gives up after a while, so that nothing stays if a check fails.
    let wait = format!("for i in $(seq 200); do test -f '{shell}/go' && break; sleep 0.1; done");
    let slow = format!("touch '{shell}/started'; {wait}; cat");
    run(&own, &["config", "filter.slow.clean", &slow]);
    run(&own, &["config", "pull.rebase", "false"]);
    Launch {
        project: workspace::Project::open(vec![own]).unwrap(),
        files: vec![],
        extensions: vec![],
        disable_extensions: true,
    }
}

fn letters(app: &Workbench) -> Vec<String> {
    let changes = app.git.changes.iter();
    changes
        .map(|change| {
            let sign = if change.staged { "+" } else { "" };
            format!("{sign}{} {}", change.status, name(&change.path))
        })
        .collect()
}

fn timeline(app: &Workbench) -> Vec<String> {
    let rows = app.timeline.rows.iter();
    rows.map(|row| match row {
        Row::Open(open) => open.title().to_owned(),
        Row::Commit(commit) => commit.subject.clone(),
        Row::Provider(item) => item.label.clone(),
        Row::Local(entry) => entry.label().to_owned(),
    })
    .collect()
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    cx.update(answers::install);
    let base = workspace::canonicalize(root.parent().unwrap()).unwrap();
    let [own, peer, remote, tree] =
        ["first", "other", "bare.git", "tree"].map(|name| base.join(name));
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
    let open = |cx: &mut AsyncApp, path: &Path| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(path, None, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let shown = |cx: &mut AsyncApp| view.read_with(cx, |app, _| letters(app));
    let says = |cx: &mut AsyncApp, text: &str| {
        view.read_with(cx, |app, _| {
            app.output.iter().any(|line| line.contains(text))
        })
    };

    // More files than the list may have.
    key(cx, "ctrl-shift-g");
    let packages = own.join("node_modules");
    fs::create_dir(&packages).unwrap();
    for file in ["a", "b", "c", "d"] {
        put(&packages, file, "");
    }
    set(cx, "git.statusLimit", json!(3));
    wait_for!(|app: &Workbench, _: &App| app.git_limits.warning.is_some());
    view.read_with(cx, |app, _| {
        assert_eq!((app.git.changes.len(), app.git.limited), (3, Some(3)));
        let warning = app.git_limits.warning.as_ref().unwrap();
        assert!(
            warning
                .text()
                .ends_with("add \"node_modules\" to .gitignore?")
        );
    });
    draw(cx, "git-too-many");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.answer_limit("Yes", w, cx))
        .unwrap();
    done!();
    assert_eq!(shown(cx), ["U .gitignore"]);
    view.read_with(cx, |app, _| {
        assert!(app.git.limited.is_none() && app.git_limits.warning.is_none());
    });
    set(cx, "git.statusLimit", json!(0));

    // A file with a new name is one row, if enough of it is the same.
    git(&["mv", "long", "longer"]);
    let text = "The same line again.\n".repeat(18) + "Another one.\n";
    put(&own, "longer", &text);
    git(&["add", "longer"]);
    command(cx, "git.refresh");
    wait_for!(|app: &Workbench, _: &App| letters(app).len() == 2);
    assert_eq!(shown(cx), ["+R longer", "U .gitignore"]);
    draw(cx, "git-new-name");
    set(cx, "git.similarityThreshold", json!(100));
    wait_for!(|app: &Workbench, _: &App| letters(app).len() == 3);
    assert_eq!(shown(cx), ["+D long", "+A longer", "U .gitignore"]);
    set(cx, "git.similarityThreshold", json!(50));
    wait_for!(|app: &Workbench, _: &App| letters(app).len() == 2);
    command(cx, "git.unstageAll");
    done!();
    assert_eq!(shown(cx), ["U .gitignore", "D long", "U longer"]);
    git(&["checkout", "--", "long"]);
    fs::remove_file(own.join("longer")).unwrap();

    // Git waits in a filter. Then the list says what is staged before Git has
    // read everything again.
    let foreseen = Rc::new(RefCell::new(BTreeSet::new()));
    let seen = foreseen.clone();
    let watch = cx.update(|cx| {
        cx.observe(view, move |view, cx| {
            let app = view.read(cx);
            if app.git.foreseen {
                seen.borrow_mut().extend(letters(app));
            }
        })
    });
    let (go, started) = (base.join("go"), base.join("started"));
    for (file, shows) in [("slow1", true), ("slow2", false)] {
        put(&own, file, "slow\n");
        command(cx, "git.refresh");
        wait_for!(|app: &Workbench, _: &App| {
            letters(app).iter().any(|row| row.ends_with(file))
        });
        set(cx, "git.optimisticUpdate", json!(shows));
        set(cx, "git.showProgress", json!(shows));
        open(cx, &own.join(file));
        command(cx, "git.stage");
        wait_for!(|_: &Workbench, _: &App| started.exists());
        view.read_with(cx, |app, _| {
            assert!(app.git_update.is_some());
            assert_eq!(app.git_shows_progress(), shows);
            assert!(letters(app).contains(&format!("U {file}")));
        });
        if shows {
            draw(cx, "git-working");
        }
        put(&base, "go", "");
        done!();
        view.read_with(cx, |app, _| {
            assert!(!app.git.foreseen && !app.git_shows_progress());
            let staged = format!("+A {file}");
            assert!(letters(app).contains(&staged));
            assert_eq!(foreseen.borrow().contains(&staged), shows);
        });
        fs::remove_file(&go).unwrap();
        fs::remove_file(&started).unwrap();
    }
    drop(watch);
    git(&["config", "--unset", "filter.slow.clean"]);
    assert!(says(
        cx,
        "[git] > git --literal-pathspecs add -A -- slow1 ["
    ));
    set(cx, "git.showProgress", json!(true));

    // Only what the branch follows comes, and somebody can stop that.
    git(&["commit", "-m", "slow"]);
    write(&peer, "theirs");
    run(&peer, &["push", "origin", "main"]);
    let pulling = base.join("pulling");
    let wait = pulling.to_string_lossy().replace('\\', "/");
    let slow = format!("touch '{wait}'; sleep 20; git-upload-pack");
    git(&["config", "remote.origin.uploadpack", &slow]);
    set(cx, "git.confirmSync", json!(false));
    set(cx, "git.supportCancellation", json!(true));
    command(cx, "git.sync");
    wait_for!(|_: &Workbench, _: &App| pulling.exists());
    view.read_with(cx, |app, _| {
        assert_eq!(app.git_busy_with(), Some(Busy::Sync));
        let item = app.sync_item().unwrap();
        assert!(item.spins && item.command.is_none());
        assert_eq!(item.tip, "Synchronizing Changes...");
        assert_eq!(app.branch_tip("main"), "main, Synchronizing Changes...");
        let progress = app.progress.values().next().unwrap();
        assert!(progress.cancellable && progress.title.starts_with("Syncing. Cancelling"));
        app.cancel_progress(progress.id);
    });
    draw(cx, "git-syncing");
    done!();
    view.read_with(cx, |app, _| {
        assert!(app.progress.is_empty() && app.git_busy_with().is_none());
    });
    git(&["config", "--unset", "remote.origin.uploadpack"]);
    let tip = |path: &Path, name: &str| run(path, &["rev-parse", name]);
    assert_ne!(tip(&own, "origin/main"), tip(&remote, "main"));
    command(cx, "git.fetchRef");
    done!();
    assert_eq!(tip(&own, "origin/main"), tip(&remote, "main"));
    set(cx, "git.commandsToLog", json!(["pull"]));
    // Both have changed the same file.
    git(&["config", "merge.default", "union"]);
    assert!(!says(cx, "Merge made by"));
    command(cx, "git.pullRef");
    done!();
    assert!(says(cx, "Merge made by"), "{:?}", shown(cx));
    command(cx, "git.pushRef");
    done!();
    assert_eq!(tip(&own, "HEAD"), tip(&remote, "main"));

    // The Timeline has what is in no commit yet. Names need some room.
    view.update(cx, |app, cx| {
        app.sidebar_width = 320.;
        cx.notify();
    });
    let file = own.join("file");
    put(&own, "file", "third");
    git(&["add", "file"]);
    put(&own, "file", "fourth");
    command(cx, "git.refresh");
    open(cx, &file);
    command(cx, "timeline.focus");
    wait_for!(|app: &Workbench, _: &App| timeline(app).len() > 3);
    let all = view.read_with(cx, |app, _| timeline(app));
    assert_eq!(all[0], "Staged Changes");
    // Git can list two commits of the same second either way.
    assert!(all[all.len() - 2..].iter().any(|row| row == "initial"));
    set(cx, "git.timeline.showUncommitted", json!(true));
    let all = view.read_with(cx, |app, _| timeline(app));
    assert_eq!(all[..2], ["Uncommitted Changes", "Staged Changes"]);
    let second = all.iter().position(|row| row == "second").unwrap();
    draw(cx, "git-timeline");
    set(cx, "git.timeline.showAuthor", json!(false));
    set(cx, "git.timeline.date", json!("authored"));
    wait_for!(|app: &Workbench, _: &App| {
        timeline(app).last().is_some_and(|row| row == "second")
    });
    draw(cx, "git-timeline-dates");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let time = app.timeline.rows.last().unwrap().timestamp();
            assert_eq!(time, 981_173_106_000);
            for row in [0, 1, second] {
                assert!(app.timeline_item_menu(row, w, cx).is_some());
            }
        })
        .unwrap();
    let commit = tip(&own, "tree");
    key(cx, "end");
    command(cx, "git.timeline.copyCommitId");
    let copied = |cx: &mut AsyncApp| cx.update(|cx| clipboard::get(cx)?.text());
    assert_eq!(copied(cx), Some(commit.clone()));
    command(cx, "git.timeline.copyCommitMessage");
    assert_eq!(copied(cx).as_deref(), Some("second\n\nMore about it"));
    command(cx, "git.timeline.selectForCompare");
    let title = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| match app.front_tab() {
            Some(Tab::Diff(editor, _)) => editor.title.to_string(),
            _ => String::new(),
        })
    };
    for (row, what) in [("home", "Working Tree"), ("down", "Index")] {
        key(cx, row);
        command(cx, "git.timeline.compareWithSelected");
        let wanted = format!("file ({}) ↔ file ({what})", &commit[..8]);
        wait_for!(|app: &Workbench, _: &App| {
            matches!(app.front_tab(), Some(Tab::Diff(editor, _)) if editor.title == wanted)
        });
        if row == "home" {
            draw(cx, "git-timeline-compare");
        }
        command(cx, "timeline.focus");
        assert_eq!(view.read_with(cx, |app, _| timeline(app)).len(), all.len());
    }
    command(cx, "git.timeline.openDiff");
    wait_for!(|app: &Workbench, _: &App| {
        matches!(app.front_tab(), Some(Tab::Diff(editor, _)) if editor.git.is_some())
    });
    assert_eq!(title(cx), "file (Index)");
    assert_eq!(view.read_with(cx, |app, _| timeline(app)).len(), all.len());

    // A file of another worktree beside the one here.
    put(&tree, "file", "elsewhere");
    set(cx, "git.detectWorktrees", json!(true));
    wait_for!(|app: &Workbench, _: &App| app.repositories.all.len() == 2);
    key(cx, "ctrl-shift-g");
    let other = tree.join("file");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let id = app.repositories.around(&other).unwrap().id;
            app.show_repository(Id::Git(id), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| letters(app) == ["M file"]);
    draw(cx, "");
    view.update(cx, |app, _| {
        assert!(app.change_of_worktree().is_none());
        let changed = Key::File(groups::CHANGES, other.clone());
        let row = app.changes.rows.iter().position(|row| row.key == changed);
        app.changes.select(row.unwrap());
        assert!(app.change_of_worktree().is_some());
    });
    command(cx, "git.compareWithWorkspace");
    let address = |path: &Path| String::from(url::Url::from_file_path(path).unwrap());
    let sides = [address(&file), address(&other)];
    wait_for!(|app: &Workbench, _: &App| {
        matches!(app.front_tab(), Some(Tab::Diff(editor, _))
            if [&editor.original, &editor.modified] == [&sides[0], &sides[1]])
    });
    assert_eq!(title(cx), "file (Working Tree)");
    draw(cx, "git-worktree-compare");
    println!(
        "Verified a list with a limit, files with new names, what shows while Git works, a sync that stops, commands for one branch, changes and comparisons in the Timeline, and a worktree beside the main one."
    );
}
