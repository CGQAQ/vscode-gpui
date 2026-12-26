//! Files that open as notebooks of extensions by themselves: at the start, from
//! Explorer, with bytes that are no text, as a setting says, and with a type
//! that the user chose.
use super::*;
use crate::cli::StartupEditor;
use gpui::AsyncApp;

fn base(root: &Path) -> PathBuf {
    root.with_file_name("own-notebooks")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = base(root);
    fs::create_dir_all(&base).unwrap();
    for name in ["first.txt", "early.list", "later.list", "plain.list"] {
        fs::write(base.join(name), "one\ntwo\n").unwrap();
    }
    fs::write(base.join("early.card"), "a card\n").unwrap();
    for name in ["early.bytes", "later.bytes"] {
        fs::write(base.join(name), [7, 0, 0, 9]).unwrap();
    }
    let base = workspace::canonicalize(&base).unwrap();
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let early = ["early.bytes", "early.card", "early.list", "first.txt"];
    Launch {
        files: early
            .map(|name| StartupEditor::File(base.join(name), None))
            .to_vec(),
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        extensions: vec![here.join("host/test/book-kinds-fixture")],
    }
}

/// What the tabs show, in their order.
fn tabs(app: &Workbench) -> Vec<String> {
    let of = |ix: &usize| match &app.tabs[*ix] {
        Tab::Notebook(book) => {
            let first = book.texts().next().map(|doc| doc.text.to_string());
            format!("{} {}", book.view_type, first.unwrap_or_default())
        }
        Tab::Doc(doc) => format!("text {}", doc.title),
        Tab::Custom(page) => page.pane.view_type.clone().unwrap_or_default(),
        tab => format!("{} waits", tab.title()),
    };
    app.groups.indices(0).iter().map(of).collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..250 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    let base = &workspace::canonicalize(base(root)).unwrap();
    let update =
        |cx: &mut AsyncApp, act: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| act(app, w, cx))
                .unwrap();
            draw(cx, "");
        };
    let open = |cx: &mut AsyncApp, name: &str, line: Option<usize>| {
        let path = base.join(name);
        let at = line.map(|line| Pos { line, character: 0 });
        update(cx, &|app, w, cx| _ = app.open_file(&path, at, w, cx));
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    let choose = |cx: &mut AsyncApp, title: &str| {
        let row = view.read_with(cx, |app, _| {
            let mut rows = app.choices.iter();
            rows.position(|row| row.title == title).unwrap()
        });
        update(cx, &|app, w, cx| app.choose(row, w, cx));
    };
    let associate = |cx: &mut AsyncApp, value: Value| {
        update(cx, &|app, _, cx| {
            let key = "workbench.editorAssociations";
            app.write_preference(false, key, value.clone(), cx).unwrap();
        });
    };
    let front = |name: &'static str| {
        let path = base.join(name);
        move |app: &Workbench| {
            app.tabs.get(app.active).and_then(Tab::decoration_path) == Some(&*path)
        }
    };

    // Files that opened before the extensions were known change their editors
    // in place. The one in front stays there.
    let early = [
        "kinds.bytes 7",
        "kinds.card",
        "kinds.list list one",
        "text first.txt",
    ];
    wait_for!(|app: &Workbench, _: &App| tabs(app) == early);
    assert!(view.read_with(cx, |app, _| front("first.txt")(app)));
    draw(cx, "own-notebooks-early");
    run(cx, "workbench.action.closeOtherEditors");
    wait_for!(|app: &Workbench, _: &App| tabs(app) == ["text first.txt"]);

    // Later nobody sees the text first.
    open(cx, "later.list", None);
    assert_eq!(
        view.read_with(cx, |app, _| tabs(app)[1].clone()),
        "later.list waits"
    );
    wait_for!(|app: &Workbench, _: &App| tabs(app)[1] == "kinds.list list one");
    open(cx, "later.bytes", None);
    wait_for!(|app: &Workbench, _: &App| tabs(app)[2..] == ["kinds.bytes 7"]);
    // This name is left out, and the other type only opens on request.
    open(cx, "plain.list", None);
    wait_for!(|app: &Workbench, _: &App| tabs(app)[3..] == ["text plain.list"]);
    run(cx, "close");

    // The user chooses another type, also for the next start.
    open(cx, "later.list", None);
    wait_for!(|app: &Workbench, _: &App| front("later.list")(app));
    run(cx, "openWith");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some() && !app.choices.is_empty());
    draw(cx, "own-notebooks-choice");
    choose(cx, "Table");
    let both = ["text first.txt", "kinds.table table one", "kinds.bytes 7"];
    wait_for!(|app: &Workbench, _: &App| tabs(app) == both);
    update(cx, &|app, w, cx| {
        app.restart_editors(w, cx);
        app.ask_for_notebooks(cx);
    });
    wait_for!(|app: &Workbench, _: &App| tabs(app) == both);

    // A place in the file is a place in its text.
    run(cx, "workbench.action.closeOtherEditors");
    open(cx, "early.list", Some(1));
    wait_for!(|app: &Workbench, _: &App| tabs(app).last().unwrap() == "text early.list");
    run(cx, "close");

    // A setting names the editor.
    associate(cx, json!({"*.list": "default", "later.*": "kinds.table"}));
    open(cx, "early.list", None);
    wait_for!(|app: &Workbench, _: &App| tabs(app).last().unwrap() == "text early.list");
    run(cx, "close");
    open(cx, "later.list", None);
    wait_for!(|app: &Workbench, _: &App| {
        tabs(app).last().unwrap() == "kinds.table table one" && front("later.list")(app)
    });
    println!(
        "Verified files that open as notebooks of extensions: at the start, from Explorer, with bytes, with a type that the user or a setting names, and after a restart."
    );
}
