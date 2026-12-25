//! Peeking at definitions and references from the text of a cell: the room for
//! the view, the page around it, keys, the mouse, ways to other cells and to a
//! file, a second editor, and cells that go away.
use super::*;
use crate::workbench::peek::{Part, Peek, Row};
use gpui::{
    AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point,
};

const SCRIPT: &str = "const { languages, workspace, Location, Position, Range, Uri } = require('vscode');
const fs = require('fs');
function find(pattern) {
  const file = Uri.joinPath(workspace.workspaceFolders[0].uri, 'library.note');
  const cells = workspace.notebookDocuments.flatMap(book => book.getCells()).map(cell => cell.document);
  const texts = cells.map(doc => [doc.uri, doc.getText()]);
  return [...texts, [file, fs.readFileSync(file.fsPath, 'utf8')]].flatMap(([uri, text]) =>
    text.split('\\n').flatMap((text, line) => {
      const match = pattern.exec(text);
      if (!match) return [];
      const start = match.index + match[0].length - match[1].length;
      return [new Location(uri, new Range(line, start, line, start + match[1].length))];
    }));
}
const word = (doc, at) => doc.getText(doc.getWordRangeAtPosition(at));
exports.activate = ({ subscriptions }) => subscriptions.push(
  languages.registerDefinitionProvider('note', {
    provideDefinition: (doc, at) => find(new RegExp('define (' + word(doc, at) + ')')),
  }),
  languages.registerReferenceProvider('note', {
    provideReferences: (doc, at) => find(new RegExp('(?:call|define) (' + word(doc, at) + ')')),
  }));
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-peek");
    let extension = root.with_file_name("notebook-peek-extension");
    fs::create_dir_all(&base).unwrap();
    fs::create_dir_all(&extension).unwrap();
    let cell = |text: String| json!({ "language": "note", "text": text });
    let long: Vec<_> = (0..60)
        .map(|line| match line {
            30 => "define helper in a cell".to_owned(),
            line => format!("line {line}"),
        })
        .collect();
    let book = json!({ "cells": [
        cell("first\ncall helper here\nlast".into()),
        cell(long.join("\n")),
        cell("call helper again\nend".into()),
    ]});
    fs::write(base.join("peek.gpnb"), book.to_string()).unwrap();
    let library = "define helper with care\nend\n";
    fs::write(base.join("library.note"), library).unwrap();
    let manifest = json!({
        "publisher":"local", "name":"peek", "version":"1.0.0", "engines":{"vscode":"*"},
        "main":"main.js", "activationEvents":["*"],
        "contributes":{"languages":[{"id":"note", "extensions":[".note"]}]}
    });
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    fs::write(extension.join("main.js"), SCRIPT).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("examples/notebook-extension"), extension],
    }
}

fn book(app: &Workbench, group: usize) -> &notebook::Notebook {
    let ix = app.groups.selected(group).unwrap();
    app.tabs[ix].book().unwrap()
}

fn editor(app: &Workbench, group: usize, index: usize) -> Entity<EditorState> {
    book(app, group).code().nth(index).unwrap().0.clone()
}

fn peek(app: &Workbench) -> &Peek {
    app.peek.as_ref().unwrap()
}

fn is_open(app: &Workbench, title: &str, count: usize) -> bool {
    let is = |peek: &Peek| peek.title == title && peek.places.list.len() == count;
    app.peek.as_ref().is_some_and(is)
}

/// The place that is selected in the list.
fn place(app: &Workbench) -> usize {
    match peek(app).selected {
        Row::Place(ix) => ix,
        Row::File(_) => panic!("a file is selected"),
    }
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            for _ in 0..5 {
                draw(cx, "");
            }
        }};
    }
    let base = workspace::canonicalize(root.with_file_name("notebook-peek")).unwrap();
    let path = base.join("peek.gpnb");
    let settle = |cx: &mut AsyncApp| (0..5).for_each(|_| draw(cx, ""));
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        settle(cx);
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        settle(cx);
    };
    // The cursor on the name in the text of a cell.
    let enter = |cx: &mut AsyncApp, index: usize, line: usize| {
        run(cx, "notebook.focusTop");
        match index {
            0 => run(cx, "notebook.cell.edit"),
            _ => (0..index).for_each(|_| run(cx, "notebook.focusNextEditor")),
        }
        view.update(cx, |app, cx| {
            let at = Pos { line, character: 6 };
            app.set_selection(app.active, at, at, cx);
        });
        settle(cx);
        view.read_with(cx, |app, _| {
            let ix = app.active;
            assert_eq!(app.tabs[ix].book().unwrap().cell_in_use(), index);
        });
    };
    let part = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.peek_part(w, cx))
            .unwrap()
    };
    // The view, the page and the line above the view.
    let areas = |cx: &mut AsyncApp, group: usize, index: usize, line: usize| {
        view.read_with(cx, |app, cx| {
            let page = book(app, group).page_bounds();
            let state = editor(app, group, index);
            let row = state.read(cx).row_bounds(line).unwrap();
            (peek(app).area.get(), page, row)
        })
    };
    let rows = |cx: &mut AsyncApp, group: usize, index: usize| {
        view.read_with(cx, |app, cx| {
            let rows = book(app, group).rows_on_page(index, cx);
            (rows.height / rows.line).round() as usize
        })
    };
    let click = |cx: &mut AsyncApp, position: Point<Pixels>, click_count: usize| {
        let button = MouseButton::Left;
        let down = MouseDownEvent {
            position,
            button,
            click_count,
            ..Default::default()
        };
        let up = MouseUpEvent {
            position,
            button,
            click_count,
            ..Default::default()
        };
        let over = MouseMoveEvent {
            position,
            ..Default::default()
        };
        for event in [
            PlatformInput::MouseMove(over),
            PlatformInput::MouseDown(down),
            PlatformInput::MouseUp(up),
        ] {
            handle
                .update(cx, |_, w, cx| w.dispatch_event(event, cx))
                .unwrap();
            settle(cx);
        }
    };

    wait_for!(|app: &Workbench, _: &App| {
        app.is_loaded("code-gpui.text-notebook") && app.is_loaded("local.peek")
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));

    // The view opens below the line, and the cell gets as much taller.
    enter(cx, 0, 1);
    assert_eq!(rows(cx, 0, 0), 3);
    press(cx, "f12");
    wait_for!(|app: &Workbench, _: &App| is_open(app, "Definitions", 2));
    draw(cx, "notebook-peek");
    assert_eq!(part(cx), Some(Part::List));
    assert_eq!(rows(cx, 0, 0), 3 + 12);
    let (area, page, row) = areas(cx, 0, 0, 1);
    assert!(area.top() >= row.bottom() && area.bottom() < page.bottom());
    assert!(area.size.height > row.size.height * 11., "{area:?}");
    view.read_with(cx, |app, cx| {
        let shown = peek(app).preview.as_ref().unwrap().editor.read(cx);
        assert!(shown.text().to_string().contains("define helper in a cell"));
        assert!(editor(app, 0, 0).read(cx).row_bounds(2).unwrap().top() >= area.bottom());
    });

    // Its keys leave the cells alone, and so does the preview.
    let first = view.read_with(cx, |app, _| place(app));
    press(cx, "home");
    press(cx, "right");
    press(cx, "down");
    assert_ne!(view.read_with(cx, |app, _| place(app)), first);
    draw(cx, "notebook-peek-file");
    press(cx, "cmd-k");
    press(cx, "f2");
    assert_eq!(part(cx), Some(Part::Preview));
    press(cx, "right");
    press(cx, "x");
    press(cx, "enter");
    view.read_with(cx, |app, cx| {
        let own = book(app, 0);
        assert_eq!((own.cell_in_use(), own.code().count()), (0, 3));
        assert!(!app.tabs[app.active].dirty());
        let text = editor(app, 0, 0).read(cx).text().to_string();
        assert_eq!(text, "first\ncall helper here\nlast");
    });
    // The preview copies its own line and not that of the cell.
    press(cx, "cmd-c");
    let line = view.read_with(cx, |app, cx| {
        let shown = peek(app).preview.as_ref().unwrap().editor.read(cx);
        let text = shown.value();
        let at = shown.cursor();
        let start = text[..at].rfind('\n').map_or(0, |at| at + 1);
        text[start..].lines().next().unwrap().to_owned()
    });
    let copied = cx.update(|cx| clipboard::get(cx).and_then(|item| item.text()));
    assert_eq!(copied.unwrap().trim_end(), line);
    press(cx, "escape");
    assert_eq!(rows(cx, 0, 0), 3);
    let has_keys = |cx: &mut AsyncApp, group: usize, index: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let focus = editor(app, group, index).focus_handle(cx);
                app.peek.is_none() && focus.is_focused(w)
            })
            .unwrap()
    };
    assert!(has_keys(cx, 0, 0));

    // At the end of the page, the page scrolls until all of it is there.
    enter(cx, 2, 0);
    press(cx, "shift-f12");
    wait_for!(|app: &Workbench, _: &App| is_open(app, "References", 4));
    draw(cx, "notebook-peek-end");
    let (area, page, row) = areas(cx, 0, 2, 0);
    assert!(area.bottom() <= page.bottom(), "{area:?} in {page:?}");
    assert!(row.top() >= page.top() && row.bottom() <= area.top());

    // F4 walks through the cells and to the file, and takes the view along.
    let mut seen = vec![];
    for _ in 0..4 {
        press(cx, "f4");
        wait_for!(|app: &Workbench, _: &App| is_open(app, "References", 4));
        seen.push(view.read_with(cx, |app, cx| {
            let area = peek(app).area.get();
            assert!(area.size.height > px(200.), "{area:?}");
            let line = app.peek_anchor(cx).unwrap().line;
            let index = (app.tabs[app.active].book()).map(notebook::Notebook::cell_in_use);
            if index.is_some() {
                let page = book(app, 0).page_bounds();
                assert!(area.top() > page.top() && area.bottom() <= page.bottom());
            }
            (index, line)
        }));
        draw(
            cx,
            ["notebook-peek-walk-0", "notebook-peek-walk-1", "", ""][seen.len() - 1],
        );
    }
    assert_eq!(seen, [(None, 0), (Some(0), 1), (Some(1), 30), (Some(2), 0)]);
    press(cx, "escape");
    assert!(has_keys(cx, 0, 2));

    // A click selects a row, and two clicks go to its place in another cell.
    enter(cx, 0, 1);
    press(cx, "f12");
    wait_for!(|app: &Workbench, _: &App| is_open(app, "Definitions", 2));
    let list = view.read_with(cx, |app, _| {
        peek(app).scroll.0.borrow().base_handle.bounds()
    });
    let row = |ix: f32| point(list.left() + px(60.), list.top() + px(23. * ix + 11.));
    click(cx, row(2.), 1);
    assert_eq!(part(cx), Some(Part::List));
    assert_eq!(view.read_with(cx, |app, _| book(app, 0).cell_in_use()), 0);
    click(cx, row(2.), 2);
    assert!(has_keys(cx, 0, 1));
    let cursor = view.read_with(cx, |app, cx| {
        let doc = app.tabs[app.active].text().unwrap();
        doc.current_selection(cx).0
    });
    assert_eq!((cursor.line, cursor.character), (30, 7));

    // The view stays in its editor when another one of the notebook is used.
    enter(cx, 0, 1);
    run(cx, "workbench.action.splitEditor");
    settle(cx);
    enter(cx, 0, 1);
    press(cx, "f12");
    wait_for!(|app: &Workbench, _: &App| is_open(app, "Definitions", 2));
    let both = |cx: &mut AsyncApp| [0, 1].map(|group| rows(cx, group, 0));
    assert_eq!(both(cx), [3, 15]);
    draw(cx, "notebook-peek-twice");
    run(cx, "group.first");
    assert_eq!(both(cx), [3, 15]);
    run(cx, "group.second");
    assert_eq!(both(cx), [3, 15]);

    // It goes with the text of its cell.
    enter(cx, 0, 1);
    run(cx, "notebook.cell.collapseCellInput");
    settle(cx);
    view.read_with(cx, |app, _| assert!(app.peek.is_none()));
    run(cx, "notebook.cell.expandCellInput");
    enter(cx, 0, 1);
    press(cx, "f12");
    wait_for!(|app: &Workbench, _: &App| is_open(app, "Definitions", 2));
    run(cx, "notebook.cell.delete");
    settle(cx);
    view.read_with(cx, |app, _| {
        assert!(app.peek.is_none());
        assert_eq!(book(app, 1).code().count(), 2);
    });
    println!(
        "Verified peeking from a cell: its room, the page around it, keys, the preview, a walk through cells and a file, clicks, a second editor, and cells that go away."
    );
}
