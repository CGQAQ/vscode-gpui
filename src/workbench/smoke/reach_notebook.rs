//! A notebook can be used without a mouse: its toolbar, the buttons of the
//! chosen cell, its outputs, what stands for collapsed parts, and the parts of
//! a comparison of notebooks.
use super::*;
use crate::workbench::source_control::git_fixture::run as git;
use gpui::{AnyWindowHandle, AsyncApp};
use reach_bars_probe::strike;
use reach_probe::unreached;
use screen_reader_probe::read;

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("reach-notebook")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir(&base).unwrap();
    let text = notebook_find_probe::example();
    fs::write(base.join("fruit.ipynb"), &text).unwrap();
    fs::write(base.join("other.txt"), "other\n").unwrap();
    git(&base, &["init", "-b", "main"]);
    git(&base, &["add", "."]);
    git(&base, &["commit", "-m", "first"]);
    let changed = text.replace("count(60)", "count(61)");
    fs::write(base.join("changed.ipynb"), &text).unwrap();
    git(&base, &["add", "."]);
    git(&base, &["commit", "-m", "second"]);
    fs::write(base.join("changed.ipynb"), changed).unwrap();
    Launch {
        files: vec![base.join("fruit.ipynb").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    root: &Path,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
            }
            wait_until!(view, cx, $condition);
            draw(cx, "");
        }};
    }
    let update =
        |cx: &mut AsyncApp, run: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| run(app, w, cx))
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        strike(cx, handle, name);
        draw(cx, "");
    };
    // The button with the keyboard, without the name of the notebook.
    let here = |cx: &mut AsyncApp| -> String {
        let id = handle.update(cx, |_, w, cx| view.read(cx).parts.links.focused(w));
        let id = id.unwrap().map_or("none".into(), |id| id.to_string());
        let own = view.read_with(cx, |app, _| match app.tabs.get(app.active) {
            Some(Tab::Notebook(book)) => book.name_of_view(),
            _ => "no notebook".into(),
        });
        id.replace(&own, "")
    };
    let head = |cx: &mut AsyncApp, id: &str| {
        let id = SharedString::from(id.to_owned());
        update(cx, &|app, w, cx| {
            let focus = app.parts.links.focus(id.clone(), cx);
            w.focus(&focus, cx);
        });
    };
    let bar = |cx: &mut AsyncApp, start: &str| {
        let mut bars = view.read_with(cx, |app, _| app.parts.links.bars.like(start));
        assert_eq!(bars.len(), 1, "{start}: {bars:?}");
        let (_, ids) = bars.remove(0);
        ids
    };
    // The chosen cell, how many are selected and there, and what has the keyboard.
    let state = |cx: &mut AsyncApp| {
        let glance = handle.update(cx, |_, w, cx| {
            let app = view.read(cx);
            match app.tabs.get(app.active) {
                Some(Tab::Notebook(book)) => book.glance(w, cx),
                _ => panic!("No notebook is in front"),
            }
        });
        glance.unwrap()
    };
    let menu = || menu_key_probe::opened().pop().map(|menu| menu.0);
    let in_sight = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let Some(Tab::Notebook(book)) = app.tabs.get(app.active) else {
                return false;
            };
            book.area().contains(&app.parts.links.corner())
        })
    };
    // Only the mouse reaches these.
    let gaps = std::cell::RefCell::new(vec![]);
    let missing = |cx: &mut AsyncApp, place: &str, counts: &dyn Fn(&str) -> bool| {
        let app = view.downgrade();
        let all = app.update_in(cx, |_, w, _| unreached(w)).unwrap();
        let all = all.into_iter().filter(|line| counts(line));
        gaps.borrow_mut()
            .extend(all.map(|line| format!("{place}: {line}")));
    };
    read(view, cx, &draw).await;
    wait_for!(|app: &Workbench, _: &App| {
        matches!(app.tabs.get(app.active), Some(Tab::Notebook(book)) if book.code().next().is_some())
    });

    // The toolbar is one stop. Tab goes on to the list of cells.
    let tools = bar(cx, "notebook-tools-");
    head(cx, &tools[0]);
    let mut names = vec![here(cx)];
    for _ in 1..tools.len() {
        press(cx, "right");
        names.push(here(cx));
    }
    let expected = [
        "addCode",
        "addMarkdown",
        "notebook.execute",
        "selectAllCells",
        "more",
        "notebook.selectKernel",
    ];
    assert_eq!(names, expected.map(|name| format!("notebook--{name}")));
    press(cx, "left");
    press(cx, "enter");
    assert_eq!(menu().as_deref(), Some("notebook-more"));
    press(cx, "escape");
    head(cx, &tools[0]);
    for _ in 0..3 {
        press(cx, "right");
    }
    press(cx, "enter");
    // The cells that it chose have the keyboard.
    let chosen = state(cx);
    assert_eq!((chosen.1, chosen.2, chosen.3), (6, 6, "list"));
    press(cx, "shift-tab");
    assert_eq!(here(cx), "notebook--selectAllCells");
    draw(cx, "reach-notebook-tools");
    press(cx, "tab");
    assert_eq!(state(cx).3, "list");
    command(cx, "notebook.focusTop");
    assert_eq!(state(cx), (0, 1, 6, "list"));

    // The buttons of the chosen cell come next, wherever it is.
    press(cx, "tab");
    assert_eq!(here(cx), "notebook-cell--fold");
    press(cx, "enter");
    assert_eq!(here(cx), "notebook-cell--fold");
    press(cx, "tab");
    assert_eq!(here(cx), "in-cell--notebook.unfold");
    draw(cx, "reach-notebook-folded");
    press(cx, "enter");
    press(cx, "right");
    assert_eq!(state(cx).3, "list");
    press(cx, "tab");
    press(cx, "right");
    assert_eq!(here(cx), "notebook-cell--notebook.section.runCells");
    press(cx, "right");
    assert_eq!(here(cx), "notebook-cell--notebook.cell.edit");
    press(cx, "escape");
    assert_eq!(state(cx), (0, 1, 6, "list"));
    // The other keys are for the list, also from a button.
    press(cx, "tab");
    press(cx, "home");
    press(cx, "down");
    assert_eq!(state(cx), (1, 1, 6, "list"));
    press(cx, "down");
    press(cx, "tab");
    assert_eq!(here(cx), "notebook-cell--run");
    press(cx, "right");
    press(cx, "right");
    press(cx, "right");
    assert_eq!(here(cx), "notebook-cell--notebook.cell.split");
    draw(cx, "reach-notebook-cell");
    press(cx, "home");
    press(cx, "shift-tab");
    assert_eq!(state(cx), (2, 1, 6, "list"));

    // The output is longer than the page. What gets the keyboard is in sight.
    command(cx, "notebook.cell.focusInOutput");
    assert_eq!(state(cx).3, "output");
    let mut links = vec![];
    for _ in 0..5 {
        press(cx, "tab");
        links.push(here(cx));
        draw(cx, "");
        assert!(in_sight(cx), "{links:?}");
    }
    let expected = ["output-menu", "scroll", "whole", "adjust"];
    let expected = expected.map(|name| format!("in-cell--{name}-2-0"));
    assert_eq!(links[..4], expected);
    assert_eq!(links[4], "in-cell--notebook.cell.insertCodeCellBelow");
    draw(cx, "reach-notebook-output");
    missing(cx, "notebook", &|line| {
        // The other cells get their buttons when they are chosen.
        let other = [0, 1, 3, 4, 5].iter().any(|cell| {
            line.contains(&format!("-{cell}-0")) || line.contains(&format!("\", {cell})"))
        });
        !other
    });
    for _ in 0..4 {
        press(cx, "shift-tab");
    }
    assert_eq!(here(cx), "in-cell--output-menu-2-0");
    draw(cx, "reach-notebook-menu");
    press(cx, "enter");
    assert_eq!(menu().as_deref(), Some("cell-output"));
    press(cx, "escape");
    assert_eq!(state(cx), (2, 1, 6, "list"));
    command(cx, "notebook.cell.focusInOutput");
    press(cx, "tab");
    press(cx, "tab");
    press(cx, "tab");
    press(cx, "tab");
    press(cx, "tab");
    press(cx, "right");
    press(cx, "enter");
    assert_eq!((state(cx).2, state(cx).3), (7, "text"));
    press(cx, "escape");
    press(cx, "cmd-z");
    assert_eq!(state(cx).2, 6);

    // A line stands for a collapsed text.
    command(cx, "notebook.focusTop");
    press(cx, "down");
    command(cx, "notebook.cell.collapseCellInput");
    press(cx, "tab");
    press(cx, "tab");
    assert_eq!(here(cx), "in-cell--notebook.cell.expandCellInput");
    press(cx, "enter");
    let has_line = |cx: &mut AsyncApp| here(cx).contains("expandCellInput");
    assert!(!has_line(cx));

    // A button of a notebook in another group is for that one.
    command(cx, "notebook.focusTop");
    command(cx, "workbench.action.splitEditorRight");
    let path = base.join("other.txt");
    update(cx, &|app, w, cx| {
        app.open_file(&path, None, w, cx);
    });
    let is_text = |app: &Workbench| matches!(app.tabs.get(app.active), Some(Tab::Doc(_)));
    assert!(view.read_with(cx, |app, _| is_text(app)));
    // Half as wide, it has fewer buttons and the others are in its menu.
    let wide = tools.iter().any(|id| id.ends_with("selectAllCells"));
    let tools = bar(cx, "notebook-tools-");
    let narrow = tools.iter().any(|id| id.ends_with("selectAllCells"));
    assert!(wide && !narrow, "{tools:?}");
    let more = tools.iter().find(|id| id.ends_with("-more"));
    head(cx, more.unwrap());
    press(cx, "enter");
    assert!(!view.read_with(cx, |app, _| is_text(app)));
    assert_eq!(menu().as_deref(), Some("notebook-more"));
    draw(cx, "reach-notebook-more");
    let entries: Vec<_> = (menu_key_probe::items().into_iter())
        .map(|entry| entry.0)
        .collect();
    let has = |title: &str| entries.iter().any(|entry| entry.contains(title));
    assert!(has("Select All") && !has("Add Code Cell"), "{entries:?}");
    press(cx, "escape");

    // The parts of two versions, side by side. A screen reader gets the text.
    let support = "editor.accessibilitySupport";
    view.update(cx, |app, cx| {
        app.settings.user[support] = json!("off");
        app.apply_settings(cx);
    });
    let path = base.join("changed.ipynb");
    update(cx, &|app, w, cx| {
        app.open_file(&path, None, w, cx);
    });
    command(cx, "git.openChange");
    let version = |app: &Workbench| match app.tabs.get(app.active) {
        Some(Tab::Diff(diff, _)) if diff.has_cells() => Some(diff.version),
        _ => None,
    };
    wait_for!(|app: &Workbench, _: &App| version(app).is_some());
    let version = view.read_with(cx, |app, _| version(app)).unwrap();
    let tools = bar(cx, &format!("compared-cells-{version}"));
    head(cx, &tools[0]);
    press(cx, "tab");
    let mut stops = vec![];
    while here(cx).starts_with("compared-") && stops.len() < 30 {
        stops.push(here(cx).replace(&format!("compared-{version}-"), ""));
        press(cx, "tab");
    }
    draw(cx, "reach-notebook-compared");
    let expected = [
        "metadata-metadata",
        "hidden-0-show",
        "2-input",
        // The first of three buttons.
        "2-input-notebook.diffEditor.2.goToCell",
        "2-metadata",
        "2-outputs",
        "hidden-3-show",
    ];
    assert_eq!(stops, expected);
    // Two clicks on the line do the same as its button.
    missing(cx, "compared notebooks", &|line| {
        !line.contains("hidden-cells")
    });
    let first = format!("compared-{version}-2-input");
    let is_open = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let start = format!("compared-{version}-2-input");
            app.parts.links.bars.like(&start).len()
        })
    };
    assert_eq!(is_open(cx), 1);
    head(cx, &first);
    press(cx, "enter");
    assert_eq!(here(cx), first);
    draw(cx, "reach-notebook-closed");
    head(cx, &format!("compared-{version}-hidden-0-show"));
    press(cx, "enter");
    let shown = bar(cx, &format!("compared-{version}-0-input"));
    assert!(!shown.is_empty(), "{shown:?}");

    let gaps = gaps.into_inner();
    assert!(
        gaps.is_empty(),
        "only the mouse reaches these:\n{}",
        gaps.join("\n")
    );
    println!(
        "Verified a notebook without a mouse: the toolbar, buttons of the chosen cell, outputs, collapsed parts, a second group and a comparison of notebooks."
    );
}
