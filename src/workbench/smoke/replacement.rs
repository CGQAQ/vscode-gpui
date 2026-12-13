//! Native Replace in Files. Review must never open or save a text editor.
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
        && app.search.matches.len() == 2);
    view.read_with(cx, |app, _| {
        for (path, expected) in [
            (&file, "😀 old_1 new_2\n"),
            (&reader, "external new_3\nnew_4\n"),
        ] {
            let doc = app.tabs[app.index(path).unwrap()].doc().unwrap();
            assert!(doc.dirty());
            assert_eq!(doc.text.as_ref(), expected);
        }
        assert!(app.index(&skip).is_none());
        assert_eq!(fs::read_to_string(&file).unwrap(), FIRST);
        assert_eq!(fs::read_to_string(&reader).unwrap(), changed);
        assert_eq!(fs::read_to_string(&skip).unwrap(), "old_5");
    });
    println!(
        "Verified search cancellation, read-only replace preview, stale batch rejection, file and match toggles, and selected unsaved replacements."
    );
}
