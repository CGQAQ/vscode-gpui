//! Making notebooks and other files, the notebook and the text of a file, and
//! notebooks of the last session. No extension is loaded, so the app starts
//! the one for Jupyter notebooks when it needs it.
use super::*;
use gpui::AsyncApp;

const BOOK: &str = r#"{
 "cells": [
  {
   "cell_type": "code",
   "execution_count": 3,
   "id": "one",
   "metadata": {},
   "outputs": [],
   "source": [
    "x = 1"
   ]
  }
 ],
 "metadata": {
  "language_info": {
   "name": "python"
  }
 },
 "nbformat": 4,
 "nbformat_minor": 5
}
"#;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-files");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("one.ipynb"), BOOK).unwrap();
    fs::write(base.join("last.txt"), "last\n").unwrap();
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
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = workspace::canonicalize(root.with_file_name("notebook-files")).unwrap();
    let path = base.join("one.ipynb");
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let dismiss = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.dismiss(w, cx))
            .unwrap();
        draw(cx, "");
    };
    let rows = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let rows = app.choices.iter().map(|row| {
                let group = row.group.as_ref().map(|group| format!("{group}: "));
                format!(
                    "{}{} ({})",
                    group.unwrap_or_default(),
                    row.title,
                    row.detail
                )
            });
            rows.collect::<Vec<_>>()
        })
    };
    let choose = |cx: &mut AsyncApp, title: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let row = app.choices.iter().position(|row| row.title == title);
                app.choose(row.unwrap_or_else(|| panic!("no {title}")), w, cx);
            })
            .unwrap();
        draw(cx, "");
    };

    // Nothing needed the extension host so far.
    view.read_with(cx, |app, _| assert!(app.host.is_none()));
    run(cx, new_file::LIST);
    assert_eq!(
        rows(cx),
        [
            "File: Text File (Built-In)",
            "Notebook: Jupyter Notebook (Built-In)"
        ]
    );
    draw(cx, "notebook-files-new");
    choose(cx, "Jupyter Notebook");
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active),
        Some(Tab::Notebook(book)) if book.path.is_none()
    ));
    draw(cx, "notebook-files-untitled");
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs[app.active].title(), "Untitled-1.ipynb");
    });

    // Now the entry comes from the extension. A typed name is the first one.
    wait_for!(|app: &Workbench, _: &App| {
        (app.contributions.menus()).is_some_and(|menus| !menus.create.is_empty())
    });
    run(cx, new_file::LIST);
    assert_eq!(rows(cx)[1], "Notebook: Jupyter Notebook (Built-In)");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.query
                .clone()
                .update(cx, |query, cx| query.set_value("Notes.md", w, cx));
            app.filter(cx);
        })
        .unwrap();
    assert_eq!(rows(cx), ["File: Create New File (Notes.md) (Built-In)"]);
    draw(cx, "notebook-files-name");
    dismiss(cx);
    let notes = base.join("Notes.md");
    fs::write(&notes, "").unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&notes, None, w, cx))
        .unwrap();
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_path(), Some(notes.as_path()));
    });

    // The text of a notebook takes its place, and the other way round.
    let order = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let tabs = app.groups.indices(0).iter();
            tabs.map(|&ix| app.tabs[ix].title().to_string())
                .collect::<Vec<_>>()
        })
    };
    for file in [&path, &base.join("last.txt")] {
        view.downgrade()
            .update_in(cx, |app, w, cx| assert!(app.open_file(file, None, w, cx)))
            .unwrap();
    }
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path).is_some());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.activate(app.notebook_index(&path).unwrap(), w, cx);
        })
        .unwrap();
    let before = order(cx);
    assert_eq!(
        before,
        ["Untitled-1.ipynb", "Notes.md", "one.ipynb", "last.txt"]
    );
    run(cx, "openWith");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    assert_eq!(
        rows(cx),
        [
            "Jupyter Notebook (jupyter-notebook)",
            "Text Editor (default)"
        ]
    );
    draw(cx, "notebook-files-with");
    choose(cx, "Text Editor");
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(path.as_path()));
    view.read_with(cx, |app, _| {
        assert!(app.notebook_index(&path).is_none());
        assert_eq!(app.tabs[app.active].doc().unwrap().text, BOOK);
    });
    assert_eq!(order(cx), before);
    run(cx, "openWith");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    choose(cx, "Jupyter Notebook");
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
    view.read_with(cx, |app, _| assert!(app.index(&path).is_none()));
    assert_eq!(order(cx), before);

    // The next window has the notebook again. A new notebook is gone, as it
    // has no file.
    let again = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            app.finish_session(true).unwrap();
            app.session.take();
            cx.new(|cx| Workbench::new(launch(root), w, cx))
        })
        .unwrap();
    let titles = |app: &Workbench| {
        let tabs = app.groups.indices(0).iter();
        tabs.map(|&ix| app.tabs[ix].title().to_string())
            .collect::<Vec<_>>()
    };
    again.read_with(cx, |app, _| {
        assert_eq!(titles(app), before[1..]);
        assert!(app.host.is_some() && app.awaits_notebooks());
    });
    wait_until!(again, cx, |app: &Workbench, _: &App| {
        app.notebook_index(&path) == Some(app.active)
    });
    again.read_with(cx, |app, _| {
        assert_eq!(titles(app), before[1..]);
        assert!(!app.awaits_notebooks());
    });
    println!(
        "Verified new files and notebooks, the notebook and the text of a file, and notebooks after a restart."
    );
}
