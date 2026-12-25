use super::*;
use crate::workbench::search_editor::{self as editor, Editor};
use gpui::AsyncApp;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let other = root.with_file_name("second");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("notes.txt"), "😀 Lens_2 lens_3 Lens_40\n").unwrap();
    fs::write(other.join("ignore.txt"), "Lens_7").unwrap();
    fs::write(other.join("unrelated.js"), "Lens_8").unwrap();
    let saved = root.with_file_name("Query.code-workspace");
    fs::write(
        &saved,
        r#"{"folders":[{"path":"hello-world","name":"API"},{"path":"second","name":"Web"}]}"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![saved]).unwrap(),
        disable_extensions: true,
        files: vec![file.to_owned().into()],
        extensions: vec![],
    }
}

fn active(app: &Workbench) -> &Editor {
    let Some(Tab::Search(page)) = app.tabs.get(app.active) else {
        panic!("Expected a Search Editor")
    };
    page
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize),
) {
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let file = root.join("notes.txt");
    let other = root.with_file_name("second");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    key(cx, "cmd-a");
    key(cx, "x");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs[0]
        .doc()
        .is_some_and(|doc| doc.dirty() && doc.text.as_ref() == "x"));

    key(cx, "cmd-shift-h");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.search.filters = true;
            app.search.case = true;
            app.search.word = true;
            app.search.regex = true;
            for (input, value) in [
                (&app.search.query, r"(?:x|Lens_\d)"),
                (&app.search.include, "*.txt"),
                (&app.search.exclude, "ignore.txt"),
                (&app.search.replacement, "do not apply"),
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
        == 2);
    key(
        cx,
        if cfg!(target_os = "macos") {
            "cmd-enter"
        } else {
            "alt-enter"
        },
    );
    wait_until!(view, cx, |app: &Workbench, _: &App| active(app)
        .search
        .matches
        .len()
        == 2);
    let id = view.read_with(cx, |app, _| {
        let page = active(app);
        assert!(page.search.filters && page.search.word && page.search.case && page.search.regex);
        assert!(!page.search.replacing && page.search.matches[0].replacement.is_none());
        assert_eq!(page.rows.len(), 4);
        assert_eq!(page.search.matches[1].start.character, 3);
        assert_eq!(
            app.search.matches[0].replacement.as_deref(),
            Some("do not apply")
        );
        page.id()
    });
    key(cx, "down");
    key(cx, "escape");
    let query_focus = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                (
                    active(app).search.query.focus_handle(cx).is_focused(w),
                    app.binding_focus(w, cx),
                    active(app).last_input.is_some(),
                    app.picker.is_some(),
                )
            })
            .unwrap()
    };
    assert_eq!(query_focus(cx), (true, 1, true, false));
    key(cx, "cmd-shift-p");
    assert!(view.read_with(cx, |app, _| matches!(app.picker, Some(Picker::Commands))));
    key(cx, "escape");
    assert_eq!(query_focus(cx), (true, 1, true, false));
    key(cx, "down");
    assert_eq!(view.read_with(cx, |app, _| active(app).selected), Some(3));
    key(cx, "up");
    key(cx, "enter");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.active_path(), Some(file.as_path()));
        assert_eq!(
            app.tabs[app.active]
                .editor()
                .unwrap()
                .read(cx)
                .selected_text(),
            "x"
        );
    });

    // Selected text would become the new search.
    key(cx, "right");
    command(cx, editor::OPEN);
    draw(cx, "search-editor");
    let (x, y) = view.read_with(cx, |app, _| {
        let page = active(app);
        assert_eq!(page.id(), id);
        let list = page.bounds.last().unwrap();
        (
            f32::from(list.left()) + 120.,
            f32::from(list.top()) + 3.5 * 24.,
        )
    });
    click(cx, x, y, 1);
    assert_eq!(view.read_with(cx, |app, _| active(app).selected), Some(3));
    click(cx, x, y, 2);
    view.read_with(cx, |app, cx| {
        assert_eq!(app.active_path(), Some(other.join("notes.txt").as_path()));
        assert_eq!(
            app.tabs[app.active]
                .editor()
                .unwrap()
                .read(cx)
                .selected_text(),
            "Lens_2"
        );
    });

    // Selected text would become the new search.
    key(cx, "right");
    command(cx, editor::OPEN);
    key(cx, "cmd-shift-r");
    assert!(view.read_with(cx, |app, _| active(app).search.searching));
    key(cx, "escape");
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    view.read_with(cx, |app, _| {
        let page = active(app);
        assert!(page.cancelled && !page.search.searching && page.rows.is_empty());
    });
    key(cx, "cmd-shift-r");
    command(cx, editor::SIDE);
    key(cx, "x");
    command(cx, editor::INCLUDE);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let include = &active(app).search.include;
            assert!(include.focus_handle(cx).is_focused(w));
            include.update(cx, |input, cx| input.set_value("*.txt", w, cx));
        })
        .unwrap();
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        active(app).search.matches.len() == 1 &&
        app.tabs.iter().any(|tab| matches!(tab, Tab::Search(page) if page.id() == id && page.search.matches.len() == 2))
    });
    draw(cx, "search-editor-split");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert_eq!(app.groups.len(), 2);
            assert_ne!(active(app).id(), id);
            assert_eq!(active(app).title, "Search: x");
            let first = app.search_editor_mut(id).unwrap();
            assert_eq!(first.search.matches.len(), 2);
            // Remove an entire root while a refresh against the old roots is pending.
            app.command(&Cmd(editor::RERUN), w, cx);
            assert!(active(app).search.searching);
            app.folder_changes.decisions.push_back(true);
            app.change_folders(Some(&other), vec![], w, cx);
            assert_eq!(app.workspace.project.folders.len(), 1);
            assert!(app.search_editor_mut(id).unwrap().rows.is_empty());
        })
        .unwrap();
    // A file that is still open counts without its folder.
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let pages = app.tabs.iter().filter_map(|tab| match tab {
            Tab::Search(page) => Some(&page.search.matches),
            _ => None,
        });
        let mut counts: Vec<_> = pages
            .filter(|found| found.first().is_some_and(|first| first.path == file))
            .map(Vec::len)
            .collect();
        counts.sort();
        app.search.matches.len() == 2 && counts == [1, 2]
    });
    command(cx, "close");
    command(cx, "reopenClosed");
    wait_until!(view, cx, |app: &Workbench, _: &App| active(app).title
        == "Search: x"
        && active(app).search.matches.len() == 1);
    view.downgrade()
        .update_in(cx, |app, w, cx| app.apply_matches(None, w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.search.matches.is_empty() && !app.search.searching &&
        app.tabs.iter().filter(|tab| matches!(tab, Tab::Search(page) if page.rows.is_empty() && !page.search.searching)).count() == 2
    });
    assert_eq!(fs::read_to_string(&file).unwrap(), "do not apply");
    view.read_with(cx, |app, _| {
        let doc = app.tabs[app.index(&file).unwrap()].doc().unwrap();
        assert!(!doc.dirty());
        assert_eq!(doc.text.as_ref(), "do not apply");
    });
    println!(
        "Verified independent Search Editors, keyboard and mouse navigation, focus, cancellation, changing roots, reopening and refresh after replacement."
    );
}
