//! A Search Editor beside its text: a click that peeks, the way through the
//! fields, a copy in another group, Auto Save, and what the next start of a
//! window brings back.
use super::*;
use crate::workbench::search_editor::{self as editor, Editor};
use gpui::AsyncApp;

const CLICK: &str = "search.searchEditor.singleClickBehaviour";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("kept");
    fs::create_dir_all(&base).unwrap();
    for (name, text) in [
        ("one.txt", "alpha\nneedle one\nomega\n"),
        ("two.txt", "needle two\nneedle three\n"),
        (
            "old.code-search",
            "# Query: needle\n\n1 result - 1 file\n\none.txt:\n  2: needle one\n",
        ),
    ] {
        fs::write(base.join(name), text).unwrap();
    }
    Launch {
        files: vec![base.join("one.txt").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: true,
        extensions: vec![],
    }
}

fn active(app: &Workbench) -> &Editor {
    let Some(Tab::Search(page)) = app.tabs.get(app.active) else {
        panic!("Expected a Search Editor")
    };
    page
}

fn searches(app: &Workbench) -> impl Iterator<Item = &Editor> {
    app.tabs.iter().filter_map(|tab| match tab {
        Tab::Search(page) => Some(page.as_ref()),
        _ => None,
    })
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition);
            draw(cx, "");
        };
    }
    let base = root.with_file_name("kept");
    let old = base.join("old.code-search");
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    // The query, the files to include, those to exclude, or the results.
    let focus = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let page = active(app);
                let search = &page.search;
                let all = [
                    search.query.focus_handle(cx),
                    search.include.focus_handle(cx),
                    search.exclude.focus_handle(cx),
                    page.doc.editor.focus_handle(cx),
                ];
                all.iter().position(|part| part.is_focused(w))
            })
            .unwrap()
    };
    let click_at = |cx: &mut AsyncApp, word: &str| {
        let (x, y) = view.read_with(cx, |app, cx| {
            let page = active(app);
            let at = page.doc.text.find(word).unwrap();
            let state = page.doc.editor.read(cx);
            let place = state.range_to_bounds(&(at..at)).unwrap();
            (f32::from(place.left()) + 2., f32::from(place.center().y))
        });
        click(cx, x, y, 1);
        draw(cx, "");
    };
    let cursor =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| active(app).doc.editor.read(cx).cursor());
    let run = |cx: &mut AsyncApp, fields: Value| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.native_command(editor::NEW, &fields, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };

    // A click puts the cursor there. With the setting it also peeks.
    run(cx, json!({ "query": "needle", "contextLines": 0 }));
    wait_for!(|app: &Workbench, _: &App| active(app).marks.len() == 3);
    let text = "3 results - 2 files\n\none.txt:\n  2: needle one\n\ntwo.txt:\n  1: needle two\n  2: needle three\n";
    assert_eq!(
        view.read_with(cx, |app, _| active(app).doc.text.to_string()),
        text
    );
    let two = text.find("needle two").unwrap();
    click_at(cx, "needle two");
    assert_eq!(cursor(cx), two);
    assert!(view.read_with(cx, |app, _| app.peek.is_none()));
    set(cx, CLICK, json!("peekDefinition"));
    click_at(cx, "needle three");
    wait_for!(|app: &Workbench, _: &App| app.peek.is_some());
    draw(cx, "search-kept-peek");
    key(cx, "escape");
    view.read_with(cx, |app, _| {
        assert!(app.peek.is_none() && matches!(app.tabs[app.active], Tab::Search(_)));
    });
    assert_eq!(cursor(cx), text.find("needle three").unwrap());
    set(cx, CLICK, Value::Null);

    // Ctrl+Down and Ctrl+Up lead through the fields that are there.
    command(cx, editor::FOCUS);
    key(cx, "cmd-down");
    assert_eq!(focus(cx), Some(3));
    command(cx, editor::FOCUS);
    key(cx, "cmd-up");
    assert_eq!(focus(cx), Some(3));
    command(cx, editor::FILTERS);
    command(cx, editor::FOCUS);
    for (next, place) in [
        ("cmd-down", 1),
        ("cmd-down", 2),
        ("cmd-up", 1),
        ("cmd-up", 0),
        ("cmd-down", 1),
        ("cmd-down", 2),
        ("cmd-down", 3),
    ] {
        key(cx, next);
        assert_eq!(focus(cx), Some(place), "{next}");
    }

    // The other group gets a copy that has a life of its own.
    command(cx, "split");
    view.read_with(cx, |app, _| {
        assert_eq!(app.groups.len(), 2);
        let pages: Vec<_> = searches(app).collect();
        assert_eq!(pages.len(), 2);
        assert!(pages[0].id() != pages[1].id() && pages[0].marks == pages[1].marks);
        assert!(pages.iter().all(|page| page.doc.text == text));
    });
    let line = text.find("  2: needle one").unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let state = active(app).doc.editor.clone();
            w.focus(&state.focus_handle(cx), cx);
            state.update(cx, |state, cx| state.set_selected_range(line..line, cx));
        })
        .unwrap();
    key(cx, "x");
    draw(cx, "search-kept-split");
    let mine = text.replace("  2: needle one", "x  2: needle one");
    view.read_with(cx, |app, _| {
        assert!(active(app).dirty && active(app).doc.text == mine);
        let other = searches(app).find(|page| page.id() != active(app).id());
        assert!(other.is_some_and(|page| !page.dirty && page.doc.text == text));
    });

    // Auto Save writes a search that has a file, and no other.
    set(cx, "files.autoSave", json!("afterDelay"));
    set(cx, "files.autoSaveDelay", json!(100));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&old, None, w, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    draw(cx, "");
    command(cx, editor::RERUN);
    wait_for!(|app: &Workbench, _: &App| { active(app).marks.len() == 3 && !active(app).dirty });
    let written = fs::read_to_string(&old).unwrap();
    assert_eq!(written, format!("# Query: needle\n\n{text}"));
    draw(cx, "search-kept-file");

    // It does not write over the text of another program, and does not try
    // it again.
    let theirs = "# Query: other\n\nother\n";
    fs::write(&old, theirs).unwrap();
    command(cx, editor::MORE);
    wait_for!(|app: &Workbench, _: &App| active(app).stuck);
    command(cx, editor::LESS);
    wait_for!(|app: &Workbench, _: &App| active(app).doc.text == text);
    cx.background_executor()
        .timer(Duration::from_millis(400))
        .await;
    assert!(view.read_with(cx, |app, _| active(app).dirty && active(app).stuck));
    assert_eq!(fs::read_to_string(&old).unwrap(), theirs);
    fs::write(&old, &written).unwrap();
    command(cx, "save");
    view.read_with(cx, |app, _| {
        assert!(!active(app).dirty && !active(app).stuck);
    });
    set(cx, "files.autoSave", Value::Null);
    set(cx, "files.autoSaveDelay", Value::Null);
    view.read_with(cx, |app, _| {
        assert_eq!(searches(app).filter(|page| page.dirty).count(), 1);
    });

    // The next start has the text that nobody saved, and the search of the
    // other one, which waits for its text.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let marks = |page: &Editor| page.marks.to_vec();
            let before = searches(app).find(|page| page.dirty).map(marks).unwrap();
            assert!(app.session.is_some());
            app.finish_session(false).unwrap();
            app.session.take();
            let launch = Launch {
                project: app.workspace.project.clone(),
                files: vec![],
                extensions: vec![],
                disable_extensions: true,
            };
            let restored = cx.new(|cx| Workbench::new(launch, w, cx));
            let next = restored.read(cx);
            let pages: Vec<_> = searches(next).collect();
            assert_eq!(pages.len(), 3);
            for page in pages {
                assert_eq!(page.search.settings(cx).term, "needle");
                match (page.path(), page.dirty) {
                    (Some(path), false) => {
                        assert!(path == old && page.doc.text == text);
                    }
                    (None, true) => {
                        assert!(page.doc.text == mine && marks(page) == before);
                        assert_eq!(page.title, "Search: needle");
                    }
                    (None, false) => assert!(page.doc.text.is_empty()),
                    (Some(_), true) => panic!("The file is saved"),
                }
            }
        })
        .unwrap();
    println!(
        "Verified Search Editors: a click that peeks, the way through the fields, a copy in another group, Auto Save and the next start."
    );
}
