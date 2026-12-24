//! Native Replace in Files. Review must never open or save a text editor.
//! Replacing saves the files and leaves only those open that were open before.
use super::*;
use gpui::AsyncApp;

const FIRST: &str = "😀 old_1 old_2\n";

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    fs::write(file, FIRST).unwrap();
    fs::write(root.join("reader.txt"), "old_3\nold_4\n").unwrap();
    fs::write(root.join("skip.txt"), "old_5").unwrap();
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: true,
        files: vec![file.to_owned().into()],
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    let file = root.join("notes.txt");
    let reader = root.join("reader.txt");
    let skip = root.join("skip.txt");
    let review = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd(replacement::REVIEW), w, cx)
            })
            .unwrap();
    };
    let ready = |app: &Workbench, _: &App| {
        app.search
            .review
            .as_ref()
            .is_some_and(|r| r.diff.is_some() && r.can_apply())
    };
    let idle = |app: &Workbench, _: &App| {
        app.search.review.is_none()
            && !app.search.searching
            && !app.search.applying
            && app.search.matches.len() == 5
    };
    let unchanged = |app: &Workbench| {
        assert_eq!(app.tabs.len(), 1);
        let doc = app.tabs[app.index(&file).unwrap()].doc().unwrap();
        assert!(!doc.dirty());
        assert_eq!(doc.text.as_ref(), FIRST);
        assert_eq!(fs::read_to_string(&file).unwrap(), FIRST);
    };
    key(cx, "cmd-shift-h");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.host.is_none());
            app.search.regex = true;
            for (input, value) in [
                (&app.search.query, r"old_(\d)"),
                (&app.search.replacement, "new_$1"),
                (&app.search.include, "*.txt"),
            ] {
                input.update(cx, |input, cx| input.set_value(value, w, cx));
            }
            app.run_search(cx);
        })
        .unwrap();
    key(cx, "escape");
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    view.downgrade()
        .update_in(cx, |app, _, cx| {
            assert!(!app.search.searching && app.search.matches.is_empty());
            assert_eq!(app.search.error.as_deref(), Some("Search cancelled."));
            app.run_search(cx);
        })
        .unwrap();
    wait_until!(view, cx, idle);
    review(cx);
    wait_until!(view, cx, ready);
    draw(cx, "replacement-review");
    let found = screen_reader_probe::read(view, cx, &draw).await;
    assert_eq!(found.find("Tree", "Replace in Files")["size_of_set"], 8);
    found.find("TreeItem", "old_3, line 1, selected");
    assert_eq!(found.count("CheckBox", "Include"), 8);
    let said = |cx: &mut AsyncApp| view.update(cx, |app, _| app.signals.said().pop());
    let first = said(cx).unwrap_or_default();
    assert_eq!(first, "notes.txt, 2 of 2 selected, 1 of 8");
    // Toggle the first file via its real checkbox, then cancel.
    click(cx, 19., 118.);
    view.read_with(cx, |app, _| {
        assert_eq!(app.search.review.as_ref().unwrap().counts(), (3, 2))
    });
    key(cx, "escape");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.search.review.is_none());
            assert!(app.search.replacement.focus_handle(cx).is_focused(w));
            unchanged(app);
        })
        .unwrap();

    // Editing a different selected file after preview aborts the entire batch.
    review(cx);
    wait_until!(view, cx, ready);
    let changed = "external old_3\nold_4\n";
    fs::write(&reader, changed).unwrap();
    key(cx, "cmd-enter");
    wait_until!(view, cx, idle);
    view.read_with(cx, |app, _| {
        unchanged(app);
        assert_eq!(fs::read_to_string(&reader).unwrap(), changed);
        assert!(app.search.matches[2].text.starts_with("external"));
    });

    review(cx);
    wait_until!(view, cx, ready);
    key(cx, "cmd-a");
    view.read_with(cx, |app, _| {
        assert!(!app.search.review.as_ref().unwrap().can_apply())
    });
    key(cx, "cmd-a");
    key(cx, "down");
    key(cx, "space");
    wait_until!(view, cx, ready);
    draw(cx, "replacement-partial");
    key(cx, "right");
    wait_until!(view, cx, ready);
    key(cx, "right");
    key(cx, "space");
    key(cx, "home");
    wait_until!(view, cx, ready);
    view.read_with(cx, |app, _| {
        let current = app.search.review.as_ref().unwrap();
        assert_eq!(current.checked, [false, true, true, true, false]);
        assert_eq!(current.counts(), (3, 2));
        unchanged(app);
    });
    key(cx, "cmd-enter");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .search
        .review
        .is_none()
        && !app.search.searching
        && !app.search.applying
        && app.search.matches.len() == 2);
    let saved = |app: &Workbench, path: &Path, expected: &str| {
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(fs::read_to_string(path).unwrap(), expected);
        if path == file {
            let doc = app.tabs[app.index(path).unwrap()].doc().unwrap();
            assert!(!doc.dirty() && doc.text.as_ref() == expected);
        }
    };
    view.read_with(cx, |app, _| {
        saved(app, &file, "😀 old_1 new_2\n");
        saved(app, &reader, "external new_3\nnew_4\n");
        saved(app, &skip, "old_5");
        assert!(app.found.notice.is_none());
    });

    // Many closed files change in turns, without a tab for any of them.
    let many: Vec<_> = (0..45)
        .map(|ix| root.join(format!("many-{ix}.txt")))
        .collect();
    for path in &many {
        fs::write(path, "one old_6, two old_7").unwrap();
    }
    view.downgrade()
        .update_in(cx, |app, _, cx| {
            let name = "search.useReplacePreview";
            app.write_preference(false, name, json!(false), cx).unwrap();
            app.apply_settings(cx);
            app.run_search(cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.search.searching
        && app.search.matches.len() == 92);
    cx.update(answers::install);
    let question = "Replace 92 occurrences across 47 files with 'new_$1'?";
    cx.update(|cx| answers::expect(cx, question, "Replace"));
    review(cx);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let text = app.found.notice.as_deref().unwrap_or_default();
        text.starts_with("Replacing… ") && text.ends_with(" of 47 files")
    });
    wait_until!(view, cx, |app: &Workbench, _: &App| !app.search.applying
        && app.search.matches.is_empty());
    assert!(cx.update(|cx| answers::done(cx)));
    cx.update(|cx| cx.reset_prompt_builder());
    view.read_with(cx, |app, _| {
        saved(app, &file, "😀 new_1 new_2\n");
        saved(app, &skip, "new_5");
        for path in &many {
            saved(app, path, "one new_6, two new_7");
        }
        let notice = "Replaced 92 occurrences across 47 files with 'new_$1'.";
        assert_eq!(app.found.notice.as_deref(), Some(notice));
    });
    println!(
        "Verified search cancellation, read-only replace preview, stale batch rejection, file and match toggles, selected replacements that are saved, and many closed files."
    );
}
