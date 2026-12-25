//! Languages that the text tells, a hint in the status bar, and the command.
use super::*;
use crate::workbench::detection::{DETECT, DETECT_CELL};
use gpui::AsyncApp;

const PYTHON: &str = "import os\nimport sys\n\n\ndef main():\n    for name in sys.argv[1:]:\n        if not os.path.exists(name):\n            print(name)\n\n\nif __name__ == \"__main__\":\n    main()\n";
const JSON: &str =
    "{\n  \"name\": \"birds\",\n  \"count\": 2,\n  \"list\": [\"robin\", \"wren\"]\n}\n";

pub(super) fn launch(root: &Path) -> Launch {
    fs::write(root.join("tool"), PYTHON).unwrap();
    fs::write(root.join("notes.txt"), PYTHON).unwrap();
    fs::write(root.join("cells.ipynb"), cells()).unwrap();
    let extension = root.with_file_name("cell-languages");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"cell-languages","publisher":"fixture","version":"1.0.0",
            "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(extension.join("extension.cjs"), KERNEL).unwrap();
    let mut launch = Launch::from_args([root.as_os_str().to_owned()]).unwrap();
    launch.extensions.push(extension);
    launch
}

const KERNEL: &str = r#"
const { notebooks } = require('vscode');
exports.activate = context => {
  const kernel = notebooks.createNotebookController('some', 'jupyter-notebook', 'Some Languages');
  kernel.supportedLanguages = ['python', 'javascript'];
  kernel.executeHandler = () => {};
  context.subscriptions.push(kernel);
};
"#;

fn cells() -> String {
    let cell = |id: &str, text: &str| {
        json!({"cell_type": "code", "id": id, "metadata": {"vscode": {"languageId": "javascript"}},
            "execution_count": null, "outputs": [], "source": text})
    };
    json!({"cells": [cell("a", PYTHON), cell("b", JSON)], "metadata": {},
        "nbformat": 4, "nbformat_minor": 5})
    .to_string()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            draw(cx, "");
            wait_until!(view, cx, $condition)
        }};
    }
    fn language(app: &Workbench) -> &str {
        app.tabs[app.active].doc().map_or("", |doc| doc.language())
    }
    let root = &workspace::canonicalize(root).unwrap();
    let open = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&root.join(name), None, w, cx));
            })
            .unwrap();
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                let editor = app.tabs[app.active].editor().unwrap().clone();
                editor.update(cx, |state, cx| {
                    let end = state.value().len();
                    state.set_selections(vec![(0..end, false)], cx);
                    state.replace(text.to_owned(), w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let choose = |cx: &mut AsyncApp, id: &str| {
        view.update(cx, |app, cx| {
            app.set_mode(app.active, id.into(), true, cx);
        });
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
    };
    let pause = async |cx: &mut AsyncApp| {
        draw(cx, "");
        cx.background_executor()
            .timer(Duration::from_millis(1200))
            .await;
        draw(cx, "");
    };

    // A new file follows its text until somebody chooses a language.
    run(cx, "new");
    view.read_with(cx, |app, _| assert_eq!(language(app), "plaintext"));
    write(cx, PYTHON);
    wait_for!(|app: &Workbench, _: &App| language(app) == "python");
    write(cx, JSON);
    wait_for!(|app: &Workbench, _: &App| language(app) == "json");
    view.read_with(cx, |app, _| assert_eq!(app.offered_language(), None));

    // After that there is only a hint, and the command accepts it.
    choose(cx, "ruby");
    wait_for!(|app: &Workbench, _: &App| app.offered_language() == Some("json"));
    view.read_with(cx, |app, _| assert_eq!(language(app), "ruby"));
    draw(cx, "language-hint");
    key(cx, "alt-shift-d");
    pause(cx).await;
    draw(cx, "language-taken");
    view.read_with(cx, |app, _| {
        assert_eq!(language(app), "json");
        assert_eq!(app.offered_language(), None);
    });
    write(cx, PYTHON);
    wait_for!(|app: &Workbench, _: &App| app.offered_language() == Some("python"));
    set(
        cx,
        "workbench.editor.languageDetectionHints",
        json!({"untitledEditors": false}),
    );
    write(cx, &PYTHON.replace("name", "path"));
    pause(cx).await;
    view.read_with(cx, |app, _| {
        assert_eq!(language(app), "json");
        assert_eq!(app.offered_language(), None);
    });

    // A file without an ending is looked at, and a text file only on request.
    open(cx, "tool");
    wait_for!(|app: &Workbench, _: &App| language(app) == "python");
    open(cx, "notes.txt");
    pause(cx).await;
    view.read_with(cx, |app, _| assert_eq!(language(app), "plaintext"));
    run(cx, DETECT);
    view.read_with(cx, |app, _| assert_eq!(language(app), "python"));

    // A short sentence is nothing, and the setting turns it all off.
    run(cx, "new");
    write(cx, "robins and wrens");
    run(cx, DETECT);
    view.read_with(cx, |app, _| {
        let warned =
            (app.toast.as_ref()).is_some_and(|(_, text)| text.contains("Unable to detect"));
        assert!(warned && language(app) == "plaintext");
    });
    set(cx, "workbench.editor.languageDetection", json!(false));
    write(cx, PYTHON);
    pause(cx).await;
    view.read_with(cx, |app, _| assert_eq!(language(app), "plaintext"));

    // A cell takes a language that the kernel runs.
    let cells = root.join("cells.ipynb");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&cells, None, w, cx))
        .unwrap();
    fn languages(app: &Workbench) -> Vec<&str> {
        let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
            return vec![];
        };
        book.code().map(|(_, language)| language).collect()
    }
    wait_for!(|app: &Workbench, _: &App| {
        let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
            return false;
        };
        let ready = book
            .kernel
            .languages
            .as_ref()
            .is_some_and(|all| all.len() == 2);
        ready && languages(app) == ["javascript"; 2]
    });
    run(cx, "notebook.focusTop");
    key(cx, "alt-shift-d");
    wait_for!(|app: &Workbench, _: &App| languages(app) == ["python", "javascript"]);
    run(cx, "notebook.focusBottom");
    run(cx, DETECT_CELL);
    view.read_with(cx, |app, _| {
        let text = app.toast.as_ref().map_or("", |(_, text)| text);
        assert_eq!(text, "Unable to detect cell language");
        assert_eq!(languages(app), ["python", "javascript"]);
    });

    // A light bulb offers it when the text changes.
    let add = |cx: &mut AsyncApp, cell: usize, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let Tab::Notebook(book) = &app.tabs[app.active] else {
                    panic!("no notebook");
                };
                let editor = book.code().nth(cell).unwrap().0.clone();
                editor.update(cx, |state, cx| {
                    state.focus(w, cx);
                    let end = state.value().len();
                    state.set_selections(vec![(end..end, false)], cx);
                    state.replace(text.to_owned(), w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let bulb = |cx: &mut AsyncApp| {
        every_menu_probe::place_of("Accept Detected Language: Python", || draw(cx, ""))
    };
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.notebook_command("notebook.focusTop", w, cx);
            app.set_cell_language("javascript".into(), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.offered_in_cells() == [Some("python"), None]);
    draw(cx, "cell-language-hint");
    let at = bulb(cx).unwrap();
    click(cx, at.x.into(), at.y.into());
    wait_for!(|app: &Workbench, _: &App| languages(app) == ["python", "javascript"]);
    assert_eq!(bulb(cx), None);
    // The kernel doesn't run JSON.
    add(cx, 1, "\n");
    pause(cx).await;
    view.read_with(cx, |app, _| assert_eq!(app.offered_in_cells(), [None; 2]));
    add(cx, 1, &PYTHON.repeat(3));
    wait_for!(|app: &Workbench, _: &App| app.offered_in_cells() == [None, Some("python")]);
    set(
        cx,
        "workbench.editor.languageDetectionHints",
        json!({"notebookEditors": false}),
    );
    draw(cx, "");
    assert_eq!(bulb(cx), None);
    println!(
        "Verified languages of new files and of files without an ending, the hint for a chosen language, the command, and cells with a kernel for some languages and a light bulb."
    );
}
