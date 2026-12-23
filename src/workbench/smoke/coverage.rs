//! A disposable coverage provider uses both range and position callbacks.
use super::*;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    fs::write(file, "😀test();\nmissed();\nbranch();\nexample();\n").unwrap();
    fs::write(root.join("other.js"), "other();\n").unwrap();
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![file.to_owned().into()],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/coverage-fixture"),
        ],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    file: &Path,
    cx: &mut gpui::AsyncApp,
    draw: impl Fn(&mut gpui::AsyncApp, &str),
    key: impl Fn(&mut gpui::AsyncApp, &'static str),
) {
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .is_loaded("gpui.coverage-fixture")
        && app.active_path() == Some(file));
    let command = |cx: &mut gpui::AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let unit = |app: &Workbench, cx: &App| {
        app.coverage.files.len() == 3
            && app.coverage.probe(cx)
                == Some((
                    vec![(0, 7, false), (1, 0, true), (2, 1, true), (3, 2, false)],
                    if app.coverage.inline { 5 } else { 0 },
                ))
    };
    command(cx, "testing.coverageAll");
    wait_until!(view, cx, unit);
    draw(cx, "test-coverage-lines");
    command(cx, coverage::INLINE);
    view.read_with(cx, |app, cx| assert!(app.coverage.inline && unit(app, cx)));
    draw(cx, "test-coverage");
    for (id, line) in [
        (coverage::NEXT, 1),
        (coverage::NEXT, 2),
        (coverage::PREVIOUS, 1),
    ] {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_commands_filtered(id, w, cx);
                assert_eq!(COMMANDS[app.choices[app.selected].index].0, id);
            })
            .unwrap();
        key(cx, "enter");
        view.read_with(cx, |app, cx| {
            let doc = app.tabs[app.active].doc().unwrap();
            assert_eq!(doc.current_selection(cx).1.line, line);
            assert!(app.coverage.label(doc, cx).is_some());
        });
    }
    let select = |cx: &mut gpui::AsyncApp, task: &str, path: &Path| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let file = &app
                    .coverage
                    .files
                    .iter()
                    .find(|r| r.file.path == path && r.file.task == task)
                    .unwrap()
                    .file;
                app.open_coverage(&file.id.clone(), w, cx)
            })
            .unwrap();
    };
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_commands_filtered(coverage::FILTER, w, cx);
            assert_eq!(
                COMMANDS[app.choices[app.selected].index].0,
                coverage::FILTER
            );
        })
        .unwrap();
    key(cx, "enter");
    view.read_with(cx, |app, _| {
        assert!(matches!(app.picker, Some(Picker::Coverage(_))));
        assert_eq!(app.choices.len(), 4);
        assert_eq!(app.choices[0].title, "All Tests");
    });
    for ch in ["s", "i", "n", "g", "enter"] {
        key(cx, ch);
    }
    let precise = |app: &Workbench, cx: &App| {
        app.coverage.rows == [0]
            && app
                .coverage
                .filtered_test()
                .is_some_and(|test| test.label == "Single file")
            && app.coverage.probe(cx) == Some((vec![(0, 3, false), (1, 0, true)], 2))
    };
    wait_until!(view, cx, precise);
    draw(cx, "test-coverage-filtered");
    command(cx, coverage::FILTER_EDITOR);
    view.read_with(cx, |app, _| {
        assert_eq!(app.choices[app.selected].title, "Single file")
    });
    key(cx, "escape");
    view.read_with(cx, |app, cx| assert!(precise(app, cx)));
    command(cx, coverage::FILTER);
    for ch in ["d", "e", "l", "a", "enter"] {
        key(cx, ch);
    }
    wait_until!(view, cx, |app: &Workbench, cx: &App| app
        .coverage
        .probe(cx)
        .is_none()
        && app
            .output
            .iter()
            .any(|s| s.contains("\"testWaiting\":true")));
    command(cx, coverage::FILTER);
    for ch in ["b", "o", "t", "h", "enter"] {
        key(cx, ch);
    }
    wait_until!(view, cx, |app: &Workbench, cx: &App| app.coverage.rows
        == [0, 1]
        && app.coverage.probe(cx) == Some((vec![(2, 4, false)], 1))
        && app
            .output
            .iter()
            .any(|s| s.contains("\"testCancelled\":true")));
    select(cx, "Unit", &file.with_file_name("other.js"));
    wait_until!(view, cx, |app: &Workbench, cx: &App| app.coverage.probe(cx)
        == Some((vec![(0, 6, false)], 1)));
    command(cx, coverage::FILTER_EDITOR);
    view.read_with(cx, |app, _| {
        assert_eq!(app.choices.len(), 2);
        assert_eq!(app.choices[1].title, "Exercises both files");
    });
    key(cx, "escape");
    select(cx, "Unit", file);
    wait_until!(view, cx, |app: &Workbench, cx: &App| app.coverage.probe(cx)
        == Some((vec![(2, 4, false)], 1)));
    command(cx, coverage::FILTER);
    for ch in ["a", "l", "l", "enter"] {
        key(cx, ch);
    }
    wait_until!(view, cx, unit);
    select(cx, "Integration", file);
    wait_until!(view, cx, |app: &Workbench, cx: &App| app.coverage.probe(cx)
        == Some((vec![(1, 0, true)], 1)));
    select(cx, "Unit", file);
    wait_until!(view, cx, unit);
    command(cx, coverage::FILTER);
    for ch in ["s", "i", "n", "g", "enter"] {
        key(cx, ch);
    }
    wait_until!(view, cx, precise);
    let old = view.read_with(cx, |app, _| app.coverage.probe_text());
    command(cx, "testing.runAll");
    wait_until!(view, cx, |app: &Workbench, cx: &App| app
        .testing
        .history_size
        == 2
        && app.coverage.files.is_empty()
        && app.coverage.filtered_test().is_none()
        && old.get_ranges(cx).is_empty()
        && app.coverage.probe(cx).is_none());
    command(cx, "testing.coverageAll");
    wait_until!(view, cx, unit);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let ix = app.active;
            app.tabs[ix]
                .editor()
                .unwrap()
                .update(cx, |s, cx| s.replace_all("edited();\n", w, cx));
            app.changed(ix, w, cx);
            assert!(app.coverage.probe(cx).is_none());
            assert_eq!(app.coverage.files.len(), 1);
        })
        .unwrap();
    select(cx, "Unit", &file.with_file_name("other.js"));
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .output
        .iter()
        .any(|s| s.contains("\"waiting\":true")));
    view.read_with(cx, |app, _| app.execute("fixture.disposeCoverageProfile"));
    wait_until!(view, cx, |app: &Workbench, cx: &App| app
        .coverage
        .files
        .is_empty()
        && app.coverage.probe(cx).is_none()
        && app.output.iter().any(|s| s.contains("\"cancelled\":true")));
    assert_eq!(
        fs::read_to_string(file).unwrap(),
        "😀test();\nmissed();\nbranch();\nexample();\n"
    );
    println!(
        "Verified per-test and per-task UTF-16 coverage, filter cancellation, hit counts, missed-line navigation, rerun and edit invalidation and profile disposal."
    );
}
