//! Two versions of a notebook side by side: cells that changed, are new or
//! gone, their metadata and outputs, and parts that come back.
use super::*;
use gpui::AsyncApp;
use source_control::git_fixture::run as git;

fn encoded(data: impl AsRef<[u8]>) -> String {
    base64::Engine::encode(&base64::prelude::BASE64_STANDARD, data)
}

fn picture(color: [u8; 3]) -> String {
    let mut file = std::io::Cursor::new(Vec::new());
    let image = image::RgbImage::from_pixel(120, 60, image::Rgb(color));
    image.write_to(&mut file, image::ImageFormat::Png).unwrap();
    encoded(file.into_inner())
}

fn text(text: &str) -> Value {
    json!([{"mime": "text/plain", "base64": encoded(text)}])
}

/// Both versions as the files of the example extension.
fn versions() -> [Value; 2] {
    let code = |text: &str| json!({"language": "plaintext", "text": text});
    let with = |text: &str, metadata: Value, outputs: Value| json!({"language": "plaintext", "text": text, "metadata": metadata, "outputs": outputs});
    let image = |color| json!([{"mime": "image/png", "base64": picture(color)}]);
    let long = |last: &str| {
        let lines: String = (1..=30).map(|line| format!("line {line}\n")).collect();
        lines + last
    };
    let same = [
        json!({"language": "markdown", "text": "# Report"}),
        code("load the data"),
        code("clean the data"),
    ];
    let mut before = same.to_vec();
    before.extend([
        with(
            "plot width=100\nshow",
            json!({"tags": ["draft"]}),
            json!([text("old numbers\n1 2 3"), image([190, 40, 50])]),
        ),
        code("this step is not needed any more"),
        code("save the result"),
        code(&long("the end")),
    ]);
    let mut after = same.to_vec();
    after.extend([
        with(
            "plot width=200\nshow",
            json!({"tags": ["final"]}),
            json!([text("new numbers\n1 2 4"), image([40, 90, 190])]),
        ),
        code("save the result"),
        // Of another kind, so it cannot belong to the cell that is gone.
        json!({"language": "markdown", "text": "A summary for the people who read the report"}),
        code(&long("the new end")),
    ]);
    [
        json!({"metadata": {"title": "Report", "year": 2025}, "cells": before}),
        json!({"metadata": {"title": "Report", "year": 2026}, "cells": after}),
    ]
}

fn jupyter(source: &str, count: Option<u32>) -> String {
    let cell = json!({"cell_type": "code", "execution_count": count, "id": "one", "metadata": {},
        "outputs": [], "source": [source]});
    json!({"cells": [cell], "metadata": {"language_info": {"name": "python"}}, "nbformat": 4,
        "nbformat_minor": 5})
    .to_string()
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-compare");
    fs::create_dir_all(&base).unwrap();
    for (name, version) in ["before.gpnb", "after.gpnb"].iter().zip(versions()) {
        fs::write(base.join(name), version.to_string()).unwrap();
    }
    let save = |name: &str, source: &str| {
        fs::write(base.join(name), jupyter(source, None)).unwrap();
    };
    git(&base, &["init", "--template=", "-b", "main"]);
    git(&base, &["config", "core.autocrlf", "false"]);
    save("old.ipynb", "x = 0");
    save("new.ipynb", "x = 1");
    git(&base, &["add", "--all"]);
    git(&base, &["commit", "-m", "first"]);
    save("new.ipynb", "x = 2");
    git(&base, &["add", "--all"]);
    save("old.ipynb", "x = 1");
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("examples/notebook-extension")],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = workspace::canonicalize(root.with_file_name("notebook-compare")).unwrap();
    let after = base.join("after.gpnb");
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
    let sketch = |cx: &mut AsyncApp| {
        draw(cx, "");
        view.read_with(cx, |app, _| app.compared_sketch())
    };
    let press = |cx: &mut AsyncApp, name: &str| {
        view.read_with(cx, |app, _| app.forget_compared_marks());
        draw(cx, "");
        let at = view.read_with(cx, |app, _| app.compared_mark(name));
        let at = at.unwrap_or_else(|| panic!("{name} is not shown")).center();
        click(cx, at.x.into(), at.y.into());
        draw(cx, "");
    };
    let compare = |cx: &mut AsyncApp, old: &str, new: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.compare_files(base.join(old), base.join(new), w, cx);
            })
            .unwrap();
    };

    // The host tells which files are notebooks. Then the cells are compared.
    wait_for!(|app: &Workbench, _: &App| app.notebook_files.contains_key("*.gpnb"));
    compare(cx, "before.gpnb", "after.gpnb");
    wait_for!(|app: &Workbench, _: &App| !app.compared_sketch().is_empty());
    let closed = [
        "> notebook true",
        "hidden 3",
        "Modified I!M!O! plot width=200",
        "Delete I!mo this step is not needed any more",
        "hidden 1",
        "Insert I!m A summary for the people who read the report",
        "Modified I!mo line 1",
    ];
    assert_eq!(sketch(cx), closed);
    draw(cx, "notebook-compare");
    draw(cx, "notebook-compare");
    let found = screen_reader_probe::read(view, cx, &draw).await;
    found.find("Button", "Show Unchanged Cells");
    view.read_with(cx, |app, cx| {
        // Names and texts in JSON have their own colors.
        let colors = app.compared_colors(1, cx);
        assert!(colors.iter().any(|color| *color != colors[0]));
        let tab = app.tabs[app.active].tab_snapshot();
        assert_eq!(tab["kind"], "notebookDiff");
        assert_eq!(tab["viewType"], "gpui.text-notebook");
        // Text comparisons have other commands.
        assert!(!app.comparison_available("workbench.action.compareEditor.nextChange"));
    });

    // Cells that did not change are shown on request.
    press(cx, "show-cells hidden 0");
    let opened = sketch(cx);
    assert_eq!(
        opened[1..4],
        [
            "Unchanged im # Report",
            "Unchanged imo load the data",
            "Unchanged imo clean the data"
        ]
    );
    press(cx, "input 1");
    assert_eq!(sketch(cx)[2], "> Unchanged Imo load the data");
    draw(cx, "notebook-compare-unchanged");
    press(cx, "hide-cells 0");
    assert_eq!(sketch(cx)[1..], closed[1..]);

    // Or all of them at once.
    let hidden = "notebook.diffEditor.unchangedCellsAreHidden";
    let state = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.cells_context());
    assert_eq!(state(cx)[1], (hidden, true));
    press(cx, "notebook.diffEditor.showUnchangedCells bar");
    let all = sketch(cx);
    assert_eq!(
        all,
        [
            "notebook true",
            "> Unchanged im # Report",
            "Unchanged Imo load the data",
            "Unchanged imo clean the data",
            "Modified I!M!O! plot width=200",
            "Delete I!mo this step is not needed any more",
            "Unchanged imo save the result",
            "Insert I!m A summary for the people who read the report",
            "Modified I!mo line 1",
        ]
    );
    assert_eq!(state(cx).map(|(_, on)| on), [true, false]);
    press(cx, "notebook.diffEditor.hideUnchangedCells bar");
    assert_eq!(sketch(cx)[1..], closed[1..]);

    // The ruler has a color for each change, and scrolls.
    let ruler = "notebook.diff.overviewRuler";
    set(cx, ruler, json!(true));
    draw(cx, "notebook-compare-ruler");
    let at = view.read_with(cx, |app, _| {
        assert_eq!(app.compared_top(), 0);
        app.compared_mark("overview bar").unwrap()
    });
    assert_eq!(f32::from(at.size.width), 30.);
    let end = f32::from(at.bottom()) - 4.;
    click(cx, at.center().x.into(), end);
    draw(cx, "");
    assert!(view.read_with(cx, |app, _| app.compared_top()) > 1);
    draw(cx, "notebook-compare-ruler-end");
    click(cx, at.center().x.into(), f32::from(at.top()) + 4.);
    draw(cx, "");
    assert_eq!(view.read_with(cx, |app, _| app.compared_top()), 0);
    set(cx, ruler, json!(false));

    // The keys go from change to change and around.
    let current = |cx: &mut AsyncApp| {
        let rows = sketch(cx);
        rows.iter().position(|row| row.starts_with("> "))
    };
    press(cx, "metadata notebook");
    for row in [2, 3, 5, 6, 0, 2] {
        key(cx, "alt-f3");
        assert_eq!(current(cx), Some(row));
    }
    key(cx, "shift-alt-f3");
    assert_eq!(current(cx), Some(0));
    run(cx, "notebook.diff.action.next");

    // Outputs as text, and parts that are left out.
    press(cx, "notebook.diff.cell.switchOutputRenderingStyleToText 3");
    assert_eq!(sketch(cx)[2], "> Modified I!M!T! plot width=200");
    draw(cx, "notebook-compare-text");
    run(cx, "notebook.diff.cell.switchOutputRenderingStyleToText");
    assert_eq!(sketch(cx)[2], "> Modified I!M!O! plot width=200");
    set(cx, "notebook.diff.ignoreMetadata", json!(true));
    assert_eq!(sketch(cx)[0], "hidden 3");
    run(cx, "notebook.diff.showMetadata");
    assert_eq!(sketch(cx)[0], "notebook true");
    run(cx, "notebook.diff.showOutputs");
    draw(cx, "notebook-compare-no-outputs");
    view.read_with(cx, |app, _| {
        assert_eq!(
            app.settings.at(None, "notebook.diff.ignoreOutputs", ""),
            true
        );
    });
    run(cx, "notebook.diff.showOutputs");

    // One column, and only the lines around changes.
    run(cx, "notebook.diff.inline.toggle");
    run(cx, "notebook.diff.cell.toggleCollapseUnchangedRegions");
    draw(cx, "notebook-compare-inline");
    for _ in 0..3 {
        run(cx, "notebook.diff.action.next");
    }
    draw(cx, "notebook-compare-inline-end");
    run(cx, "notebook.diff.cell.toggleCollapseUnchangedRegions");
    run(cx, "notebook.diff.inline.toggle");

    // A part comes back into the notebook, which opens behind and is not saved.
    let tabs = view.read_with(cx, |app, _| app.tabs.len());
    let saved = fs::read(&after).unwrap();
    run(cx, "notebook.diff.action.next");
    run(cx, "notebook.diff.action.next");
    assert_eq!(current(cx), Some(2));
    press(cx, "notebook.diff.cell.revertInput 3");
    wait_for!(|app: &Workbench, _: &App| {
        let rows = app.compared_sketch();
        rows.get(2)
            .is_some_and(|row| row == "> Modified iM!O! plot width=100")
    });
    let book = view.read_with(cx, |app, _| {
        assert_eq!(app.tabs.len(), tabs + 1);
        let book = app.notebook_index(&after).unwrap();
        assert!(app.tabs[book].dirty() && app.active != book);
        book
    });
    press(cx, "notebook.diff.cell.revertOutputs 3");
    wait_for!(|app: &Workbench, _: &App| app
        .compared_sketch()
        .get(2)
        .is_some_and(|row| row == "> Modified iM!o plot width=100"));
    press(cx, "notebook.diff.cell.revertMetadata 3");
    wait_for!(|app: &Workbench, _: &App| app
        .compared_sketch()
        .get(1)
        .is_some_and(|row| row == "hidden 4"));
    // The list goes on from the cell that is hidden now.
    run(cx, "notebook.diff.action.previous");
    assert_eq!(current(cx), Some(0));
    press(cx, "notebook.diff.revertMetadata notebook");
    wait_for!(|app: &Workbench, _: &App| app.compared_sketch()[0].ends_with("notebook false"));
    draw(cx, "notebook-compare-reverted");
    assert_eq!(fs::read(&after).unwrap(), saved);

    // The notebook can undo that, and the comparison follows.
    let comparison = view.read_with(cx, |app, _| app.active);
    let activate = |cx: &mut AsyncApp, ix: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.activate(ix, w, cx))
            .unwrap();
        draw(cx, "");
    };
    activate(cx, book);
    run(cx, "notebook.focusTop");
    key(cx, "cmd-z");
    draw(cx, "");
    activate(cx, comparison);
    wait_for!(|app: &Workbench, _: &App| app.compared_sketch()[0].ends_with("notebook true"));
    activate(cx, book);
    key(cx, "cmd-z");
    draw(cx, "");
    activate(cx, comparison);
    wait_for!(|app: &Workbench, _: &App| app
        .compared_sketch()
        .iter()
        .any(|row| row.ends_with("Modified iM!o plot width=100")));

    // A cell in the notebook itself.
    run(cx, "notebook.diffEditor.showUnchangedCells");
    let on_plot = |cx: &mut AsyncApp| {
        let rows = sketch(cx);
        { rows.iter() }.any(|row| row.starts_with("> ") && row.contains(" plot "))
    };
    for _ in 0..8 {
        if on_plot(cx) {
            break;
        }
        run(cx, "notebook.diff.action.next");
    }
    press(cx, "notebook.diffEditor.2.goToCell 3");
    wait_for!(|app: &Workbench, _: &App| {
        let Tab::Notebook(page) = &app.tabs[book] else {
            return false;
        };
        app.active == book && page.selection.focus == 3
    });
    activate(cx, comparison);
    run(cx, "notebook.diffEditor.hideUnchangedCells");

    // The text of the files, and back.
    run(cx, "notebook.diff.switchToText");
    view.read_with(cx, |app, _| {
        assert!(app.compared_sketch().is_empty());
        assert_eq!(app.tabs[app.active].tab_snapshot()["kind"], "diff");
    });
    draw(cx, "notebook-compare-as-text");
    // Neither the cells nor their text have an editor.
    view.read_with(cx, |app, _| assert!(app.groups.inner(app.active).is_none()));
    run(cx, "workbench.action.toggleEditorType");
    wait_for!(|app: &Workbench, _: &App| !app.compared_sketch().is_empty());

    // Only text, if the user prefers that.
    let cells = "notebook.diff.enablePreview";
    set(cx, cells, json!(false));
    compare(cx, "old.ipynb", "new.ipynb");
    wait_for!(|app: &Workbench, _: &App| {
        let path = app
            .active_comparison()
            .and_then(|diff| diff.modified_path());
        path.is_some_and(|path| path.ends_with("new.ipynb"))
    });
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert_eq!(app.tabs[app.active].tab_snapshot()["kind"], "diff");
    });
    run(cx, "close");
    set(cx, cells, json!(true));

    // Jupyter notebooks need nothing installed.
    compare(cx, "old.ipynb", "new.ipynb");
    wait_for!(|app: &Workbench, _: &App| app.compared_sketch().len() == 2);
    assert_eq!(sketch(cx), ["notebook false", "> Modified I!mo x = 2"]);
    draw(cx, "notebook-compare-jupyter");

    // Git compares notebooks too. What is staged can only be read.
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 2);
    let changed = |cx: &mut AsyncApp, staged: bool| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let mut changes = app.git.changes.iter();
                let change = changes.find(|change| change.staged == staged).unwrap();
                app.compare_change(change.clone(), false, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    changed(cx, true);
    wait_for!(|app: &Workbench, _: &App| {
        app.active_comparison().is_some_and(|diff| !diff.writable())
            && app.compared_sketch() == ["notebook false", "> Modified I!mo x = 2"]
    });
    view.read_with(cx, |app, _| app.forget_compared_marks());
    draw(cx, "notebook-compare-staged");
    view.read_with(cx, |app, _| {
        assert!(app.compared_mark("input 0").is_some());
        assert!(
            app.compared_mark("notebook.diff.cell.revertInput 0")
                .is_none()
        );
    });
    changed(cx, false);
    wait_for!(|app: &Workbench, _: &App| {
        app.compared_sketch() == ["notebook false", "> Modified I!mo x = 1"]
    });
    press(cx, "notebook.diff.cell.revertInput 0");
    wait_for!(|app: &Workbench, _: &App| {
        app.compared_sketch() == ["notebook false", "hidden 1"]
    });

    // What is not saved, beside the file and beside copied text.
    let path = base.join("saved.ipynb");
    fs::write(&path, jupyter("x = 1", None)).unwrap();
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&path, None, w, cx);
        })
        .unwrap();
    let book = |app: &Workbench| {
        let ix = app.notebook_index(&path).filter(|ix| *ix == app.active)?;
        app.tabs[ix]
            .book()?
            .texts()
            .next()
            .map(|doc| doc.editor.clone())
    };
    wait_for!(|app: &Workbench, _: &App| book(app).is_some());
    let editor = view.read_with(cx, |app, _| book(app)).unwrap();
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            editor.update(cx, |editor, cx| editor.replace_all("x = 3", w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.tabs[app.active].dirty());
    run(cx, "compareSaved");
    wait_for!(|app: &Workbench, _: &App| {
        app.compared_sketch() == ["notebook false", "> Modified I!mo x = 3"]
    });
    draw(cx, "notebook-compare-saved");
    let texts = |app: &Workbench| {
        let diff = app.active_comparison()?;
        Some((
            diff.original.clone(),
            <[&str; 2]>::from(diff.both_texts()).map(str::to_owned),
        ))
    };
    let (original, [before, after]) = view.read_with(cx, |app, _| texts(app)).unwrap();
    assert!(original.starts_with("code-gpui-saved:"), "{original}");
    assert!(
        before.contains("x = 1") && after.contains("x = 3"),
        "{after}"
    );
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| book(app).is_some());
    view.update(cx, |_, cx| {
        clipboard::put(gpui::ClipboardItem::new_string("copied\n".into()), cx)
    });
    run(cx, review::CLIPBOARD);
    wait_for!(|app: &Workbench, _: &App| {
        texts(app).is_some_and(|(original, _)| original.starts_with(review::COPIED))
    });
    draw(cx, "notebook-compare-copied");
    let (_, [before, after]) = view.read_with(cx, |app, _| texts(app)).unwrap();
    assert_eq!(before, "copied\n");
    assert!(after.contains("x = 3"), "{after}");
    view.read_with(cx, |app, _| assert!(app.compared_sketch().is_empty()));
    assert_eq!(fs::read_to_string(&path).unwrap(), jupyter("x = 1", None));
    println!(
        "Verified comparing notebooks: cells, metadata, outputs, hidden cells, keys, settings, one column, reverting, undo, the text, Git, and what is not saved with the file and with copied text."
    );
}
