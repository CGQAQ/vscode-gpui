//! The headings, cells and symbols of a notebook in the Outline view, the
//! breadcrumbs, Go to Symbol and at the top while it scrolls.
use super::*;
use crate::workbench::crumbs::{Part, Rows};
use crate::workbench::explorer::sections::Section;
use gpui::{AsyncApp, Modifiers};

const CELLS: [(&str, &str); 9] = [
    ("markdown", "# Plan\nWhat to do"),
    ("code", "class Bird:\n    def sing(self): pass"),
    ("markdown", "Only *words*"),
    ("markdown", "## Numbers"),
    ("code", "def count(): pass"),
    ("markdown", "### Deep `code`"),
    ("code", ""),
    ("markdown", "# Results"),
    ("code", ""),
];

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-outline");
    fs::create_dir_all(&base).unwrap();
    let cells = CELLS.iter().enumerate().map(|(index, (kind, text))| {
        // Two long cells, so that there is something to scroll.
        let text = match text.is_empty() {
            true => (0..24).map(|line| format!("x{line} = {index}\n")).collect(),
            false => (*text).to_owned(),
        };
        let mut cell = json!({"cell_type": kind, "id": format!("cell-{index}"),
            "metadata": {}, "source": text});
        if *kind == "code" {
            cell["execution_count"] = Value::Null;
            cell["outputs"] = json!([]);
        }
        cell
    });
    let book = json!({"cells": cells.collect::<Vec<_>>(),
        "metadata": {"language_info": {"name": "python"}},
        "nbformat": 4, "nbformat_minor": 5});
    fs::write(base.join("birds.ipynb"), book.to_string()).unwrap();
    let extension =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/cell-symbols-fixture");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![extension],
    }
}

fn book(app: &Workbench) -> &notebook::Notebook {
    let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
        panic!("No notebook is in front");
    };
    book
}

/// The rows of the Outline view. A plus is in front of closed ones.
fn outline(app: &Workbench) -> Vec<String> {
    let line = |row: &outline::model::Row| {
        let plus = if row.open == Some(false) { "+" } else { "" };
        let name = &app.outline.tree.item(row.item).symbol.name;
        format!("{}{plus}{name}", " ".repeat(row.depth))
    };
    app.outline.rows.iter().map(line).collect()
}

fn crumbs(app: &Workbench) -> String {
    let Some(pane) = app.crumbs.pane(app.groups.focused()) else {
        return String::new();
    };
    let name = |part: &Part| match part {
        Part::Folder { name, .. } => name.clone(),
        Part::File(path) => super::super::name(path),
        Part::Symbol(ix) => pane.tree.item(*ix).symbol.name.clone(),
        Part::Symbols => "…".into(),
    };
    let names: Vec<_> = pane.parts.iter().map(name).collect();
    names.join(" / ")
}

fn crumb_list(app: &Workbench) -> Vec<String> {
    let list = app.crumbs.list.as_ref();
    let Some(Rows::Symbols { rows, .. }) = list.map(|list| &list.rows) else {
        return vec![];
    };
    let pane = app.crumbs.pane(app.groups.focused()).unwrap();
    let name = |row: &outline::model::Row| pane.tree.item(row.item).symbol.name.clone();
    rows.iter().map(name).collect()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let base = workspace::canonicalize(root.with_file_name("notebook-outline")).unwrap();
    let path = base.join("birds.ipynb");
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &'static str, value: Value| {
        view.update(cx, |app, cx| app.set_preference(true, name, value, cx));
        draw(cx, "");
        draw(cx, "");
    };
    let click_row = |cx: &mut AsyncApp, row: usize, x: f32, count: usize| {
        let (left, top) = view.read_with(cx, |app, _| {
            let list = app.outline.bounds[1];
            (f32::from(list.left()), f32::from(list.top()))
        });
        let y = top + row as f32 * 22. + 11.;
        click(cx, left + x, y, count, Modifiers::none());
        draw(cx, "");
        draw(cx, "");
    };
    // The selected cell, and whether the list or a text has the keyboard.
    let place = |cx: &mut AsyncApp| {
        let state = view
            .downgrade()
            .update_in(cx, |app, w, cx| app.notebook_state(w, cx).unwrap())
            .unwrap();
        let sketch = view.read_with(cx, |app, _| book(app).sketch());
        let index = sketch.iter().position(|line| line.starts_with('>'));
        (index.unwrap(), state.list, state.text)
    };
    let kept = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).kept_headings());
    let choices = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let rows = app.choices.iter();
            rows.map(|row| row.title.to_string()).collect::<Vec<_>>()
        })
    };

    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&path, None, w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| matches!(
        app.tabs.get(app.active),
        Some(Tab::Notebook(_))
    ));

    // At first the outline has only headings.
    run(cx, outline::FOCUS);
    let headings = ["Plan", " Numbers", "  Deep code", "Results"];
    wait_for!(|app: &Workbench, _: &App| outline(app) == headings);
    assert!(view.read_with(cx, |app, _| app.section_open(Section::Outline)));
    draw(cx, "notebook-outline-headings");
    run(cx, "notebook.outline.toggleShowMarkdownHeadersOnly");
    let words = ["Plan", " Only words", " Numbers", "  Deep code", "Results"];
    wait_for!(|app: &Workbench, _: &App| outline(app) == words);
    run(cx, "notebook.outline.toggleCodeCells");
    let all = [
        "Plan",
        " class Bird:",
        "  Bird",
        "   sing",
        " Only words",
        " Numbers",
        "  def count(): pass",
        "   count",
        "  Deep code",
        "   x0 = 6",
        "Results",
        " x0 = 8",
    ];
    wait_for!(|app: &Workbench, _: &App| outline(app) == all);
    // The warning belongs to the cell. Headings above only have a mark.
    let troubles = |app: &Workbench| {
        let rows = app.outline.rows.iter().enumerate();
        let trouble = |row: &outline::model::Row| app.outline.tree.item(row.item).trouble;
        rows.filter_map(|(row, found)| Some((row, trouble(found)?.count)))
            .collect::<Vec<_>>()
    };
    wait_for!(|app: &Workbench, _: &App| troubles(app) == [(0, 0), (5, 0), (6, 1)]);
    draw(cx, "notebook-outline-all");

    // A click shows the cell or the symbol. Two go there.
    click_row(cx, 5, 90., 1);
    assert_eq!(place(cx), (3, false, false));
    click_row(cx, 3, 90., 2);
    assert_eq!(place(cx), (1, false, true));
    let caret = view.read_with(cx, |app, cx| {
        app.focused_cell().unwrap().read(cx).selections()
    });
    assert_eq!(caret, [(12..12, false)]);

    // The breadcrumbs show the headings around the selected cell.
    let trail = |cx: &mut AsyncApp| view.read_with(cx, |app, _| crumbs(app));
    assert_eq!(trail(cx), "birds.ipynb / Plan / class Bird:");
    set(cx, "notebook.breadcrumbs.showCodeCells", json!(false));
    assert_eq!(trail(cx), "birds.ipynb / Plan");
    set(cx, "notebook.breadcrumbs.showCodeCells", json!(true));
    press(cx, "escape");
    run(cx, "notebook.focusTop");
    let listed = |cx: &mut AsyncApp| view.read_with(cx, |app, _| crumb_list(app));
    press(cx, "cmd-shift-.");
    assert!(
        listed(cx).contains(&"Results".to_owned()),
        "{:?}",
        listed(cx)
    );
    draw(cx, "notebook-outline-crumbs");
    let top = view.read_with(cx, |app, _| book(app).place_of(0));
    press(cx, "end");
    draw(cx, "notebook-outline-pointed");
    assert_ne!(view.read_with(cx, |app, _| book(app).place_of(0)), top);
    press(cx, "escape");
    assert_eq!(view.read_with(cx, |app, _| book(app).place_of(0)), top);
    assert_eq!(place(cx).0, 0);
    press(cx, "cmd-shift-.");
    for letter in ["right", "n", "u", "m"] {
        press(cx, letter);
    }
    press(cx, "enter");
    assert_eq!(place(cx), (3, true, false));
    assert_eq!(trail(cx), "birds.ipynb / Plan / Numbers");

    // Go to Symbol has the same entries.
    run(cx, "gotoSymbol");
    wait_for!(|app: &Workbench, _: &App| !app.choices.is_empty());
    let found = choices(cx);
    assert!(found.contains(&"count".to_owned()), "{found:?}");
    assert!(found.contains(&"Deep code".to_owned()), "{found:?}");
    draw(cx, "notebook-outline-symbols");
    for letter in ["s", "i", "n", "g"] {
        press(cx, letter);
    }
    assert_eq!(choices(cx)[0], "sing");
    press(cx, "enter");
    assert_eq!(place(cx), (1, false, true));
    press(cx, "escape");

    // The headings of a section stay at the top.
    assert!(kept(cx).is_empty());
    run(cx, "notebook.action.toggleNotebookStickyScroll");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_symbol((app.outline.revision, 9), false, false, w, cx);
        })
        .unwrap();
    let deep = ["Plan", " Numbers", "  Deep code"];
    wait_for!(|app: &Workbench, _: &App| book(app).kept_headings() == deep);
    draw(cx, "notebook-outline-sticky");
    set(cx, "notebook.stickyScroll.mode", json!("flat"));
    draw(cx, "notebook-outline-flat");
    run(cx, "notebook.focusTop");
    draw(cx, "");
    assert!(kept(cx).is_empty());

    // An extension shows a cell, and says where it has to stand.
    run(cx, "notebook.action.toggleNotebookStickyScroll");
    let reveal = |cx: &mut AsyncApp, cell: usize, place: u8| {
        let id = view.read_with(cx, |app, _| book(app).id.clone());
        let event = json!({"id":id, "op":"position", "cell":cell, "select":false, "place":place});
        let event = serde_json::from_value(event).unwrap();
        view.downgrade()
            .update_in(cx, |app, w, cx| app.notebook_event(event, w, cx))
            .unwrap();
        for _ in 0..3 {
            draw(cx, "");
        }
        view.read_with(cx, |app, _| {
            let [list, cell] = book(app).stands(cell).unwrap();
            let above = f32::from(cell.top() - list.top());
            (above, f32::from(list.bottom() - cell.bottom()))
        })
    };
    let (above, below) = reveal(cx, 5, 1);
    assert!((above - below).abs() < 2., "{above} {below}");
    let (above, _) = reveal(cx, 5, 3);
    assert!(above.abs() < 2., "{above}");
    // This one is in view already.
    assert_eq!(reveal(cx, 5, 2).0, above);
    assert_eq!(reveal(cx, 5, 0).0, above);
    run(cx, "notebook.focusTop");

    // Commands for a whole section.
    let sketch = |cx: &mut AsyncApp| view.read_with(cx, |app, _| book(app).sketch());
    click_row(cx, 5, 90., 1);
    run(cx, "notebook.section.foldSection");
    let hidden: Vec<_> = sketch(cx)
        .iter()
        .map(|line| line.contains("hidden"))
        .collect();
    assert_eq!(hidden[3..], [false, true, true, true, false, false]);
    draw(cx, "notebook-outline-folded");
    run(cx, "notebook.section.expandSection");
    assert!(sketch(cx).iter().all(|line| !line.contains("hidden")));
    let (id, handle) = view.read_with(cx, |app, _| {
        let entry = app.outline.tree.item(app.outline.rows[5].item);
        let (cell, _, folded) = book(app).entry_actions(&entry.symbol).unwrap();
        assert_eq!(folded, Some(false));
        (book(app).id.clone(), cell)
    });
    let action = notebook::SectionAction(id, handle, "notebook.section.runCells");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.section_action(&action, w, cx))
        .unwrap();
    let ran = |app: &Workbench| {
        let lines = book(app).sketch();
        let ran = lines.iter().map(|line| line.contains("=ran"));
        ran.collect::<Vec<_>>()
    };
    let section = [false, false, false, false, true, false, true, false, false];
    wait_for!(|app: &Workbench, _: &App| ran(app) == section);
    draw(cx, "notebook-outline-ran");

    // The entries follow the text.
    run(cx, "notebook.focusBottom");
    press(cx, "enter");
    press(cx, "cmd-home");
    press(cx, "z");
    wait_for!(|app: &Workbench, _: &App| outline(app).last().unwrap() == " zx0 = 8");

    println!(
        "Verified the outline of a notebook, its breadcrumbs, Go to Symbol, headings that stay in view, and commands for sections."
    );
}
