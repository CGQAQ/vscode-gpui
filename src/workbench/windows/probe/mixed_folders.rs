//! A window with folders of this computer and of an extension: files that go
//! from one to the other, and what runs in only one of them.
use super::{
    computer_folders::search,
    computers::able,
    virtual_folders::{at, open, package, row, run, said, select},
    *,
};
use crate::{
    installed,
    workbench::{source_control::git_fixture, terminals::sessions::probe as shells},
};

const VIRTUAL: &str = "drawer:/";
const TODAY: &str = "drawer:/notes/today.txt";

/// The window with these folders, whichever workbench it has by now.
async fn window(cx: &mut AsyncApp, names: &[&str]) -> Item {
    settled(cx, &names.join(", "), |cx| {
        let mut all = items(cx).into_iter();
        asked(cx)
            && all.any(|item| {
                let folders = &item.1.read(cx).workspace.project.folders;
                folders
                    .iter()
                    .map(|folder| &*folder.name)
                    .eq(names.iter().copied())
            })
    })
    .await;
    let item = count(cx, 1, "the only window").await.remove(0);
    draw(cx, &item, "");
    item
}

async fn until(
    cx: &mut AsyncApp,
    item: &Item,
    what: &str,
    ready: impl Fn(&Workbench, &App) -> bool,
) {
    settled(cx, what, |cx| ready(item.1.read(cx), cx)).await;
    draw(cx, item, "");
}

fn shows(app: &Workbench, path: &Path, text: &str) -> bool {
    let doc = app.tabs.get(app.active).and_then(Tab::doc);
    app.active_path().is_some_and(|active| active == path)
        && doc.is_some_and(|doc| doc.text == text && !doc.dirty())
}

fn tab_size(app: &Workbench, path: &Path) -> Option<i64> {
    let size = app.settings.at(Some(path), "editor.tabSize", "");
    size.as_i64()
}

fn select_here(cx: &mut AsyncApp, item: &Item, path: &Path) {
    with(cx, item, |app, w, cx| {
        app.workspace.reveal(path);
        app.explorer.selection.single(Some(path.to_owned()));
        w.focus(&app.explorer.focus, cx);
    });
    draw(cx, item, "");
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let here = workspace::canonicalize(tmp).unwrap().join("here");
    let inner = here.join(".vscode");
    fs::create_dir_all(&inner).unwrap();
    // Workflows keep what belongs to a folder on a disk beside it.
    for set in [installed::for_workspace(&here), installed::without_folder()] {
        let set = set.unwrap();
        fs::create_dir_all(&set).unwrap();
        fs::write(set.join("test.drawers.vsix"), package()).unwrap();
    }
    let node = std::env::var("CODE_GPUI_NODE").expect("a program for a task");
    let script = "require('fs').writeFileSync('built.txt', 'Done\\n')";
    let task = json!({"version": "2.0.0", "tasks": [{
        "label": "Build", "type": "process", "command": node, "args": ["-e", script],
        "group": {"kind": "build", "isDefault": true},
    }]});
    let paper = here.join("paper.txt");
    fs::write(inner.join("tasks.json"), task.to_string()).unwrap();
    fs::write(inner.join("settings.json"), r#"{"editor.tabSize": 2}"#).unwrap();
    fs::write(&paper, "needle of paper\n").unwrap();
    git_fixture::run(&here, &["init", "--template=", "-b", "main"]);

    // An extension adds its folder in front of the one that is open. Nobody
    // has to trust that, and the window goes on.
    let launch = Launch {
        project: workspace::Project::open(vec![here.clone()]).unwrap(),
        ..able()
    };
    cx.update(|cx| start(launch, Default::default(), false, None, cx));
    let mut item = window(cx, &["here"]).await;
    until(cx, &item, "the extension", |app, _| {
        app.host.is_some() && app.is_loaded("test.drawers") && app.trust.trusted
    })
    .await;
    with(cx, &item, |app, w, cx| {
        app.open_file(&paper, None, w, cx);
    });
    run(cx, &item, "add", json!([VIRTUAL, "All"]));
    item = window(cx, &["here", "All"]).await;
    let both =
        |app: &Workbench, _: &App| row(app, "drawer:/notes") && row(app, "drawer:/read%20me.md");
    until(cx, &item, "the files of both", both).await;
    with(cx, &item, |app, w, cx| {
        assert!(app.trust.trusted && !app.is_virtual() && app.runs_programs());
        assert!(app.active_path() == Some(&paper), "{:?}", app.active_path());
        let title = app.window_title(app.active, w, cx);
        assert!(title.contains("Untitled (Workspace)"), "{title}");
        let place = at(app, VIRTUAL);
        app.move_folder(&place, true, w, cx);
    });
    item = window(cx, &["All", "here"]).await;
    let today = with(cx, &item, |app, _, _| at(app, TODAY));

    // Each has its settings, and files of both are saved.
    until(cx, &item, "the settings of both", |app, _| {
        tab_size(app, &today) == Some(3) && tab_size(app, &paper) == Some(2)
    })
    .await;
    open(cx, &item, TODAY);
    until(cx, &item, "the file of the extension", |app, _| {
        shows(app, &today, "Milk\nBread\n")
    })
    .await;
    draw(cx, &item, "mixed-folders");
    write_text(cx, &item, "needle of milk\n");
    command(cx, &item, "save");
    until(cx, &item, "the saved file", |app, _| {
        shows(app, &today, "needle of milk\n")
    })
    .await;

    // One search goes through both, and Quick Open knows the names in both.
    let later = json!(["drawer:/notes/later.txt", "needle\n"]);
    run(cx, &item, "change", later);
    command(cx, &item, find_view::FIND);
    let found = [
        "All/notes/later.txt",
        "All/notes/today.txt",
        "here/paper.txt",
    ];
    let found = found.map(|name| name.replace('/', std::path::MAIN_SEPARATOR_STR));
    search(cx, &item, "", &found.each_ref().map(|name| &**name)).await;
    draw(cx, &item, "mixed-folders-search");
    with(cx, &item, |app, w, cx| app.quick_open("", w, cx));
    with(cx, &item, |app, w, cx| {
        let query = app.query.clone();
        query.update(cx, |query, cx| query.replace_all("er txt", w, cx));
    });
    draw(cx, &item, "");
    until(cx, &item, "names in both folders", |app, _| {
        let rows = app.choices.iter().map(|row| &*row.title);
        let mut rows: Vec<_> = rows.collect();
        rows.sort_unstable();
        app.picker.is_some() && rows == ["later.txt", "paper.txt"]
    })
    .await;
    with(cx, &item, |app, w, cx| app.dismiss(w, cx));
    command(cx, &item, "explorer");

    // Programs start in the folder that is on a disk, without a question.
    until(cx, &item, "the repository", |app, _| {
        app.known_roots() == std::slice::from_ref(&here)
    })
    .await;
    command(cx, &item, "buildTask");
    until(cx, &item, "the review of the task", |app, _| {
        app.tasks.reviewing().is_some()
    })
    .await;
    with(cx, &item, |app, _, cx| {
        let review = app.tasks.reviewing().unwrap();
        app.answer_task(review, true, cx);
    });
    settled(cx, "what the task has made", |_| {
        fs::read_to_string(here.join("built.txt")).is_ok_and(|text| text == "Done\n")
    })
    .await;
    let before = with(cx, &item, |app, _, _| shells::count(app));
    command(cx, &item, "terminalNew");
    until(cx, &item, "a shell", |app, _| {
        shells::count(app) == before + 1
    })
    .await;
    with(cx, &item, |app, _, cx| {
        assert!(app.picker.is_none());
        let term = app.active_terminal().unwrap().read(cx);
        let folder = term.first_folder().map(|folder| folder.to_owned());
        assert_eq!(folder, Some(here.clone()));
    });
    for (id, words) in [
        (file_commands::SHELL, "A terminal"),
        (file_commands::REVEAL, file_commands::REVEAL_TITLE),
    ] {
        with(cx, &item, |app, w, cx| {
            app.notices.list.clear();
            app.file_command(id, Some(today.clone()), w, cx);
            let words = format!("{words} can't be used in a virtual folder yet.");
            assert!(said(app, &words), "{id}");
            app.notices.list.clear();
        });
    }

    with(cx, &item, |app, w, cx| {
        app.file_command(file_commands::FIND, Some(today.clone()), w, cx);
        let include = app.search.include.read(cx).value();
        assert_eq!(include.as_ref(), "./All/notes");
    });
    command(cx, &item, "explorer");

    // Copies and moves go both ways.
    let copied = "drawer:/notes/paper.txt";
    select_here(cx, &item, &paper);
    command(cx, &item, "explorer.copy");
    select(cx, &item, "drawer:/notes");
    command(cx, &item, "explorer.paste");
    until(cx, &item, "the copy for the extension", |app, _| {
        row(app, copied) && shows(app, &at(app, copied), "needle of paper\n")
    })
    .await;
    select(cx, &item, "drawer:/notes/later.txt");
    command(cx, &item, "explorer.cut");
    select_here(cx, &item, &paper);
    command(cx, &item, "explorer.paste");
    let later = here.join("later.txt");
    until(cx, &item, "the moved file", |app, _| {
        !app.explorer.busy() && later.is_file() && !row(app, "drawer:/notes/later.txt")
    })
    .await;
    assert_eq!(fs::read_to_string(&later).unwrap(), "needle\n");
    select_here(cx, &item, &later);
    with(cx, &item, |app, w, cx| app.undo_files(false, w, cx));
    draw(cx, &item, "");
    until(cx, &item, "the file where it was", |app, _| {
        !app.explorer.busy() && !later.is_file() && row(app, "drawer:/notes/later.txt")
    })
    .await;
    draw(cx, &item, "mixed-folders-moved");

    // Editors of both come back with the text that nobody has saved.
    open(cx, &item, TODAY);
    until(cx, &item, "the text again", |app, _| {
        shows(app, &today, "needle of milk\n")
    })
    .await;
    write_text(cx, &item, "Draft\n");
    let sizes = with(cx, &item, |app, _, _| app.tabs.len());
    drop(item);
    cx.update(super::super::quit);
    restart(cx, true, able()).await;
    item = window(cx, &["All", "here"]).await;
    until(cx, &item, "the editors after a restart", |app, _| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        app.tabs.len() == sizes && doc.is_some_and(|doc| doc.text == "Draft\n" && doc.dirty())
    })
    .await;
    draw(cx, &item, "mixed-folders-restored");
    drop(item);
    cx.update(super::super::quit);

    // Without the extension nobody waits for its files forever.
    restart(cx, true, plain()).await;
    item = window(cx, &["All", "here"]).await;
    for _ in 0..2 {
        let wait = cx.background_executor().timer(Duration::from_secs(5));
        wait.await;
    }
    until(cx, &item, "the editors without the extension", |app, _| {
        app.tabs.len() == sizes && texts(app).iter().any(|text| text == "needle of paper\n")
    })
    .await;
    draw(cx, &item, "mixed-folders-alone");
    drop(item);
    cx.update(super::super::quit);
    restart(cx, true, able()).await;
    item = window(cx, &["All", "here"]).await;
    until(cx, &item, "the draft with the extension", |app, _| {
        app.tabs.len() == sizes && texts(app).iter().any(|text| text == "Draft\n")
    })
    .await;

    // The window stays when only its own folder is left.
    let shell = with(cx, &item, |app, w, cx| {
        let place = at(app, VIRTUAL);
        app.change_folders(Some(&place), vec![], w, cx);
        item.1.entity_id()
    });
    item = window(cx, &["here"]).await;
    assert_eq!(item.1.entity_id(), shell);
    until(cx, &item, "the settings of the folder", |app, _| {
        tab_size(app, &paper) == Some(2) && !app.workspace.project.has_provided()
    })
    .await;
    println!(
        "Verified a window with a folder of this computer and one of an extension: settings and files of both, a search, a task, a shell and a repository in the first, copies and moves between them, restarts with and without the extension, and the first one alone."
    );
}
