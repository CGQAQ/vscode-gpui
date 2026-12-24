//! What the button and the status bar say about the remote, fetching by
//! itself, and a branch that is protected. Somebody else works in a copy.
use super::{answers, *};
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::{
    git_fixture::{run, seed, write},
    syncing::Next,
};

pub(super) fn launch(root: &Path) -> Launch {
    let (own, ..) = seed(root.parent().unwrap());
    run(&own, &["config", "pull.rebase", "false"]);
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
    let [own, peer, remote] = ["first", "other", "bare.git"].map(|name| base.join(name));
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
    let answer = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let query = app.query.clone();
                query.update(cx, |query, cx| query.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
        key(cx, "enter");
        draw(cx, "");
    };
    // The button stands right above the list.
    let press_button = |cx: &mut AsyncApp| {
        let (x, y) = view.read_with(cx, |app, _| {
            let area = app.changes.scroll.0.borrow().base_handle.bounds();
            (f32::from(area.left()) + 60., f32::from(area.top()) - 21.)
        });
        click(cx, x, y);
        draw(cx, "");
    };
    let shown = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let sync = app.sync_item().unwrap();
            (app.next_step(), app.branch_item().1, sync.text, sync.tip)
        })
    };
    let state = |next, branch: &str, text: &str, tip: &str| {
        (
            Some(next),
            branch.to_owned(),
            text.to_owned(),
            tip.to_owned(),
        )
    };

    // This change stays, and is not offered for a commit.
    set(cx, "git.suggestSmartCommit", json!(false));
    fs::write(own.join("note.txt"), "later").unwrap();
    key(cx, "ctrl-shift-g");
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 1);
    let usual = "Synchronize Changes";
    assert_eq!(shown(cx), state(Next::Commit, "main*", "", usual));

    // Somebody pushes, and the window finds it by itself.
    write(&peer, "theirs");
    run(&peer, &["push", "origin", "main"]);
    set(cx, "git.autofetchPeriod", json!(1));
    view.update(cx, |app, cx| app.simulate_metered(true, cx));
    set(cx, "git.autofetch", json!(true));
    let pause = std::time::Duration::from_secs(2);
    cx.background_executor().timer(pause).await;
    let behind = |app: &Workbench| app.git.tracking.behind;
    assert_eq!(view.read_with(cx, |app, _| behind(app)), 0);
    view.update(cx, |app, cx| app.simulate_metered(false, cx));
    wait_for!(|app: &Workbench, _: &App| app.git.tracking.behind == 1);
    let tip = "Pull 1 commits from origin/main";
    assert_eq!(shown(cx), state(Next::Sync, "main*", "1↓ 0↑", tip));
    set(cx, "git.autofetch", json!(false));
    git(&["commit", "--allow-empty", "-m", "ours"]);
    view.update(cx, |app, cx| app.refresh_git(cx));
    wait_for!(|app: &Workbench, _: &App| app.git.tracking.ahead == 1);
    let tip = "Pull 1 and push 1 commits between origin/main";
    assert_eq!(shown(cx), state(Next::Sync, "main*", "1↓ 1↑", tip));
    draw(cx, "git-sync");
    cx.update(|cx| {
        let question = "This action will pull and push commits from and to \"origin/main\".";
        answers::expect(cx, question, "OK");
    });
    press_button(cx);
    done!();
    assert_eq!(shown(cx), state(Next::Commit, "main*", "", usual));
    let tip = |path: &Path, name: &str| run(path, &["rev-parse", name]);
    assert_eq!(tip(&remote, "main"), tip(&own, "HEAD"));

    // The remote does not have a new branch.
    command(cx, "git.branch");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    answer(cx, "topic");
    done!();
    let publish = "Publish Branch";
    assert_eq!(shown(cx), state(Next::Publish, "topic*", "", publish));
    draw(cx, "git-publish");
    press_button(cx);
    done!();
    assert_eq!(tip(&remote, "topic"), tip(&own, "HEAD"));
    assert_eq!(shown(cx).0, Some(Next::Commit));
    set(cx, "git.showActionButton", json!({"commit": false}));
    view.read_with(cx, |app, _| assert_eq!(app.next_step(), None));
    set(cx, "git.enableStatusBarSync", json!(false));
    view.read_with(cx, |app, _| assert_eq!(app.sync_item(), None));
    set(cx, "git.showActionButton", json!({}));
    set(cx, "git.enableStatusBarSync", json!(true));

    // Work on a protected branch goes to a new one.
    set(cx, "git.branchProtection", json!(["ma*"]));
    command(cx, "git.checkout");
    wait_for!(|app: &Workbench, _: &App| app.choices.len() > 3);
    draw(cx, "git-locked");
    answer(cx, "main");
    done!();
    command(cx, "git.stageAll");
    done!();
    assert_eq!(shown(cx), state(Next::Commit, "main+", "", usual));
    draw(cx, "git-protected");
    let main = tip(&own, "main");
    let question = "You are trying to commit to a protected branch. How would you like to proceed?";
    for button in ["Cancel", "Commit to a New Branch"] {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let input = app.git_commit.input.clone();
                input.update(cx, |input, cx| input.set_value("note", w, cx));
            })
            .unwrap();
        cx.update(|cx| answers::expect(cx, question, button));
        press_button(cx);
        if button != "Cancel" {
            wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
            answer(cx, "saved");
        }
        done!();
    }
    assert_eq!(
        (tip(&own, "main"), tip(&own, "saved~")),
        (main.clone(), main)
    );
    assert_eq!(git(&["log", "-1", "--format=%s"]), "note");
    assert_eq!(shown(cx), state(Next::Publish, "saved", "", publish));
    println!(
        "Verified fetching by itself, the button and the status bar for commits that differ, publishing a branch, and a commit to a protected branch."
    );
}
