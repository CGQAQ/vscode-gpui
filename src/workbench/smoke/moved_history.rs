//! Entries of local history follow a file that another program or Git gave a
//! new name, and a deleted file comes back with its folder.
use super::*;
use gpui::AsyncApp;
use timeline::Row;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("moved");
    fs::create_dir_all(base.join("parts")).unwrap();
    for name in ["old.txt", "notes.txt", "parts/deep.txt", "other.txt"] {
        fs::write(base.join(name), format!("first {name}\n")).unwrap();
    }
    Launch {
        files: vec![base.join("other.txt").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: true,
        extensions: vec![],
    }
}

fn labels(app: &Workbench) -> Vec<String> {
    let rows = app.timeline.rows.iter().filter_map(|row| match row {
        Row::Local(entry) => Some(entry.label().to_owned()),
        _ => None,
    });
    rows.collect()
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
    cx.update(answers::install);
    let base = root.with_file_name("moved");
    let path = |name: &str| base.join(name);
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = path(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&path, None, w, cx));
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    // Save a new text and close the file.
    macro_rules! write {
        ($name:expr, $text:expr) => {
            open(cx, $name);
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    let ix = app.active;
                    let editor = app.tabs[ix].editor().unwrap().clone();
                    editor.update(cx, |editor, cx| editor.replace_all($text, w, cx));
                    app.changed(ix, w, cx);
                    app.save(ix, None, w, cx).unwrap();
                    app.close(ix, w, cx);
                })
                .unwrap();
            wait_for!(|app: &Workbench, _: &App| app.index(&path($name)).is_none());
            assert_eq!(fs::read_to_string(path($name)).unwrap(), $text);
        };
    }
    // The files in the list of those with entries.
    let listed = |app: &Workbench| {
        let names = app.choices.iter().map(|choice| choice.title.to_string());
        let mut names: Vec<_> = names.collect();
        names.sort();
        names
    };
    command(cx, "timeline.focus");
    write!("old.txt", "second\n");
    write!("notes.txt", "notes\n");
    write!("parts/deep.txt", "deep\n");

    // Another program moves the file and changes it.
    fs::create_dir(path("new")).unwrap();
    fs::rename(path("old.txt"), path("new/name.txt")).unwrap();
    open(cx, "new/name.txt");
    wait_for!(|app: &Workbench, _: &App| {
        labels(app) == ["File Moved", "File Saved", "Before Save"]
    });
    draw(cx, "moved-history");
    fs::rename(path("new/name.txt"), path("new/last.txt")).unwrap();
    fs::write(path("new/last.txt"), "third\n").unwrap();
    open(cx, "new/last.txt");
    wait_for!(|app: &Workbench, _: &App| {
        labels(app) == ["File Moved", "File Saved", "Before Save"]
    });

    // Git writes a new file. Two with the same text could both be the one.
    for name in ["copy.txt", "twin.txt"] {
        fs::write(path(name), "notes\n").unwrap();
    }
    fs::remove_file(path("notes.txt")).unwrap();
    command(cx, local_history::FIND);
    let before = ["deep.txt", "last.txt", "notes.txt"];
    wait_for!(|app: &Workbench, _: &App| listed(app) == before);
    let pause = cx.background_executor().timer(Duration::from_millis(1500));
    pause.await;
    view.read_with(cx, |app, _| assert_eq!(listed(app), before));
    key(cx, "escape");
    fs::remove_file(path("twin.txt")).unwrap();
    command(cx, local_history::FIND);
    wait_for!(|app: &Workbench, _: &App| listed(app) == ["copy.txt", "deep.txt", "last.txt"]);
    draw(cx, "moved-history-list");
    key(cx, "escape");
    open(cx, "copy.txt");
    wait_for!(|app: &Workbench, _: &App| {
        labels(app) == ["File Renamed", "File Saved", "Before Save"]
    });

    // A deleted file is in the list, and its folder comes back with it.
    fs::remove_dir_all(path("parts")).unwrap();
    command(cx, local_history::FIND);
    for letter in ["d", "e", "e", "p"] {
        key(cx, letter);
    }
    wait_for!(|app: &Workbench, _: &App| listed(app) == ["deep.txt"]);
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.choices.len() == 2 && app.choices[0].title == "File Saved"
    });
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| {
        app.shown_history().is_some()
            && app.timeline.label().as_deref() == Some("deep.txt")
            && labels(app) == ["File Saved", "Before Save"]
    });
    draw(cx, "moved-history-deleted");
    let question = "Do you want to restore the contents of 'deep.txt'?";
    cx.update(|cx| answers::expect(cx, question, "Restore"));
    command(cx, local_history::RESTORE);
    let deep = path("parts/deep.txt");
    wait_for!(|app: &Workbench, _: &App| app.active_path() == Some(deep.as_path()));
    assert_eq!(fs::read_to_string(&deep).unwrap(), "deep\n");
    assert!(cx.update(|cx| answers::done(cx)));
    println!(
        "Verified that local history follows files which other programs renamed, moved or wrote again, that two equal files keep it where it was, and that a deleted file returns with its folder."
    );
}
