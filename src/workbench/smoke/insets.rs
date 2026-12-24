use super::*;
use gpui::AsyncApp;

fn output(app: &Workbench, text: &str) -> bool {
    count(app, text) > 0
}

fn count(app: &Workbench, text: &str) -> usize {
    app.channels
        .items
        .values()
        .filter(|channel| channel.label == "Insets")
        .map(|channel| channel.text().matches(text).count())
        .sum()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("test.editor-inset"));
    let (editor, path) = view.read_with(cx, |app, _| {
        app.execute("test.inset.create");
        (
            app.tabs[app.active].editor().unwrap().clone(),
            app.active_path().unwrap().to_owned(),
        )
    });
    wait_until!(view, cx, |app: &Workbench, _: &App| output(
        app,
        "delivered true"
    ) && output(
        app,
        r#"received {"echo":"hello"}"#
    ) && output(
        app,
        "layout and asset ready"
    ));
    draw(cx, "editor-inset");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.insets.counts(), (1, 1));
        let state = editor.read(cx);
        for row in 0..8 {
            assert_eq!(
                state.display_map().is_spacer_row(row),
                (2..6).contains(&row)
            );
        }
        let height = state.line_height().unwrap();
        let gap = state.row_bounds(2).unwrap().top() - state.row_bounds(1).unwrap().bottom();
        assert!((f32::from(gap - height * 4.)).abs() < 1.);
    });
    for (offset, visible) in [(-900., 0), (0., 1)] {
        editor.update(cx, |state, cx| state.set_scroll_y_f64(offset, cx));
        draw(cx, "");
        draw(cx, "");
        view.read_with(cx, |app, _| assert_eq!(app.insets.counts(), (1, visible)));
    }
    view.downgrade()
        .update_in(cx, |app, window, cx| {
            app.close(app.active, window, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app.insets.counts().0
        == 0
        && output(app, "disposed"));
    // A comparison without an editor in it keeps its tab ID when it comes
    // again, but has other texts. The old inset must be disposed before the
    // new one can be used.
    let hide = |cx: &mut AsyncApp, value: bool| {
        view.update(cx, |app, cx| {
            let name = "diffEditor.hideUnchangedRegions.enabled";
            app.write_preference(false, name, value.into(), cx).unwrap();
        });
        draw(cx, "");
        draw(cx, "");
    };
    hide(cx, true);
    let modified = url::Url::from_file_path(&path).unwrap().to_string();
    let after = fs::read_to_string(path).unwrap();
    let compare = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, window, cx| {
                let diff = diff::DiffEditor::new(
                    "Inset comparison".into(),
                    "code-gpui-saved:/inset-fixture".into(),
                    modified.clone(),
                    diff::Prepared::new(after.replacen("two", "earlier\nvalue", 1), after.clone()),
                );
                let ix = app.show_diff(diff, host::Placement::default(), window, cx);
                app.sync_tabs();
                app.tabs[ix].tab_id()
            })
            .unwrap()
    };
    let tab = compare(cx);
    view.read_with(cx, |app, _| app.execute("test.inset.create"));
    wait_until!(view, cx, |app: &Workbench, _: &App| count(
        app,
        "layout and asset ready"
    ) == 2
        && count(app, r#"received {"echo":"hello"}"#) == 2);
    draw(cx, "comparison-editor-inset");
    view.read_with(cx, |app, _| assert_eq!(app.insets.counts(), (1, 1)));
    for (line, visible) in [(90, 0), (0, 1)] {
        view.update(cx, |app, cx| {
            let Some(Tab::Diff(diff, _)) = app.front_tab() else {
                panic!("expected comparison")
            };
            let position = crate::document::Pos { line, character: 0 };
            diff.reveal(position, position, 3);
            cx.notify();
        });
        draw(cx, "");
        draw(cx, "");
        view.read_with(cx, |app, _| assert_eq!(app.insets.counts(), (1, visible)));
    }
    assert_eq!(compare(cx), tab);
    wait_until!(view, cx, |app: &Workbench, _: &App| app.insets.counts().0
        == 0
        && count(app, "disposed") == 2);
    println!("Verified modified-side comparison inset scrolling, messaging and snapshot disposal.");
    // With an editor in it, the inset belongs to that and stays.
    hide(cx, false);
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .groups
        .is_inner(app.active));
    view.read_with(cx, |app, _| app.execute("test.inset.create"));
    wait_until!(view, cx, |app: &Workbench, _: &App| count(
        app,
        "layout and asset ready"
    ) == 3);
    assert_eq!(compare(cx), tab);
    draw(cx, "");
    draw(cx, "comparison-live-inset");
    view.read_with(cx, |app, _| {
        assert_eq!(app.insets.counts(), (1, 1));
        assert_eq!(count(app, "disposed"), 2);
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.close(app.active, w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app.insets.counts().0
        == 0
        && count(app, "disposed") == 3);
    println!(
        "Verified inline webview geometry, native messaging, scroll visibility and editor disposal."
    );
}
