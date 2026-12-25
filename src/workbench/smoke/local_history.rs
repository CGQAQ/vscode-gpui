//! Local history in the Timeline and its commands: names, comparisons,
//! contents, restoring, deleting, the limits and rows of an extension.
use super::*;
use gpui::{AsyncApp, Modifiers};
use timeline::Row;

const FIRST: &str = "one\n";
const RESTORE: &str = "Do you want to restore the contents of 'notes.txt'?";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("versions");
    fs::create_dir(&base).unwrap();
    for (name, text) in [
        ("notes.txt", FIRST),
        ("private.txt", "key\n"),
        ("old.log", "old\n"),
        ("new.log", "new\n"),
    ] {
        fs::write(base.join(name), text).unwrap();
    }
    fs::create_dir_all(base.join("parts/deep")).unwrap();
    for (name, text) in [
        ("one.txt", "one\n"),
        ("deep/two.txt", "two\n"),
        (".env", "KEY=1\n"),
    ] {
        fs::write(base.join("parts").join(name), text).unwrap();
    }
    let extension = root.with_file_name("versions-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"versions","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { workspace, window, Uri, TimelineItem } = require('vscode');
exports.activate = context => {
  context.subscriptions.push(workspace.registerTimelineProvider('logs', 'Logs', 'file', {
    provideTimeline(uri) {
      if (!uri.path.endsWith('.log')) return { items: [] };
      const items = ['new', 'old'].map((name, i) => {
        const item = new TimelineItem('Log ' + name, 1e12 - i);
        item.resourceUri = Uri.joinPath(uri, '..', name + '.log');
        return item;
      });
      return { items };
    },
  }));
};
",
    )
    .unwrap();
    Launch {
        files: vec![base.join("notes.txt").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        extensions: vec![extension],
    }
}

fn labels(app: &Workbench) -> Vec<String> {
    let rows = app.timeline.rows.iter().map(|row| match row {
        Row::Local(entry) => entry.label().to_owned(),
        Row::Commit(commit) => commit.subject.clone(),
        Row::Open(open) => open.title().to_owned(),
        Row::Provider(item) => item.label.clone(),
    });
    rows.collect()
}

/// The names in the title of the comparison in front, without the dates.
fn compared(app: &Workbench) -> Option<String> {
    let Some(Tab::Diff(diff, _)) = app.front_tab() else {
        return None;
    };
    let side = |text: &str| {
        let (text, end) = text.split_once(" • ").unwrap_or((text, ""));
        format!("{text}{}", if end.is_empty() { "" } else { ")" })
    };
    let sides = diff.title.split(" ↔ ").map(side).collect::<Vec<_>>();
    Some(sides.join(" ↔ "))
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("versions");
    let notes = base.join("notes.txt");
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let edited = |cx: &mut AsyncApp, path: &Path, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(path, None, w, cx);
                let ix = app.index(path).unwrap();
                let editor = app.tabs[ix].editor().unwrap().clone();
                editor.update(cx, |editor, cx| editor.replace_all(text, w, cx));
                app.changed(ix, w, cx);
                app.focus_editor(w, cx);
            })
            .unwrap();
        key(cx, "cmd-s");
        draw(cx, "");
    };
    macro_rules! write {
        ($path:expr, $text:expr) => {
            edited(cx, $path, $text);
            wait_for!(|app: &Workbench, _: &App| {
                let doc = app.index($path).and_then(|ix| app.tabs[ix].doc());
                doc.is_some_and(|doc| !doc.dirty())
                    && fs::read_to_string($path).is_ok_and(|text| text == $text)
            });
        };
    }
    let typed = |cx: &mut AsyncApp, pick: fn(&Workbench) -> &Entity<InputState>, text: &str| {
        let text = text.to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let input = pick(app).clone();
                assert!(input.focus_handle(cx).is_focused(w));
                input.update(cx, |input, cx| input.replace(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let row = |cx: &mut AsyncApp, index: usize, held: Modifiers| {
        let list = view.read_with(cx, |app, _| app.timeline.bounds[1]);
        let (x, y) = (f32::from(list.left()) + 60., f32::from(list.top()));
        click(cx, x, y + index as f32 * 22. + 11., 1, held);
        draw(cx, "");
    };
    let more = Modifiers {
        platform: cfg!(target_os = "macos"),
        control: !cfg!(target_os = "macos"),
        ..Default::default()
    };
    let choose = |cx: &mut AsyncApp, index: usize, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                w.focus(&app.timeline.focus, cx);
                let Some(Row::Local(entry)) = app.timeline.rows.get(index) else {
                    panic!("no entry in row {index}");
                };
                let action = local_history::HistoryCommand::probe(id, entry.clone());
                w.dispatch_action(Box::new(action), cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let expect = |cx: &mut AsyncApp, question: &str, button: &str| {
        cx.update(|cx| answers::expect(cx, question, button));
    };
    macro_rules! rows {
        ($($label:expr),* $(,)?) => {{
            let expected: &[&str] = &[$($label),*];
            wait_for!(|app: &Workbench, _: &App| labels(app) == expected);
            draw(cx, "");
        }};
    }
    macro_rules! diff {
        ($title:expr) => {
            wait_for!(|app: &Workbench, _: &App| compared(app).as_deref() == Some($title));
            draw(cx, "");
        };
    }
    let pause = |cx: &mut AsyncApp| cx.background_executor().timer(Duration::from_millis(1200));

    cx.update(answers::install);
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.versions"));
    command(cx, "timeline.focus");
    wait_for!(|app: &Workbench, _: &App| !app.timeline.loading());
    assert_eq!(view.read_with(cx, |app, _| labels(app)), [""; 0]);
    draw(cx, "local-history-empty");

    // Saves that follow each other quickly are one entry.
    write!(&notes, "two\n");
    rows!["File Saved", "Before Save"];
    write!(&notes, "three\n");
    rows!["File Saved", "Before Save"];
    set(cx, "workbench.localHistory.mergeWindow", json!(1));
    pause(cx).await;
    write!(&notes, "four\n");
    rows!["File Saved", "File Saved", "Before Save"];

    // An entry with a name.
    command(cx, local_history::CREATE);
    draw(cx, "local-history-create");
    typed(cx, |app| &app.query, "Milestone");
    key(cx, "enter");
    rows!["Milestone", "File Saved", "File Saved", "Before Save"];

    // A click compares with the file, and another one with the entry before.
    row(cx, 3, Modifiers::default());
    diff!("notes.txt (Before Save) ↔ notes.txt");
    draw(cx, "local-history-file");
    choose(cx, 1, "compareWithPrevious");
    diff!("notes.txt (File Saved) ↔ notes.txt (File Saved)");
    choose(cx, 3, "selectForCompare");
    choose(cx, 0, "compareWithSelected");
    diff!("notes.txt (Before Save) ↔ notes.txt (Milestone)");

    // Two rows. The older one is on the left.
    row(cx, 1, Modifiers::default());
    diff!("notes.txt (File Saved) ↔ notes.txt");
    row(cx, 3, more);
    view.read_with(cx, |app, _| assert!(app.timeline.comparable()));
    draw(cx, "local-history-pair");
    command(cx, timeline::COMPARE);
    diff!("notes.txt (Before Save) ↔ notes.txt (File Saved)");

    // The name is typed in the row. Escape keeps the old one.
    for (text, end, label) in [("No", "escape", "Before Save"), ("Start", "enter", "Start")] {
        choose(cx, 3, "rename");
        typed(cx, |app| &app.local_history.input, text);
        if end == "enter" {
            draw(cx, "local-history-rename");
        }
        key(cx, end);
        rows!["Milestone", "File Saved", "File Saved", label];
    }

    // The contents alone, and the question before they are restored.
    choose(cx, 3, "open");
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active),
        Some(Tab::Virtual(doc)) if doc.title.starts_with("notes.txt (Start • ")
    ));
    draw(cx, "local-history-contents");
    expect(cx, RESTORE, "Cancel");
    command(cx, local_history::RESTORE_SHOWN);
    draw(cx, "");
    assert_eq!(fs::read_to_string(&notes).unwrap(), "four\n");
    expect(cx, RESTORE, "Restore");
    command(cx, local_history::RESTORE_SHOWN);
    wait_for!(
        |app: &Workbench, _: &App| app.active_path() == Some(notes.as_path())
            && app.tabs[app.active].doc().unwrap().text.as_ref() == FIRST
    );
    assert_eq!(fs::read_to_string(&notes).unwrap(), FIRST);
    assert!(!view.read_with(cx, |app, _| {
        app.tabs.iter().any(|tab| matches!(tab, Tab::Virtual(_)))
    }));
    rows![
        "File Restored",
        "Milestone",
        "File Saved",
        "File Saved",
        "Start"
    ];

    // Delete asks, for one entry and for several.
    let several = "Do you want to delete 2 local history entries?";
    row(cx, 2, Modifiers::default());
    diff!("notes.txt (File Saved) ↔ notes.txt");
    row(cx, 3, more);
    expect(cx, several, "Cancel");
    command(cx, "workbench.action.localHistory.delete");
    draw(cx, "");
    rows![
        "File Restored",
        "Milestone",
        "File Saved",
        "File Saved",
        "Start"
    ];
    expect(cx, several, "Delete");
    command(cx, "workbench.action.localHistory.delete");
    rows!["File Restored", "Milestone", "Start"];
    // Its comparison is closed as well.
    assert_eq!(view.read_with(cx, |app, _| compared(app)), None);

    // As a command with a list, when the keyboard is in the editor.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    command(cx, "workbench.action.localHistory.compareWithFile");
    wait_for!(
        |app: &Workbench, _: &App| app.choices.len() == 3 && app.choices[1].title == "Milestone"
    );
    draw(cx, "local-history-list");
    key(cx, "escape");
    command(cx, "workbench.action.localHistory.revealInOS");
    key(cx, "down");
    key(cx, "enter");
    view.read_with(cx, |app, _| {
        let shown = app.explorer.shown.last().unwrap();
        assert_eq!(fs::read_to_string(shown).unwrap(), "four\n");
    });
    command(cx, "workbench.action.localHistory.rename");
    for _ in 0..2 {
        key(cx, "down");
    }
    key(cx, "enter");
    draw(cx, "");
    typed(cx, |app| &app.query, "Oldest");
    key(cx, "enter");
    rows!["File Restored", "Milestone", "Oldest"];

    // The settings for the number of entries and for files that are not kept.
    set(cx, "workbench.localHistory.maxFileEntries", json!(2));
    pause(cx).await;
    write!(&notes, "five\n");
    rows!["File Saved", "File Restored"];
    set(
        cx,
        "workbench.localHistory.exclude",
        json!({"**/private.txt": true}),
    );
    write!(&base.join("private.txt"), "secret\n");
    wait_for!(
        |app: &Workbench, _: &App| app.timeline.label().as_deref() == Some("private.txt")
            && !app.timeline.loading()
    );
    rows![];
    assert!(view.read_with(cx, |app, _| {
        app.history_texts(&base.join("private.txt"))
            .unwrap()
            .is_empty()
    }));

    // Rows of an extension that have a resource.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&base.join("new.log"), None, w, cx);
        })
        .unwrap();
    rows!["Log new", "Log old"];
    row(cx, 0, more);
    row(cx, 1, more);
    view.read_with(cx, |app, _| assert!(app.timeline.comparable()));
    command(cx, timeline::COMPARE);
    diff!("old.log (Log old) ↔ new.log (Log new)");

    // One of them and an entry. The entry is newer.
    write!(&base.join("new.log"), "newest\n");
    rows!["File Saved", "Before Save", "Log new", "Log old"];
    row(cx, 0, Modifiers::default());
    row(cx, 3, more);
    command(cx, timeline::COMPARE);
    diff!("old.log (Log old) ↔ new.log (File Saved)");
    view.read_with(cx, |app, _| {
        let Some(Tab::Diff(diff, _)) = app.front_tab() else {
            panic!("no comparison");
        };
        assert_eq!(diff.both_texts(), ("old\n", "newest\n"));
    });
    draw(cx, "local-history-row");

    // A file outside of the workspace.
    let outside = tempfile::Builder::new()
        .prefix("outside")
        .tempdir()
        .unwrap();
    let outside = workspace::canonicalize(outside.path()).unwrap();
    let far = outside.join("far.txt");
    fs::write(&far, "before\n").unwrap();
    write!(&far, "after\n");
    rows!["File Saved", "Before Save"];
    draw(cx, "local-history-outside");

    // A window that the user doesn't trust keeps and shows entries, too.
    let trust = |cx: &mut AsyncApp, trusted: bool| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.set_trust(trusted, w, cx))
            .unwrap();
        draw(cx, "");
    };
    trust(cx, false);
    rows!["File Saved", "Before Save"];
    pause(cx).await;
    write!(&far, "far away\n");
    rows!["File Saved", "File Saved"];
    draw(cx, "local-history-restricted");
    trust(cx, true);

    // The files of a deleted folder, but not what looks like a secret.
    let parts = base.join("parts");
    set(cx, "files.enableTrash", json!(false));
    expect(cx, "Permanently delete “parts”?", "Delete Permanently");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.ask_trash(parts.clone(), w, cx))
        .unwrap();
    let kept = |app: &Workbench, name: &str| app.history_texts(&parts.join(name)).unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        !parts.exists()
            && kept(app, "one.txt") == ["one\n"]
            && kept(app, "deep/two.txt") == ["two\n"]
    });
    assert!(view.read_with(cx, |app, _| kept(app, ".env").is_empty()));
    command(cx, local_history::FIND);
    wait_for!(|app: &Workbench, _: &App| {
        ["one.txt", "two.txt", "far.txt"]
            .iter()
            .all(|name| app.choices.iter().any(|choice| choice.title == *name))
    });
    draw(cx, "local-history-files");
    key(cx, "escape");

    // Everything goes after one more question.
    let all = "Do you want to delete all entries of all files in local history?";
    expect(cx, all, "Cancel");
    command(cx, local_history::CLEAR);
    draw(cx, "");
    assert!(cx.update(|cx| answers::done(cx)));
    assert_eq!(
        view.read_with(cx, |app, _| app.history_texts(&notes).unwrap().len()),
        2
    );
    expect(cx, all, "Delete All");
    command(cx, local_history::CLEAR);
    wait_for!(|app: &Workbench, _: &App| {
        [&notes, &far]
            .iter()
            .all(|path| app.history_texts(path).unwrap().is_empty())
    });
    assert!(cx.update(|cx| answers::done(cx)));
    println!(
        "Verified local history in the Timeline and as commands: names, comparisons, contents, restoring, deleting, limits, excluded files, rows of an extension, files outside of the workspace, those of a deleted folder and Restricted Mode."
    );
}
