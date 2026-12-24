//! Stage, unstage, discard and commit in a repository of its own, whose
//! remote is a folder beside it.
use super::{answers, pairs_probe::editor, *};
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::{
    changes::*,
    git_fixture::run,
    groups::{CHANGES, STAGED, UNTRACKED},
};

const TEXT: &str = "one\ntwo\nthree\nfour\nfive\n";

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("git-commits")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    let remote = base.with_extension("remote");
    for path in [&base, &remote] {
        fs::create_dir(path).unwrap();
    }
    run(&remote, &["init", "--bare", "--template=", "-b", "main"]);
    run(&base, &["init", "--template=", "-b", "main"]);
    for (name, value) in [
        ("core.autocrlf", "false"),
        ("commit.gpgsign", "false"),
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
    ] {
        run(&base, &["config", name, value]);
    }
    run(
        &base,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    for name in ["a.txt", "b.txt", "c.txt"] {
        fs::write(base.join(name), TEXT).unwrap();
    }
    run(&base, &["add", "--all"]);
    run(&base, &["commit", "-m", "base"]);
    for name in ["a.txt", "b.txt"] {
        fs::write(base.join(name), TEXT.replace("two", "2")).unwrap();
    }
    for name in ["new.txt", "old.txt"] {
        fs::write(base.join(name), "new\n").unwrap();
    }
    Launch::from_args([
        "--disable-extensions".into(),
        base.clone().into_os_string(),
        base.join("a.txt").into_os_string(),
    ])
    .unwrap()
}

/// Groups in capitals, and the files below them.
fn listed(app: &Workbench) -> Vec<String> {
    let text = |row: &Row| match &row.key {
        Key::Group(group) => app.change_group(*group).0.to_uppercase(),
        Key::Repository | Key::Folder(..) => row.names.clone(),
        Key::Message(_) => "message".into(),
        Key::File(_, path) => path.file_name().unwrap().to_string_lossy().into_owned(),
    };
    app.changes.rows.iter().map(text).collect()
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
    let base = workspace::canonicalize(folder(root)).unwrap();
    let git = |args: &[&str]| run(&base, args);
    cx.update(answers::install);
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    // A command is done once nothing runs and no question is left.
    macro_rules! done {
        () => {
            wait_for!(|app: &Workbench, cx: &App| app.git_update.is_none() && answers::done(cx))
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
    let rows = |cx: &mut AsyncApp| view.read_with(cx, |app, _| listed(app));
    // The buttons of a row stand before its letter or its number.
    let press_button = |cx: &mut AsyncApp, name: &str, from_right: f32| {
        let (x, y) = view.read_with(cx, |app, _| {
            let row = listed(app).iter().position(|row| row == name).unwrap();
            let scroll = app.changes.scroll.0.borrow();
            let area = scroll.base_handle.bounds();
            let top = area.top() + scroll.base_handle.offset().y;
            (
                f32::from(area.right()) - from_right,
                f32::from(top) + row as f32 * 22. + 11.,
            )
        });
        click(cx, x, y);
        draw(cx, "");
    };
    let message = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            app.git_commit.input.read(cx).value().to_string()
        })
    };
    let toast = |cx: &mut AsyncApp| {
        let toast = view.update(cx, |app, _| app.toast.take());
        toast.map(|(_, text)| text).unwrap_or_default()
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let file = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| assert!(app.open_file(&file, None, w, cx)))
            .unwrap();
        draw(cx, "");
    };
    let select = |cx: &mut AsyncApp, range: std::ops::Range<usize>| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = editor(app).clone();
                editor.update(cx, |state, cx| state.set_selected_range(range, cx));
                w.focus(&editor.focus_handle(cx), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp| {
        command(cx, NEXT_INPUT);
        press(cx, "cmd-a backspace");
    };

    // Everything is where VS Code shows it, with a button for each group.
    set(cx, "scm.alwaysShowActions", json!(true));
    set(cx, "git.discardUntrackedChangesToTrash", json!(false));
    press(cx, "ctrl-shift-g");
    wait_for!(|app: &Workbench, _: &App| listed(app).len() == 5);
    let all = ["CHANGES", "a.txt", "b.txt", "new.txt", "old.txt"];
    assert_eq!(rows(cx), all);
    draw(cx, "git-commits");
    set(cx, "git.untrackedChanges", json!("separate"));
    let separate = [
        "CHANGES",
        "a.txt",
        "b.txt",
        "UNTRACKED CHANGES",
        "new.txt",
        "old.txt",
    ];
    assert_eq!(rows(cx), separate);
    let count = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.scm_count());
    assert_eq!(count(cx), 4);
    set(cx, "git.countBadge", json!("tracked"));
    assert_eq!(count(cx), 2);
    set(cx, "git.alwaysShowStagedChangesResourceGroup", json!(true));
    assert_eq!(rows(cx)[0], "STAGED CHANGES");
    draw(cx, "git-groups");
    // All changes are only those that Git knows now.
    command(cx, "git.stageAll");
    done!();
    assert_eq!(git(&["diff", "--cached", "--name-only"]), "a.txt\nb.txt");
    set(cx, "git.untrackedChanges", json!("hidden"));
    set(cx, "git.countBadge", json!("all"));
    assert_eq!(rows(cx), ["STAGED CHANGES", "a.txt", "b.txt"]);
    set(cx, "git.untrackedChanges", json!("mixed"));
    set(cx, "git.alwaysShowStagedChangesResourceGroup", json!(false));

    // Buttons of a row and of a group.
    press_button(cx, "b.txt", 38.);
    done!();
    assert_eq!(git(&["diff", "--cached", "--name-only"]), "a.txt");
    press_button(cx, "STAGED CHANGES", 38.);
    done!();
    assert_eq!(git(&["diff", "--cached", "--name-only"]), "");
    let question = "Are you sure you want to discard changes in 'b.txt'?";
    expect(cx, question, "Cancel");
    press_button(cx, "b.txt", 62.);
    done!();
    assert_eq!(rows(cx), all);
    expect(cx, question, "Discard File");
    press_button(cx, "b.txt", 62.);
    done!();
    assert_eq!(fs::read_to_string(base.join("b.txt")).unwrap(), TEXT);
    open(cx, "old.txt");
    expect(
        cx,
        "Are you sure you want to DELETE the following untracked file: 'old.txt'?",
        "Delete File",
    );
    command(cx, "git.clean");
    done!();
    assert!(!base.join("old.txt").exists());
    assert_eq!(view.read_with(cx, |app, _| app.tabs.len()), 1);
    assert_eq!(rows(cx), ["CHANGES", "a.txt", "new.txt"]);

    // A click compares a file or opens it. The comparison goes when it is staged.
    let is_diff = |app: &Workbench, _: &App| matches!(app.front_tab(), Some(Tab::Diff(..)));
    press_button(cx, "a.txt", 160.);
    wait_for!(is_diff);
    set(cx, "git.closeDiffOnOperation", json!(true));
    command(cx, "git.stage");
    done!();
    let tabs = |app: &Workbench| app.tabs.iter().map(|tab| tab.title().to_owned()).collect();
    let titles: Vec<String> = view.read_with(cx, |app, _| tabs(app));
    assert_eq!(titles, ["a.txt"]);
    command(cx, "git.unstageAll");
    done!();
    set(cx, "git.openDiffOnClick", json!(false));
    press_button(cx, "new.txt", 160.);
    let titles: Vec<String> = view.read_with(cx, |app, _| tabs(app));
    assert_eq!(titles, ["a.txt", "new.txt"]);
    set(cx, "git.openDiffOnClick", json!(true));

    // Nothing is staged, and the editor has a change that is not saved.
    open(cx, "a.txt");
    select(cx, 0..0);
    press(cx, "z");
    write(cx);
    press(cx, "f i r s t");
    expect(
        cx,
        "The following file has unsaved changes which won't be included in the commit if you proceed: a.txt.",
        "Save All & Commit Changes",
    );
    expect(cx, "There are no staged changes to commit.", "Yes");
    press(cx, "cmd-enter");
    done!();
    assert_eq!(message(cx), "");
    assert_eq!(git(&["log", "-1", "--format=%s"]), "first");
    assert_eq!(git(&["show", "--name-only", "--format="]), "a.txt\nnew.txt");
    assert!(git(&["show", "HEAD:a.txt"]).starts_with("zone\n2\n"));
    assert!(rows(cx).is_empty());

    // The commit goes back into the field, and comes from it again.
    command(cx, "git.undoCommit");
    done!();
    assert_eq!(message(cx), "first");
    assert_eq!(rows(cx), ["STAGED CHANGES", "a.txt", "new.txt"]);
    command(cx, "git.commitStagedSigned");
    done!();
    let signed = "Signed-off-by: Test <test@example.com>";
    assert_eq!(git(&["log", "-1", "--format=%b"]), signed);
    let old = git(&["rev-parse", "HEAD"]);
    set(cx, "git.useEditorAsCommitInput", json!(false));
    command(cx, "git.commitAmend");
    done!();
    assert_eq!(git(&["log", "-1", "--format=%s"]), "first");
    assert_eq!(git(&["rev-list", "--count", "HEAD"]), "2");
    expect(
        cx,
        "Are you sure you want to create an empty commit?",
        "Yes",
    );
    command(cx, "git.commitEmpty");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "git-ask-message");
    press(cx, "e enter");
    done!();
    assert_eq!(git(&["log", "-1", "--format=%s"]), "e");
    assert_ne!(git(&["rev-parse", "HEAD~"]), "");
    assert!(!old.is_empty());

    // Only the selected lines, with keys in an ordinary editor.
    open(cx, "c.txt");
    select(cx, 0..3);
    press(cx, "x");
    let text = "x\ntwo\nthree\nfour\nfive\n";
    let end = text.len();
    select(cx, end - 5..end - 1);
    press(cx, "y cmd-s");
    wait_for!(
        |app: &Workbench, _: &App| app.tabs.iter().all(|tab| !tab.dirty())
            && app.git.changes.iter().any(|change| !change.staged)
    );
    select(cx, 0..1);
    press(cx, "cmd-k cmd-alt-s");
    done!();
    assert_eq!(git(&["show", ":c.txt"]), "x\ntwo\nthree\nfour\nfive");
    assert_eq!(rows(cx), ["STAGED CHANGES", "c.txt", "CHANGES", "c.txt"]);
    let last = text.len() - 5;
    select(cx, last..last);
    press(cx, "cmd-k cmd-r");
    done!();
    let saved = fs::read_to_string(base.join("c.txt")).unwrap();
    assert_eq!(saved, text);
    let file = base.join("c.txt");
    wait_for!(|app: &Workbench, _: &App| {
        let session = app.gutters.of(&file);
        listed(app).len() == 2 && session.is_some_and(|s| !s.stale && s.marks.is_empty())
    });

    // What is wrong with a message.
    set(cx, "git.inputValidation", json!(true));
    set(cx, "git.inputValidationSubjectLength", json!(6));
    write(cx);
    press(cx, "o n e space t w o");
    let note = |cx: &mut AsyncApp| {
        let note = view.read_with(cx, |app, cx| app.message_note(cx));
        note.map(|note| note.text)
    };
    assert_eq!(
        note(cx).as_deref(),
        Some("1 character over 6 in current line")
    );
    draw(cx, "git-message-note");
    press(cx, "escape");
    assert_eq!(note(cx), None);
    assert_eq!(message(cx), "one two");
    press(cx, "s");
    assert!(note(cx).is_some());
    let fix = view.read_with(cx, |app, cx| app.message_note(cx).unwrap().fixes[0]);
    view.downgrade()
        .update_in(cx, |app, w, cx| app.fix_message(fix, w, cx))
        .unwrap();
    assert_eq!(message(cx), "one\ntwos");
    assert_eq!(note(cx), None);

    // A hook refuses the commit. Skipping it takes a setting and a yes.
    let hooks = base.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    let hook = hooks.join("pre-commit");
    fs::write(&hook, "#!/bin/sh\necho 'no way' >&2\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    }
    toast(cx);
    press(cx, "cmd-enter");
    done!();
    assert_eq!(toast(cx), "Git: no way");
    assert_eq!(message(cx), "one\ntwos");
    command(cx, "git.commitNoVerify");
    done!();
    assert!(toast(cx).starts_with("Commits without verification are not allowed"));
    set(cx, "git.allowNoVerifyCommit", json!(true));
    set(cx, "git.postCommitCommand", json!("push"));
    draw(cx, "git-commit-push");
    expect(
        cx,
        "You are about to commit your changes without verification, this skips pre-commit hooks and can be undesirable.",
        "OK",
    );
    expect(
        cx,
        "The branch \"main\" has no remote branch. Would you like to publish this branch?",
        "OK",
    );
    command(cx, "git.commitNoVerify");
    done!();
    assert_eq!(toast(cx), "");
    let remote = base.with_extension("remote");
    assert_eq!(run(&remote, &["log", "-1", "--format=%s"]), "one twos");
    fs::remove_file(&hook).unwrap();

    // The template of the repository waits in the field.
    fs::write(base.join(".git/template"), "# Say why\nWhy: \n").unwrap();
    git(&["config", "commit.template", ".git/template"]);
    set(cx, "git.inputValidation", json!(false));
    set(cx, "git.postCommitCommand", json!("none"));
    fs::write(base.join("new.txt"), "newer\n").unwrap();
    view.update(cx, |app, cx| app.refresh_git(cx));
    wait_for!(|app: &Workbench, cx: &App| {
        let input = app.git_commit.input.read(cx);
        input.value().starts_with("Why:") && listed(app).len() == 2
    });
    write(cx);
    command(cx, "git.restoreCommitTemplate");
    assert!(message(cx).starts_with("Why:"));
    view.read_with(cx, |app, _| {
        let file = base.join("new.txt");
        assert_eq!(app.changes_below(CHANGES, &file).len(), 1);
        assert!(app.changes_below(STAGED, &file).is_empty());
        assert!(app.changes_below(UNTRACKED, &file).is_empty());
    });
    println!(
        "Verified staging, discarding and committing files and lines, questions before a commit, notes about a message, hooks, a push afterwards and a template."
    );
}
