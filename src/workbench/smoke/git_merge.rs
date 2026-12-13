use super::*;
use source_control::{git_fixture::run, merge, merge_fixture};

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    merge_fixture::seed(root, file, "diff3");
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
    command(cx, "git.open");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .active_merge()
        .is_some());
    command(cx, merge::BASE_CURRENT);
    command(cx, merge::BASE_INCOMING);
    command(cx, merge::INPUTS);
    command(cx, merge::BOTH);
    assert!(result(cx).starts_with("current one\nincoming one\n"));
    key(cx, "cmd-s");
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
