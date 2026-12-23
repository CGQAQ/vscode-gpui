//! Exercise a Code - OSS snapshot, live results, persistence and session restore.
use super::*;
use crate::workbench::search_editor::{self as editor, Editor, Row};
use gpui::AsyncApp;
const ORIGINAL: &str = concat!(
    "# Query: Lens_[0-9]+\r\n# Flags: CaseSensitive WordMatch RegExp\r\n",
    "# Including: *.txt\r\n# Excluding: skip.txt\r\n# ContextLines: 1\r\n\r\n",
    "1 result - 1 file\r\n\r\nAPI • notes.txt:\r\n  1: Lens_99\r\n"
);
pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let other = root.with_file_name("second");
    fs::create_dir(&other).unwrap();
    fs::write(file, "before\n😀 Lens_2 Lens_8\nafter\nmore").unwrap();
    fs::write(other.join("notes.txt"), "web\nLens_3\nend").unwrap();
    fs::write(other.join("skip.txt"), "Lens_4").unwrap();
    fs::write(other.join("ignored.md"), "Lens_5").unwrap();
    let workspace = root.with_file_name("Lenses.code-workspace");
    fs::write(
        &workspace,
        r#"{"folders":[{"path":"hello-world","name":"API"},{"path":"second","name":"Web"}]}"#,
    )
    .unwrap();
    let path = root.join("lenses.code-search");
    fs::write(&path, ORIGINAL).unwrap();
    Launch {
        project: workspace::Project::open(vec![workspace]).unwrap(),
        disable_extensions: true,
        files: vec![path.into()],
        extensions: vec![],
    }
}
fn active(app: &Workbench) -> &Editor {
    let Some(Tab::Search(page)) = app.tabs.get(app.active) else {
        panic!("Expected saved Search Editor")
    };
    page
}
pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let command = |cx: &mut AsyncApp, id| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap()
    };
    let path = root.join("lenses.code-search");
    let copy = root.join("copy.code-search");
    draw(cx, "saved-search-open");
    view.read_with(cx, |app, cx| {
        let page = active(app);
        assert!(page.snapshot && !page.dirty && !page.search.searching);
        assert_eq!(page.path(), Some(path.as_path()));
        assert_eq!(page.search.settings(cx).term, "Lens_[0-9]+");
        assert_eq!(page.options().context, 1);
        assert!(
            page.rows
                .iter()
                .any(|row| matches!(row,Row::Snapshot{start,end}
            if page.snapshot_line(*start,*end)==Some("  1: Lens_99")))
        );
    });
    key(cx, "cmd-shift-r");
    wait_until!(view, cx, |app: &Workbench, _: &App| active(app)
        .search
        .matches
        .len()
        == 3);
    draw(cx, "saved-search-live");
    let (id, generation) = view.read_with(cx, |app, _| {
        let page = active(app);
        assert!(!page.snapshot && page.dirty);
        assert_eq!(page.search.files, 2);
        assert_eq!(page.lines.len(), 6);
        assert_eq!(
            page.rows
                .iter()
                .filter(|row| matches!(row, Row::Context(_)))
                .count(),
            4
        );
        (page.id(), page.search.generation)
    });
    assert_eq!(fs::read_to_string(&path).unwrap(), ORIGINAL);
    key(cx, "cmd-s");
    assert!(!view.read_with(cx, |app, _| active(app).dirty));
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains(
        "3 results - 2 files\r\n\r\nAPI • notes.txt:\r\n  1  before\r\n  2: 😀 Lens_2 Lens_8"
    ));
    assert!(saved.contains("Web • notes.txt:\r\n  1  web"));
    let toggle = if cfg!(target_os = "macos") {
        "cmd-alt-l"
    } else {
        "alt-l"
    };
    key(cx, toggle);
    wait_until!(view, cx, |app: &Workbench, _: &App| active(app)
        .options()
        .context
        == 0
        && active(app).search.matches.len() == 3);
    assert_eq!(view.read_with(cx, |app, _| active(app).rows.len()), 5);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.select_search_result(id, generation, 1, editor::Select::Open, w, cx);
            assert_eq!(active(app).id(), id);
            assert!(active(app).selected.is_none());
        })
        .unwrap();
    key(cx, toggle);
    key(cx, "alt-=");
    wait_until!(view, cx, |app: &Workbench, _: &App| active(app)
        .options()
        .context
        == 2
        && active(app).lines.len() == 7);
    key(cx, "down");
    assert_eq!(view.read_with(cx, |app, _| active(app).selected), Some(2));
    key(cx, "enter");
    view.read_with(cx, |app, cx| {
        assert_eq!(
            app.tabs[app.active]
                .editor()
                .unwrap()
                .read(cx)
                .selected_text(),
            "Lens_2"
        );
    });
    // Selected text would become the new search.
    key(cx, "right");
    command(cx, editor::OPEN);
    // A delayed external replacement must survive Save and Save As attempts.
    fs::write(&path, ORIGINAL).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.save(app.active, None, w, cx).is_err());
            assert!(active(app).dirty);
            assert_eq!(fs::read_to_string(&path).unwrap(), ORIGINAL);
            let protected = root.join("occupied.code-search");
            fs::write(&protected, ORIGINAL).unwrap();
            assert!(
                app.save(app.active, Some(protected.clone()), w, cx)
                    .is_err()
            );
            assert_eq!(fs::read_to_string(&protected).unwrap(), ORIGINAL);
            assert_eq!(active(app).path(), Some(path.as_path()));
            assert!(active(app).dirty);
            let source = root.join("notes.txt");
            assert!(app.save(app.active, Some(source), w, cx).is_err());
            app.save(app.active, Some(copy.clone()), w, cx).unwrap();
            assert_eq!(active(app).path(), Some(copy.as_path()));
            assert!(!active(app).dirty);
        })
        .unwrap();
    assert!(
        fs::read_to_string(&copy)
            .unwrap()
            .contains("# ContextLines: 2\r\n")
    );
    command(cx, "close");
    command(cx, "reopenClosed");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(active(app).snapshot);
            assert_eq!(active(app).path(), Some(copy.as_path()));
            assert_eq!(active(app).options().context, 2);
            assert!(app.open_file(&copy, None, w, cx));
            assert_eq!(
                app.tabs
                    .iter()
                    .filter(|t| matches!(t, Tab::Search(_)))
                    .count(),
                1
            );
            // Start another workbench in the same profile with no launch files.
            assert!(app.session.is_some());
            app.finish_session(false).unwrap();
            app.session.take();
            let launch = Launch {
                project: app.workspace.project.clone(),
                files: vec![],
                extensions: vec![],
                disable_extensions: true,
            };
            let restored = cx.new(|cx| Workbench::new(launch, w, cx));
            let next = restored.read(cx);
            let page = active(next);
            assert!(page.snapshot && !page.dirty && !page.search.searching);
            assert_eq!(page.path(), Some(copy.as_path()));
            assert_eq!(page.options().context, 2);
        })
        .unwrap();
    println!(
        "Verified Code - OSS saved search, multi-root context, keyboard navigation, stale results, atomic saves, external conflicts, reopening and session restoration."
    );
}
