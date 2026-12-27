//! Local history of files that an extension provides, in two windows that have
//! folders of it.
use super::{
    computers::able,
    starting::call,
    virtual_folders::{at, keys, open, package, row, run, shown},
    virtual_search::{shows, type_in},
    *,
};
use crate::{installed, workbench::timeline::Row};

const TODAY: &str = "drawer:/notes/today.txt";
const PLANS: &str = "drawer:/notes/plans.txt";
const FIRST: &str = "Milk\nBread\n";

fn labels(app: &Workbench) -> Vec<String> {
    let rows = app.timeline.rows.iter().filter_map(|row| match row {
        Row::Local(entry) => Some(entry.label().to_owned()),
        _ => None,
    });
    rows.collect()
}

fn lists(rows: &'static [&'static str]) -> impl Fn(&Workbench, &App) -> bool {
    move |app, _| labels(app) == rows
}

fn titles(app: &Workbench) -> Vec<String> {
    let rows = app.choices.iter().map(|row| row.title.to_string());
    rows.collect()
}

fn offers(rows: &'static [&'static str]) -> impl Fn(&Workbench, &App) -> bool {
    move |app, _| app.picker.is_some() && titles(app) == rows
}

pub(super) async fn exercise(cx: &mut AsyncApp) {
    let set = installed::without_folder().unwrap();
    fs::create_dir_all(&set).unwrap();
    fs::write(set.join("test.drawers.vsix"), package()).unwrap();
    let (folder, oak) = ("drawer:/", "drawer://oak/");
    cx.update(|cx| start(able(), Default::default(), true, None, cx));
    drop(count(cx, 1, "the first window").await);
    let args = ["-r", "--folder-uri", folder].map(Into::into);
    drop(call(cx, "", args.into()).await);
    let item = shown(cx, folder, "the folder of the extension", |app, _| {
        row(app, "drawer:/notes")
    })
    .await;

    // A save keeps the text from before as well.
    open(cx, &item, TODAY);
    shown(cx, folder, "the file", shows(TODAY, FIRST)).await;
    command(cx, &item, "timeline.focus");
    with(cx, &item, |app, w, cx| app.focus_editor(w, cx));
    write_text(cx, &item, "Milk\n");
    command(cx, &item, "save");
    let saved = lists(&["File Saved", "Before Save"]);
    shown(cx, folder, "the entries of a save", saved).await;

    // The version from before beside the file, and then in its place.
    with(cx, &item, |app, w, cx| {
        let Some(Row::Local(entry)) = app.timeline.rows.get(1) else {
            panic!("not an entry");
        };
        let entry = entry.clone();
        w.focus(&app.timeline.focus, cx);
        let action = local_history::HistoryCommand::probe("compareWithFile", entry);
        w.dispatch_action(Box::new(action), cx);
    });
    shown(cx, folder, "the comparison", |app, _| {
        let Some(Tab::Diff(diff, _)) = app.front_tab() else {
            return false;
        };
        diff.title.starts_with("today.txt (Before Save • ")
            && diff.both_texts() == (FIRST, "Milk\n")
    })
    .await;
    draw(cx, &item, "virtual-history");
    let question = "Do you want to restore the contents of 'today.txt'?";
    expect(cx, &[(question, "Restore")]);
    command(cx, &item, local_history::RESTORE_SHOWN);
    shown(cx, folder, "the text from before", shows(TODAY, FIRST)).await;
    let restored = lists(&["File Restored", "File Saved", "Before Save"]);
    shown(cx, folder, "the entry of it", restored).await;

    // The entries follow the file to its new name.
    with(cx, &item, |app, w, cx| {
        app.exercise_rename(at(app, TODAY), "plans.txt", w, cx);
    });
    shown(cx, folder, "the new name", shows(PLANS, FIRST)).await;
    let renamed = lists(&["File Renamed", "File Restored", "File Saved", "Before Save"]);
    shown(cx, folder, "the entries under it", renamed).await;
    draw(cx, &item, "virtual-history-rows");

    // Another window has the same extension, and lists the file as well.
    run(cx, &item, "open", json!([oak, {"forceNewWindow": true}]));
    let other = shown(cx, oak, "another drawer", |app, _| {
        row(app, "drawer://oak/notes")
    })
    .await;
    let theirs = with(cx, &other, |app, _, _| at(app, PLANS));
    assert_ne!(theirs, with(cx, &item, |app, _, _| at(app, PLANS)));
    command(cx, &other, local_history::FIND);
    shown(cx, oak, "the file with entries", offers(&["plans.txt"])).await;
    keys(cx, &other, &["enter"]);
    let all = ["File Renamed", "File Restored", "File Saved", "Before Save"];
    shown(cx, oak, "its entries", move |app, _| titles(app) == all).await;
    type_in(cx, &other, "Before");
    shown(cx, oak, "one of them", offers(&["Before Save"])).await;
    draw(cx, &other, "virtual-history-other");
    keys(cx, &other, &["enter"]);
    shown(cx, oak, "its text", |app, _| {
        app.shown_history()
            .is_some_and(|shown| shown.entry.label() == "Before Save")
    })
    .await;
    drop(other);

    // A deleted file comes back from its last entry.
    let question = "Permanently delete “plans.txt”?";
    expect(cx, &[(question, "Delete Permanently")]);
    with(cx, &item, |app, w, cx| {
        app.explorer.selection.single(Some(at(app, PLANS)));
        w.focus(&app.explorer.focus, cx);
        app.command(&Cmd("explorer.delete"), w, cx);
    });
    shown(cx, folder, "no file any more", |app, _| {
        !app.explorer.busy() && !row(app, PLANS) && app.index(&at(app, PLANS)).is_none()
    })
    .await;
    command(cx, &item, local_history::FIND);
    shown(cx, folder, "the lost file", offers(&["plans.txt"])).await;
    keys(cx, &item, &["enter"]);
    shown(cx, folder, "what it had", move |app, _| titles(app) == all).await;
    keys(cx, &item, &["enter"]);
    shown(cx, folder, "its last text", |app, _| {
        app.shown_history().is_some()
    })
    .await;
    let question = "Do you want to restore the contents of 'plans.txt'?";
    expect(cx, &[(question, "Restore")]);
    command(cx, &item, local_history::RESTORE_SHOWN);
    shown(cx, folder, "the file again", shows(PLANS, FIRST)).await;
    shown(cx, folder, "its row", |app, _| row(app, PLANS)).await;
    println!(
        "Verified local history in folders of an extension: entries of saves, a comparison, a version that comes back, a new name, another window with its entries, and a deleted file that comes back."
    );
}
