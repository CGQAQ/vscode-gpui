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

/// The selected text of the editor in front, and the place of its cursor.
fn selected(app: &Workbench, cx: &App) -> (String, Pos) {
    let state = app.tabs[app.active].editor().unwrap().read(cx);
    let at = Pos::at(state.text(), state.cursor());
    (state.selected_text().to_string(), at)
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
        assert_eq!(
            page.doc.text,
            concat!(
                "2 results - 2 files\n\nAPI • notes.txt:\n  1: x\n\n",
                "Web • notes.txt:\n  1: 😀 Lens_2 lens_3 Lens_40\n"
            )
        );
        assert_eq!(page.search.matches[1].start.character, 3);
        assert_eq!(
            app.search.matches[0].replacement.as_deref(),
            Some("do not apply")
        );
        page.id()
    });
    key(cx, "down");
    assert_eq!(view.read_with(cx, |app, cx| selected(app, cx).0), "x");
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
    assert_eq!(view.read_with(cx, |app, cx| selected(app, cx).0), "Lens_2");
    key(cx, "f4");
    assert_eq!(view.read_with(cx, |app, cx| selected(app, cx).0), "x");
    key(cx, "shift-f4");
    draw(cx, "search-editor");
    // A place in the second half of a letter counts for the next one.
    let place = |cx: &mut AsyncApp, word: &str| {
        view.read_with(cx, |app, cx| {
            let page = active(app);
            let at = page.doc.text.find(word).unwrap();
            let state = page.doc.editor.read(cx);
            let place = state.range_to_bounds(&(at..at)).unwrap();
            (f32::from(place.left()) + 2., f32::from(place.center().y))
        })
    };
    assert_eq!(view.read_with(cx, |app, _| active(app).id()), id);
    let (x, y) = place(cx, "ens_2");
    click(cx, x, y, 1);
    click(cx, x, y, 2);
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.active_path(), Some(other.join("notes.txt").as_path()));
        let at = Pos {
            line: 0,
            character: 4,
        };
        assert_eq!(selected(app, cx), (String::new(), at));
    });
    command(cx, editor::OPEN);
    key(cx, "cmd-shift-r");
    assert!(view.read_with(cx, |app, _| active(app).search.searching));
    key(cx, "escape");
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    view.read_with(cx, |app, _| {
        let page = active(app);
        assert!(page.cancelled && !page.search.searching);
        // What was found before stays until there is something else.
        assert!(page.doc.text.starts_with("2 results"));
    });
    key(cx, "cmd-shift-r");
    wait_until!(view, cx, |app: &Workbench, _: &App| active(app)
        .search
        .matches
        .len()
        == 2);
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
            app.folder_changes.decisions.push_back(true);
            app.change_folders(Some(&other), vec![], w, cx);
            assert_eq!(app.workspace.project.folders.len(), 1);
            // Results only change when somebody searches again.
            let first = app.search_editor_mut(id).unwrap();
            assert!(first.doc.text.contains("Web • notes.txt:"));
            app.search_again(id, false, None, cx);
            app.command(&Cmd(editor::RERUN), w, cx);
        })
        .unwrap();
    // The other notes are still open, so a search finds them outside of the
    // workspace.
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let pages = app.tabs.iter().filter_map(|tab| match tab {
            Tab::Search(page) if !page.search.searching => Some(page),
            _ => None,
        });
        let texts = pages.map(|page| (page.search.matches.len(), &page.doc.text));
        let mut counts: Vec<_> = (texts.filter(|(_, text)| !text.contains(" • ")))
            .map(|(count, _)| count)
            .collect();
        counts.sort();
        app.search.matches.len() == 2 && counts == [1, 2]
    });
    let outside = workspace::full_label(&other.join("notes.txt"));
    assert_eq!(
        view.update(cx, |app, _| app
            .search_editor_mut(id)
            .unwrap()
            .doc
            .text
            .clone()),
        format!(
            "2 results - 2 files\n\nnotes.txt:\n  1: x\n\n{outside}:\n  1: 😀 Lens_2 lens_3 Lens_40\n"
        )
    );
    command(cx, "close");
    command(cx, "reopenClosed");
    wait_until!(view, cx, |app: &Workbench, _: &App| active(app).title
        == "Search: x"
        && active(app).search.matches.len() == 1);
    assert_eq!(
        view.read_with(cx, |app, _| active(app).doc.text.clone()),
        "1 result - 1 file\n\nnotes.txt:\n  1: x\n"
    );
    // One key takes the results of a file away, also from the fields.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let page = active(app);
            let at = page.doc.text.find("  1: x").unwrap();
            let editor = page.doc.editor.clone();
            w.focus(&page.search.query.focus_handle(cx), cx);
            editor.update(cx, |state, cx| state.set_selected_range(at..at, cx));
        })
        .unwrap();
    key(cx, "cmd-shift-backspace");
    assert_eq!(
        view.read_with(cx, |app, _| active(app).doc.text.clone()),
        "1 result - 1 file\n\n"
    );
    view.downgrade()
        .update_in(cx, |app, w, cx| app.apply_matches(None, w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.search.matches.is_empty() && !app.search.searching
    });
    key(cx, "cmd-shift-r");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        active(app).doc.text == "No Results\n"
    });
    assert_eq!(fs::read_to_string(&file).unwrap(), "do not apply");
    view.read_with(cx, |app, _| {
        let doc = app.tabs[app.index(&file).unwrap()].doc().unwrap();
        assert!(!doc.dirty());
        assert_eq!(doc.text.as_ref(), "do not apply");
    });
    println!(
        "Verified independent Search Editors, keyboard and mouse navigation, focus, cancellation, changing roots, reopening and searching again after replacement."
    );
}
