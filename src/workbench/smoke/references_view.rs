//! References and calls in the view of a built-in extension: by key, with
//! icons and highlighted names, from place to place, and again later.
//! Reading the files for it opens no tab.
use super::*;
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("references");
    fs::create_dir_all(&base).unwrap();
    let first = base.join("first.txt");
    fs::write(&first, "greet print\nmain greet\n").unwrap();
    fs::write(base.join("second.txt"), "one\n  other greet greet\n").unwrap();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test/references-fixture");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![first.into()],
        extensions: vec![fixture],
    }
}

fn labels(app: &Workbench) -> Vec<String> {
    let rows = app.trees.first().map_or(&[][..], |(tree, _)| &tree.rows);
    rows.iter()
        .map(|row| format!("{}{}", "  ".repeat(row.depth as usize), row.label))
        .collect()
}

fn message(app: &Workbench) -> &str {
    let tree = app.trees.first();
    tree.and_then(|(tree, _)| tree.message.as_deref())
        .unwrap_or_default()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let place = |app: &Workbench| {
        let doc = app.tabs[app.active].doc()?;
        let name = doc.path.as_ref()?.file_name()?.to_str()?.to_owned();
        Some((name, doc.selection.1.line, doc.selection.1.character))
    };
    let at = |name: &str, line, character| Some((name.to_owned(), line, character));
    let row = |cx: &mut AsyncApp, row: usize| {
        draw(cx, "");
        let (x, y) = view.read_with(cx, |app, _| {
            let list = app.trees[0].1.0.borrow().base_handle.bounds();
            let row = 22. * row as f32 + 11.;
            (f32::from(list.left()) + 60., f32::from(list.top()) + row)
        });
        click(cx, x, y);
    };

    wait_for!(|app: &Workbench, _: &App| app.lenses.has_title("4 references"));
    // Conditions of keys follow the cursor through the host.
    macro_rules! settle {
        () => {
            for _ in 0..10 {
                draw(cx, "");
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
        };
    }
    let main = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.activate(0, w, cx);
                app.focus_editor(w, cx);
                let start = Pos {
                    line: 1,
                    character: 6,
                };
                app.set_selection(0, start, start, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    main(cx);
    settle!();

    key(cx, "alt-shift-f12");
    let results = ["first.txt", "  greet print", "  main greet", "second.txt"];
    wait_for!(|app: &Workbench, _: &App| {
        labels(app) == results && message(app) == "4 results in 2 files"
    });
    view.read_with(cx, |app, _| {
        let rows = &app.trees[0].0.rows;
        assert_eq!(rows[2].highlights, [[5, 10]]);
        assert!(matches!(&rows[3].icon, Some(host::TreeIcon::File(path)) if path.ends_with("second.txt")));
        // The place under the cursor is the one that is selected.
        assert_eq!(app.trees[0].0.selection, [rows[2].handle.clone()].into());
    });
    // The second file opens in the tree, not in the editor.
    row(cx, 3);
    wait_for!(|app: &Workbench, _: &App| labels(app).len() == 6);
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs.len(), 1);
        assert_eq!(app.decorations.active_layers(), 1);
    });
    draw(cx, "references-tree");

    // A click shows the place, the keys go on from there and around.
    row(cx, 5);
    wait_for!(|app: &Workbench, _: &App| place(app) == at("second.txt", 1, 14));
    key(cx, "f4");
    wait_for!(|app: &Workbench, _: &App| place(app) == at("first.txt", 0, 0));
    key(cx, "shift-f4");
    wait_for!(|app: &Workbench, _: &App| place(app) == at("second.txt", 1, 14));

    // Who calls it, and what it calls.
    main(cx);
    wait_for!(|app: &Workbench, _: &App| place(app) == at("first.txt", 1, 6));
    settle!();
    key(cx, "alt-shift-h");
    let callers = ["greet", "  main", "  other", "  other"];
    wait_for!(|app: &Workbench, _: &App| labels(app) == callers);
    draw(cx, "references-calls");
    view.read_with(cx, |app, _| {
        let icon = app.trees[0].0.rows[0].icon.as_ref();
        assert!(matches!(icon, Some(host::TreeIcon::Glyph { id, .. }) if id == "symbol-function"));
        app.execute("references-view.showOutgoingCalls");
    });
    wait_for!(|app: &Workbench, _: &App| labels(app) == ["greet", "  print"]);

    // An empty view offers what was looked for before.
    view.read_with(cx, |app, _| app.execute("references-view.clear"));
    wait_for!(|app: &Workbench, _: &App| {
        message(app).starts_with("No results.") && labels(app) == ["greet"; 3]
    });
    draw(cx, "references-history");
    println!(
        "Verified references, calls and the history in the view of the built-in extension, with keys, icons and files that are read without a tab."
    );
}
