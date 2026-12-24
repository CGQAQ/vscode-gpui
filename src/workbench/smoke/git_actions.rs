//! Branches, tags, stashes and a remote that is a folder. Somebody else works
//! in a copy of it.
use super::{answers, *};
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::git_fixture::{run, seed, write};

pub(super) fn launch(root: &Path) -> Launch {
    let (selected, other, _) = seed(root.parent().unwrap());
    run(&selected, &["config", "pull.rebase", "false"]);
    write(&other, "from peer");
    run(&other, &["push", "origin", "main"]);
    Launch {
        project: workspace::Project::open(vec![other, selected]).unwrap(),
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
) {
    cx.update(answers::install);
    let base = workspace::canonicalize(root.parent().unwrap()).unwrap();
    let [own, peer, remote] = ["first", "other", "bare.git"].map(|name| base.join(name));
    let file = own.join("file");
    let git = |args: &[&str]| run(&own, args);
    let text = || fs::read_to_string(&file).unwrap();
    let branch = || git(&["branch", "--show-current"]);
    let tip = |path: &Path, name: &str| run(path, &["rev-parse", name]);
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
    // Wait for a list or a field with this text in it, type, and press Enter.
    macro_rules! answer {
        ($placeholder:expr, $typed:expr) => {
            answer!($placeholder, $typed, "")
        };
        ($placeholder:expr, $typed:expr, $picture:expr) => {{
            wait_for!(|app: &Workbench, _: &App| {
                app.picker
                    .as_ref()
                    .is_some_and(|p| p.prompt() == $placeholder)
            });
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    let query = app.query.clone();
                    query.update(cx, |query, cx| query.replace_all($typed, w, cx));
                })
                .unwrap();
            draw(cx, "");
            draw(cx, $picture);
            let titles: Vec<String> = view.read_with(cx, |app, _| {
                app.choices
                    .iter()
                    .map(|row| row.title.to_string())
                    .collect()
            });
            key(cx, "enter");
            draw(cx, "");
            titles
        }};
    }

    let peer_head = tip(&peer, "HEAD");
    wait_for!(|app: &Workbench, _: &App| app.repositories.all.len() == 2);
    command(cx, "git.selectRepository");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let position = app.choices.iter().position(|v| v.index == 1).unwrap();
            app.choose(position, w, cx);
            assert_eq!(app.git_root(), own);
            assert!(app.sidebar == Sidebar::Git);
        })
        .unwrap();
    let old = tip(&own, "HEAD");
    command(cx, "git.fetch");
    done!();
    assert_eq!(tip(&own, "origin/main"), peer_head);
    assert_eq!(tip(&own, "HEAD"), old);
    command(cx, "git.pull");
    done!();
    assert_eq!(text(), "from peer");

    // A name that nothing has becomes a new branch.
    let checkout = "Select a branch or tag to checkout";
    command(cx, "git.checkout");
    wait_for!(|app: &Workbench, _: &App| app.choices.len() == 5);
    draw(cx, "git-checkout");
    let rows = answer!(checkout, "my topic");
    assert_eq!(rows[0], "Create new branch...");
    assert!(!rows.contains(&"main".to_owned()), "{rows:?}");
    done!();
    assert_eq!(branch(), "my-topic");

    // A prefix, and what happens to a name.
    set(cx, "git.branchPrefix", json!("fix/"));
    let name = "Branch name";
    command(cx, "git.branch");
    answer!(name, "fix/one two", "git-branch-name");
    done!();
    assert_eq!(branch(), "fix/one-two");
    let head = write(&own, "ours");
    let publish =
        "The branch \"fix/one-two\" has no remote branch. Would you like to publish this branch?";
    expect(cx, publish, "OK");
    command(cx, "git.push");
    done!();
    assert_eq!(tip(&remote, "fix/one-two"), head);
    command(cx, "git.renameBranch");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    // Only what stands after the prefix is selected.
    for letter in ["n", "e", "w", "enter"] {
        key(cx, letter);
        draw(cx, "");
    }
    done!();
    assert_eq!(branch(), "fix/new");

    // A checkout would lose a change, so that goes into a stash.
    fs::write(&file, "draft").unwrap();
    expect(
        cx,
        "Your local changes would be overwritten by checkout.",
        "Stash & Checkout",
    );
    command(cx, "git.checkout");
    let rows = answer!(checkout, "origin/main");
    assert_eq!(rows[0], "origin/main");
    let message = "Stash message";
    answer!(message, "my draft");
    done!();
    assert_eq!((branch(), text()), ("main".into(), "from peer".into()));
    command(cx, "git.stashView");
    let rows = answer!("Pick a stash to view", "", "git-stashes");
    assert_eq!(rows, ["#0: my draft"]);
    done!();
    // Until the stash is there, no editor is open.
    wait_for!(|app: &Workbench, _: &App| matches!(app.tabs.get(app.active), Some(Tab::Changes(_))));
    draw(cx, "git-stash-file");
    let question = "Are you sure you want to drop the stash: my draft?";
    for button in ["Cancel", "Yes"] {
        assert!(git(&["stash", "list"]).contains("my draft"));
        expect(cx, question, button);
        command(cx, "git.stashDrop");
        answer!("Pick a stash to drop", "");
        done!();
    }
    assert_eq!(git(&["stash", "list"]), "");
    command(cx, "git.stashPopLatest");
    done!();
    assert_eq!(toast(cx), "There are no stashes in the repository.");
    fs::write(&file, "later").unwrap();
    command(cx, "git.stash");
    answer!(message, "");
    done!();
    assert_eq!(text(), "from peer");
    command(cx, "git.stashPopLatest");
    done!();
    assert_eq!((text().as_str(), &*git(&["stash", "list"])), ("later", ""));

    // Both have changed the line. Going back takes a yes.
    write(&own, "mine");
    let mine = tip(&own, "HEAD");
    let other = "Select a branch or tag to merge from";
    command(cx, "git.merge");
    let rows = answer!(other, "fix");
    assert_eq!(rows, ["fix/new", "origin/fix/one-two"]);
    done!();
    assert!(text().contains("<<<<<<<"));
    assert!(toast(cx).contains("There are merge conflicts."));
    expect(
        cx,
        "Are you sure you want to abort the merge?",
        "Abort Merge",
    );
    command(cx, "git.mergeAbort");
    done!();
    assert_eq!((text().as_str(), tip(&own, "HEAD")), ("mine", mine));
    let unmerged = "The branch \"fix/new\" is not fully merged. Delete anyway?";
    let delete = "Select a branch to delete";
    git(&["branch", "--unset-upstream", "fix/new"]);
    expect(cx, unmerged, "Delete Branch");
    command(cx, "git.deleteBranch");
    answer!(delete, "fix");
    done!();
    assert!(!git(&["branch"]).contains("fix/new"));
    let question =
        "Are you sure you want to delete the branch \"fix/one-two\" of the remote \"origin\"?";
    expect(cx, question, "Delete Branch");
    command(cx, "git.deleteRemoteBranch");
    answer!("Select a remote branch to delete", "");
    done!();
    assert_eq!(
        run(&remote, &["branch", "--format=%(refname:short)"]),
        "main"
    );

    // Tags, here and on the remote.
    command(cx, "git.createTag");
    answer!("Tag name", "version 1");
    answer!("Message", "The first");
    done!();
    command(cx, "git.pushTags");
    done!();
    assert_eq!(run(&remote, &["tag", "-n"]), "version-1       The first");
    let question =
        "Are you sure you want to delete the tag \"version-1\" of the remote \"origin\"?";
    expect(cx, question, "Delete Tag");
    command(cx, "git.deleteRemoteTag");
    answer!("Select a remote tag to delete", "");
    done!();
    assert_eq!(run(&remote, &["tag"]), "");
    command(cx, "git.deleteTag");
    answer!("Select a tag to delete", "", "git-tags");
    done!();
    assert_eq!(git(&["tag"]), "");

    // Commits that others have are only replaced after a setting and a yes.
    command(cx, "git.push");
    done!();
    git(&["commit", "--amend", "-m", "mine, again"]);
    let again = tip(&own, "HEAD");
    toast(cx);
    command(cx, "git.push");
    done!();
    assert!(toast(cx).starts_with("Can't push refs to remote."));
    command(cx, "git.pushForce");
    done!();
    assert!(toast(cx).starts_with("Force push is not allowed"));
    set(cx, "git.allowForcePush", json!(true));
    set(cx, "git.showPushSuccessNotification", json!(true));
    let question = "You are about to force push your changes, this can be destructive and could inadvertently overwrite changes made by others.";
    expect(cx, question, "Cancel");
    command(cx, "git.pushForce");
    done!();
    assert_ne!(tip(&remote, "main"), again);
    expect(cx, question, "OK");
    command(cx, "git.pushForce");
    done!();
    assert_eq!(toast(cx), "Successfully pushed.");
    assert_eq!(tip(&remote, "main"), again);

    // Both sides have something new.
    run(&peer, &["fetch"]);
    run(&peer, &["reset", "--hard", "origin/main"]);
    fs::write(peer.join("theirs"), "theirs").unwrap();
    run(&peer, &["add", "--all"]);
    run(&peer, &["commit", "-m", "theirs"]);
    run(&peer, &["push"]);
    write(&own, "last");
    let question = "This action will pull and push commits from and to \"origin/main\".";
    expect(cx, question, "OK, Don't Show Again");
    command(cx, "git.syncRebase");
    done!();
    assert!(own.join("theirs").exists());
    assert_eq!(tip(&remote, "main"), tip(&own, "HEAD"));
    assert_eq!(git(&["log", "-2", "--format=%s"]), "last\ntheirs");
    view.read_with(cx, |app, _| {
        assert_eq!(app.settings.user["git.confirmSync"], json!(false));
    });

    // One more remote, whose branch is checked out by itself.
    command(cx, "git.addRemote");
    answer!("Repository URL", peer.to_str().unwrap());
    answer!("Remote name", "peer");
    done!();
    assert_eq!(git(&["remote"]), "origin\npeer");
    command(cx, "git.checkoutDetached");
    answer!("Select a branch to checkout in detached mode", "peer/main");
    done!();
    assert_eq!(
        (branch(), tip(&own, "HEAD")),
        ("".into(), tip(&peer, "HEAD"))
    );
    command(cx, "git.push");
    done!();
    let text = "Please check out a branch to push to a remote.";
    assert_eq!(toast(cx), text);
    command(cx, "git.removeRemote");
    let rows = answer!("Pick a remote to remove", "peer");
    assert_eq!(rows[0], "peer");
    done!();
    assert_eq!(git(&["remote"]), "origin");

    // A commit of one branch goes to another, and then a branch follows it.
    let switch = "Select a branch or tag to checkout";
    command(cx, "git.checkout");
    answer!(switch, "main");
    done!();
    set(cx, "git.branchPrefix", json!(""));
    command(cx, "git.branchFrom");
    answer!("Select a ref to create the branch from", "main");
    answer!(name, "side");
    done!();
    assert_eq!(branch(), "side");
    let commit = |name: &str| {
        fs::write(own.join(name), name).unwrap();
        git(&["add", "--all"]);
        git(&["commit", "-m", name]);
        tip(&own, "HEAD")
    };
    let side = commit("work");
    command(cx, "git.checkout");
    answer!(switch, "main");
    done!();
    assert!(!own.join("work").exists());
    commit("more");
    command(cx, "git.cherryPick");
    answer!("Commit Hash", side);
    done!();
    assert_eq!(git(&["log", "-2", "--format=%s"]), "work\nmore");
    command(cx, "git.checkout");
    answer!(switch, "side");
    done!();
    commit("last");
    command(cx, "git.rebase");
    answer!("Select a branch to rebase onto", "main");
    done!();
    assert_eq!(git(&["log", "-3", "--format=%s"]), "last\nwork\nmore");
    assert_eq!(tip(&own, "HEAD~"), tip(&own, "main"));
    println!(
        "Verified fetching, pulling and publishing, new branches and their names, a checkout with changes, stashes, tags, a merge with conflicts, a forced push, a sync, a cherry-pick and a rebase."
    );
}
