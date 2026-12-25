//! Workspace, folder and live search exclusions with no extension host.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let other = root.with_file_name("web");
    for dir in [root, &other] {
        fs::create_dir_all(dir.join(".vscode")).unwrap();
        for name in [
            "visible.txt",
            "hidden.txt",
            "only-search.txt",
            "ignored.txt",
            "omit.txt",
        ] {
            fs::write(dir.join(name), "exclusion fixture").unwrap();
        }
        fs::write(dir.join(".gitignore"), "ignored.txt\n").unwrap();
    }
    fs::write(
        other.join(".vscode/settings.json"),
        r#"{
        "files.exclude": { "**/hidden.txt": false },
        "search.useIgnoreFiles": false
    }"#,
    )
    .unwrap();
    let saved = root.with_file_name("Filter.code-workspace");
    fs::write(
        &saved,
        r#"{
        "folders":[{"path":"hello-world","name":"API"},{"path":"web","name":"Web"}],
        "settings": {
            "files.exclude": { "**/hidden.txt": true },
            "search.exclude": { "**/only-search.txt": true },
        }
    }"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![saved]).unwrap(),
        disable_extensions: true,
        files: vec![file.to_owned().into()],
        extensions: vec![],
    }
}

fn indexed(app: &Workbench, path: &Path) -> bool {
    app.quick_files.iter().any(|file| file.path == path)
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let other = root.with_file_name("web");
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let visible =
        |app: &Workbench, path: &Path| app.workspace.rows().iter().any(|row| row.path == path);
    view.read_with(cx, |app, _| {
        assert!(app.host.is_none());
        assert!(!visible(app, &root.join("hidden.txt")));
        assert!(visible(app, &other.join("hidden.txt")));
        assert!(visible(app, &root.join("only-search.txt")));
        assert!(visible(app, &root.join("ignored.txt")));
    });
    key(cx, "cmd-shift-f");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.search.filters = true;
            for (input, value) in [
                (&app.search.query, "exclusion fixture"),
                (&app.search.include, "*.txt"),
                (&app.search.exclude, "omit.txt"),
            ] {
                input.update(cx, |input, cx| input.set_value(value, w, cx));
            }
            app.run_search(cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .search
        .matches
        .len()
        == 4
        && !app
            .search
            .matches
            .iter()
            .any(|hit| hit.path == root.join("ignored.txt")));
    draw(cx, "search-use-excludes");
    command(cx, "search.toggleExcludes");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .search
        .matches
        .len()
        == 8
        && !app
            .search
            .matches
            .iter()
            .any(|hit| hit.path.ends_with("omit.txt")));
    command(cx, search_editor::HANDOFF);
    wait_until!(
        view,
        cx,
        |app: &Workbench, _: &App| matches!(&app.tabs[app.active], Tab::Search(page)
        if page.search.ignore_excludes && page.search.filters && page.search.matches.len() == 8)
    );
    command(cx, search_editor::IGNORE);
    wait_until!(
        view,
        cx,
        |app: &Workbench, _: &App| matches!(&app.tabs[app.active], Tab::Search(page)
        if page.search.matches.len() == 4 && !page.search.ignore_excludes)
    );
    draw(cx, "search-editor-use-excludes");

    // The settings watcher must replace an open Quick Open index and
    // recompute live results. A Search Editor waits until someone asks.
    key(cx, "cmd-p");
    wait_until!(view, cx, |app: &Workbench, _: &App| matches!(
        app.picker,
        Some(Picker::Files)
    ) && indexed(
        app,
        &root.join("visible.txt")
    ) && !indexed(
        app,
        &root.join("only-search.txt")
    ));
    fs::write(
        root.join(".vscode/settings.json"),
        r#"{
        "files.exclude": { "**/visible.txt": true },
        "search.exclude": { "**/only-search.txt": false },
        "explorer.excludeGitIgnore": true
    }"#,
    )
    .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| !visible(
        app,
        &root.join("ignored.txt")
    ) && !visible(
        app,
        &root.join("visible.txt")
    ) && visible(
        app,
        &other.join("visible.txt")
    ) && indexed(
        app,
        &root.join("only-search.txt")
    ) && !indexed(
        app,
        &root.join("visible.txt")
    ) && app
        .search
        .matches
        .len()
        == 8);
    key(cx, "escape");
    command(cx, search_editor::RERUN);
    wait_until!(
        view,
        cx,
        |app: &Workbench, _: &App| matches!(&app.tabs[app.active], Tab::Search(page)
        if page.search.matches.len() == 4 && page.search.matches.iter().any(|hit| hit.path == root.join("only-search.txt")))
    );
    command(cx, "search.toggleExcludes");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .search
        .matches
        .len()
        == 4
        && app
            .search
            .matches
            .iter()
            .any(|hit| hit.path == root.join("only-search.txt")));
    command(cx, "explorer");
    draw(cx, "explorer-per-root-excludes");
    println!(
        "Verified per-root Explorer and search exclusions, manual filters, Search Editor handoff, live settings and Quick Open refresh."
    );
}
