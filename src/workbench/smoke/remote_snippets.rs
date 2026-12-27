//! Snippets of a folder on "another computer": the list that opens and creates
//! their files, a snippet that counts right after it was saved, and the paths
//! that it writes. The home folder over there is known, too.
use super::*;
use crate::{remote, workbench::distant::Reach};
use gpui::AsyncApp;

const TEAM: &str = r#"{
  // For everybody who works in this folder
  "Only if": { "scope": "javascript", "prefix": "when", "body": "if (${1:condition}) {}" },
}
"#;
const OWN: &str = r#"{
  "Where": { "prefix": "where", "body": "$RELATIVE_FILEPATH|$TM_FILEPATH|$WORKSPACE_NAME" }
}
"#;

/// The folder as the window knows it, and as this computer has it.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let path = there.join("files").to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (
        remote::path("test+box", &path).unwrap(),
        there.join("files"),
    )
}

pub(super) fn launch(cx: &mut App) -> Launch {
    answers::install(cx);
    let question = "Do you trust the authors of this workspace?";
    answers::expect(cx, question, "Trust Workspace");
    let (folder, files) = folder();
    fs::create_dir_all(files.join("parts")).unwrap();
    fs::create_dir_all(files.join(".vscode")).unwrap();
    fs::write(files.join("parts/app.js"), "").unwrap();
    fs::write(files.join(".vscode/team.code-snippets"), TEAM).unwrap();
    fs::write(files.join(".vscode/settings.json"), "{}").unwrap();
    let finder = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/remote-fixture");
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![finder],
        disable_extensions: false,
    }
}

fn rows(app: &Workbench) -> Vec<(&str, &str)> {
    let rows = app.choices.iter();
    rows.map(|row| (row.title.as_str(), row.detail.as_str()))
        .collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    let (folder, files) = &folder();
    let update =
        |cx: &mut AsyncApp, act: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| act(app, w, cx))
                .unwrap();
            draw(cx, "");
        };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    let typed = |cx: &mut AsyncApp, text: &'static str| {
        update(cx, &|app, w, cx| {
            app.query
                .update(cx, |query, cx| query.replace_all(text, w, cx));
        });
    };
    macro_rules! wait_for_list {
        () => {
            wait_for!(|app: &Workbench, _: &App| {
                matches!(&app.picker, Some(Picker::SnippetFiles(_)))
            })
        };
    }
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Here);
    while !cx.update(|cx| answers::done(cx)) {
        draw(cx, "");
        cx.background_executor()
            .timer(Duration::from_millis(20))
            .await;
    }
    wait_for!(|app: &Workbench, _: &App| !app.trust.prompting && app.is_settled());

    // The list has the files over there, and says for which languages they are.
    run(cx, snippet_files::OPEN);
    wait_for_list!();
    draw(cx, "remote-snippets-list");
    view.read_with(cx, |app, _| {
        let expected = [
            ("team.code-snippets", "(JavaScript)"),
            ("New Global Snippets file...", ""),
            ("New Snippets file for 'files'...", ""),
        ];
        assert_eq!(rows(app)[..3], expected);
    });

    // A new one needs a name that nobody has over there.
    typed(cx, "new snippets file for");
    key(cx, "enter");
    typed(cx, "team");
    key(cx, "enter");
    draw(cx, "remote-snippets-name");
    view.read_with(cx, |app, cx| match &app.picker {
        Some(Picker::SnippetFiles(menu)) => {
            let mistake = menu.shown_mistake(&app.query.read(cx).value());
            assert_eq!(mistake.as_deref(), Some("'team' already exists"));
        }
        _ => panic!("Expected the name of a file"),
    });
    typed(cx, "own");
    key(cx, "enter");
    let own = &folder.join(".vscode").join("own.code-snippets");
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(own));
    let written = fs::read_to_string(files.join(".vscode/own.code-snippets")).unwrap();
    assert!(written.contains("Place your files workspace snippets here."));
    draw(cx, "remote-snippets-new");

    // A saved snippet counts right away, and knows the paths over there.
    update(cx, &|app, w, cx| {
        let ix = app.active;
        let editor = app.tabs[ix].editor().unwrap().clone();
        editor.update(cx, |editor, cx| editor.replace_all(OWN, w, cx));
        app.changed(ix, w, cx);
        app.focus_editor(w, cx);
    });
    key(cx, "cmd-s");
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    let script = &folder.join("parts").join("app.js");
    update(cx, &|app, w, cx| {
        app.open_file(script, None, w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(script));
    update(cx, &|app, w, cx| app.focus_editor(w, cx));
    let has = |app: &Workbench, name: &str| {
        let is_open = matches!(&app.picker, Some(Picker::Extension { items: Some(_), .. }));
        is_open && rows(app).iter().any(|(title, _)| *title == name)
    };
    let mut left = 100;
    loop {
        run(cx, snippet_files::INSERT);
        wait_for!(|app: &Workbench, _: &App| has(app, "when"));
        if view.read_with(cx, |app, _| has(app, "where")) {
            break;
        }
        assert!(left > 0, "The new snippet does not count");
        left -= 1;
        key(cx, "escape");
    }
    typed(cx, "where");
    draw(cx, "remote-snippets-insert");
    key(cx, "enter");
    let shown = remote::label(script);
    wait_for!(|app: &Workbench, cx: &App| {
        let editor = app.tabs[app.active].editor().unwrap().read(cx);
        !editor.text().to_string().is_empty()
    });
    view.read_with(cx, |app, cx| {
        let text = app.tabs[app.active].editor().unwrap().read(cx).text();
        let text = text.to_string().replace('\\', "/");
        assert_eq!(text, format!("parts/app.js|{shown}|files"));
        // What a Search Editor fills in for the home folder.
        let place = app.text_place(cx);
        let home = place.resolve("${userHome}", false).unwrap();
        let expected = files.with_file_name("home");
        let expected = expected.to_str().unwrap().replace('\\', "/");
        assert_eq!(home.to_lowercase(), expected.to_lowercase());
    });
    draw(cx, "remote-snippets-paths");
    println!(
        "Verified snippets of a folder on another computer: the list of their files, a new one with a name that is free there, a snippet that counts once it is saved, the paths that it writes, and the home folder over there."
    );
}
