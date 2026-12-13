use super::*;
use source_control::git_fixture::{run, seed, write};

pub(super) fn launch(root: &Path) -> Launch {
    let (selected, other, _) = seed(root.parent().unwrap());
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
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut gpui::AsyncApp,
    key: impl Fn(&mut gpui::AsyncApp, &'static str),
) {
    cx.update(modal::install);
    let selected = root.with_file_name("first");
    let peer = root.with_file_name("other");
    let remote = root.with_file_name("bare.git");
    let file = selected.join("file");
    let command = |cx: &mut gpui::AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let tip = |path: &Path, branch: &str| run(path, &["rev-parse", branch]);
    let peer_head = tip(&peer, "HEAD");
    let old = tip(&selected, "HEAD");
    command(cx, "git.selectRepository");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.choices.len(), 2);
            let position = app.choices.iter().position(|v| v.index == 1).unwrap();
            app.choose(position, w, cx);
            assert_eq!(app.git_root(), selected);
            assert!(app.sidebar == Sidebar::Git);
        })
        .unwrap();
    for (i, id) in [
        "git.fetch",
        "git.fetch",
        "git.pull",
        "git.push",
        "git.stash",
        "git.stashApply",
    ]
    .into_iter()
    .enumerate()
    {
        if i == 3 {
            write(&selected, "published");
        }
        if i == 4 {
            fs::write(&file, "draft").unwrap();
        }
        command(cx, id);
        if i == 5 {
            wait_until!(view, cx, |app: &Workbench, _: &App| matches!(
                app.picker,
                Some(Picker::GitStashes(_))
            ) && app.choices.len()
                == 1);
            key(cx, "enter");
        }
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .git_update
            .is_none());
        match i {
            0 => assert_eq!(tip(&selected, "origin/main"), old),
            1 => {
                assert_eq!(tip(&selected, "origin/main"), peer_head);
                assert_eq!(tip(&selected, "HEAD"), old);
            }
            2 => assert_eq!(fs::read_to_string(&file).unwrap(), "from peer"),
            3 => assert_eq!(tip(&remote, "main"), tip(&selected, "HEAD")),
            4 => assert_eq!(fs::read_to_string(&file).unwrap(), "published"),
            _ => {
                assert_eq!(fs::read_to_string(&file).unwrap(), "draft");
                assert!(!run(&selected, &["stash", "list"]).is_empty());
            }
        }
        assert_eq!(tip(&peer, "HEAD"), peer_head);
    }
    println!(
        "Verified Git review, cancellation, fetch, fast-forward pull, push and stash round trip in the selected worktree."
    );
}
