//! What a Search Editor starts with and where clicks and searches lead:
//! its settings, the previous search and the fields of a command.
use super::*;
use crate::workbench::search_editor::{self as editor, Editor};
use gpui::AsyncApp;

const CLICK: &str = "search.searchEditor.doubleClickBehaviour";
const FOCUS: &str = "search.searchEditor.focusResultsOnSearch";
const REUSE: &str = "search.searchEditor.reusePriorSearchConfiguration";
const LINES: &str = "search.searchEditor.defaultNumberOfContextLines";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("queries");
    fs::create_dir_all(base.join("src")).unwrap();
    for (name, text) in [
        ("src/one.txt", "alpha\nneedle one\nomega\n"),
        ("src/two.md", "needle two\n"),
        ("top.txt", "first\nneedle top\nneedles\nlast\n"),
    ] {
        fs::write(base.join(name), text).unwrap();
    }
    Launch {
        files: vec![base.join("src").join("one.txt").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: true,
        extensions: vec![],
    }
}

fn active(app: &Workbench) -> &Editor {
    let Some(Tab::Search(page)) = app.tabs.get(app.active) else {
        panic!("Expected a Search Editor")
    };
    page
}

fn found(app: &Workbench, count: usize) -> bool {
    matches!(app.tabs.get(app.active), Some(Tab::Search(page))
        if !page.search.searching && page.search.matches.len() == count)
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition);
            draw(cx, "");
        };
    }
    let base = root.with_file_name("queries");
    let one = base.join("src").join("one.txt");
    let top = base.join("top.txt");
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
    let show = |cx: &mut AsyncApp, path: &Path, selected: std::ops::Range<usize>| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(path, None, w, cx);
                let ix = app.index(path).unwrap();
                let editor = app.tabs[ix].editor().unwrap().clone();
                editor.update(cx, |editor, cx| editor.set_selected_range(selected, cx));
                app.focus_editor(w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    // In the query, in the results or somewhere else.
    let focus = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let page = active(app);
                let query = page.search.query.focus_handle(cx).is_focused(w);
                (query, page.doc.editor.focus_handle(cx).is_focused(w))
            })
            .unwrap()
    };
    const QUERY: (bool, bool) = (true, false);
    const RESULTS: (bool, bool) = (false, true);
    let double_click = |cx: &mut AsyncApp, hit: usize| {
        draw(cx, "");
        let (x, y) = view.read_with(cx, |app, cx| {
            let page = active(app);
            let at = page.marks[hit].start;
            let state = page.doc.editor.read(cx);
            let place = state.range_to_bounds(&(at..at)).unwrap();
            (f32::from(place.left()) + 2., f32::from(place.center().y))
        });
        click(cx, x, y, 1);
        click(cx, x, y, 2);
        draw(cx, "");
    };
    let fill = |cx: &mut AsyncApp, pick: fn(&Editor) -> &Entity<InputState>, text: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let input = pick(active(app)).clone();
                w.focus(&input.focus_handle(cx), cx);
                input.update(cx, |input, cx| input.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &str, fields: Value| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.native_command(id, &fields, w, cx))
            .unwrap();
        draw(cx, "");
    };

    // A new search uses the selected text and shows a line above and below.
    show(cx, &one, 6..12);
    command(cx, editor::NEW);
    wait_for!(|app: &Workbench, _: &App| found(app, 4));
    view.read_with(cx, |app, cx| {
        let page = active(app);
        assert_eq!(page.search.query.read(cx).value(), "needle");
        assert_eq!(page.options().context, 1);
        assert!(!page.search.filters);
        let lines = page.doc.text.lines();
        let around = lines.filter(|line| line.starts_with("  ") && !line.contains(": "));
        assert!(around.count() >= 4);
        assert_eq!(page.marks.len(), 4);
    });
    assert_eq!(focus(cx), QUERY);

    double_click(cx, 0);
    view.read_with(cx, |app, cx| {
        assert_eq!(app.groups.len(), 1);
        let editor = app.tabs[app.active].editor().unwrap().read(cx);
        assert!(app.active_path().is_some() && editor.selected_range().is_empty());
        assert!(editor.text().to_string()[editor.cursor()..].starts_with("needle"));
    });
    set(cx, CLICK, json!("selectWord"));
    command(cx, editor::OPEN);
    assert_eq!(focus(cx), QUERY);
    wait_for!(|app: &Workbench, _: &App| found(app, 4));
    double_click(cx, 2);
    assert_eq!(focus(cx), RESULTS);
    view.read_with(cx, |app, cx| {
        let state = active(app).doc.editor.read(cx);
        assert_eq!(state.selected_text().to_string(), "needle");
    });
    draw(cx, "search-editor-select");
    set(cx, CLICK, json!("openLocationToSide"));
    double_click(cx, 1);
    view.read_with(cx, |app, _| {
        assert_eq!(app.groups.len(), 2);
        assert!(app.active_path().is_some());
    });
    command(cx, "close");
    set(cx, CLICK, Value::Null);

    // Returning with another selection searches for that text.
    show(cx, &top, 6..16);
    command(cx, editor::OPEN);
    wait_for!(|app: &Workbench, _: &App| found(app, 1));
    view.read_with(cx, |app, cx| {
        let page = active(app);
        assert_eq!(page.search.query.read(cx).value(), "needle top");
        assert_eq!(page.title, "Search: needle top");
        let searches = app.tabs.iter().filter(|tab| matches!(tab, Tab::Search(_)));
        assert_eq!(searches.count(), 1);
    });
    assert_eq!(focus(cx), QUERY);

    // A search can end in the results, unless there are none.
    set(cx, FOCUS, json!(true));
    fill(cx, |page| &page.search.query, "nothing like it");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| found(app, 0));
    assert_eq!(focus(cx), QUERY);
    fill(cx, |page| &page.search.query, "needles");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| found(app, 1));
    assert_eq!(focus(cx), RESULTS);
    draw(cx, "search-editor-results");
    double_click(cx, 0);
    assert_eq!(
        view.read_with(cx, |app, _| app.active_path().map(Path::to_owned)),
        Some(top.clone())
    );
    set(cx, FOCUS, json!(false));

    // The next search starts with the files, options and lines of this one.
    command(cx, editor::OPEN);
    command(cx, editor::INCLUDE);
    fill(cx, |page| &page.search.include, "*.txt");
    command(cx, editor::WORD);
    command(cx, editor::MORE);
    command(cx, editor::MORE);
    fill(cx, |page| &page.search.query, "needle");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| found(app, 2));
    let options = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let page = active(app);
            let query = page.search.settings(cx);
            (
                query.include,
                query.word,
                page.options().context,
                page.search.filters,
            )
        })
    };
    assert_eq!(options(cx), ("*.txt".into(), true, 3, true));
    show(cx, &one, 0..0);
    command(cx, editor::NEW);
    assert_eq!(options(cx), (String::new(), false, 1, false));
    set(cx, REUSE, json!(true));
    show(cx, &one, 0..0);
    command(cx, editor::NEW);
    assert_eq!(options(cx), ("*.txt".into(), true, 1, true));
    set(cx, LINES, Value::Null);
    let remembered = view.read_with(cx, |app, _| serde_json::to_string(&app.search_memory()));
    let remembered = remembered.unwrap();
    assert!(remembered.contains("*.txt") && !remembered.contains("needle"));

    // An extension or an own shortcut can name the file in front.
    show(cx, &one, 0..5);
    let fields = json!({ "query": "needle", "filesToInclude": "${relativeFileDirname}",
        "matchWholeWord": false, "contextLines": 0, "focusResults": true });
    run(cx, editor::SIDE, fields);
    wait_for!(|app: &Workbench, _: &App| found(app, 2));
    assert_eq!(options(cx), ("src".into(), false, 0, true));
    assert_eq!(focus(cx), RESULTS);
    assert_eq!(view.read_with(cx, |app, _| app.groups.len()), 2);
    draw(cx, "search-editor-fields");
    run(
        cx,
        editor::NEW,
        json!({ "query": "omega", "triggerSearch": false }),
    );
    assert!(view.read_with(cx, |app, _| {
        let page = active(app);
        !page.search.searching && page.doc.text.is_empty()
    }));
    draw(cx, "search-editor-waiting");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| found(app, 1));
    let tabs = view.read_with(cx, |app, _| app.tabs.len());
    run(cx, editor::NEW, json!({ "query": "${file}" }));
    view.update(cx, |app, _| {
        assert_eq!(app.tabs.len(), tabs);
        let told = app.toast.take().unwrap();
        assert!(
            told.1
                .contains("${file} can not be resolved. Please open an editor.")
        );
    });

    let file = settings::profile().unwrap().join("keybindings.json");
    let binding = json!([{ "key": "ctrl+alt+9", "command": "search.action.openNewEditor",
        "args": { "query": "${selectedText}", "filesToInclude": "${relativeFile}" } }]);
    fs::write(&file, binding.to_string()).unwrap();
    wait_for!(|app: &Workbench, _: &App| app.contributions.has_user_keys());
    show(cx, &one, 0..5);
    key(cx, "ctrl-alt-9");
    wait_for!(|app: &Workbench, _: &App| found(app, 1));
    assert_eq!(options(cx).0, "src/one.txt");
    fs::remove_file(&file).unwrap();

    println!(
        "Verified Search Editor settings for double clicks, focus, lines and the previous search, and fields of commands and shortcuts."
    );
}
