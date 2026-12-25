//! Letters, dots and colors beside the names of files, in all lists with
//! files: from Git, from an extension, and for rows that are no files.
use super::*;
use gpui::{AnyWindowHandle, AsyncApp};
use source_control::git_fixture::run;

pub(super) fn launch(root: &Path) -> Launch {
    let own = root.with_file_name("marks");
    for (name, text) in [
        ("src/one.txt", "one word\n"),
        ("src/two.txt", "another word\n"),
        ("notes/kept.txt", "a word that stays\n"),
        ("out/made.txt", "made\n"),
        (".gitignore", "out/\n"),
    ] {
        let path = own.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    run(&own, &["init", "--template=", "-b", "main"]);
    run(&own, &["config", "user.name", "Synthetic"]);
    run(&own, &["config", "user.email", "test@example.invalid"]);
    run(&own, &["add", "."]);
    run(&own, &["commit", "-m", "One"]);
    fs::write(own.join("src/one.txt"), "one more word\n").unwrap();
    fs::write(own.join("src/new.txt"), "a new word\n").unwrap();
    Launch {
        project: workspace::Project::open(vec![own.clone()]).unwrap(),
        files: vec![
            own.join("out/made.txt").into(),
            own.join("src/one.txt").into(),
        ],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/file-marks-fixture"),
        ],
        disable_extensions: false,
    }
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let own = workspace::canonicalize(root.parent().unwrap()).unwrap();
    let own = own.join("marks");
    let path = |name: &str| own.join(Path::new(name));
    let [one, two, new, made] =
        ["src/one.txt", "src/two.txt", "src/new.txt", "out/made.txt"].map(path);
    let [src, out, notes] = ["src", "out", "notes"].map(path);
    // Each answer waits for the next frame.
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..150 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
            }
            wait_until!(view, cx, $condition);
        }};
    }
    let command = |cx: &mut AsyncApp, id: &'static str| {
        handle
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, key: &str, value: serde_json::Value| {
        view.update(cx, |app, cx| {
            app.settings.user[key] = value;
            cx.notify();
        });
        draw(cx, "");
    };
    let letters = |app: &Workbench, path: &Path| app.file_face(path).letters(true).join(", ");
    fn words(app: &Workbench, path: &Path) -> String {
        app.file_face(path).words().join(" • ")
    }

    // Explorer, Open Editors and tabs.
    set(cx, "explorer.openEditors.visible", json!(4));
    command(cx, "explorer");
    view.update(cx, |app, cx| {
        for folder in [&src, &out] {
            let mut rows = app.workspace.rows().iter();
            if rows.any(|row| row.path == *folder && !row.expanded) {
                app.workspace.toggle(folder);
            }
        }
        cx.notify();
    });
    wait_for!(
        |app: &Workbench, _: &App| letters(app, &one) == "2, M" && app.ignored_names.has(&made)
    );
    view.read_with(cx, |app, _| {
        assert_eq!(words(app, &one), "Two notes • Modified");
        assert_eq!(
            (letters(app, &new), words(app, &new)),
            ("U".into(), "Untracked".into())
        );
        // The folder has a dot, and what Git ignores only another color.
        assert!(app.file_face(&src).inside() && letters(app, &src).is_empty());
        assert_eq!(words(app, &src), "Contains emphasized items");
        assert!(app.ignored_names.has(&out) && letters(app, &made).is_empty());
        for path in [&two, &notes] {
            assert!(app.file_face(path).is_empty(), "{}", path.display());
        }
        assert_eq!(
            app.path_tip(&one),
            format!("{} • Two notes • Modified", workspace::full_label(&one))
        );
    });
    draw(cx, "file-marks-explorer");

    // Rows of the extension's view, also for addresses that are no files.
    let [shelf, book] = ["memo:/shelf", "memo:/shelf/book"].map(Path::new);
    view.read_with(cx, |app, _| app.execute("marks.shelf.focus"));
    wait_for!(|app: &Workbench, _: &App| letters(app, book) == "B" && app.file_face(shelf).inside());
    draw(cx, "file-marks-view");

    // Results of a search, and the changes in a tree.
    command(cx, "workbench.view.search");
    let ask = handle.update(cx, |_, w, cx| {
        view.update(cx, |app, cx| {
            app.search
                .query
                .update(cx, |query, cx| query.set_value("word", w, cx));
        });
    });
    ask.unwrap();
    command(cx, "search.action.refreshSearchResults");
    wait_for!(|app: &Workbench, _: &App| app.search.matches.len() == 4
        && app.file_decorations.watched().contains(&two));
    draw(cx, "file-marks-search");
    let open = handle.update(cx, |_, w, cx| {
        view.update(cx, |app, cx| app.show_side(Sidebar::Git, w, cx));
    });
    open.unwrap();
    set(cx, "scm.defaultViewMode", json!("tree"));
    command(cx, "workbench.scm.action.setListViewMode");
    command(cx, "workbench.scm.action.setTreeViewMode");
    draw(cx, "file-marks-changes");

    // Git is asked again when the rules change.
    command(cx, "explorer");
    fs::write(own.join(".gitignore"), "").unwrap();
    view.update(cx, |app, cx| app.refresh_git(cx));
    wait_for!(|app: &Workbench, _: &App| !app.ignored_names.has(&made)
        && letters(app, &made) == "U"
        && app.file_face(&out).inside());
    // Without the extension only Git is left, and then nothing.
    view.read_with(cx, |app, _| app.execute("marks.stop"));
    wait_for!(|app: &Workbench, _: &App| letters(app, &one) == "M");
    set(cx, "git.decorations.enabled", json!(false));
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert!(
            [&one, &src, &made]
                .iter()
                .all(|path| app.file_face(path).is_empty())
        );
    });
    draw(cx, "file-marks-none");
    println!("Verified letters, dots and colors of files in lists, tabs and views.");
}
