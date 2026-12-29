//! What Run and Debug starts: its title, the list with everything that can
//! start, and new configurations. Then the scripts and the sub-sessions of a
//! program.
use super::{debug::scripts::Kind, *};
use gpui::AsyncApp;
use host::debug::Status;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("launching");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    let program = base.join("main.js");
    fs::write(&program, "start()\n").unwrap();
    let paths = [
        "src/lib/shapes/round.js",
        "src/lib/shapes/square.js",
        "src/lib/tools.js",
    ]
    .map(|path| base.join(path).display().to_string());
    let mut paths = paths.to_vec();
    paths.push("<node_internals>/internal/loader.js".into());
    paths.push("https://localhost:3000/static/page.js".into());
    let inline = |name: &str| {
        json!({"name":name, "type":"inline", "request":"launch", "program":program,
            "loadedSources":true, "scriptPaths":paths})
    };
    let mut hidden = inline("Hidden part");
    hidden["presentation"] = json!({"hidden":true});
    let mut first = inline("Zebra first");
    first["presentation"] = json!({"group":"a", "order":1});
    fs::write(
        base.join(".vscode/launch.json"),
        format!(
            "{:#}\n",
            json!({"version":"0.2.0",
                "configurations":[inline("Front"), hidden, inline("Back"), first],
                "compounds":[{"name":"Everything", "configurations":["Front", "Hidden part"]}]})
        ),
    )
    .unwrap();
    crate::registry::mock_requests(|url| {
        assert_eq!(url.path(), "/api/-/search", "{url}");
        serde_json::to_vec(&json!({"totalSize":0, "extensions":[]})).unwrap()
    });
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![program.into()],
        extensions: vec![tests.join("inline-debug"), tests.join("thread-debug")],
    }
}

fn shown(app: &Workbench) -> Option<&str> {
    let launch = app.debug.launch.as_ref().filter(|_| app.debug.can_launch);
    Some(launch?.name.as_str())
}

fn titles(app: &Workbench) -> Vec<&str> {
    app.choices.iter().map(|item| item.title.as_ref()).collect()
}

fn rows(app: &Workbench) -> Vec<String> {
    let rows = app.debug.scripts.rows().into_iter().map(|row| {
        let mark = match (row.kind, row.is_open) {
            (Kind::File, _) => "",
            (_, true) => "- ",
            (_, false) => "+ ",
        };
        format!("{}{mark}{}", "  ".repeat(row.depth), row.label)
    });
    rows.collect()
}

fn chosen(app: &Workbench) -> Option<String> {
    let rows = app.debug.scripts.rows();
    let chosen = app.debug.scripts.list.chosen.as_ref()?;
    Some(rows.iter().find(|row| row.key == *chosen)?.label.clone())
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let picks = |titles_: &'static [&'static str]| {
        move |app: &Workbench, _: &App| app.picker.is_some() && titles(app) == titles_
    };
    let idle = |app: &Workbench, _: &App| app.debug.status == Status::Idle;
    let running = |name: &'static str| {
        move |app: &Workbench, _: &App| {
            app.debug.status == Status::Running && app.debug.name == name
        }
    };

    // The title shows the first configuration of all groups, and no hidden one.
    command(cx, "debug.view");
    wait_for!(|app: &Workbench, _: &App| shown(app) == Some("Zebra first"));
    draw(cx, "launcher");
    command(cx, "debug.chooseLaunch");
    wait_for!(picks(&[
        "Zebra first",
        "Front",
        "Back",
        "Everything",
        "Threaded…",
        "Add Configuration…",
    ]));
    draw(cx, "launcher-choices");
    for letter in ["b", "a", "c", "k", "enter"] {
        key(cx, letter);
    }
    wait_for!(|app: &Workbench, cx: &App| shown(app) == Some("Back") && idle(app, cx));
    view.update(cx, |app, cx| app.start_launch(cx));
    wait_for!(running("Back"));
    view.read_with(cx, |app, _| assert!(app.picker.is_none()));

    // The scripts of the program, with keys.
    command(cx, "workbench.debug.loadedScriptsView.focus");
    wait_for!(
        |app: &Workbench, _: &App| !app.debug.scripts.sessions.is_empty()
            && rows(app).contains(&"+ src/lib".to_owned())
    );
    view.read_with(cx, |app, _| {
        let rows = rows(app);
        assert_eq!(rows.last().unwrap(), "+ <node_internals>/internal");
        assert!(rows.contains(&"+ https://localhost:3000/static".to_owned()));
    });
    command(cx, "workbench.debug.loadedScriptsView.focus");
    for _ in 0..20 {
        if view.read_with(cx, |app, _| chosen(app).as_deref() == Some("src/lib")) {
            break;
        }
        key(cx, "down");
        draw(cx, "");
    }
    key(cx, "right");
    draw(cx, "");
    key(cx, "right");
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert_eq!(chosen(app).as_deref(), Some("shapes"))
    });
    key(cx, "right");
    draw(cx, "");
    key(cx, "down");
    draw(cx, "loaded-scripts");
    view.read_with(cx, |app, _| {
        assert_eq!(chosen(app).as_deref(), Some("round.js"));
        assert_eq!(app.debug.chosen_types()[2], "file");
        assert!(rows(app).contains(&"    square.js".to_owned()));
    });
    let has_script = |app: &Workbench, _: &App| {
        matches!(app.tabs.get(app.active), Some(Tab::Virtual(doc))
            if !doc.writable && doc.title.contains("round.js") && doc.debug_session == app.debug.session_id)
    };
    // Space looks at it, and Enter goes on in the editor.
    let in_list = |cx: &mut AsyncApp| {
        draw(cx, "");
        view.downgrade()
            .update_in(cx, |app, w, _| app.debug.scripts.list.is_focused(w))
            .unwrap()
    };
    key(cx, "space");
    wait_for!(has_script);
    assert!(in_list(cx));
    draw(cx, "loaded-scripts-source");
    key(cx, "enter");
    for _ in 0..40 {
        if !in_list(cx) {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(50))
            .await;
    }
    assert!(!in_list(cx));
    command(cx, "loadedScripts.collapse");
    view.read_with(cx, |app, _| {
        assert!(rows(app).iter().all(|row| !row.contains("- ")));
    });

    // A second program from Quick Open. The words behind the prefix filter.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_quick("debug everyth", w, cx);
        })
        .unwrap();
    wait_for!(picks(&["Everything", "Add Configuration…"]));
    draw(cx, "launcher-quick");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.sessions.len() == 3
            && app
                .debug
                .sessions
                .iter()
                .all(|s| s.status == Status::Running)
            && app.debug.scripts.sessions.len() == 3
            && shown(app) == Some("Everything")
    });
    draw(cx, "loaded-scripts-programs");
    command(cx, "debug.stopAll");
    wait_for!(|app: &Workbench, cx: &App| idle(app, cx) && rows(app).is_empty());

    // F5 starts what the title shows, without a list.
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| {
        app.debug.sessions.len() == 2
            && app
                .debug
                .sessions
                .iter()
                .all(|s| s.status == Status::Running)
    });
    assert!(view.read_with(cx, |app, _| app.picker.is_none()));
    command(cx, "debug.stopAll");
    wait_for!(idle);
    command(cx, "debug.selectAndStart");
    wait_for!(|app: &Workbench, _: &App| {
        app.picker.is_some() && titles(app).contains(&"Zebra first")
    });
    for letter in ["z", "e", "b", "enter"] {
        key(cx, letter);
    }
    wait_for!(running("Zebra first"));

    // The toolbar has one place for a program and its sub-sessions.
    view.read_with(cx, |app, _| {
        let args = json!(["Worker", true, false, {}]);
        app.send(json!({"type":"command","id":"inline.startChild","args":args}));
    });
    wait_for!(|app: &Workbench, cx: &App| {
        app.debug.sessions.len() == 2 && running("Worker")(app, cx)
    });
    wait_for!(|app: &Workbench, _: &App| !rows(app).is_empty());
    view.read_with(cx, |app, _| {
        assert_eq!(app.debug.toolbar_sessions(false), (1, "Zebra first"));
    });
    draw(cx, "sub-sessions-hidden");
    set(cx, "debug.showSubSessionsInToolBar", json!(true));
    draw(cx, "sub-sessions");
    set(cx, "debug.hideLauncherWhileDebugging", json!(true));
    draw(cx, "launcher-hidden");
    set(cx, "debug.hideLauncherWhileDebugging", json!(false));
    key(cx, "shift-f5");
    wait_for!(|app: &Workbench, cx: &App| {
        app.debug.sessions.len() == 1 && running("Zebra first")(app, cx)
    });
    key(cx, "shift-f5");
    wait_for!(idle);

    // A new configuration goes to the top of the list.
    command(cx, "debug.addConfiguration");
    wait_for!(|app: &Workbench, cx: &App| {
        let Some(doc) = app.tabs[app.active].doc() else {
            return false;
        };
        let at = doc.current_selection(cx).1;
        let lines: Vec<_> = doc.text.lines().collect();
        doc.path
            .as_deref()
            .is_some_and(|p| p.ends_with("launch.json"))
            && at.line > 0
            && lines[at.line - 1] == "  \"configurations\": ["
            && lines[at.line].trim().is_empty()
            && lines[at.line].len() == at.character
            && lines[at.line + 1].trim() == "{"
            && suggested(app).contains(&"Threaded: Launch")
    });
    draw(cx, "launcher-new");
    key(cx, "escape");
    draw(cx, "");
    key(cx, "cmd-z");
    draw(cx, "");
    view.read_with(cx, |app, _| assert!(!app.tabs[app.active].dirty()));

    // A saved change shows at once, and a mistake starts nothing.
    let write = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let input = app.tabs[app.active].editor().unwrap().clone();
                input.update(cx, |input, cx| {
                    input.set_selected_range(0..input.text().len(), cx);
                    input.replace(text.to_owned(), w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
        command(cx, "save");
    };
    write(
        cx,
        r#"{"configurations":[{"name":"New one","type":"inline","request":"launch"}]}"#,
    );
    wait_for!(|app: &Workbench, _: &App| shown(app) == Some("New one"));
    write(cx, "{");
    wait_for!(|app: &Workbench, _: &App| shown(app).is_none());
    command(cx, "debug.view");
    draw(cx, "launcher-none");

    // Without its debugger a program can't start. A dialog says so and helps.
    write(
        cx,
        r#"{"configurations":[{"name":"Unknown","type":"else","request":"launch"}]}"#,
    );
    wait_for!(|app: &Workbench, _: &App| shown(app) == Some("Unknown"));
    cx.update(answers::install_all);
    let problem = "Configured debug type 'else' is not supported.";
    for button in ["Open 'launch.json'", "Install else Extension"] {
        cx.update(|cx| answers::expect(cx, problem, button));
        command(cx, "debug.view");
        key(cx, "f5");
        wait_for!(|_: &Workbench, cx: &App| answers::done(cx));
    }
    wait_for!(|app: &Workbench, cx: &App| {
        app.sidebar == Sidebar::Extensions && app.gallery.term(cx) == "@category:debuggers else"
    });
    draw(cx, "launcher-debugger-missing");

    command(cx, "debug.installAdditionalDebuggers");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.sidebar, Sidebar::Extensions);
        assert_eq!(app.gallery.term(cx), "@category:debuggers");
    });
    println!(
        "Verified the title that starts a program, the list of everything that can start, loaded scripts, sub-sessions, and new configurations."
    );
}
