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
                    2,
                ))
    };
    command(cx, "testing.coverageAll");
    wait_until!(view, cx, unit);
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
    select(cx, "Integration", file);
    wait_until!(view, cx, |app: &Workbench, cx: &App| app.coverage.probe(cx)
        == Some((vec![(1, 0, true)], 0)));
    select(cx, "Unit", file);
    wait_until!(view, cx, unit);
    let old = view.read_with(cx, |app, _| app.coverage.probe_text());
    command(cx, "testing.runAll");
    wait_until!(view, cx, |app: &Workbench, cx: &App| app
        .testing
        .history_size
        == 2
        && app.coverage.files.is_empty()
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
        "Verified per-task UTF-16 coverage, hit counts, missed-line navigation, rerun and edit invalidation and profile disposal."
    );
}
