//! Files that can't be shown as text: missing ones, folders, large and binary
//! files, and other encodings. Undo steps that come back with a file.
use super::*;
use crate::workbench::unopened::Why;
use gpui::AsyncApp;

const LIMIT: &str = "workbench.editorLargeFileConfirmation";
const BINARY: &str = "workbench.editor.defaultBinaryEditor";
const UNDO: &str = "files.restoreUndoStack";

pub(super) fn launch(root: &Path) -> Launch {
    let extension = root.with_file_name("unopened-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"blobs","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"customEditors":[{"viewType":"blobs.view","displayName":"Blob View",
        "selector":[{"filenamePattern":"*.blob"}],"priority":"option"}]}}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { window } = require('vscode');
exports.activate = context => context.subscriptions.push(
  window.registerCustomEditorProvider('blobs.view', {
    openCustomDocument: uri => ({ uri, dispose() {} }),
    resolveCustomEditor(document, panel) { panel.webview.html = '<p>Blob</p>'; },
  }));
",
    )
    .unwrap();
    for (name, bytes) in [
        ("photo.raw", &b"PK\x03\x04\0\0binary\r\nlines"[..]),
        ("other.raw", b"\0\x01\x02"),
        ("one.blob", b"\0one"),
        ("two.blob", b"\0two"),
        ("latin.txt", b"caf\xe9\n"),
        ("notes.txt", b"first\n"),
        ("large.txt", &b"0123456789abcde\n".repeat(80_000)),
    ] {
        fs::write(root.join(name), bytes).unwrap();
    }
    fs::create_dir(root.join("inside")).unwrap();
    fs::write(root.join("inside/leaf.txt"), "leaf\n").unwrap();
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
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = root.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
        path
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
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
    };
    let page = |app: &Workbench| match app.tabs.get(app.active) {
        Some(Tab::Unopened(page)) => Some((page.path.clone(), page.why.clone())),
        _ => None,
    };
    let text = |app: &Workbench| {
        let doc = app.tabs.get(app.active).and_then(Tab::doc);
        doc.map(|doc| (doc.title.clone(), doc.text.to_string()))
    };
    let buttons = |cx: &mut AsyncApp, picture: &str| {
        view.read_with(cx, |app, _| app.unopened.buttons.borrow_mut().clear());
        draw(cx, picture);
        view.read_with(cx, |app, _| {
            let buttons = app.unopened.buttons.borrow();
            buttons.keys().copied().collect::<Vec<_>>()
        })
    };
    let press = |cx: &mut AsyncApp, name: &str| {
        buttons(cx, "");
        let at = view.read_with(cx, |app, _| {
            let buttons = app.unopened.buttons.borrow();
            let button = buttons
                .get(name)
                .unwrap_or_else(|| panic!("{name}: {:?}", page(app)));
            button.center()
        });
        click(cx, f32::from(at.x), f32::from(at.y));
        draw(cx, "");
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.blobs"));
    let tabs = view.read_with(cx, |app, _| app.tabs.len());

    // A missing file opens as soon as something creates it.
    let gone = open(cx, "gone.txt");
    let missing = (gone.clone(), Why::Missing { create: true });
    view.read_with(cx, |app, _| assert_eq!(page(app), Some(missing)));
    assert_eq!(buttons(cx, "unopened-missing"), ["Create File"]);
    fs::write(&gone, "back\n").unwrap();
    wait_for!(|app: &Workbench, _: &App| text(app) == Some(("gone.txt".into(), "back\n".into())));
    view.read_with(cx, |app, _| assert_eq!(app.tabs.len(), tabs + 1));
    let idea = open(cx, "new/idea.txt");
    press(cx, "Create File");
    wait_for!(|app: &Workbench, _: &App| text(app) == Some(("idea.txt".into(), String::new())));
    assert_eq!(fs::read(&idea).unwrap(), b"");

    // A folder can be shown in Explorer.
    let folder = open(cx, "inside");
    let names = buttons(cx, "unopened-folder");
    assert_eq!(names, ["Open Folder", "Reveal Folder"]);
    press(cx, "Reveal Folder");
    view.read_with(cx, |app, _| {
        assert_eq!(app.explorer.selection.cursor.as_ref(), Some(&folder));
    });

    // Large files ask first.
    set(cx, LIMIT, json!(1));
    open(cx, "large.txt");
    wait_for!(
        |app: &Workbench, _: &App| page(app).is_some_and(|(_, why)| {
            matches!(
                why,
                Why::Large {
                    size: 1_280_000,
                    asks: true
                }
            )
        })
    );
    let names = buttons(cx, "unopened-large");
    assert_eq!(names, ["Configure Limit", "Open Anyway"]);
    press(cx, "Configure Limit");
    wait_for!(
        |app: &Workbench, cx: &App| matches!(app.tabs.get(app.active),
        Some(Tab::Settings(page)) if page.filter.read(cx).value() == LIMIT)
    );
    run(cx, "close");
    open(cx, "large.txt");
    wait_for!(|app: &Workbench, _: &App| page(app).is_some());
    press(cx, "Open Anyway");
    wait_for!(|app: &Workbench, _: &App| text(app)
        .is_some_and(|(name, text)| name == "large.txt" && text.len() == 1_280_000));
    run(cx, "close");
    set(cx, LIMIT, Value::Null);

    // Binary files are shown as text that can't change, or in an editor of an
    // extension.
    let photo = open(cx, "photo.raw");
    wait_for!(|app: &Workbench, _: &App| page(app).is_some_and(|(_, why)| why == Why::Binary));
    assert_eq!(buttons(cx, "unopened-binary"), ["Open Anyway"]);
    press(cx, "Open Anyway");
    let shown = |app: &Workbench, cx: &App| match app.tabs.get(app.active) {
        Some(Tab::Unopened(page)) => {
            let editor = page.editor.as_ref()?;
            Some((page.title.clone(), editor.read(cx).value().to_string()))
        }
        _ => None,
    };
    let bytes = "PK\u{3}\u{4}\u{2400}\u{2400}binary\nlines";
    let photo_text = Some(("photo.raw".to_owned(), bytes.to_owned()));
    wait_for!(|app: &Workbench, cx: &App| shown(app, cx) == photo_text);
    draw(cx, "unopened-text");
    key(cx, "x");
    key(cx, "cmd-s");
    view.read_with(cx, |app, cx| assert_eq!(shown(app, cx), photo_text));
    assert_eq!(fs::read(&photo).unwrap(), b"PK\x03\x04\0\0binary\r\nlines");
    let custom = |app: &Workbench, name: &str| {
        matches!(app.tabs.get(app.active), Some(Tab::Custom(editor))
            if editor.path == root.join(name))
    };
    let blob = open(cx, "one.blob");
    wait_for!(|app: &Workbench, _: &App| page(app) == Some((blob.clone(), Why::Binary)));
    let count = view.read_with(cx, |app, _| app.tabs.len());
    press(cx, "Open Anyway");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "unopened-choice");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| custom(app, "one.blob"));
    view.read_with(cx, |app, _| assert_eq!(app.tabs.len(), count));
    set(cx, BINARY, json!("blobs.view"));
    open(cx, "two.blob");
    wait_for!(|app: &Workbench, _: &App| custom(app, "two.blob"));
    set(cx, BINARY, json!("default"));
    open(cx, "other.raw");
    wait_for!(
        |app: &Workbench, cx: &App| shown(app, cx).is_some_and(|(name, _)| name == "other.raw")
    );
    set(cx, BINARY, Value::Null);

    // Another encoding opens the file as an ordinary editor.
    open(cx, "latin.txt");
    wait_for!(|app: &Workbench, _: &App| page(app).is_some_and(|(_, why)| why == Why::Encoding));
    press(cx, "Choose Encoding");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    for letter in ["i", "s", "o", "8", "8", "5", "9", "1"] {
        key(cx, letter);
    }
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| text(app) == Some(("latin.txt".into(), "café\n".into())));

    // Undo works after a file was closed, unless the setting says no.
    let notes = open(cx, "notes.txt");
    for (kept, after) in [(true, "first\n"), (false, "second\n")] {
        set(cx, UNDO, json!(kept));
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[app.active].editor().unwrap().clone();
                editor.update(cx, |state, cx| state.replace_all("second\n", w, cx));
            })
            .unwrap();
        run(cx, "save");
        wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
        assert_eq!(fs::read_to_string(&notes).unwrap().trim(), "second");
        run(cx, "close");
        view.read_with(cx, |app, _| assert!(app.index(&notes).is_none()));
        open(cx, "notes.txt");
        draw(cx, "");
        key(cx, "cmd-z");
        wait_for!(|app: &Workbench, _: &App| text(app) == Some(("notes.txt".into(), after.into())));
    }
    println!(
        "Verified pages for missing, large and binary files, folders and other encodings, their buttons and settings, and undo steps of a file that was closed."
    );
}
