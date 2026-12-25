//! What is not saved in notebooks, while windows and extension hosts come and
//! go.
use super::files::{newest, press, quiet, told};
use super::*;
use crate::workbench::notebook::Notebook;
use unopened::Why;

const LOST: &str = "Close this window and discard unsaved changes?";
const FAILED: &str =
    "The following editors with unsaved changes could not be saved to the backup location.";
const RESTART: &str = "workbench.action.restartExtensionHost";
const FILE: &str = "plan.gpnb";
const NEW: &str = "Untitled-1.gpnb";

fn books(app: &Workbench) -> impl Iterator<Item = &Notebook> {
    app.tabs.iter().filter_map(|tab| match tab {
        Tab::Notebook(book) => Some(&**book),
        _ => None,
    })
}

fn book<'a>(app: &'a Workbench, title: &str) -> Option<&'a Notebook> {
    books(app).find(|book| book.title == title)
}

fn sketch(cx: &mut AsyncApp, item: &Item, title: &str) -> Vec<String> {
    let look = |app: &Workbench, _: &App| book(app, title).map(Notebook::sketch);
    item.1.read_with(cx, look).unwrap()
}

fn write(cx: &mut AsyncApp, item: &Item, title: &str, cell: usize, text: &'static str) {
    with(cx, item, |app, w, cx| {
        let doc = book(app, title).unwrap().texts().nth(cell).unwrap();
        let editor = doc.editor.clone();
        editor.update(cx, |editor, cx| editor.replace_all(text, w, cx));
    });
    draw(cx, item, "");
}

/// The host has written all that is not saved.
async fn drafted(cx: &mut AsyncApp, item: &Item, title: &str) {
    settled(cx, "the draft", |cx| {
        let tabs = &item.1.read(cx).tabs;
        tabs.iter()
            .any(|tab| tab.title() == title && tab.is_drafted())
    })
    .await;
}

/// These notebooks are open, and those with a mark have changes.
async fn shows(cx: &mut AsyncApp, item: &Item, expected: &[&str]) {
    let list = |app: &Workbench| {
        let mark = |book: &Notebook| if book.dirty { "*" } else { "" };
        let titles = books(app).map(|book| format!("{}{}", mark(book), book.title));
        let mut titles: Vec<_> = titles.collect();
        titles.sort();
        titles
    };
    for _ in 0..200 {
        draw(cx, item, "");
        if item.1.read_with(cx, |app, _| list(app) == expected) {
            return;
        }
        let pause = Duration::from_millis(50);
        cx.background_executor().timer(pause).await;
    }
    let found = item.1.read_with(cx, |app, _| {
        let titles: Vec<_> = app.tabs.iter().map(|tab| tab.title().to_owned()).collect();
        (list(app), titles, app.toast.clone())
    });
    panic!("{found:?} is not {expected:?}");
}

fn drafts(cx: &mut AsyncApp, item: &Item) -> usize {
    item.1.read_with(cx, |app, _| {
        app.session.as_ref().unwrap().kept_notebooks().len()
    })
}

/// The window has another workbench with the same folder.
async fn renewed(cx: &mut AsyncApp, old: gpui::WeakEntity<Workbench>) -> Item {
    settled(cx, "the next workbench", |cx| {
        let items = items(cx);
        old.upgrade().is_none() && items.len() == 1 && items[0].1.read(cx).session.is_some()
    })
    .await;
    count(cx, 1, "the window").await.remove(0)
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let folder = workspace::canonicalize(tmp).unwrap().join("project");
    fs::create_dir_all(&folder).unwrap();
    let path = folder.join(FILE);
    let cells = ["one", "two", "three"].map(|text| json!({"language":"plaintext", "text":text}));
    let disk = json!({"cells": cells.as_slice()}).to_string();
    fs::write(&path, &disk).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let launch = |extensions: Vec<PathBuf>| Launch {
        project: workspace::Project::open(vec![folder.clone()]).unwrap(),
        files: vec![],
        extensions,
        disable_extensions: false,
    };
    let reads = || vec![here.join("examples/notebook-extension")];
    let first = launch(reads());
    cx.update(|cx| start(first, Default::default(), false, None, cx));
    let mut item = count(cx, 1, "the first window").await.remove(0);
    settled(cx, "the host", |cx| {
        let app = item.1.read(cx);
        app.session.is_some() && app.host.is_some()
    })
    .await;
    with(cx, &item, |app, w, cx| app.open_notebook(&path, w, cx));
    shows(cx, &item, &[FILE]).await;
    with(cx, &item, |app, _, _| {
        app.send(json!({"type":"notebook", "op":"new", "viewType":"gpui.text-notebook"}));
    });
    shows(cx, &item, &[NEW, FILE]).await;

    // The host writes what is new a moment after each change. The files of the
    // user stay as they are.
    command(cx, &item, "notebook.cell.insertCodeCellBelow");
    write(cx, &item, NEW, 0, "a new notebook");
    drafted(cx, &item, NEW).await;
    with(cx, &item, |app, w, cx| {
        app.activate(app.notebook_index(&path).unwrap(), w, cx);
    });
    command(cx, &item, "notebook.cell.moveDown");
    write(cx, &item, FILE, 1, "one more");
    command(cx, &item, "notebook.cell.execute");
    settled(cx, "the output", |cx| {
        let app = item.1.read(cx);
        book(app, FILE).unwrap().sketch()[1].ends_with("=ONE MORE")
    })
    .await;
    drafted(cx, &item, FILE).await;
    assert_eq!(drafts(cx, &item), 2);
    assert_eq!(fs::read_to_string(&path).unwrap(), disk);
    draw(cx, &item, "notebook-drafts-before");

    // A window that starts again does not ask, but waits for the last change.
    write(cx, &item, FILE, 0, "two too");
    let before = sketch(cx, &item, FILE);
    assert!(before[1].contains("one more") && before[1].ends_with("=ONE MORE"));
    let old = item.1.downgrade();
    command(cx, &item, RELOAD);
    assert!(item.1.read_with(cx, |app, _| app.session.is_some()));
    drop(item);
    item = renewed(cx, old).await;
    shows(cx, &item, &["*Untitled-1.gpnb", "*plan.gpnb"]).await;
    let texts = |lines: Vec<String>| -> Vec<String> {
        let text = |line: String| line.trim_start_matches(['>', ' ']).to_owned();
        lines.into_iter().map(text).collect()
    };
    let before = texts(before);
    assert_eq!(texts(sketch(cx, &item, FILE)), before);
    assert_eq!(texts(sketch(cx, &item, NEW)), ["code a new notebook"]);
    draw(cx, &item, "notebook-drafts-after");

    // Another extension host shows them again too.
    let id = with(cx, &item, |app, _, _| book(app, FILE).unwrap().id.clone());
    command(cx, &item, RESTART);
    settled(cx, "another host", |cx| {
        book(item.1.read(cx), FILE).is_none_or(|book| book.id != id)
    })
    .await;
    shows(cx, &item, &["*Untitled-1.gpnb", "*plan.gpnb"]).await;
    assert_eq!(texts(sketch(cx, &item, FILE)), before);

    // They also survive the end of the app. Without the extension a page keeps
    // their place.
    command(cx, &item, QUIT);
    drop(item);
    restart(cx, false, launch(vec![])).await;
    item = count(cx, 1, "the window without the extension")
        .await
        .remove(0);
    let page = |app: &Workbench, title: &str| {
        let mut pages = app.tabs.iter().filter_map(|tab| match tab {
            Tab::Unopened(page) if page.title == title => Some(page),
            _ => None,
        });
        let page = pages.next()?;
        let buttons = page.buttons().into_iter().map(|(text, _)| text);
        matches!(page.why, Why::Notebook(Some(_))).then(|| (page.id, buttons.collect::<Vec<_>>()))
    };
    settled(cx, "the pages", |cx| {
        let app = item.1.read(cx);
        page(app, FILE).is_some() && page(app, NEW).is_some()
    })
    .await;
    let (file, new) = item.1.read_with(cx, |app, _| {
        (page(app, FILE).unwrap(), page(app, NEW).unwrap())
    });
    assert_eq!(
        file.1,
        ["Open in Text Editor", "Try Again", "Discard Changes"]
    );
    assert_eq!(new.1, ["Try Again", "Discard Changes"]);
    draw(cx, &item, "notebook-drafts-page");
    expect(
        cx,
        &[(
            "Discard the unsaved changes in Untitled-1.gpnb?",
            "Discard Changes",
        )],
    );
    with(cx, &item, |app, w, cx| {
        app.page_button(new.0, unopened::Step::Discard, w, cx);
    });
    settled(cx, "the answer", asked).await;
    settled(cx, "the closed page", |cx| {
        let tabs = &item.1.read(cx).tabs;
        !tabs.iter().any(|tab| tab.title() == NEW)
    })
    .await;
    assert_eq!(drafts(cx, &item), 1);
    command(cx, &item, QUIT);
    drop(item);

    // Another program changes the file in the meantime.
    fs::write(&path, r#"{"cells":[]}"#).unwrap();
    restart(cx, false, launch(reads())).await;
    item = count(cx, 1, "the window with the extension")
        .await
        .remove(0);
    shows(cx, &item, &["*plan.gpnb"]).await;
    assert_eq!(texts(sketch(cx, &item, FILE)), before);
    command(cx, &item, "save");
    told(cx, &item, "Failed to save 'plan.gpnb': The content").await;
    let (_, buttons, _) = item.1.read_with(cx, |app, _| newest(app).unwrap());
    assert_eq!(buttons, ["Overwrite", "Revert"]);
    draw(cx, &item, "notebook-drafts-conflict");
    press(cx, &item, "Overwrite");
    shows(cx, &item, &["plan.gpnb"]).await;
    quiet(cx, &item).await;
    assert!(fs::read_to_string(&path).unwrap().contains("two too"));
    settled(cx, "no draft", |cx| {
        let app = item.1.read(cx);
        app.session.as_ref().unwrap().kept_notebooks().is_empty()
    })
    .await;

    // The file wins if the user wants that.
    write(cx, &item, FILE, 2, "nobody wants this");
    drafted(cx, &item, FILE).await;
    expect(
        cx,
        &[("Revert plan.gpnb to the version on disk?", "Revert")],
    );
    command(cx, &item, "revert");
    settled(cx, "the question", asked).await;
    shows(cx, &item, &["plan.gpnb"]).await;
    assert_eq!(texts(sketch(cx, &item, FILE)), before);

    // Too much for a file of the session.
    configure(cx, json!({"notebook.backup.sizeLimit": 1}));
    settled(cx, "the limit", |cx| {
        item.1
            .read(cx)
            .settings
            .get("notebook.backup.sizeLimit", "")
            == 1
    })
    .await;
    let long: &'static str = Box::leak("long ".repeat(300).into_boxed_str());
    write(cx, &item, FILE, 2, long);
    command(cx, &item, "notebook.focusBottom");
    // The host looks at the file with the settings later than the window, so
    // the first output may still be written.
    let refused = |cx: &App| {
        let mut lines = item.1.read(cx).output.iter();
        lines.any(|line| line.contains("Notebook too large to backup"))
    };
    for _ in 0..100 {
        command(cx, &item, "notebook.cell.execute");
        let pause = Duration::from_millis(100);
        cx.background_executor().timer(pause).await;
        if cx.update(|cx| refused(cx)) {
            break;
        }
    }
    settled(cx, "the limit of the host", refused).await;
    settled(cx, "the long output", |cx| {
        let app = item.1.read(cx);
        book(app, FILE).unwrap().sketch()[2].contains("=LONG")
    })
    .await;
    expect(cx, &[(FAILED, "OK")]);
    command(cx, &item, RELOAD);
    settled(cx, "the refusal", asked).await;
    count(cx, 1, "the same window").await;
    shows(cx, &item, &["*plan.gpnb"]).await;
    draw(cx, &item, "notebook-drafts-large");

    // Without hot exit, closing asks and leaves nothing behind.
    configure(cx, json!({"files.hotExit": "off"}));
    settled(cx, "no hot exit", |cx| {
        item.1.read(cx).settings.get("files.hotExit", "") == "off"
    })
    .await;
    write(cx, &item, FILE, 0, "lost");
    drafted(cx, &item, FILE).await;
    let store = item.1.read_with(cx, |app, _| app.session.clone().unwrap());
    expect(cx, &[(LOST, "Discard Changes")]);
    command(cx, &item, QUIT);
    drop(item);
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;
    expect(cx, &[]);
    assert!(store.kept_notebooks().is_empty());
    println!(
        "Verified unsaved notebooks after a reload, another extension host and a restart, a page without their extension, a conflict, a revert, a limit and windows without hot exit."
    );
}
