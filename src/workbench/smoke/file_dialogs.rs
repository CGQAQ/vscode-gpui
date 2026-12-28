//! The list that replaces the file dialogs of the system, "New File…", and
//! comparisons of documents that have no file.
use super::*;
use crate::workbench::{comparing, new_file, output};
use gpui::AsyncApp;

const SIMPLE: &str = "files.simpleDialog.enable";
/// The button beside the title of the dialog.
const EYE: (f32, f32) = (872., 26.);

pub(super) fn launch(root: &Path) -> Launch {
    let extension = root.with_file_name("pages-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"pages","displayName":"Page Tools","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"commands":[{"command":"pages.new","title":"Create a New Page","shortTitle":"Page"},
        {"command":"pages.hidden","title":"Hidden"}],
        "menus":{"file/newFile":[{"command":"pages.new","group":"file"},
        {"command":"pages.hidden","group":"file","when":"never"}]}}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, window, workspace } = require('vscode');
exports.activate = context => context.subscriptions.push(
  commands.registerCommand('pages.new', async () => {
    const [file] = await window.showOpenDialog({ title: 'Choose a Template', openLabel: 'Use' }) ?? [];
    if (file) await window.showTextDocument(await workspace.openTextDocument(file));
    require('fs').writeFileSync(__dirname + '/done', '');
  }));
",
    )
    .unwrap();
    for folder in ["inside/deeper", ".secret"] {
        fs::create_dir_all(root.join(folder)).unwrap();
    }
    for (name, text) in [
        ("notes.txt", "notes\n"),
        ("other.txt", "other\n"),
        ("inside/leaf.txt", "leaf\n"),
    ] {
        fs::write(root.join(name), text).unwrap();
    }
    let mut launch = Launch::from_args([root.as_os_str().to_owned()]).unwrap();
    launch.extensions = vec![extension];
    launch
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
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let root = &workspace::canonicalize(root).unwrap();
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let write = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.query
                    .update(cx, |query, cx| query.replace(text.to_owned(), w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    // The text after the folder of the workspace, and the names below it.
    let dialog = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let Some(Picker::Path(dialog)) = &app.picker else {
                panic!("no dialog is open");
            };
            let text = app.query.read(cx).value().replace('\\', "/");
            let start = root.to_string_lossy().replace('\\', "/");
            let rest = text[start.len()..].to_owned();
            assert!(text.to_lowercase().starts_with(&start.to_lowercase()));
            let names: Vec<_> = dialog.rows.iter().map(|row| row.name.clone()).collect();
            (rest, names.join(" "))
        })
    };
    let open = |app: &Workbench| matches!(app.picker, Some(Picker::Path(_)));
    let text = |app: &Workbench| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        doc.map(|doc| (doc.title.clone(), doc.text.to_string()))
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.pages"));
    view.update(cx, |app, cx| {
        app.write_preference(false, SIMPLE, json!(true), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    let notes = root.join("notes.txt");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&notes, None, w, cx))
        .unwrap();
    draw(cx, "");

    // Save As starts with the name of the file, and typing replaces it.
    run(cx, "saveAs");
    wait_for!(|app: &Workbench, _: &App| open(app));
    draw(cx, "");
    assert_eq!(
        dialog(cx),
        (
            "/notes.txt".into(),
            ".. .secret inside src Cargo.toml notes.txt other.txt".into()
        )
    );
    write(cx, "copy");
    draw(cx, "file-dialog-save");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| text(app) == Some(("copy.txt".into(), "notes\n".into())));
    assert_eq!(fs::read(root.join("copy.txt")).unwrap(), b"notes\n");

    // An existing file needs a second answer.
    run(cx, "saveAs");
    wait_for!(|app: &Workbench, _: &App| open(app));
    draw(cx, "");
    write(cx, "other");
    key(cx, "enter");
    draw(cx, "file-dialog-question");
    let asks = |app: &Workbench| matches!(&app.picker, Some(Picker::Path(dialog)) if dialog.question.is_some());
    view.read_with(cx, |app, _| assert!(asks(app)));
    key(cx, "escape");
    view.read_with(cx, |app, _| assert!(open(app) && !asks(app)));
    assert_eq!(fs::read(root.join("other.txt")).unwrap(), b"other\n");
    key(cx, "enter");
    draw(cx, "");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| text(app).is_some_and(|(name, _)| name == "other.txt"));
    assert_eq!(fs::read(root.join("other.txt")).unwrap(), b"notes\n");

    // Typed names and arrow keys lead through folders.
    run(cx, "open");
    wait_for!(|app: &Workbench, _: &App| open(app));
    draw(cx, "");
    write(cx, "ins");
    draw(cx, "file-dialog-open");
    key(cx, "enter");
    draw(cx, "");
    assert_eq!(dialog(cx), ("/inside/".into(), ".. deeper leaf.txt".into()));
    key(cx, "up");
    draw(cx, "");
    assert_eq!(dialog(cx).0, "/inside/leaf.txt");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| text(app) == Some(("leaf.txt".into(), "leaf\n".into())));

    // The eye hides names that start with a dot. Escape closes the dialog.
    run(cx, "open");
    wait_for!(|app: &Workbench, _: &App| open(app));
    draw(cx, "");
    write(cx, "../");
    draw(cx, "");
    assert!(dialog(cx).1.contains(".secret"));
    click(cx, EYE.0, EYE.1);
    draw(cx, "file-dialog-dots");
    assert!(!dialog(cx).1.contains(".secret"));
    write(cx, "nowhere/");
    draw(cx, "file-dialog-error");
    let error = view.read_with(cx, |app, _| match &app.picker {
        Some(Picker::Path(dialog)) => dialog.error.clone(),
        _ => None,
    });
    assert!(error.unwrap().contains("does not exist"));
    key(cx, "escape");
    view.read_with(cx, |app, _| assert!(app.picker.is_none()));

    // A log comes from this list too, and goes to a new file.
    run(cx, output::IMPORT);
    wait_for!(|app: &Workbench, _: &App| open(app));
    draw(cx, "");
    assert_eq!(dialog(cx).0, "/");
    write(cx, "notes.txt");
    key(cx, "enter");
    let shown = |app: &Workbench| app.channels.shown().label == "notes.txt";
    wait_for!(|app: &Workbench, _: &App| shown(app));
    run(cx, output::SAVE);
    wait_for!(|app: &Workbench, _: &App| open(app));
    draw(cx, "file-dialog-log");
    assert_eq!(dialog(cx).0, "/notes.txt.log");
    key(cx, "enter");
    let log = root.join("notes.txt.log");
    wait_for!(|_: &Workbench, _: &App| fs::read(&log).is_ok_and(|text| text == b"notes\n"));

    // New File lists what extensions offer, and creates typed names.
    run(cx, new_file::LIST);
    draw(cx, "new-file");
    let rows = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let rows = app.choices.iter();
            rows.map(|row| (row.title.clone(), row.detail.clone()))
                .collect::<Vec<_>>()
        })
    };
    let own = ("Text File".into(), "Built-In".into());
    assert_eq!(rows(cx), [own, ("Page".into(), "Page Tools".into())]);
    key(cx, "down");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| open(app));
    draw(cx, "file-dialog-extension");
    write(cx, "leaf.txt");
    key(cx, "enter");
    // The extension opens the file in two steps. Both come before the next one.
    let done = root.with_file_name("pages-extension").join("done");
    wait_for!(|_: &Workbench, _: &App| done.exists());
    run(cx, new_file::LIST);
    write(cx, "idea.md");
    draw(cx, "new-file-name");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| open(app));
    draw(cx, "new-file-place");
    assert_eq!(dialog(cx).0, "/inside/idea.md");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| text(app) == Some(("idea.md".into(), String::new())));
    assert_eq!(fs::read(root.join("inside/idea.md")).unwrap(), b"");

    // Two new documents and their comparison, which follows what is typed.
    run(cx, comparing::UNTITLED);
    let diff = |app: &Workbench| {
        app.tabs.iter().find_map(|tab| match tab {
            Tab::Diff(diff, _) => Some((diff.title.clone(), diff.shown().changes)),
            _ => None,
        })
    };
    wait_for!(|app: &Workbench, _: &App| diff(app).is_some_and(|(_, changes)| changes == 0));
    draw(cx, "");
    for letter in ["o", "n", "e"] {
        key(cx, letter);
    }
    wait_for!(|app: &Workbench, _: &App| diff(app).is_some_and(|(_, changes)| changes == 1));
    run(cx, "next");
    for letter in ["t", "w", "o"] {
        key(cx, letter);
    }
    draw(cx, "");
    cx.background_executor()
        .timer(Duration::from_millis(400))
        .await;
    draw(cx, "compare-new-files");
    view.read_with(cx, |app, _| {
        let (title, changes) = diff(app).unwrap();
        assert!(title.starts_with("Untitled-") && title.contains(" ↔ Untitled-"));
        assert_eq!(changes, 1);
        assert_eq!(text(app).unwrap().1, "two");
    });
    println!(
        "Verified the simple file dialog with its questions, messages, dot files and logs, New File entries of an extension and typed names, and a comparison of two new documents that follows the typing."
    );
}
