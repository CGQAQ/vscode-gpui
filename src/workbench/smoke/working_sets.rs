//! Branches that remember their editors, in a repository of its own.
use super::*;
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::git_fixture::run;

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("working-sets")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir_all(&base).unwrap();
    for name in ["a.txt", "b.txt", "c.txt"] {
        fs::write(base.join(name), "one\n").unwrap();
    }
    run(&base, &["init", "--template=", "-b", "main"]);
    run(&base, &["config", "core.autocrlf", "false"]);
    run(&base, &["config", "commit.gpgsign", "false"]);
    run(&base, &["add", "--all"]);
    run(&base, &["commit", "-m", "base"]);
    for name in ["topic", "empty"] {
        run(&base, &["branch", name]);
    }
    Launch::from_args(["--disable-extensions".into(), base.into_os_string()]).unwrap()
}

/// The names in each group, with a star at the one that shows.
fn open_editors(app: &Workbench) -> Vec<String> {
    let group = |group| {
        let names = app.groups.indices(group).iter().map(|&ix| {
            let star = if app.groups.selected(group) == Some(ix) {
                "*"
            } else {
                ""
            };
            format!("{star}{}", app.tab_name(ix))
        });
        names.collect::<Vec<_>>().join(" ")
    };
    (0..app.groups.len()).map(group).collect()
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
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
    let open = |cx: &mut AsyncApp, name: &str| {
        let file = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&file, None, w, cx));
                app.keep_preview(app.active, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    macro_rules! shows {
        ($groups:expr) => {{
            let expected = $groups;
            for _ in 0..100 {
                draw(cx, "");
                if view.read_with(cx, |app, _| open_editors(app) == expected) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
            }
            view.read_with(cx, |app, _| assert_eq!(open_editors(app), expected));
        }};
    }
    macro_rules! switch {
        ($branch:expr) => {{
            run(&base, &["checkout", $branch]);
            view.update(cx, |app, cx| app.refresh_git(cx));
            on_branch!($branch);
        }};
    }
    macro_rules! on_branch {
        ($branch:expr) => {{
            for _ in 0..200 {
                draw(cx, "");
                if view.read_with(cx, |app, _| app.git.branch == $branch) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
            }
            view.read_with(cx, |app, _| assert_eq!(app.git.branch, $branch));
            draw(cx, "");
            draw(cx, "");
        }};
    }

    view.update(cx, |app, cx| app.refresh_git(cx));
    wait_until!(view, cx, |app: &Workbench, _: &App| app.git.branch
        == "main");
    // Without the setting a branch changes nothing.
    open(cx, "a.txt");
    switch!("topic");
    shows!(["*a.txt"]);
    switch!("main");
    set(cx, "scm.workingSets.enabled", json!(true));

    // A new branch starts with the editors that are open.
    open(cx, "b.txt");
    command(cx, "workbench.action.splitEditorRight");
    open(cx, "c.txt");
    let main = ["a.txt *b.txt", "b.txt *c.txt"];
    shows!(main);
    switch!("topic");
    shows!(main);
    command(cx, "workbench.action.closeAllEditors");
    open(cx, "c.txt");
    shows!(["*c.txt"]);

    // Then each has its own. A switch in the terminal is noticed after a
    // while, and leaves the keys in the panel.
    let in_panel = |cx: &mut AsyncApp| {
        handle
            .update(cx, |_, w, cx| {
                view.read(cx).parts.panel.contains_focused(w, cx)
            })
            .unwrap()
    };
    command(cx, "workbench.action.focusPanel");
    assert!(in_panel(cx));
    run(&base, &["checkout", "main"]);
    on_branch!("main");
    shows!(main);
    assert!(in_panel(cx));
    view.read_with(cx, |app, _| assert_eq!(app.groups.focused(), 1));
    draw(cx, "working-sets");
    switch!("topic");
    shows!(["*c.txt"]);

    // An editor with changes stays open, and takes its place in the other set.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let doc = app.tabs[app.active].doc().unwrap().editor.clone();
            doc.update(cx, |editor, cx| editor.replace("new ", w, cx));
        })
        .unwrap();
    draw(cx, "");
    switch!("main");
    shows!(main);
    view.read_with(cx, |app, _| {
        let dirty = app.tabs.iter().filter(|tab| tab.dirty());
        assert_eq!(dirty.count(), 1);
    });
    // So does a page that no file can bring back.
    set(cx, "scm.workingSets.default", json!("empty"));
    command(cx, "settings");
    switch!("empty");
    shows!(["c.txt *Settings"]);
    command(cx, "close");
    shows!(["*c.txt"]);
    view.read_with(cx, |app, cx| {
        let doc = app.tabs[app.active].doc().unwrap();
        assert!(doc.dirty() && doc.editor.read(cx).value().starts_with("new one"));
    });

    // Turned off, nothing is remembered any more.
    set(cx, "scm.workingSets.enabled", json!(false));
    switch!("main");
    shows!(["*c.txt"]);
    println!(
        "Verified editors that each branch remembers, new and empty branches, and unsaved editors that stay open."
    );
}
