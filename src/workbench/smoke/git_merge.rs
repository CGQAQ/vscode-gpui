use super::*;
use source_control::{git_fixture::run, merge, merge_fixture};

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    if std::env::var_os("CODE_GPUI_GIT_RENAME_PROBE").is_some() {
        merge_fixture::seed_renames(root);
    } else if std::env::var_os("CODE_GPUI_GIT_MERGE_DELETE_PROBE").is_some() {
        merge_fixture::seed_file_choices(root, file);
    } else {
        merge_fixture::seed(root, file, "diff3");
    }
    Launch::from_args([
        "--disable-extensions".into(),
        root.as_os_str().into(),
        file.as_os_str().into(),
    ])
    .unwrap()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    file: &Path,
    cx: &mut gpui::AsyncApp,
    key: impl Fn(&mut gpui::AsyncApp, &'static str),
) {
    cx.update(modal::install);
    let original = fs::read_to_string(file).unwrap();
    let unresolved = run(root, &["ls-files", "-u"]);
    view.update(cx, |app, cx| app.refresh_git(cx));
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .git
        .changes
        .iter()
        .any(|c| c.conflict && c.path == file));
    let command = |cx: &mut gpui::AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_commands_filtered(id, w, cx);
                assert_eq!(COMMANDS[app.choices[app.selected].index].0, id);
            })
            .unwrap();
        key(cx, "enter");
    };
    let unchanged = || {
        assert_eq!(fs::read_to_string(file).unwrap(), original);
        assert_eq!(run(root, &["ls-files", "-u"]), unresolved);
    };
    let result = |cx: &gpui::AsyncApp| {
        view.read_with(cx, |app, _| {
            app.tabs[app.active].doc().unwrap().text.to_string()
        })
    };
    command(cx, "git.openChange");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .active_merge()
        .is_some());
    command(cx, merge::BOTH);
    assert!(result(cx).starts_with("current one\nincoming one\n"));
    key(cx, "cmd-s");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .git_update
        .is_none());
    unchanged();
    for cancel in [true, false] {
        command(cx, merge::ABORT);
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .git_update
            .is_none()
            && app.active_merge().is_some() == cancel);
        unchanged();
    }
    command(cx, merge::OPEN);
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .active_merge()
        .is_some());
    key(cx, "f7");
    command(cx, merge::INCOMING);
    assert!(result(cx).ends_with("incoming two\n"));
    key(cx, "f7");
    command(cx, merge::CURRENT);
    assert_eq!(
        result(cx),
        "current one\nalpha\nbravo\ncharlie\ndelta\nincoming two\n"
    );
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let ix = app.active;
            app.tabs[ix].editor().unwrap().update(cx, |state, cx| {
                let text = format!("{}manual addition\n", state.value());
                state.replace_all(text, w, cx);
            });
            app.changed(ix, w, cx);
        })
        .unwrap();
    let expected = result(cx);
    key(cx, "cmd-s");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .git_update
        .is_none());
    unchanged();
    command(cx, merge::ACCEPT);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.git_update.is_none()
            && app.active_merge().is_none()
            && !app.git.changes.iter().any(|c| c.conflict)
            && app
                .index(file)
                .and_then(|i| app.tabs[i].doc())
                .is_some_and(|doc| !doc.dirty() && doc.text.as_ref() == expected)
    });
    assert_eq!(fs::read_to_string(file).unwrap(), expected);
    assert_eq!(run(root, &["show", ":notes.txt"]), expected.trim_end());
    assert_eq!(run(root, &["show", ":keep"]), "staged");
    assert_eq!(fs::read_to_string(root.join("keep")).unwrap(), "unstaged\n");
    assert!(root.join(".git/MERGE_HEAD").exists());
    println!(
        "Verified three-way conflict review, acceptance, abort, manual editing and confirmed single-file completion."
    );
}

pub(super) async fn file_choices(
    view: &Entity<Workbench>,
    root: &Path,
    file: &Path,
    cx: &mut gpui::AsyncApp,
    draw: impl Fn(&mut gpui::AsyncApp, &str),
    key: impl Fn(&mut gpui::AsyncApp, &'static str),
) {
    cx.update(modal::install);
    let before = run(root, &["ls-files", "-u"]);
    let original = fs::read_to_string(file).unwrap();
    view.update(cx, |app, cx| app.refresh_git(cx));
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .git
        .changes
        .iter()
        .filter(|c| c.conflict)
        .count()
        == 3);
    let command = |cx: &mut gpui::AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_commands_filtered(id, w, cx);
                assert_eq!(COMMANDS[app.choices[app.selected].index].0, id);
            })
            .unwrap();
        key(cx, "enter");
    };
    let needs_choice = |app: &Workbench, _: &App| {
        app.active_merge().is_some() && !app.merge_available(merge::ACCEPT)
    };
    command(cx, merge::OPEN);
    wait_until!(view, cx, needs_choice);
    command(cx, merge::KEEP);
    command(cx, merge::DELETE);
    draw(cx, "merge-delete");
    command(cx, merge::ACCEPT);
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .git_update
        .is_none()
        && app.active_merge().is_some());
    assert_eq!(run(root, &["ls-files", "-u"]), before);
    assert_eq!(fs::read_to_string(file).unwrap(), original);
    command(cx, merge::ACCEPT);
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .git_update
        .is_none()
        && app.active_merge().is_none()
        && app.index(file).is_none()
        && app.git.changes.iter().filter(|c| c.conflict).count() == 2);
    assert!(!file.exists());
    for (name, mode, left) in [("take.txt", "100755", 1), ("mode.sh", "100644", 0)] {
        let path = root.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&path, None, w, cx));
            })
            .unwrap();
        command(cx, merge::OPEN);
        wait_until!(view, cx, needs_choice);
        if name == "mode.sh" {
            command(cx, merge::CURRENT);
            view.read_with(cx, |app, _| assert!(!app.merge_available(merge::ACCEPT)));
            command(cx, merge::INCOMING_MODE);
            draw(cx, "merge-mode");
        } else {
            command(cx, merge::KEEP);
        }
        key(cx, "cmd-s");
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .git_update
            .is_none()
            && app.active_merge().is_none()
            && app.git.changes.iter().filter(|c| c.conflict).count() == left);
        assert!(run(root, &["ls-files", "--stage", "--", name]).starts_with(mode));
        assert_eq!(fs::read_to_string(path).unwrap(), format!("main {name}\n"));
    }
    assert!(run(root, &["ls-files", "-u"]).is_empty());
    assert_eq!(run(root, &["show", ":keep"]), "staged");
    assert_eq!(fs::read_to_string(root.join("keep")).unwrap(), "unstaged\n");
    assert!(root.join(".git/MERGE_HEAD").exists());
    println!(
        "Verified explicit delete approval, keeping the surviving file, independent mode and text choices and unrelated changes."
    );
}

pub(super) async fn renames(
    view: &Entity<Workbench>,
    root: &Path,
    file: &Path,
    cx: &mut gpui::AsyncApp,
    key: impl Fn(&mut gpui::AsyncApp, &'static str),
) {
    cx.update(modal::install);
    view.update(cx, |app, cx| app.refresh_git(cx));
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .git
        .grouped_changes());
    let before = run(root, &["ls-files", "-u"]);
    let command = |cx: &mut gpui::AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_commands_filtered(id, w, cx);
                assert_eq!(COMMANDS[app.choices[app.selected].index].0, id);
            })
            .unwrap();
        key(cx, "enter");
    };
    view.read_with(cx, |app, _| {
        let visible = app
            .git
            .changes
            .iter()
            .filter(|c| app.git.visible_change(c) && app.git.rename_for(c).is_some())
            .count();
        assert_eq!(visible, 3);
        assert_eq!(app.active_path(), Some(file));
    });
    key(cx, "x");
    view.read_with(cx, |app, _| assert!(app.tabs[app.active].dirty()));
    command(cx, merge::OPEN);
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .git_update
        .is_none());
    view.read_with(cx, |_, cx| assert_eq!(modal::prompt_count(cx), 0));
    key(cx, "cmd-z");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.tabs[app.active]
        .dirty());
    for count in [1, 3] {
        command(cx, merge::OPEN);
        wait_until!(view, cx, |app: &Workbench, cx: &App| modal::prompt_count(
            cx
        ) == count
            && app.git_update.is_none());
        assert_eq!(run(root, &["ls-files", "-u"]), before);
        assert!(root.join("incoming copy.txt").exists());
    }
    command(cx, "git.openChange");
    wait_until!(view, cx, |app: &Workbench, cx: &App| modal::prompt_count(
        cx
    ) == 5
        && app.git_update.is_none()
        && !app.git.changes.iter().any(|c| c.path == file && c.conflict));
    assert!(!root.join("incoming copy.txt").exists());
    assert_eq!(run(root, &["show", ":notes.txt"]), "shared content");
    let renamed = root.join("main-left");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&renamed, None, w, cx));
        })
        .unwrap();
    command(cx, merge::OPEN);
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .active_merge()
        .is_some());
    command(cx, merge::KEEP);
    command(cx, merge::ACCEPT);
    wait_until!(view, cx, |app: &Workbench, cx: &App| modal::prompt_count(
        cx
    ) == 6
        && app.git_update.is_none()
        && app.active_merge().is_none());
    assert_eq!(run(root, &["show", ":main-left"]), "left");
    assert_eq!(run(root, &["show", ":keep"]), "staged");
    assert_eq!(fs::read_to_string(root.join("keep")).unwrap(), "unstaged\n");
    assert!(!run(root, &["ls-files", "-u", "--", "one", "other-right"]).is_empty());
    assert!(root.join(".git/MERGE_HEAD").exists());
    println!(
        "Verified rename groups, dirty editor guards, both cancellation paths, confirmed resolution and preservation of unrelated work."
    );
}
