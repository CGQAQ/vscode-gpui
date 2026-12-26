//! Notebooks of "another computer": those that an extension over there reads,
//! runs and writes, and Jupyter notebooks, which the app reads itself.
use super::*;
use crate::{remote, workbench::distant::Reach};
use gpui::AsyncApp;

/// The folder as the window knows it, and the other side.
fn folder() -> (PathBuf, PathBuf) {
    let there = std::env::var_os("CODE_GPUI_TEST_THERE").expect("the folder of the other side");
    let there = workspace::canonicalize(Path::new(&there)).unwrap();
    let path = there.join("files").to_str().unwrap().replace('\\', "/");
    let path = format!("/{}", path.trim_start_matches('/'));
    (remote::path("test+box", &path).unwrap(), there)
}

/// A Jupyter notebook with a text, a cell of Python and what it failed with.
fn jupyter(code: &str) -> String {
    let text = ["# Birds\n", "\n", "![A bird](pictures/a%20bird.png)"];
    let stack = "ValueError\nFile ./notes.txt:3, in fly()\n----> 3 three";
    let output =
        json!({"output_type": "error", "ename": "ValueError", "evalue": "", "traceback": [stack]});
    json!({
        "cells": [
            {"cell_type": "markdown", "id": "a", "metadata": {}, "source": text},
            {"cell_type": "code", "id": "b", "execution_count": 1, "metadata": {},
                "source": [code], "outputs": [output]},
        ],
        "metadata": {"language_info": {"name": "python"}},
        "nbformat": 4,
        "nbformat_minor": 5,
    })
    .to_string()
}

fn sample(texts: &[&str]) -> String {
    let cells = texts.iter();
    let cells: Vec<_> = cells
        .map(|text| json!({"language": "plaintext", "text": text}))
        .collect();
    json!({ "cells": cells }).to_string()
}

pub(super) fn launch(cx: &mut App) -> Launch {
    let question = "Do you trust the authors of this workspace?";
    answers::install(cx);
    answers::expect(cx, question, "Trust Workspace");
    let (folder, there) = folder();
    let files = there.join("files");
    fs::create_dir_all(files.join(".vscode")).unwrap();
    fs::create_dir_all(files.join("pictures")).unwrap();
    for (name, text) in [
        ("birds.ipynb", jupyter("fly()")),
        ("list.gpnb", sample(&["one", "two"])),
        ("notes.txt", "one\ntwo\nthree\n".into()),
        (
            ".vscode/settings.json",
            r#"{"files.simpleDialog.enable": true}"#.into(),
        ),
    ] {
        fs::write(files.join(name), text).unwrap();
    }
    let bird = image::RgbaImage::from_pixel(160, 90, image::Rgba([60, 120, 200, 255]));
    bird.save(files.join("pictures/a bird.png")).unwrap();
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let installed = there.join("server/extensions/code-gpui.text-notebook-0.1.0");
    fs::create_dir_all(&installed).unwrap();
    for name in ["package.json", "extension.js"] {
        let from = here.join("examples/notebook-extension").join(name);
        fs::copy(from, installed.join(name)).unwrap();
    }
    Launch {
        project: workspace::Project::single(folder),
        files: vec![],
        extensions: vec![here.join("host/test/remote-fixture")],
        disable_extensions: false,
    }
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
    let (folder, there) = &folder();
    let files = &there.join("files");
    let update =
        |cx: &mut AsyncApp, act: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| act(app, w, cx))
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = folder.join(name);
        update(cx, &|app, w, cx| {
            app.open_file(&path, None, w, cx);
        });
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    // A notebook is in front, with these texts, and has changes or not.
    let shows = |name: &'static str, texts: &'static [&'static str], dirty: bool| {
        let path = folder.join(name);
        move |app: &Workbench, _: &App| {
            app.tabs.get(app.active).is_some_and(|tab| match tab {
                Tab::Notebook(book) => {
                    book.path.as_deref() == Some(&*path)
                        && book.dirty == dirty
                        && book.texts().map(|doc| &*doc.text).eq(texts.iter().copied())
                }
                _ => false,
            })
        }
    };
    let text = |name: &'static str| {
        let path = folder.join(name);
        move |app: &Workbench, _: &App| {
            let tab = app.tabs.get(app.active);
            tab.is_some_and(|tab| matches!(tab, Tab::Doc(_)) && tab.path() == Some(&*path))
        }
    };
    let write = |cx: &mut AsyncApp, cell: usize, text: &'static str| {
        update(cx, &|app, w, cx| {
            let doc = app.tabs[app.active].book().unwrap();
            let editor = doc.texts().nth(cell).unwrap().editor.clone();
            editor.update(cx, |editor, cx| editor.replace_all(text, w, cx));
        });
    };
    let failed = |name: &'static str| {
        move |app: &Workbench| {
            let mut all = app.notices.list.items().iter();
            let start = format!("Failed to save '{name}'");
            let found = all.find(|notice| notice.text.raw.starts_with(&start));
            found.map(|notice| notice.id)
        }
    };
    let drafted = |app: &Workbench, _: &App| app.tabs[app.active].is_drafted();
    let choose = |cx: &mut AsyncApp, title: &str| {
        let rows = view.read_with(cx, |app, _| {
            let rows = app.choices.iter().map(|row| row.title.clone());
            rows.collect::<Vec<_>>()
        });
        let row = rows.iter().position(|own| own == title);
        let row = row.unwrap_or_else(|| panic!("{title} is not in {rows:?}"));
        update(cx, &|app, w, cx| app.choose(row, w, cx));
    };
    let read = |name: &str| -> serde_json::Value {
        serde_json::from_str(&fs::read_to_string(files.join(name)).unwrap()).unwrap()
    };
    let written = |name: &str| -> Vec<String> {
        let cells = read(name)["cells"].as_array().unwrap().clone();
        let cells = cells.iter();
        let texts = cells.map(|cell| cell["text"].as_str().unwrap().to_owned());
        texts.collect()
    };
    wait_for!(|app: &Workbench, _: &App| app.distant.reach() == Reach::Here);
    wait_for!(|app: &Workbench, cx: &App| answers::done(cx) && !app.trust.prompting);
    wait_for!(|app: &Workbench, _: &App| app.is_settled()
        && app.is_loaded("code-gpui.text-notebook")
        && app.workspace.position(&folder.join("list.gpnb")).is_some());

    // A notebook that an extension over there reads, runs and writes.
    let list = folder.join("list.gpnb");
    update(cx, &|app, w, cx| app.open_notebook(&list, w, cx));
    wait_for!(shows("list.gpnb", &["one", "two"], false));
    write(cx, 0, "first");
    wait_for!(shows("list.gpnb", &["first", "two"], true));
    assert_eq!(written("list.gpnb"), ["one", "two"]);
    run(cx, "notebook.cell.execute");
    wait_for!(|app: &Workbench, _: &App| {
        let book = app.tabs[app.active].book().unwrap();
        book.sketch()[0].ends_with("=FIRST")
    });
    draw(cx, "remote-notebooks-run");
    run(cx, "save");
    wait_for!(shows("list.gpnb", &["first", "two"], false));
    assert_eq!(written("list.gpnb"), ["first", "two"]);

    // What another program wrote does not get lost without a question.
    write(cx, 1, "mine");
    wait_for!(shows("list.gpnb", &["first", "mine"], true));
    fs::write(files.join("list.gpnb"), sample(&["others"])).unwrap();
    run(cx, "save");
    let find = failed("list.gpnb");
    wait_for!(|app: &Workbench, _: &App| find(app).is_some());
    assert_eq!(written("list.gpnb"), ["others"]);
    draw(cx, "remote-notebooks-conflict");
    update(cx, &|app, w, cx| {
        let id = find(app).unwrap();
        app.press_notice(id, 0, w, cx);
    });
    wait_for!(shows("list.gpnb", &["first", "mine"], false));
    assert_eq!(written("list.gpnb"), ["first", "mine"]);

    // Without changes the cells follow the file over there.
    fs::write(
        files.join("list.gpnb"),
        sample(&["first", "mine", "theirs"]),
    )
    .unwrap();
    wait_for!(shows("list.gpnb", &["first", "mine", "theirs"], false));
    fs::write(files.join("list.gpnb"), sample(&["first", "mine"])).unwrap();
    wait_for!(shows("list.gpnb", &["first", "mine"], false));

    // The file gets another name while its cells have changes.
    write(cx, 0, "ours");
    wait_for!(shows("list.gpnb", &["ours", "mine"], true));
    update(cx, &|app, w, cx| {
        let path = folder.join("list.gpnb");
        app.exercise_rename(path, "later.gpnb", w, cx);
    });
    wait_for!(shows("later.gpnb", &["ours", "mine"], true));
    assert_eq!(written("later.gpnb"), ["first", "mine"]);
    assert!(!files.join("list.gpnb").exists());

    // What is not saved comes back when the extensions start again.
    wait_for!(drafted);
    let id = |app: &Workbench| app.tabs[app.active].book().map(|book| book.id.clone());
    let first = view.read_with(cx, |app, _| id(app));
    update(cx, &|app, w, cx| assert!(app.start_host(w, cx)));
    wait_for!(|app: &Workbench, cx: &App| {
        id(app) != first && shows("later.gpnb", &["ours", "mine"], true)(app, cx)
    });

    // Save As shows the folders over there.
    run(cx, "saveAs");
    wait_for!(|app: &Workbench, _: &App| match &app.picker {
        Some(Picker::Path(dialog)) => dialog.busy.is_none() && !dialog.rows.is_empty(),
        _ => false,
    });
    draw(cx, "remote-notebooks-save");
    update(cx, &|app, w, cx| {
        let text = remote::label(folder) + "/copy.gpnb";
        let query = app.query.clone();
        query.update(cx, |query, cx| query.replace_all(text, w, cx));
    });
    key(cx, "enter");
    wait_for!(shows("copy.gpnb", &["ours", "mine"], false));
    assert_eq!(written("copy.gpnb"), ["ours", "mine"]);
    assert_eq!(written("later.gpnb"), ["first", "mine"]);

    // The session remembers it.
    update(cx, &|app, w, cx| {
        app.restart_editors(w, cx);
        app.ask_for_notebooks(cx);
    });
    wait_for!(shows("copy.gpnb", &["ours", "mine"], false));

    // The text of the file, and its cells again.
    run(cx, "openWith");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some() && !app.choices.is_empty());
    choose(cx, "Text Editor");
    wait_for!(text("copy.gpnb"));
    run(cx, "openWith");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some() && !app.choices.is_empty());
    choose(cx, "Text Notebook");
    wait_for!(shows("copy.gpnb", &["ours", "mine"], false));

    // Two files over there side by side, cell by cell.
    update(cx, &|app, w, cx| {
        let (old, new) = (folder.join("later.gpnb"), folder.join("copy.gpnb"));
        app.compare_files(old, new, w, cx);
    });
    wait_for!(|app: &Workbench, _: &App| !app.compared_sketch().is_empty());
    let rows = view.read_with(cx, |app, _| app.compared_sketch());
    assert!(rows.iter().any(|row| row.contains("Modified")), "{rows:?}");
    draw(cx, "remote-notebooks-compared");

    // A new one gets its name over there.
    run(cx, "newNotebook");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some() && !app.choices.is_empty());
    choose(cx, "Text Notebook");
    let fresh = |cells: usize| {
        move |app: &Workbench, _: &App| {
            let book = app.tabs.get(app.active).and_then(Tab::book);
            book.is_some_and(|book| book.path.is_none() && book.texts().count() == cells)
        }
    };
    wait_for!(fresh(0));
    run(cx, "addCode");
    wait_for!(fresh(1));
    write(cx, 0, "new");
    run(cx, "save");
    wait_for!(|app: &Workbench, _: &App| match &app.picker {
        Some(Picker::Path(dialog)) => dialog.busy.is_none() && !dialog.rows.is_empty(),
        _ => false,
    });
    update(cx, &|app, w, cx| {
        let text = remote::label(folder) + "/new.gpnb";
        let query = app.query.clone();
        query.update(cx, |query, cx| query.replace_all(text, w, cx));
    });
    key(cx, "enter");
    wait_for!(shows("new.gpnb", &["new"], false));
    assert_eq!(written("new.gpnb"), ["new"]);

    // The app reads Jupyter notebooks on this side. Pictures and files beside
    // the notebook come from there.
    const BIRDS: &str = "# Birds\n\n![A bird](pictures/a%20bird.png)";
    open(cx, "birds.ipynb");
    wait_for!(shows("birds.ipynb", &[BIRDS, "fly()"], false));
    wait_for!(|app: &Workbench, _: &App| { app.tabs[app.active].book().unwrap().has_pictures(0) });
    draw(cx, "remote-notebooks-jupyter");
    write(cx, 1, "land()");
    wait_for!(shows("birds.ipynb", &[BIRDS, "land()"], true));
    run(cx, "save");
    wait_for!(shows("birds.ipynb", &[BIRDS, "land()"], false));
    assert_eq!(read("birds.ipynb")["cells"][1]["source"], json!(["land()"]));
    update(cx, &|app, w, cx| app.click_file("./notes.txt", 3, w, cx));
    wait_for!(text("notes.txt"));
    wait_for!(|app: &Workbench, cx: &App| {
        let state = app.tabs[app.active].editor().unwrap().read(cx);
        state.cursor_position().line == 2
    });

    // Links in Markdown cells mean the other computer, also with an address.
    let whole = remote::there(&folder.join("notes.txt")).unwrap();
    let whole = format!("file:///{}#L1", whole.trim_start_matches('/'));
    for (link, line) in [("notes.txt#L2", 1), (whole.as_str(), 0)] {
        open(cx, "birds.ipynb");
        wait_for!(shows("birds.ipynb", &[BIRDS, "land()"], false));
        update(cx, &|app, w, cx| app.click_link(link, w, cx));
        wait_for!(text("notes.txt"));
        wait_for!(|app: &Workbench, cx: &App| {
            let state = app.tabs[app.active].editor().unwrap().read(cx);
            state.cursor_position().line == line
        });
    }

    // What is not saved, beside the file over there.
    open(cx, "birds.ipynb");
    wait_for!(shows("birds.ipynb", &[BIRDS, "land()"], false));
    write(cx, 1, "sing()");
    wait_for!(shows("birds.ipynb", &[BIRDS, "sing()"], true));
    run(cx, "compareSaved");
    wait_for!(|app: &Workbench, _: &App| {
        let rows = app.compared_sketch();
        rows.iter()
            .any(|row| row.contains("Modified I!") && row.ends_with(" sing()"))
    });
    draw(cx, "remote-notebooks-saved");
    println!(
        "Verified notebooks of another computer: an extension there reads, runs and writes them, changes of other programs, a new name, unsaved cells after a restart, Save As, two of them side by side, a new one, and Jupyter notebooks with pictures and files beside them."
    );
}
