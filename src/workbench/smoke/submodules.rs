//! Submodules in the list of changes: their rows, comparisons and letters,
//! the commands for them, and the setting that leaves them out.
use super::{answers, *};
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::{
    Change,
    changes::Key,
    git_fixture::run,
    repository::{
        graph,
        submodules::fixture::{add, commit, write},
    },
};

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("around")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir(&base).unwrap();
    run(&base, &["init", "--template=", "-b", "main"]);
    for (name, value) in [
        ("core.autocrlf", "false"),
        ("user.name", "Synthetic"),
        ("user.email", "test@example.invalid"),
    ] {
        run(&base, &["config", name, value]);
    }
    write(&base.join("a.txt"), "a\n");
    add(&base, "lib");
    Launch::from_args(["--disable-extensions".into(), base.into_os_string()]).unwrap()
}

fn title(app: &Workbench) -> String {
    let tab = app.tabs.get(app.active);
    tab.map(|tab| tab.title().to_string()).unwrap_or_default()
}

/// Both texts of the comparison in front.
fn texts(app: &Workbench) -> [String; 2] {
    let Some(Tab::Diff(editor, _)) = app.front_tab() else {
        return Default::default();
    };
    let (before, after) = editor.both_texts();
    [before, after].map(|text| text.trim_end().to_owned())
}

/// The changes of the outer repository.
fn changes(app: &Workbench) -> Vec<String> {
    let text = |change: &Change| {
        let group = if change.staged { "staged " } else { "" };
        format!("{group}{} {}", change.status, name(&change.path))
    };
    app.git.changes.iter().map(text).collect()
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    cx.update(answers::install);
    let own = workspace::canonicalize(folder(root)).unwrap();
    let lib = own.join("lib");
    let short = |root: &Path, name: &str| run(root, &["rev-parse", name]);
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
            }
            view.read_with(cx, |app, cx| {
                assert!(
                    ($condition)(app, cx),
                    "{}: {} {:?} {:?} {:?}",
                    stringify!($condition),
                    title(app),
                    texts(app),
                    changes(app),
                    app.toast.as_ref().map(|toast| &toast.1)
                );
            });
            draw(cx, "");
        }};
    }
    let command = |cx: &mut AsyncApp, id: &'static str| {
        handle
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    // Select a row of the outer repository as a click does, and maybe open it.
    macro_rules! row {
        ($path:expr, $opens:expr) => {{
            let path: &Path = $path;
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    let mut rows = app.changes.rows.iter();
                    let row = rows
                        .position(|row| matches!(&row.key, Key::File(_, own) if own == path))
                        .expect("a row for the change");
                    app.changes.select(row);
                    w.focus(&app.changes.focus, cx);
                    if $opens {
                        app.open_change_row(row, true, w, cx);
                    }
                    cx.notify();
                })
                .unwrap();
            draw(cx, "");
        }};
    }

    // The outer repository knows the first commit, and the second one is there.
    let (old, new) = (short(&lib, "HEAD~"), short(&lib, "HEAD"));
    let line = |commit: &str| format!("Subproject commit {commit}");
    command(cx, "scm");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            if let Some(known) = app.repositories.around(&own) {
                let id = known.id;
                app.select_repository(id, w, cx);
            }
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.git_root() == own
        && changes(app) == ["M lib"]
        && !app.changes.rows.is_empty());
    row!(&lib, true);
    let sides = [line(&old), line(&new)];
    wait_for!(|app: &Workbench, _: &App| title(app) == "lib (Working Tree)" && texts(app) == sides);
    draw(cx, "submodule-change");
    // Its folder keeps the letter for a submodule.
    wait_for!(|app: &Workbench, _: &App| {
        let mark = app.git_marks.of.get(&lib);
        mark.is_some_and(|mark| mark.letter() == Some("S"))
    });

    // What is in no commit yet counts too.
    write(&lib.join("inner.txt"), "three\n");
    command(cx, "git.viewChanges");
    let page = |app: &Workbench| {
        let page = app.active_multi_diff();
        page.map(|page| page.all()).unwrap_or_default()
    };
    wait_for!(|app: &Workbench, _: &App| page(app) == ["Modified lib"]);
    command(cx, "git.refresh");
    row!(&lib, true);
    let dirty = [line(&old), format!("{}-dirty", line(&new))];
    wait_for!(|app: &Workbench, _: &App| title(app) == "lib (Working Tree)" && texts(app) == dirty);

    // A submodule opens in Explorer, because it is no file.
    command(cx, "git.openFile");
    wait_for!(|app: &Workbench, _: &App| app.sidebar == Sidebar::Explorer
        && app.explorer.selection.contains(&lib));
    draw(cx, "submodule-explorer");

    // Staging takes the commit, and what is not committed stays.
    command(cx, "scm");
    row!(&lib, false);
    command(cx, "git.stage");
    wait_for!(
        |app: &Workbench, _: &App| changes(app) == ["staged M lib", "M lib"]
            && !app.git.foreseen
            && app.git_update.is_none()
    );
    assert_eq!(run(&own, &["ls-files", "--stage", "lib"])[7..47], new);
    run(&lib, &["checkout", "--", "."]);
    command(cx, "git.refresh");
    wait_for!(|app: &Workbench, _: &App| changes(app) == ["staged M lib"]);
    row!(&lib, true);
    wait_for!(|app: &Workbench, _: &App| title(app) == "lib (Index)" && texts(app) == sides);
    command(cx, "git.unstageAll");
    wait_for!(|app: &Workbench, _: &App| changes(app) == ["M lib"]
        && !app.git.foreseen
        && app.git_update.is_none());

    // The setting leaves it out at once.
    for (value, wanted) in [(true, vec![]), (false, vec!["M lib"])] {
        view.update(cx, |app, cx| {
            app.settings.user["git.ignoreSubmodules"] = json!(value);
            app.apply_settings(cx);
        });
        wait_for!(|app: &Workbench, _: &App| changes(app) == wanted);
    }

    // Discard brings the known commit back.
    row!(&lib, true);
    wait_for!(|app: &Workbench, _: &App| title(app) == "lib (Working Tree)");
    let question = "Are you sure you want to discard changes in 'lib'?";
    cx.update(|cx| answers::expect(cx, question, "Discard File"));
    command(cx, "git.clean");
    wait_for!(|app: &Workbench, cx: &App| changes(app).is_empty()
        && !app.git.foreseen
        && app.git_update.is_none()
        && answers::done(cx));
    assert_eq!(short(&lib, "HEAD"), old);

    // The commit that moved it is in the graph with both sides.
    run(&lib, &["checkout", "-q", "main"]);
    commit(&own, "Move the library");
    let (now, before) = (short(&own, "HEAD"), short(&own, "HEAD~"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let changed = graph::changed(&own, &now, Some(&before)).unwrap();
            assert_eq!(changed.len(), 1);
            let (root, file) = (own.clone(), changed[0].clone());
            let load = move || graph::revision(&root, &file, &now, Some(&before));
            app.open_revision(lib.clone(), false, load, |_| true, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| texts(app) == sides);
    draw(cx, "submodule-commit");
    println!(
        "Verified changed submodules in the list of changes: their comparisons and letters, staging, discarding, the setting that leaves them out, and a commit that moves one."
    );
}
