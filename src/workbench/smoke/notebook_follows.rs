//! An open notebook shows what another program writes into its file.
use super::*;
use gpui::AsyncApp;

fn book(cells: &[&str]) -> String {
    book_with(cells, json!([]))
}

/// The last cell has these outputs.
fn book_with(cells: &[&str], outputs: Value) -> String {
    let last = cells.len() - 1;
    let cells = cells.iter().enumerate().map(|(ix, text)| {
        json!({"cell_type": "code", "id": format!("c{ix}"), "metadata": {}, "outputs": if ix == last { outputs.clone() } else { json!([]) },
            "execution_count": null, "source": [text]})
    });
    json!({
        "cells": cells.collect::<Vec<_>>(),
        "metadata": {"language_info": {"name": "python"}},
        "nbformat": 4,
        "nbformat_minor": 5,
    })
    .to_string()
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-follows");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("plan.ipynb"), book(&["x = 1", "y = 2"])).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let base = workspace::canonicalize(root.with_file_name("notebook-follows")).unwrap();
    let path = base.join("plan.ipynb");
    let write = |cells: &[&str]| fs::write(&path, book(cells)).unwrap();
    let update =
        |cx: &mut AsyncApp, act: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| act(app, w, cx))
                .unwrap();
            draw(cx, "");
        };
    let change = |cx: &mut AsyncApp, cell: usize, text: &'static str| {
        update(cx, &|app, w, cx| {
            let book = app.tabs[app.active].book().unwrap();
            let editor = book.texts().nth(cell).unwrap().editor.clone();
            editor.update(cx, |editor, cx| editor.replace_all(text, w, cx));
        });
    };
    // Every editor of the notebook has these cells.
    let shows = |texts: &'static [&'static str], dirty: bool, editors: usize| {
        move |app: &Workbench, _: &App| {
            let books = app.tabs.iter().filter_map(Tab::book);
            let books: Vec<_> = books.collect();
            books.len() == editors
                && books.iter().all(|book| {
                    let own = book.texts().map(|doc| &*doc.text);
                    own.eq(texts.iter().copied()) && book.dirty == dirty
                })
        }
    };
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    // Long enough for the window to look at the file twice.
    macro_rules! wait_a_while {
        () => {
            for _ in 0..10 {
                draw(cx, "");
                let pause = Duration::from_millis(250);
                cx.background_executor().timer(pause).await;
            }
        };
    }
    update(cx, &|app, w, cx| {
        app.open_file(&path, None, w, cx);
    });
    wait_for!(shows(&["x = 1", "y = 2"], false, 1));
    update(cx, &|app, w, cx| {
        app.command(&Cmd("notebook.focusBottom"), w, cx)
    });

    // The folder of the check can be inside of a repository, which the app says.
    let says_nothing = |app: &Workbench| {
        let mut notes = app.notices.list.items().iter();
        notes.all(|note| note.text.raw.contains("repository"))
    };

    // Another cell in front of the selected one, which stays selected.
    write(&["import os", "x = 1", "y = 2"]);
    wait_for!(shows(&["import os", "x = 1", "y = 2"], false, 1));
    let sketch = view.read_with(cx, |app, _| {
        app.tabs[app.active].book().unwrap().sketch().join("\n")
    });
    assert!(sketch.lines().nth(2).unwrap().starts_with('>'), "{sketch}");
    draw(cx, "notebook-follows");

    // Two editors.
    update(cx, &|app, w, cx| {
        app.command(&Cmd("workbench.action.splitEditor"), w, cx)
    });
    wait_for!(shows(&["import os", "x = 1", "y = 2"], false, 2));
    write(&["import os", "x = 10", "y = 2"]);
    wait_for!(shows(&["import os", "x = 10", "y = 2"], false, 2));
    draw(cx, "notebook-follows-two");

    // What is not saved stays, and the file comes once it is undone.
    change(cx, 2, "y = 3");
    wait_for!(shows(&["import os", "x = 10", "y = 3"], true, 2));
    write(&["import sys", "x = 10", "y = 2"]);
    wait_a_while!();
    view.read_with(cx, |app, cx| {
        assert!(shows(&["import os", "x = 10", "y = 3"], true, 2)(app, cx));
        assert!(says_nothing(app));
    });
    change(cx, 2, "y = 2");
    wait_for!(shows(&["import sys", "x = 10", "y = 2"], false, 2));

    // A save is no news.
    change(cx, 1, "x = 11");
    wait_for!(shows(&["import sys", "x = 11", "y = 2"], true, 2));
    let steps = |app: &Workbench| app.tabs[app.active].book().unwrap().steps();
    let before = view.read_with(cx, |app, _| steps(app));
    update(cx, &|app, w, cx| app.command(&Cmd("save"), w, cx));
    wait_for!(shows(&["import sys", "x = 11", "y = 2"], false, 2));
    wait_a_while!();
    view.read_with(cx, |app, cx| {
        assert!(shows(&["import sys", "x = 11", "y = 2"], false, 2)(app, cx));
        assert_eq!(steps(app), before);
    });

    // Half a file or none leaves the cells alone and says nothing.
    let text = book(&["import sys", "z = 4"]);
    fs::write(&path, &text[..text.len() / 2]).unwrap();
    wait_a_while!();
    fs::remove_file(&path).unwrap();
    wait_a_while!();
    view.read_with(cx, |app, cx| {
        assert!(shows(&["import sys", "x = 11", "y = 2"], false, 2)(app, cx));
        assert!(says_nothing(app));
    });
    fs::write(&path, &text).unwrap();
    wait_for!(shows(&["import sys", "z = 4"], false, 2));

    // New outputs, with the same cell.
    let print = |text: &str| json!([{"output_type": "stream", "name": "stdout", "text": [text]}]);
    let written = |text: &str| book_with(&["import sys", "z = 4"], print(text));
    let last = |app: &Workbench| {
        let book = app.tabs[app.active].book().unwrap();
        (book.cell_handle(1), book.sketch()[1].clone())
    };
    let (handle, _) = view.read_with(cx, |app, _| last(app));
    fs::write(&path, written("first")).unwrap();
    wait_for!(|app: &Workbench, _: &App| last(app).1.ends_with("=first"));
    fs::write(&path, written("second")).unwrap();
    wait_for!(|app: &Workbench, _: &App| last(app).1.ends_with("=second"));
    view.read_with(cx, |app, cx| {
        assert_eq!(last(app).0, handle);
        assert!(shows(&["import sys", "z = 4"], false, 2)(app, cx));
    });
    draw(cx, "notebook-follows-output");

    // A long notebook stays where the user looks.
    let cells: Vec<_> = (0..40).map(|ix| format!("a = {ix}")).collect();
    let mut cells: Vec<_> = cells.iter().map(String::as_str).collect();
    let long = base.join("long.ipynb");
    fs::write(&long, book(&cells)).unwrap();
    update(cx, &|app, w, cx| {
        app.open_file(&long, None, w, cx);
    });
    let count = |app: &Workbench| {
        let book = app.tabs[app.active].book();
        book.filter(|book| book.path.as_ref() == Some(&long))
            .map_or(0, |book| book.sketch().len())
    };
    wait_for!(|app: &Workbench, _: &App| count(app) == 40);
    draw(cx, "");
    update(cx, &|app, _, cx| {
        app.tabs[app.active].book_mut().unwrap().roll(900.);
        cx.notify();
    });
    draw(cx, "");
    let top = |app: &Workbench| {
        let place = serde_json::to_value(app.tabs[app.active].last_place()).unwrap();
        let cell = place["top"][0].as_u64().unwrap() as usize;
        let text = app.tabs[app.active].book().unwrap().texts().nth(cell);
        (
            text.unwrap().text.to_string(),
            place["top"][1].as_f64().unwrap().round(),
        )
    };
    let before = view.read_with(cx, |app, _| top(app));
    assert_ne!(before.0, "a = 0");
    cells.splice(0..0, ["import os", "import sys"]);
    fs::write(&long, book(&cells)).unwrap();
    wait_for!(|app: &Workbench, _: &App| count(app) == 42 && top(app) == before);
    draw(cx, "notebook-follows-long");
    println!(
        "Verified notebooks that follow their files: with two editors, beside changes, after a save, and with a file that is half written or gone."
    );
}
