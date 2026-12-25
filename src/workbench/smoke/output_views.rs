//! Logs in Output: files, filter, levels, several as one, and scrolling.
use super::*;
use gpui::AsyncApp;
use gpui_kit::component::input::RopeExt;
use std::ops::Range;

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let fixture = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/output-fixture");
    Launch {
        project: workspace::Project::single(root.to_owned()),
        disable_extensions: false,
        files: vec![file.to_owned().into()],
        extensions: vec![fixture],
    }
}

/// What the view shows.
fn body(app: &Workbench, cx: &App) -> String {
    let editor = app.channels.editor.as_ref();
    editor.map_or_else(String::new, |editor| editor.read(cx).value().to_string())
}

fn log(app: &Workbench) -> Option<&output::Channel> {
    let mut items = app.channels.items.values();
    items.find(|channel| channel.label == "Diagnostics")
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let invoke = |cx: &mut AsyncApp, calls: Value| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":"test.output","args":[2,calls]}))
        });
    };
    let shown = |cx: &mut AsyncApp| {
        draw(cx, "");
        view.read_with(cx, body)
    };
    // Choose rows of a list by their names.
    let pick = |cx: &mut AsyncApp, names: &[&str]| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                for name in names {
                    let found = app.choices.iter().position(|row| row.title == *name);
                    let row = found.unwrap_or_else(|| panic!("{name} is not in the list"));
                    if !app.toggle_choice(row, w, cx) {
                        app.choose(row, w, cx);
                    }
                }
            })
            .unwrap();
        draw(cx, "");
    };
    let profile = settings::profile().unwrap();
    let day = |text: &str| text.starts_with("20") && text.as_bytes()[10] == b' ';

    // The app has a log of its own.
    wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
    invoke(cx, json!([]));
    wait_for!(|app: &Workbench, _: &App| log(app).is_some());
    view.update(cx, |app, cx| {
        app.message("warn", "Something is odd", cx);
        app.message("info", "All is well", cx);
    });
    run(cx, output::FOCUS);
    let text = shown(cx);
    assert!(day(&text), "{text}");
    assert!(text.contains("[warning] Something is odd\n") && text.contains("[info] All is well\n"));

    // The filter leaves out words and levels.
    run(cx, output::TOGGLES[2]);
    let text = shown(cx);
    assert!(text.contains("odd") && !text.contains("well"), "{text}");
    draw(cx, "output-levels");
    run(cx, output::TOGGLES[2]);
    let query = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let field = app.channels.query.clone();
                w.focus(&field.focus_handle(cx), cx);
                field.update(cx, |field, cx| field.insert(text.to_owned(), w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    query(cx, "!odd, WELL");
    let text = shown(cx);
    assert!(!text.contains("odd") && text.contains("well"), "{text}");
    draw(cx, "output-filter");
    key(cx, "escape");
    assert!(shown(cx).contains("odd"));

    // Find has the box of the editors, which searches this text.
    run(cx, output::FOCUS);
    let is_mac = cfg!(target_os = "macos");
    key(cx, if is_mac { "cmd-f" } else { "ctrl-f" });
    draw(cx, "");
    for letter in ["w", "e", "l", "l"] {
        key(cx, letter);
    }
    draw(cx, "");
    let found = |app: &Workbench, cx: &App| {
        let finder = app.output_finder().map(|finder| finder.read(cx));
        let finder = finder.filter(|finder| finder.visible)?;
        let text = finder.editor.read(cx);
        let (all, current) = finder.found();
        let text = |at: &Range<usize>| text.text().slice(at.clone()).to_string();
        Some((all.iter().map(text).collect::<Vec<_>>(), current.is_some()))
    };
    wait_for!(|app: &Workbench, cx: &App| found(app, cx) == Some((vec!["well".to_owned()], true)));
    draw(cx, "output-find");
    // Another line comes while the box is open, and F3 goes there.
    view.update(cx, |app, cx| app.message("info", "Still well", cx));
    draw(cx, "");
    wait_for!(|app: &Workbench, cx: &App| found(app, cx).is_some_and(|(all, _)| all.len() == 2));
    let place = |app: &Workbench, cx: &App| {
        let editor = app.channels.editor.as_ref().unwrap();
        editor.read(cx).selected_range()
    };
    let first = view.read_with(cx, place);
    key(cx, "f3");
    draw(cx, "");
    assert!(view.read_with(cx, place).start > first.start);
    key(cx, "escape");
    draw(cx, "");
    view.read_with(cx, |app, cx| assert_eq!(found(app, cx), None));
    let focused = view.downgrade().update_in(cx, |app, w, cx| {
        let editor = app.channels.editor.as_ref().unwrap();
        editor.focus_handle(cx).is_focused(w)
    });
    assert!(focused.unwrap());

    // A log is a file as well. It opens, and goes on in the editor.
    invoke(cx, json!([["warn", "First"], ["show", true]]));
    wait_for!(|app: &Workbench, cx: &App| body(app, cx).contains("[warning] First"));
    run(cx, output::EDITOR);
    let tab = |app: &Workbench, cx: &App| {
        let doc = app.tabs[app.active].doc();
        doc.map(|doc| {
            (
                doc.readonly.is_some(),
                doc.editor.read(cx).value().to_string(),
            )
        })
    };
    let (locked, text) = view.read_with(cx, tab).unwrap();
    assert!(locked && text.contains("[warning] First"), "{text}");
    let path = view.read_with(cx, |app, _| app.active_path().unwrap().to_owned());
    assert!(path.ends_with("exthost/test.output/Diagnostics.log"));
    assert!(path.starts_with(workspace::canonicalize(profile.join("logs")).unwrap()));
    invoke(cx, json!([["error", "Second"]]));
    wait_for!(|app: &Workbench, cx: &App| tab(app, cx)
        .is_some_and(|(_, text)| text.contains("[error] Second")));

    // All logs without a level of their own follow the common one.
    run(cx, output::LEVEL);
    draw(cx, "output-log-levels");
    pick(cx, &["Error"]);
    wait_for!(|app: &Workbench, _: &App| log(app).unwrap().level == Some(5));
    run(cx, output::LEVEL);
    pick(cx, &["Diagnostics"]);
    pick(cx, &["Trace"]);
    wait_for!(|app: &Workbench, _: &App| log(app).unwrap().level == Some(1));
    run(cx, output::LEVEL);
    pick(cx, &["Info"]);
    wait_for!(|app: &Workbench, _: &App| app.channels.level() == Some(1));
    run(cx, output::LEVEL);
    pick(cx, &["Diagnostics"]);
    pick(cx, &["Set As Default"]);
    let saved = fs::read_to_string(profile.join("log-levels.json")).unwrap();
    let saved: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(saved, json!({"extensions": {"test.output": "trace"}}));

    // Several logs as one, in the order of time.
    run(cx, output::ADD);
    draw(cx, "output-choose-logs");
    pick(cx, &["Code GPUI", "Diagnostics"]);
    key(cx, "enter");
    let text = shown(cx);
    view.read_with(cx, |app, _| {
        assert_eq!(app.channels.label(), "Code GPUI, Diagnostics");
    });
    assert!(text.contains("[Code GPUI] Something is odd"), "{text}");
    assert!(text.contains("[Diagnostics] Second"), "{text}");
    invoke(cx, json!([["trace", "Third"]]));
    wait_for!(|app: &Workbench, _: &App| log(app).unwrap().text().contains("Third"));
    assert!(shown(cx).ends_with("[trace] [Diagnostics] Third\n"));
    draw(cx, "output-compound");
    run(cx, output::EDITOR);
    let (_, text) = view.read_with(cx, tab).unwrap();
    assert!(text.ends_with("[trace] [Diagnostics] Third\n"), "{text}");

    // The end stays in view until the user goes to another line.
    let focus = |cx: &mut AsyncApp| run(cx, output::FOCUS);
    let locked = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.channels.locked);
    focus(cx);
    assert!(!locked(cx));
    key(cx, "up");
    key(cx, "up");
    draw(cx, "");
    assert!(locked(cx));
    let line = |app: &Workbench, cx: &App| {
        let state = app.channels.editor.as_ref().unwrap().read(cx);
        let line = Pos::at(state.text(), state.cursor()).line;
        (line, state.text().lines_len() - 1)
    };
    let (before, _) = view.read_with(cx, line);
    invoke(cx, json!([["info", "Fourth"]]));
    wait_for!(|app: &Workbench, _: &App| log(app).unwrap().text().contains("Fourth"));
    assert!(shown(cx).contains("Fourth"));
    assert_eq!(view.read_with(cx, line).0, before);
    for _ in 0..4 {
        key(cx, "down");
    }
    draw(cx, "");
    assert!(!locked(cx));
    invoke(cx, json!([["info", "Fifth"]]));
    wait_for!(|app: &Workbench, _: &App| log(app).unwrap().text().contains("Fifth"));
    assert!(shown(cx).contains("Fifth"));
    let (at, last) = view.read_with(cx, line);
    assert_eq!(at, last);
    view.update(cx, |app, cx| {
        let key = "output.smartScroll.enabled";
        app.write_preference(false, key, json!(false), cx).unwrap();
        app.apply_settings(cx);
    });
    key(cx, "up");
    draw(cx, "");
    assert!(!locked(cx));

    // Export some logs, import two files as one, and remove them again.
    let target = root.with_file_name("exported.log");
    let export = json!({"outputPath": {"scheme": "file", "fsPath": target},
        "outputChannelIds": ["window", "Test.output.Diagnostics.log"]});
    let done = view.downgrade().update_in(cx, |app, w, cx| {
        app.native_command(output::EXPORT, &export, w, cx)
    });
    assert!(done.unwrap());
    let text = fs::read_to_string(&target).unwrap();
    assert!(text.contains("[Code GPUI] All is well"), "{text}");
    let other = root.with_file_name("other.log");
    fs::write(&other, "2001-01-01 00:00:00.000 [info] Long ago\n").unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| app.import_logs(&[target, other], w, cx))
        .unwrap();
    let text = shown(cx);
    assert!(text.starts_with("2001-01-01 00:00:00.000 [info] [other] Long ago\n"));
    assert!(
        text.contains("[exported] [Code GPUI] All is well"),
        "{text}"
    );
    run(cx, output::REMOVE);
    pick(cx, &["Code GPUI, Diagnostics", "exported.log"]);
    key(cx, "enter");
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert_eq!(app.channels.label(), "Code GPUI");
        assert_eq!(app.channels.items.len(), 3);
    });

    // The folders and the logs of this start.
    run(cx, output::FOLDER);
    run(cx, output::EXTENSIONS);
    view.read_with(cx, |app, _| {
        let [window, extensions] = app.explorer.shown.as_slice() else {
            panic!("{:?}", app.explorer.shown)
        };
        assert!(window.is_dir() && extensions.is_dir());
        assert_eq!(*extensions, window.join("exthost"));
    });
    run(cx, output::SESSION);
    key(cx, "enter");
    draw(cx, "output-files");
    pick(cx, &["window.log"]);
    let (_, text) = view.read_with(cx, tab).unwrap();
    assert!(text.contains("[warning] Something is odd"), "{text}");

    // An editor of its own window.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.choose_output(None, false, w, cx);
            app.command(&Cmd(output::WINDOW), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let input = view.read_with(cx, |app, _| app.text_window().unwrap().1);
    let text = input.read_with(cx, |state, _| state.value().to_string());
    assert!(text.contains("Something is odd"), "{text}");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(auxiliary::RESTORE), w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_none());
    println!(
        "Verified log files, filters by word and level, the find box, levels and their defaults, compound logs, smart scrolling, export, import and the logs of this start."
    );
}
