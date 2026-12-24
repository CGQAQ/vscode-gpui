//! Editors of extensions: several pages of one document, new documents and
//! files that only an extension can read.
use super::*;
use gpui::AsyncApp;

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("boards")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("words.board"), "abcdef").unwrap();
    fs::write(base.join("first.paint"), [1, 3, 5, 7]).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        files: vec![],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/boards-fixture"),
        ],
        disable_extensions: false,
    }
}

/// What the pages show, in the order in which they opened.
fn shown(app: &Workbench) -> String {
    let mut texts = app.status.iter().map(|item| item.entry.text.as_str());
    let found = texts.find_map(|text| text.strip_prefix("boards: "));
    found.unwrap_or_default().to_owned()
}

/// The tabs, group by group: a page with the text, a page that follows, or
/// the text itself.
fn tabs(app: &Workbench) -> String {
    let look = |&ix: &usize| {
        let name = match &app.tabs[ix] {
            Tab::Custom(page) if page.document.is_some() => "page",
            Tab::Custom(page) if page.owner.is_some() => "follower",
            Tab::Custom(_) => "picture",
            Tab::Doc(_) | Tab::Linked(_) => "text",
            _ => "other",
        };
        let changed = if app.tabs[ix].dirty() { "*" } else { "" };
        format!("{name}{changed}")
    };
    let group = |group| {
        let tabs: Vec<_> = app.groups.indices(group).iter().map(look).collect();
        tabs.join(" ")
    };
    let groups: Vec<_> = (0..app.groups.len()).map(group).collect();
    groups.join(" | ")
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    root: &Path,
) {
    macro_rules! soon {
        ($what:expr, $text:expr) => {{
            let mut found = String::new();
            for _ in 0..500 {
                found = view.read_with(cx, |app, _| $what(app));
                if found == $text {
                    break;
                }
                draw(cx, "");
                cx.background_executor()
                    .timer(Duration::from_millis(30))
                    .await;
            }
            assert_eq!(found, $text);
            draw(cx, "");
        }};
    }
    let base = folder(root);
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, path: PathBuf| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let ask = |cx: &mut AsyncApp, id: &str, args: Value| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type": "command", "id": id, "args": args}));
        });
    };
    let loaded = |app: &Workbench| app.is_loaded("test.boards");
    wait_until!(view, cx, |app: &Workbench, _: &App| loaded(app));

    // The page of a text, and a second one beside it.
    let words = base.join("words.board");
    open(cx, words.clone());
    soon!(tabs, "page");
    soon!(shown, "abcdef");
    run(cx, "workbench.action.splitEditorRight");
    soon!(tabs, "follower | page");
    soon!(shown, "abcdef · abcdef");
    ask(cx, "boards.add", json!([]));
    soon!(tabs, "follower* | page*");
    soon!(shown, "abcdef+ · abcdef+");
    draw(cx, "extension-editors");
    run(cx, "save");
    soon!(tabs, "follower | page");
    assert_eq!(fs::read_to_string(&words).unwrap(), "abcdef+");

    // The text takes the place of the second page. The first one follows it.
    view.read_with(cx, |app, _| app.reopen_as("default"));
    soon!(tabs, "follower | text");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = app.tabs[app.active].editor().unwrap().clone();
            editor.update(cx, |state, cx| state.set_value("beside", w, cx));
            app.changed(app.active, w, cx);
        })
        .unwrap();
    soon!(tabs, "follower* | text*");
    soon!(shown, "beside");
    draw(cx, "extension-editors-text");
    run(cx, "workbench.action.focusLeftGroup");
    soon!(tabs, "page* | text*");
    ask(cx, "boards.add", json!([]));
    soon!(shown, "beside+");
    let text = |app: &Workbench| {
        let other = app.groups.selected(1).unwrap();
        app.text_of(other).unwrap().text.to_string()
    };
    soon!(text, "beside+");
    // Nobody is asked for the changes while the text is still open.
    run(cx, "close");
    soon!(tabs, "text*");
    run(cx, "save");
    soon!(tabs, "text");
    run(cx, "close");
    soon!(tabs, "");

    // Two pages of a picture, which belongs to the extension.
    open(cx, base.join("first.paint"));
    soon!(tabs, "picture");
    run(cx, "workbench.action.splitEditorRight");
    soon!(tabs, "picture | picture");
    soon!(shown, "4 squares in 2 pages · 4 squares in 2 pages");
    ask(cx, "boards.add", json!([]));
    soon!(tabs, "picture* | picture*");
    soon!(shown, "5 squares in 2 pages · 5 squares in 2 pages");
    draw(cx, "extension-editors-pictures");
    run(cx, "close");
    soon!(tabs, "picture*");
    run(cx, "save");
    soon!(tabs, "picture");
    assert_eq!(fs::read(base.join("first.paint")).unwrap(), [1, 3, 5, 7, 5]);

    // A new picture has no file until somebody saves it.
    let place = base.join("second.paint");
    ask(cx, "boards.new", json!([base.join("new.paint")]));
    soon!(tabs, "picture picture");
    ask(cx, "boards.add", json!([]));
    soon!(tabs, "picture picture*");
    draw(cx, "extension-editors-new");
    view.update(cx, |app, _| {
        app.saves.destinations.push_back(Some(place.clone()));
    });
    run(cx, "save");
    soon!(tabs, "picture picture");
    let path = |app: &Workbench| {
        let path = app.tabs[app.active].path();
        path.map(|path| path.display().to_string())
            .unwrap_or_default()
    };
    let saved = workspace::canonicalize(&place)
        .unwrap()
        .display()
        .to_string();
    soon!(path, saved);
    assert_eq!(fs::read(&place).unwrap(), [7, 2]);

    // This one is in a file system of the extension.
    ask(cx, "boards.far", json!([]));
    soon!(tabs, "picture picture picture");
    ask(cx, "boards.add", json!([]));
    soon!(tabs, "picture picture picture*");
    run(cx, "save");
    soon!(tabs, "picture picture picture");
    draw(cx, "extension-editors-far");
    println!(
        "Verified editors of extensions: two pages of a text and its text editor beside each other, two pages of a picture, a new picture that gets its place, and one from another file system."
    );
}
