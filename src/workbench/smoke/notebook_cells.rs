//! Working in a notebook with the keyboard: the list of cells and the text of
//! one, and the commands that VS Code has for both.
use super::{pairs_probe::shown, *};
use gpui::AsyncApp;

/// The menu of the example counts on this order of cells.
const CELLS: [(&str, &str); 6] = [
    ("markdown", "# Plan\nWith *formatted* text"),
    ("plaintext", "alpha"),
    ("plaintext", "beta\nmore"),
    ("markdown", "## Details"),
    ("plaintext", "gamma"),
    ("plaintext", "delta"),
];

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("cells");
    fs::create_dir_all(&base).unwrap();
    let cells = CELLS.map(|(language, text)| json!({"language": language, "text": text}));
    fs::write(
        base.join("plan.gpnb"),
        json!({"cells": cells.as_slice()}).to_string(),
    )
    .unwrap();
    let many: Vec<_> = (1..=40).map(|line| format!("line {line}")).collect();
    let printed = json!([[{"mime": "text/plain",
        "base64": base64::Engine::encode(&base64::prelude::BASE64_STANDARD, many.join("\n"))}]]);
    fs::write(
        base.join("long.gpnb"),
        json!({"cells": [{"language": "plaintext", "text": "print", "outputs": printed}]})
            .to_string(),
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("examples/notebook-extension"),
        ],
    }
}

fn book(app: &Workbench) -> &notebook::Notebook {
    let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
        panic!("No notebook is in front");
    };
    book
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
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("cells");
    let path = base.join("plan.gpnb");
    let press = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
            draw(cx, "");
        }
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
        draw(cx, "");
        draw(cx, "");
    };
    let sketch = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).sketch());
    let state = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.notebook_state(w, cx).unwrap())
            .unwrap()
    };
    // The text with the keyboard, or nothing while the list has it.
    let typing = |cx: &mut AsyncApp| {
        let state = state(cx);
        assert!(state.list != state.text, "{state:?}");
        view.read_with(cx, |app, cx| {
            let cell = app.focused_cell().filter(|_| state.text);
            cell.map(|cell| shown(cell.read(cx)))
        })
    };
    let open = |cx: &mut AsyncApp, path: &Path| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_notebook(path, w, cx))
            .unwrap();
    };

    wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
    open(cx, &path);
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
    draw(cx, "");
    let first = [
        "> md # Plan",
        "  code alpha",
        "  code beta",
        "  md ## Details",
        "  code gamma",
        "  code delta",
    ];
    assert_eq!(sketch(cx), first);
    assert_eq!(typing(cx), None);
    draw(cx, "notebook-list");

    // Enter edits, and Escape goes back. Markdown is formatted again.
    press(cx, &["enter"]);
    assert_eq!(
        typing(cx).as_deref(),
        Some("|# Plan\nWith *formatted* text")
    );
    assert_eq!(sketch(cx)[0], "> md edit # Plan");
    press(cx, &["escape"]);
    assert_eq!(
        (typing(cx), sketch(cx)),
        (None, first.map(Into::into).into())
    );

    // Up and Down move in the list, and through the texts of cells.
    press(cx, &["down", "enter", "d"]);
    assert_eq!(typing(cx).as_deref(), Some("d|alpha"));
    press(cx, &["down"]);
    assert_eq!(typing(cx).as_deref(), Some("dalpha|"));
    press(cx, &["down"]);
    assert_eq!(typing(cx).as_deref(), Some("|beta\nmore"));
    press(cx, &["down"]);
    assert_eq!(typing(cx).as_deref(), Some("beta\n|more"));
    press(cx, &["down", "down"]);
    assert_eq!(typing(cx), None);
    assert_eq!(sketch(cx)[3], "> md ## Details");
    // A formatted text on the way doesn't stop the arrow keys.
    press(cx, &["down"]);
    assert_eq!(typing(cx).as_deref(), Some("|gamma"));
    press(cx, &["up"]);
    assert_eq!(typing(cx), None);
    press(cx, &["up"]);
    assert_eq!(typing(cx).as_deref(), Some("beta\n|more"));
    press(cx, &["up"]);
    assert_eq!(typing(cx).as_deref(), Some("|beta\nmore"));
    let changed = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).dirty);
    assert!(changed(cx));
    press(cx, &["up", "cmd-z"]);
    assert_eq!(typing(cx).as_deref(), Some("|alpha"));
    // Nothing is left to save.
    assert!(!changed(cx));
    press(cx, &["escape"]);

    // Letters are commands in the list. Several cells, copies and undo.
    press(cx, &["m"]);
    assert_eq!(sketch(cx)[1], "> md alpha");
    press(cx, &["y"]);
    assert_eq!(sketch(cx)[1], "> code alpha");
    press(cx, &["shift-down", "cmd-c", "escape"]);
    assert_eq!(sketch(cx)[1..3], ["  code alpha", "> code beta"]);
    let copied = cx.update(|cx| clipboard::get(cx)).unwrap();
    assert_eq!(copied.text().as_deref(), Some("alpha\nbeta\nmore"));
    run(cx, "notebook.focusBottom");
    press(cx, &["cmd-v"]);
    assert_eq!(
        sketch(cx)[5..],
        ["  code delta", "> code alpha", "* code beta"]
    );
    press(cx, &["d"]);
    assert_eq!(sketch(cx).len(), 8);
    press(cx, &["d"]);
    assert_eq!(sketch(cx).len(), 6);
    press(cx, &["cmd-z", "cmd-z"]);
    assert_eq!(sketch(cx)[4..], ["  code gamma", "> code delta"]);
    press(cx, &["cmd-shift-z"]);
    assert_eq!(
        sketch(cx)[5..],
        ["  code delta", "> code alpha", "* code beta"]
    );
    press(cx, &["cmd-z", "alt-up"]);
    assert_eq!(sketch(cx)[4..], ["> code delta", "  code gamma"]);
    press(cx, &["alt-down", "shift-alt-down"]);
    assert_eq!(
        sketch(cx)[4..],
        ["  code gamma", "  code delta", "> code delta"]
    );
    press(cx, &["delete"]);
    assert_eq!(sketch(cx)[4..], ["  code gamma", "> code delta"]);

    // Run in place, go on to the next one, or insert one below.
    press(cx, &["ctrl-enter"]);
    wait_for!(|app: &Workbench, _: &App| book(app).has_output("DELTA"));
    assert_eq!(typing(cx), None);
    run(cx, "notebook.focusTop");
    press(cx, &["down", "enter", "shift-enter"]);
    wait_for!(|app: &Workbench, _: &App| book(app).has_output("ALPHA"));
    assert_eq!(typing(cx), None);
    assert_eq!(sketch(cx)[1..3], ["  code alpha =ALPHA", "> code beta"]);
    press(cx, &["alt-enter"]);
    wait_for!(|app: &Workbench, _: &App| book(app).has_output("BETA\nMORE"));
    assert_eq!(sketch(cx)[3], "> code ");
    press(cx, &["d", "d", "up"]);
    run(cx, "notebook.cell.executeCellAndBelow");
    wait_for!(|app: &Workbench, _: &App| book(app).has_output("GAMMA"));

    // Outputs and texts can be collapsed, and sections folded.
    press(cx, &["cmd-k", "t"]);
    assert_eq!(sketch(cx)[2], "> code -out beta =BETA");
    press(cx, &["cmd-k", "cmd-c"]);
    assert_eq!(sketch(cx)[2], "> code -in -out beta =BETA");
    press(cx, &["down", "left"]);
    assert_eq!(
        sketch(cx)[3..],
        [
            "> md ## Details",
            "  hidden code gamma =GAMMA",
            "  hidden code delta =DELTA"
        ]
    );
    draw(cx, "notebook-folded");
    press(cx, &["down"]);
    assert_eq!(sketch(cx)[3], "> md ## Details");
    press(cx, &["right", "up", "cmd-k", "cmd-c", "cmd-k", "t"]);
    assert_eq!(sketch(cx)[2], "> code beta =BETA");
    press(cx, &["alt-delete"]);
    wait_for!(|app: &Workbench, _: &App| !book(app).has_output("BETA\nMORE"));

    // Split where the cursor is, and join again. Undo in the text means both.
    press(cx, &["enter", "down", "cmd-k", "cmd-shift-\\"]);
    assert_eq!(sketch(cx)[2..4], ["> code beta", "  code more"]);
    press(cx, &["cmd-z"]);
    assert_eq!(sketch(cx)[2..4], ["> code beta", "  md ## Details"]);
    press(cx, &["escape", "shift-up"]);
    run(cx, "notebook.cell.joinSelected");
    assert_eq!(sketch(cx)[1..3], ["> code alpha =ALPHA", "  md ## Details"]);
    press(cx, &["escape", "cmd-z"]);
    assert_eq!(sketch(cx).len(), 6);

    // The list of languages has Markdown, which is another kind of cell.
    run(cx, "notebook.focusBottom");
    press(cx, &["cmd-k", "m"]);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.picker.is_some());
            let query = app.query.clone();
            query.update(cx, |query, cx| query.replace_all("markdown", w, cx));
        })
        .unwrap();
    press(cx, &["enter"]);
    assert_eq!((typing(cx), &*sketch(cx)[5]), (None, "> md delta"));
    press(cx, &["cmd-z"]);
    assert_eq!(sketch(cx)[5], "> code delta =DELTA");

    // A click selects a formatted cell, and two edit it.
    run(cx, "notebook.focusTop");
    press(cx, &["down", "enter"]);
    let at = view.read_with(cx, |app, _| book(app).place_of(0).unwrap().center());
    click(cx, at.x.into(), at.y.into(), 1);
    assert_eq!((typing(cx), &*sketch(cx)[0]), (None, "> md # Plan"));
    click(cx, at.x.into(), at.y.into(), 2);
    draw(cx, "");
    assert!(typing(cx).is_some());
    assert_eq!(sketch(cx)[0], "> md edit # Plan");
    press(cx, &["ctrl-enter"]);
    assert_eq!((typing(cx), &*sketch(cx)[0]), (None, "> md # Plan"));
    // So does a click on an output.
    press(cx, &["enter"]);
    let below = view.read_with(cx, |app, _| book(app).place_of(1).unwrap());
    let (x, y) = (below.center().x, below.bottom() - gpui::px(28.));
    click(cx, x.into(), y.into(), 1);
    draw(cx, "");
    assert_eq!(typing(cx), None);
    assert_eq!(sketch(cx)[1], "> code alpha =ALPHA");
    run(cx, "notebook.focusTop");

    // Settings change the page, and the user can give keys to commands.
    set(cx, "notebook.lineNumbers", json!("on"));
    set(
        cx,
        "notebook.cellToolbarLocation",
        json!({"default": "left"}),
    );
    set(cx, "notebook.consolidatedRunButton", json!(true));
    set(cx, "notebook.insertToolbarLocation", json!("betweenCells"));
    press(cx, &["down", "enter"]);
    draw(cx, "notebook-settings");
    assert!(view.read_with(cx, |app, cx| {
        app.focused_cell()
            .is_some_and(|cell| cell.read(cx).line_number_width() > gpui::px(0.))
    }));
    set(
        cx,
        "notebook.navigation.allowNavigateToSurroundingCells",
        json!(false),
    );
    press(cx, &["down", "down", "down"]);
    assert_eq!(sketch(cx)[1], "> code alpha =ALPHA");
    let file = settings::profile().unwrap().join("keybindings.json");
    let map = json!([
        {"key": "b", "command": "notebook.cell.insertCodeCellBelow",
            "when": "notebookEditorFocused && !inputFocus && notebookCellType == 'code'"},
        {"key": "d d", "command": "-notebook.cell.delete"}
    ]);
    fs::write(&file, map.to_string()).unwrap();
    wait_for!(|app: &Workbench, _: &App| app.contributions.has_user_keys());
    press(cx, &["b"]);
    assert_eq!(typing(cx).as_deref(), Some("alphab|"));
    press(cx, &["cmd-z", "escape", "b"]);
    assert_eq!(typing(cx).as_deref(), Some("|"));
    press(cx, &["escape", "d", "d"]);
    assert_eq!(sketch(cx).len(), 7);
    press(cx, &["delete", "cmd-s"]);
    wait_for!(|app: &Workbench, _: &App| !app.tabs[app.active].dirty());
    let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let texts = saved["cells"].as_array().unwrap().iter();
    let texts: Vec<_> = texts.map(|cell| cell["text"].as_str().unwrap()).collect();
    assert_eq!(texts, CELLS.map(|(_, text)| text));
    // The cells of the file count, also after steps in both directions.
    press(cx, &["delete"]);
    assert!(changed(cx));
    press(cx, &["cmd-z"]);
    assert!(!changed(cx));
    press(cx, &["cmd-shift-z"]);
    assert!(changed(cx));
    press(cx, &["cmd-z"]);
    assert!(!changed(cx));
    press(cx, &["cmd-z"]);
    assert!(changed(cx));
    press(cx, &["cmd-shift-z"]);
    assert!(!changed(cx));

    // A long output shows its ends.
    open(cx, &base.join("long.gpnb"));
    wait_for!(|app: &Workbench, _: &App| app.tabs.len() == 2
        && book(app).sketch() == ["> code print =line 1"]);
    draw(cx, "notebook-long-output");
    press(cx, &["cmd-k", "y"]);
    draw(cx, "notebook-output-scrolls");
    assert!(state(cx).list);
    println!(
        "Verified notebook cells with keys: both modes, moving through texts, several cells, copies, undo, runs, folding, split, join, settings and own shortcuts."
    );
}
