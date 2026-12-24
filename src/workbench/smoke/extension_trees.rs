//! Trees and entries of the status bar of extensions: tooltips with links and
//! icons, boxes, messages above the rows, and progress at a view.
use super::*;
use gpui::{AnyWindowHandle, AsyncApp, Modifiers, MouseMoveEvent, PlatformInput, point};
use list_commands::{List, ROW};

const LIST: &str = "grove.list";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("grove");
    fs::create_dir_all(base.join("src")).unwrap();
    fs::write(base.join("src/tree.js"), "leaves();\n").unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/tree-state-fixture"),
        ],
    }
}

fn tree(app: &Workbench) -> Option<&host::Tree> {
    let mut trees = app.trees.iter().map(|(tree, _)| tree);
    trees.find(|tree| tree.id == LIST)
}

fn labels(app: &Workbench) -> Vec<&str> {
    let rows = tree(app).map_or(&[][..], |tree| &tree.rows);
    rows.iter().map(|row| row.label.as_str()).collect()
}

fn boxes(app: &Workbench) -> Vec<bool> {
    let rows = tree(app).map_or(&[][..], |tree| &tree.rows);
    rows.iter().filter_map(|row| row.checked).collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
    window: AnyWindowHandle,
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let act = |cx: &mut AsyncApp, name: &str| {
        view.read_with(cx, |app, _| app.execute(&format!("grove.{name}")));
    };
    let hover = |cx: &mut AsyncApp, x: f32, y: f32| {
        let event = MouseMoveEvent {
            position: point(px(x), px(y)),
            ..Default::default()
        };
        window
            .update(cx, |_, w, cx| {
                w.dispatch_event(PlatformInput::MouseMove(event), cx)
            })
            .unwrap();
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.grove"));
    view.read_with(cx, |app, _| app.execute("grove.list.focus"));
    wait_for!(|app: &Workbench, _: &App| labels(app).len() == 7);
    draw(cx, "extension-tree");

    // A click on a box, whose rows follow.
    let row_at = |cx: &mut AsyncApp, row: usize, x: f32| {
        let origin = view.read_with(cx, |app, _| {
            let ix = app.trees.iter().position(|(tree, _)| tree.id == LIST);
            let handle = app.scroll_of(List::Tree(ix.unwrap())).unwrap().0.borrow();
            handle.base_handle.bounds().origin
        });
        let y = f32::from(origin.y) + (row as f32 + 0.5) * ROW;
        (f32::from(origin.x) + x, y)
    };
    let (x, y) = row_at(cx, 0, 34.);
    click(cx, x, y, 1, Modifiers::none());
    wait_for!(|app: &Workbench, _: &App| boxes(app) == [true; 3]);
    draw(cx, "extension-tree-boxes");

    // The mouse stays on a row.
    let (x, y) = row_at(cx, 4, 60.);
    hover(cx, x, y);
    wait_for!(|app: &Workbench, _: &App| app
        .last_tip()
        .starts_with("![](icon:info/ea74) A **note**"));
    draw(cx, "extension-tree-tooltip");
    // The same for the keyboard, with an extension that looks something up.
    hover(cx, 600., 300.);
    cx.background_executor()
        .timer(Duration::from_millis(600))
        .await;
    draw(cx, "");
    click(cx, x, y - ROW, 1, Modifiers::none());
    wait_for!(|app: &Workbench, _: &App| labels(app).len() == 9);
    run(cx, "list.showHover");
    wait_for!(|app: &Workbench, _: &App| app.last_tip() == "Found ![](icon:check/eab2) late");
    draw(cx, "extension-tree-hover");
    key(cx, "escape");
    draw(cx, "");
    view.read_with(cx, |app, _| {
        let texts: Vec<_> = (app.status.iter())
            .map(|item| item.entry.text.as_str())
            .collect();
        for text in ["Summer", "Lazy", "Noted"] {
            assert!(texts.contains(&text), "{texts:?}");
        }
    });

    act(cx, "message");
    wait_for!(|app: &Workbench, _: &App| {
        app.tree_message_text(LIST)
            == "All **trees**\nAsk\nSee ![](icon:book/eaa4) [more](https://example.com)"
    });
    draw(cx, "extension-tree-message");
    act(cx, "plain");
    wait_for!(|app: &Workbench, _: &App| app.tree_message_text(LIST) == "Only *text*");
    act(cx, "quiet");
    wait_for!(|app: &Workbench, _: &App| app.tree_message_text(LIST).is_empty());

    // Progress is a line in the view and a clock at its icon.
    act(cx, "work");
    let late = |app: &Workbench, place: &str| {
        let mut all = app.progress.values();
        all.any(|progress| progress.late && progress.view.as_deref() == Some(place))
    };
    wait_for!(|app: &Workbench, _: &App| late(app, LIST));
    draw(cx, "extension-tree-progress");
    act(cx, "done");
    wait_for!(|app: &Workbench, _: &App| app.progress.is_empty());
    run(cx, "scm");
    act(cx, "git");
    wait_for!(|app: &Workbench, _: &App| late(app, "workbench.view.scm"));
    draw(cx, "extension-git-progress");
    act(cx, "done");
    wait_for!(|app: &Workbench, _: &App| app.progress.is_empty());

    // Brings its row into view, with those inside of it.
    act(cx, "reveal");
    wait_for!(|app: &Workbench, _: &App| labels(app).contains(&"needle"));
    println!(
        "Verified trees of extensions: tooltips with links and icons, boxes that follow each other, messages with buttons, progress at a view and at Source Control, and entries of the status bar that are there early."
    );
}
