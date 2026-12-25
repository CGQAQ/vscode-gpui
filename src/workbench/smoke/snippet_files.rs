//! Snippets without an extension: the list that opens and creates files, a
//! snippet around a selection and in Quick Fix, one that starts a file, and one
//! that is not suggested any more.
use super::*;
use gpui::AsyncApp;

const TEAM: &str = r#"{
  // Shared with the folder
  "Only if": {
    "scope": "javascript", "prefix": "when", "description": "Run it only if something is true",
    "body": ["if (${1:condition}) {", "\t$TM_SELECTED_TEXT", "}$0"],
  },
  "Page": {
    "scope": "html", "isFileTemplate": true, "body": "<h1>${1:Title}</h1>\n$0",
  },
}
"#;
const WRAPPED: &str = "if (condition) {\n    run();\n}";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("site");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    fs::write(base.join("app.js"), "run();").unwrap();
    fs::write(base.join("index.txt"), "old text\n").unwrap();
    Launch {
        files: vec![base.join("app.js").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        extensions: vec![],
    }
}

fn rows(app: &Workbench) -> Vec<(&str, &str)> {
    let rows = app.choices.iter();
    rows.map(|row| (row.title.as_str(), row.detail.as_str()))
        .collect()
}

fn text(app: &Workbench, cx: &App) -> String {
    let editor = app.tabs[app.active].editor().unwrap();
    editor.read(cx).text().to_string()
}

fn choosing(app: &Workbench, name: &str) -> bool {
    matches!(&app.picker, Some(Picker::Extension { title: Some(title), items: Some(_), .. }) if title == name)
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
            wait_until!(view, cx, $condition);
            draw(cx, "");
        };
    }
    let base = root.with_file_name("site");
    let home = settings::profile().unwrap().join("snippets");
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let typed = |cx: &mut AsyncApp, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.query.focus_handle(cx).is_focused(w));
                app.query
                    .update(cx, |query, cx| query.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let show_path = |cx: &mut AsyncApp, path: &Path| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(path, None, w, cx);
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let show = |cx: &mut AsyncApp, name: &str| show_path(cx, &base.join(name));
    let palette = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, "cmd-shift-p");
        typed(cx, name);
        view.read_with(cx, |app, _| {
            app.choices
                .iter()
                .any(|row| row.title.starts_with("Snippets: Surround"))
        })
    };

    // Without extensions and snippets nothing needs the extension host.
    view.read_with(cx, |app, _| assert!(app.host.is_none()));
    fs::write(base.join(".vscode").join("team.code-snippets"), TEAM).unwrap();
    assert!(!palette(cx, ">surround with"));
    key(cx, "escape");

    // The list starts with what exists, then the ways to create a file.
    key(cx, "cmd-shift-p");
    typed(cx, ">configure snippets");
    key(cx, "enter");
    draw(cx, "snippet-files");
    view.read_with(cx, |app, _| {
        let rows = rows(app);
        assert_eq!(
            rows[..4],
            [
                ("team.code-snippets", "(JavaScript, HTML)"),
                ("New Global Snippets file...", ""),
                ("New Snippets file for 'site'...", ""),
                ("JavaScript", "(javascript) *"),
            ]
        );
        assert!(rows.contains(&("Rust", "(rust)")));
        let groups = app.choices.iter().take(3).map(|row| row.group.as_deref());
        let expected = [Some("Existing Snippets"), Some("New Snippets"), None];
        assert_eq!(groups.collect::<Vec<_>>(), expected);
    });
    typed(cx, "rust");
    key(cx, "enter");
    let rust = home.join("rust.json");
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("rust.json")));
    draw(cx, "snippet-language-file");
    view.read_with(cx, |app, cx| {
        assert!(text(app, cx).contains("Place your snippets for Rust here."));
        assert_eq!(app.tabs[app.active].doc().unwrap().language(), "snippets");
    });
    assert!(
        fs::read_to_string(&rust)
            .unwrap()
            .contains("\"Print to console\"")
    );
    wait_for!(|app: &Workbench, _: &App| (app.output.iter())
        .any(|line| line.starts_with("Extension host started")));

    // A wrong name can be corrected.
    command(cx, snippet_files::OPEN);
    view.read_with(cx, |app, _| {
        assert_eq!(
            rows(app)[..2],
            [
                ("team.code-snippets", "(JavaScript, HTML)"),
                ("rust.json", "(Rust)")
            ]
        );
    });
    typed(cx, "new global");
    key(cx, "enter");
    let mistake = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| match &app.picker {
            Some(Picker::SnippetFiles(menu)) => menu.shown_mistake(&app.query.read(cx).value()),
            _ => panic!("Expected the name of a file"),
        })
    };
    assert_eq!(mistake(cx), None);
    key(cx, "enter");
    assert_eq!(mistake(cx).as_deref(), Some("Invalid file name"));
    typed(cx, "my/own");
    key(cx, "enter");
    assert_eq!(
        mistake(cx).as_deref(),
        Some("'my/own' is not a valid file name")
    );
    draw(cx, "snippet-name");
    typed(cx, "own");
    key(cx, "enter");
    let own = home.join("own.code-snippets");
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("own.code-snippets")));
    assert!(
        fs::read_to_string(&own)
            .unwrap()
            .contains("Place your global snippets here.")
    );

    // The folder can have more than one file.
    command(cx, snippet_files::OPEN);
    typed(cx, "new snippets file for");
    key(cx, "enter");
    typed(cx, "team");
    key(cx, "enter");
    assert_eq!(mistake(cx).as_deref(), Some("'team' already exists"));
    typed(cx, "more");
    key(cx, "enter");
    let more = base.join(".vscode").join("more.code-snippets");
    wait_for!(|app: &Workbench, _: &App| {
        app.active_path()
            .is_some_and(|path| path.ends_with("more.code-snippets"))
    });
    let written = fs::read_to_string(&more).unwrap();
    assert!(written.contains("Place your site workspace snippets here."));

    // A saved snippet works right away.
    show_path(cx, &own);
    let snippet = "{\n  \"Log\": { \"prefix\": \"mylog\", \"body\": \"log($SELECTION);\" }\n}\n";
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = app.tabs[app.active].editor().unwrap().clone();
            editor.update(cx, |editor, cx| editor.replace_all(snippet, w, cx));
            app.changed(app.active, w, cx);
            app.focus_editor(w, cx);
        })
        .unwrap();
    key(cx, "cmd-s");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].doc().unwrap().dirty());
    assert_eq!(fs::read_to_string(&own).unwrap(), snippet);
    show(cx, "app.js");
    key(cx, "cmd-a");
    assert!(palette(cx, ">surround with"));
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| choosing(app, "Surround with Snippet"));
    draw(cx, "snippet-surround");
    // The snippets of the language come after the own ones.
    view.read_with(cx, |app, _| {
        assert_eq!(rows(app)[..2], [("mylog", "Log"), ("when", "Only if")]);
        assert!(rows(app).contains(&("trycatch", "Try-Catch Statement")));
    });
    typed(cx, "only if");
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| text(app, cx) == WRAPPED);
    draw(cx, "snippet-surrounded");
    for letter in ["o", "k", "escape"] {
        key(cx, letter);
    }
    wait_for!(|app: &Workbench, cx: &App| text(app, cx) == WRAPPED.replace("condition", "ok"));
    while view.read_with(cx, |app, cx| text(app, cx) != "run();") {
        let before = view.read_with(cx, text);
        key(cx, "cmd-z");
        assert_ne!(view.read_with(cx, text), before);
    }

    // Quick Fix has the same snippets, and the one used last comes first.
    key(cx, "cmd-a");
    key(cx, "cmd-.");
    wait_for!(|app: &Workbench, _: &App| app.action_list.is_about("Quick Fix"));
    draw(cx, "snippet-quick-fix");
    view.read_with(cx, |app, _| {
        let titles = app.action_list.titles();
        assert_eq!(titles[..2], ["Only if", "Log"]);
        assert_eq!(titles[4..], ["More..."]);
    });
    for letter in ["l", "o", "g", "enter"] {
        key(cx, letter);
        draw(cx, "");
    }
    wait_for!(|app: &Workbench, cx: &App| text(app, cx) == "log(run(););");

    // Typing the name of an own snippet suggests it.
    key(cx, "cmd-a");
    for letter in ["m", "y", "l", "o"] {
        key(cx, letter);
    }
    wait_for!(|app: &Workbench, _: &App| suggested(app).first() == Some(&"mylog"));
    key(cx, "escape");

    // More than four lead to the whole list.
    let surround = |name: &str| format!("\"{name}\": {{ \"body\": \"{name}($SELECTION)\" }}");
    let list = ["a", "b", "c"].map(surround).join(", ");
    fs::write(&more, format!("{{ {list} }}")).unwrap();
    key(cx, "cmd-a");
    key(cx, "cmd-.");
    wait_for!(|app: &Workbench, _: &App| app.action_list.is_about("Quick Fix"));
    draw(cx, "snippet-more");
    view.read_with(cx, |app, _| {
        let titles = app.action_list.titles();
        assert_eq!(titles, ["Only if", "Log", "a", "b", "More..."]);
    });
    for letter in ["m", "o", "r", "e"] {
        key(cx, letter);
        draw(cx, "");
    }
    draw(cx, "snippet-more-found");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| choosing(app, "Surround with Snippet"));
    view.read_with(cx, |app, _| assert!(rows(app).len() > 5));
    key(cx, "escape");

    // A file can start with a snippet and gets its language.
    show(cx, "index.txt");
    command(cx, snippet_files::FILL);
    wait_for!(|app: &Workbench, _: &App| choosing(app, "Fill File with Snippet"));
    draw(cx, "snippet-fill");
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| text(app, cx) == "<h1>Title</h1>\n");
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs[app.active].doc().unwrap().language(), "html");
    });
    draw(cx, "snippet-filled");
    key(cx, "escape");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| text(app, cx) == "old text\n");

    // Quick Fix offers it in an empty file.
    key(cx, "cmd-a");
    key(cx, "backspace");
    wait_for!(|app: &Workbench, cx: &App| text(app, cx).is_empty());
    key(cx, "cmd-.");
    wait_for!(|app: &Workbench, _: &App| app.action_list.is_about("Quick Fix"));
    view.read_with(cx, |app, _| {
        assert_eq!(app.action_list.titles()[0], "Start with: Page")
    });
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| text(app, cx) == "<h1>Title</h1>\n");

    // A snippet of an extension can stay out of the suggestions.
    show(cx, "app.js");
    let write = |cx: &mut AsyncApp| {
        key(cx, "cmd-a");
        for letter in ["t", "r", "y", "c"] {
            key(cx, letter);
        }
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let live = app.live_input().unwrap();
            app.send(
                json!({"type":"quickInput","session":live.session,"revision":live.revision,
                "action":"button","item":app.choices[0].index,"handle":0}),
            );
        });
    };
    const TRY: (&str, &str) = ("trycatch", "Try-Catch Statement");
    write(cx);
    wait_for!(|app: &Workbench, _: &App| suggested(app).first() == Some(&TRY.0));
    key(cx, "escape");
    command(cx, snippet_files::INSERT);
    wait_for!(|app: &Workbench, _: &App| choosing(app, "Insert Snippet"));
    let place = |app: &Workbench, name| rows(app).iter().position(|row| row.0 == name);
    view.read_with(cx, |app, _| {
        assert!(place(app, "class") < place(app, TRY.0))
    });
    typed(cx, "try-catch");
    view.read_with(cx, |app, _| assert_eq!(rows(app)[0], TRY));
    press(cx);
    let hidden = "Try-Catch Statement (hidden from IntelliSense)";
    wait_for!(|app: &Workbench, _: &App| rows(app).first() == Some(&(TRY.0, hidden)));
    draw(cx, "snippet-hidden");
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| text(app, cx).contains("} catch (error) {"));
    key(cx, "escape");
    write(cx);
    for _ in 0..20 {
        let pause = Duration::from_millis(40);
        cx.background_executor().timer(pause).await;
        draw(cx, "");
        view.read_with(cx, |app, _| assert!(!suggested(app).contains(&TRY.0)));
    }
    command(cx, snippet_files::INSERT);
    wait_for!(|app: &Workbench, _: &App| choosing(app, "Insert Snippet"));
    view.read_with(cx, |app, _| {
        assert!(place(app, TRY.0) < place(app, "class"))
    });
    draw(cx, "snippet-used");
    typed(cx, "try-catch");
    press(cx);
    wait_for!(|app: &Workbench, _: &App| rows(app).first() == Some(&TRY));
    key(cx, "escape");
    write(cx);
    wait_for!(|app: &Workbench, _: &App| suggested(app).first() == Some(&TRY.0));
    println!(
        "Verified own snippet files, snippets around a selection and in Quick Fix, files that start with a snippet, and snippets that are not suggested any more."
    );
}
