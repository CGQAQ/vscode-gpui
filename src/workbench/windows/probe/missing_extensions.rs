//! An extension that needs one that isn't here, and an output of a notebook
//! that nothing here can show. Both lead to what helps.
use super::*;
use crate::{
    installed,
    workbench::{
        profiles::Ask,
        smoke::signed_registry::{self, Release, archive},
    },
};
use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, Pixels, PlatformInput};

const RUNS: &str = "The tool runs";
const TOOL: &str = "const v = require('vscode');
exports.activate = () => {
    if (!v.extensions.getExtension('other.base').isActive) throw new Error('Too early');
    v.window.setStatusBarMessage('The tool runs');
};
";
const PLOT: &str = "application/vnd.plotly.v1+json";

fn package(name: &str) -> Vec<u8> {
    let mut about = json!({
        "publisher": "local", "name": name, "displayName": format!("The {name}"),
        "version": "1.0.0", "engines": {"vscode": "*"}, "main": "./main.js",
    });
    let mut code = "exports.activate = () => {};";
    match name {
        "tool" => {
            about["extensionDependencies"] = json!(["other.base"]);
            about["activationEvents"] = json!(["onStartupFinished"]);
            code = TOOL;
        }
        _ => about["publisher"] = json!("other"),
    }
    let about = serde_json::to_vec(&about).unwrap();
    archive(&[
        ("extension/package.json", &about),
        ("extension/main.js", code.as_bytes()),
    ])
}

fn click(cx: &mut AsyncApp, item: &Item, position: gpui::Point<Pixels>) {
    let click = |_, w: &mut Window, cx: &mut App| {
        let (button, click_count) = (MouseButton::Left, 1);
        let moved = gpui::MouseMoveEvent {
            position,
            ..Default::default()
        };
        w.dispatch_event(PlatformInput::MouseMove(moved), cx);
        w.draw(cx).clear(cx);
        let down = MouseDownEvent {
            button,
            position,
            click_count,
            ..Default::default()
        };
        w.dispatch_event(PlatformInput::MouseDown(down), cx);
        let up = MouseUpEvent {
            button,
            position,
            click_count,
            ..Default::default()
        };
        w.dispatch_event(PlatformInput::MouseUp(up), cx);
    };
    item.0.update(cx, click).unwrap();
}

fn book(app: &Workbench) -> Option<&notebook::Notebook> {
    match app.tabs.get(app.active)? {
        Tab::Notebook(book) => Some(book),
        _ => None,
    }
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let desk = base.join("desk");
    fs::create_dir_all(&desk).unwrap();
    let output = |data: Value| json!({"output_type": "display_data", "metadata": {}, "data": data});
    let cell = |outputs: Value| {
        json!({
            "cell_type": "code", "execution_count": 1, "metadata": {}, "source": ["draw()"],
            "outputs": outputs,
        })
    };
    let cells = [
        cell(json!([output(json!({(PLOT): {"data": []}}))])),
        // Text is there as well, so this one is no riddle.
        cell(json!([output(
            json!({(PLOT): {"data": []}, "text/plain": ["Figure()"]})
        )])),
    ];
    let text = json!({"cells": cells, "metadata": {}, "nbformat": 4, "nbformat_minor": 5});
    let plot = desk.join("plot.ipynb");
    fs::write(&plot, text.to_string()).unwrap();
    let own = installed::for_workspace(&desk).unwrap();
    let file = base.join("tool.vsix");
    fs::write(&file, package("tool")).unwrap();
    installed::stage(&file, &own).unwrap().install().unwrap();
    crate::registry::mock_requests(|url| {
        if url.path().ends_with("/search") {
            return json!({"offset": 0, "totalSize": 0, "extensions": []})
                .to_string()
                .into();
        }
        let releases = |publisher: &str, name: &str| {
            assert_eq!((publisher, name), ("other", "base"));
            vec![Release::old("1.0.0")]
        };
        signed_registry::answer(url, releases, |_, name, _| package(name))
    });
    let launch = Launch {
        project: workspace::Project::open(vec![desk]).unwrap(),
        ..Launch::empty(false)
    };
    cx.update(|cx| start(launch, Ask::Usual, true, None, cx));
    let item = count(cx, 1, "the window").await.remove(0);

    // The message names both, and has a button.
    let notice = |app: &Workbench| {
        let mut all = app.notices.list.items().iter();
        let found = all.find(|notice| notice.text.shown.starts_with("Cannot activate"));
        found.map(|notice| {
            (
                notice.id,
                notice.text.shown.to_string(),
                notice.buttons.len(),
            )
        })
    };
    settled(cx, "the message", |cx| notice(item.1.read(cx)).is_some()).await;
    let (id, text, buttons) = item.1.read_with(cx, |app, _| notice(app)).unwrap();
    assert_eq!(
        text,
        "Cannot activate the 'The tool' extension because it depends on the 'base' extension from 'other', which is not installed. Would you like to install the extension and reload the window?"
    );
    assert_eq!(buttons, 1);
    draw(cx, &item, "missing-extension");

    // It installs the other one after the usual questions, and reloads.
    let list = [
        (
            "Look up the missing extensions?",
            "Check and Download for Review",
        ),
        (
            "Trust and install other.base 1.0.0?",
            "Install for Workspace",
        ),
    ];
    expect(cx, &list);
    let old = item.1.downgrade();
    with(cx, &item, |app, w, cx| app.press_notice(id, 0, w, cx));
    drop(item);
    settled(cx, "the reload", |_| old.upgrade().is_none()).await;
    let item = count(cx, 1, "the window after the reload").await.remove(0);
    settled(cx, "the extension", |cx| {
        let mut status = item.1.read(cx).status.iter();
        status.any(|item| item.entry.text == RUNS)
    })
    .await;
    assert!(item.1.read_with(cx, |app, _| notice(app).is_none()));

    // An output that nothing can show says so, and has a link to a search.
    with(cx, &item, |app, w, cx| app.open_notebook(&plot, w, cx));
    settled(cx, "the notebook", |cx| {
        book(item.1.read(cx)).is_some_and(|book| book.cell_handle(1).is_some())
    })
    .await;
    draw(cx, &item, "missing-renderer");
    let link = item.1.read_with(cx, |app, _| {
        let book = book(app).unwrap();
        let says = format!(
            "text: No renderer could be found for mimetype \"{PLOT}\", but one might be available on the Marketplace."
        );
        assert_eq!(book.parts_of(0, app), [says]);
        assert_eq!(book.parts_of(1, app), ["text: Figure(), choices"]);
        assert!(book.link_of("renderers", 1).is_none());
        book.link_of("renderers", 0)
    });
    click(cx, &item, link.expect("a link to a search").center());
    let query = format!("@tag:notebookRenderer {PLOT}");
    settled(cx, "the search", |cx| {
        let app = item.1.read(cx);
        app.gallery.query.read(cx).value() == *query && !app.gallery.searching
    })
    .await;
    draw(cx, &item, "missing-renderer-search");
    println!(
        "Verified help for what is missing: an extension that needs another one starts after its installation and a reload, and an output without a renderer leads to a search."
    );
}
