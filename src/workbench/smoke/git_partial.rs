use super::*;
use source_control::git_fixture::run;

const CURRENT: &str = "one\ntwo\nsteady\nthree\n";
const INDEX: &str = "first\nsecond\nsteady\nthree";

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    run(root, &["init", "--template=", "-b", "main"]);
    fs::write(file, "first\nsecond\nsteady\nlast\n").unwrap();
    run(root, &["add", "--all"]);
    run(root, &["commit", "-m", "base"]);
    fs::write(file, CURRENT).unwrap();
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
    view.update(cx, |app, cx| {
        // With two columns, one row has both sides of a replaced line.
        app.sidebar_visible = false;
        // Then no side is an editor.
        let name = "diffEditor.hideUnchangedRegions.enabled";
        app.write_preference(false, name, true.into(), cx).unwrap();
        app.refresh_git(cx);
    });
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .git
        .changes
        .iter()
        .any(|c| c.path == file));
    let command = |cx: &mut gpui::AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_commands_filtered(id, w, cx);
                assert_eq!(COMMANDS[app.choices[app.selected].index].0, id);
            })
            .unwrap();
        key(cx, "enter");
    };
    let index = || run(root, &["show", ":notes.txt"]);
    let version = |app: &Workbench| match app.front_tab() {
        Some(Tab::Diff(editor, _)) if editor.partial.is_some() => editor.version,
        _ => 0,
    };
    macro_rules! refreshed {
        ($id:literal) => {{
            let previous = view.read_with(cx, |app, _| version(app));
            command(cx, $id);
            wait_until!(view, cx, |app: &Workbench, _: &App| app
                .git_update
                .is_none()
                && version(app) > previous);
        }};
    }
    refreshed!("git.openChange");
    key(cx, "alt-f5");
    // A selected line is not the same one in the other layout.
    for _ in 0..2 {
        key(cx, "down");
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd(diff::commands::TOGGLE_INLINE), w, cx)
            })
            .unwrap();
    }
    refreshed!("git.diff.stageHunk");
    assert_eq!(index(), INDEX);
    key(cx, "down");
    refreshed!("git.stageSelectedRanges");
    assert_eq!(index(), "one\nsecond\nsteady\nthree");
    refreshed!("git.openStaged");
    key(cx, "down");
    refreshed!("git.unstageSelectedRanges");
    assert_eq!(index(), INDEX);
    assert_eq!(fs::read_to_string(file).unwrap(), CURRENT);
    refreshed!("git.openChange");
    key(cx, "down");
    command(cx, "git.revertSelectedRanges");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .git_update
        .is_none());
    assert_eq!(fs::read_to_string(file).unwrap(), CURRENT);
    refreshed!("git.revertSelectedRanges");
    assert_eq!(
        fs::read_to_string(file).unwrap(),
        "first\ntwo\nsteady\nthree\n"
    );
    command(cx, "git.revertChange");
    // Closing the resolved working-tree diff may reveal the staged diff
    // opened above. Its index hunk is still valid and should remain open.
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .git_update
        .is_none()
        && app.git.changes.len() == 1
        && app.git.changes[0].staged
        && !app.tabs.iter().any(|tab| matches!(tab, Tab::Diff(editor, _)
            if matches!(&editor.git, Some((path, false)) if path == file)))
        && app
            .index(file)
            .and_then(|i| app.tabs[i].doc())
            .is_some_and(|d| !d.dirty() && d.text.trim_end() == INDEX));
    assert_eq!(index(), INDEX);
    assert_eq!(fs::read_to_string(file).unwrap(), format!("{INDEX}\n"));
    println!(
        "Verified diff navigation, hunk and line staging, unstaging, cancelled and confirmed revert, and editor reload."
    );
}
