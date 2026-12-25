//! Breadcrumbs above the text: their lists, keys, commands and settings.
use super::*;
use crate::workbench::crumbs::{Part, Rows};
use gpui::{AsyncApp, Modifiers};

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("crumbs");
    for folder in ["src/birds", "src/cats", ".vscode"] {
        fs::create_dir_all(base.join(folder)).unwrap();
    }
    let robin = format!(
        "class Robin {{\n  method sing {{\n    const tune\n  }}\n  method fly {{\n  }}\n}}\nclass Nest {{\n}}\n{}function zebra {{\n}}\n",
        "// far away\n".repeat(60)
    );
    for (file, text) in [
        ("src/birds/robin.txt", robin.as_str()),
        ("src/birds/wren.txt", "class Wren {\n}\n"),
        ("src/cats/tabby.txt", "no symbols\n"),
        ("src/notes.txt", "no symbols\n"),
        (".vscode/settings.json", "{}"),
    ] {
        fs::write(base.join(file), text).unwrap();
    }
    let extension = root.with_file_name("crumbs-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"crumbs","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { languages, DocumentSymbol, Range, SymbolKind } = require('vscode');
const kinds = { class: SymbolKind.Class, method: SymbolKind.Method, const: SymbolKind.Constant,
  function: SymbolKind.Function };
exports.activate = context => context.subscriptions.push(
  languages.registerDocumentSymbolProvider('plaintext', { provideDocumentSymbols(document) {
    const top = { children: [] }, open = [top];
    for (let line = 0; line < document.lineCount; line++) {
      const { text, range } = document.lineAt(line);
      const found = /^ *(class|method|const|function) (\w+)/.exec(text);
      if (found) {
        const from = found[0].length - found[2].length;
        const symbol = new DocumentSymbol(found[2], '', kinds[found[1]], range, new Range(line, from, line, found[0].length));
        open.at(-1).children.push(symbol);
        if (text.endsWith('{')) open.push(symbol);
      } else if (/^ *}/.test(text)) {
        const symbol = open.pop();
        symbol.range = symbol.range.union(range);
      }
    }
    return top.children;
  } }));
",
    )
    .unwrap();
    Launch {
        files: vec![base.join("src/birds/robin.txt").into()],
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        extensions: vec![extension],
    }
}

/// The parts of the active group.
pub(super) fn parts(app: &Workbench) -> String {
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
    names.join(" ")
}

/// The rows of the open list. A star marks the selected one.
pub(super) fn rows(app: &Workbench) -> String {
    let Some(list) = &app.crumbs.list else {
        return String::new();
    };
    let names: Vec<_> = match &list.rows {
        Rows::Files { rows, .. } => rows.iter().map(|r| super::super::name(&r.path)).collect(),
        Rows::Symbols { rows, .. } => {
            let pane = app.crumbs.pane(app.groups.focused()).unwrap();
            let name = |r: &outline::model::Row| pane.tree.item(r.item).symbol.name.clone();
            rows.iter().map(name).collect()
        }
    };
    let star = |(row, name): (usize, &String)| {
        let star = if list.selected == Some(row) { "*" } else { "" };
        format!("{star}{name}")
    };
    names
        .iter()
        .enumerate()
        .map(star)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The line of the cursor, and how far the text has moved up.
fn place(app: &Workbench, cx: &App) -> (usize, f64) {
    let editor = app.tabs[app.active].editor().unwrap().read(cx);
    let line = Pos::at(editor.text(), editor.cursor()).line;
    (line, editor.scroll_y_f64())
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    macro_rules! wait_for {
        ($test:expr) => {{
            wait_until!(view, cx, $test);
            draw(cx, "");
        }};
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &'static str, value: Value| {
        view.update(cx, |app, cx| app.set_preference(true, name, value, cx));
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let go = |cx: &mut AsyncApp, line: usize| {
        let at = Pos { line, character: 0 };
        view.update(cx, |app, cx| app.jump(at, at, cx));
        draw(cx, "");
    };
    let part = |cx: &mut AsyncApp, ix: usize| {
        let at = view.read_with(cx, |app, _| {
            let pane = app.crumbs.pane(app.groups.focused()).unwrap();
            pane.scroll.bounds_for_item(2 * ix).unwrap().center()
        });
        click(cx, at.x.into(), at.y.into(), 1, Modifiers::none());
        draw(cx, "");
    };
    let row = |cx: &mut AsyncApp, ix: usize, x: f32, count: usize| {
        let (left, top) = view.read_with(cx, |app, _| {
            let list = app.crumbs.list.as_ref().unwrap();
            let handle = &list.scroll.0.borrow().base_handle;
            let (origin, offset) = (handle.bounds().origin, handle.offset());
            (f32::from(origin.x), f32::from(origin.y + offset.y))
        });
        let y = top + ix as f32 * 22. + 11.;
        click(cx, left + x, y, count, Modifiers::none());
        draw(cx, "");
    };
    let shown = |cx: &mut AsyncApp| view.read_with(cx, |app, _| (parts(app), rows(app)));
    let list = |cx: &mut AsyncApp| shown(cx).1;
    let at = |cx: &mut AsyncApp| view.read_with(cx, place);
    let file = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| super::super::name(app.active_path().unwrap()))
    };

    // The symbols around the cursor follow the file.
    wait_for!(|app: &Workbench, _: &App| parts(app).ends_with("robin.txt Robin"));
    go(cx, 2);
    assert_eq!(shown(cx).0, "src birds robin.txt Robin sing tune");
    draw(cx, "crumbs");
    go(cx, 20);
    assert_eq!(shown(cx).0, "src birds robin.txt …");

    // The list of symbols shows each one in the editor, and Escape goes back.
    go(cx, 2);
    let before = at(cx);
    press(cx, "cmd-shift-.");
    assert_eq!(list(cx), "Robin sing *tune fly Nest zebra");
    draw(cx, "crumbs-symbols");
    press(cx, "end");
    assert!(at(cx).1 != before.1, "{:?} {before:?}", at(cx));
    let band = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.found.marks.band());
    assert_eq!(band(cx), Some(69..70));
    draw(cx, "crumbs-preview");
    press(cx, "escape");
    assert_eq!(band(cx), None);
    assert_eq!((at(cx), list(cx).as_str()), (before, ""));
    press(cx, "cmd-shift-.");
    press(cx, "z");
    press(cx, "enter");
    assert_eq!((at(cx).0, list(cx).as_str()), (69, ""));
    assert!(view.read_with(cx, |app, _| app.crumbs.at.is_none()));

    // Without a list the arrows go from part to part, and stop at the ends.
    go(cx, 4);
    press(cx, "cmd-shift-;");
    draw(cx, "crumbs-focus");
    let focus = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.crumbs.at);
    assert_eq!(focus(cx), Some(4));
    press(cx, "right");
    assert_eq!(focus(cx), Some(4));
    for _ in 0..3 {
        press(cx, "left");
    }
    assert_eq!((focus(cx), list(cx).as_str()), (Some(1), ""));
    press(cx, "down");
    assert_eq!(list(cx), "*birds cats notes.txt");
    let next = if cfg!(target_os = "macos") {
        "alt-right"
    } else {
        "cmd-right"
    };
    press(cx, next);
    assert_eq!(list(cx), "*robin.txt wren.txt");
    press(cx, next);
    assert_eq!(list(cx), "*Robin Nest zebra");
    press(cx, "right");
    assert_eq!(list(cx), "*Robin sing fly Nest zebra");
    press(cx, "escape");
    press(cx, "cmd-shift-;");
    press(cx, "left");
    press(cx, "space");
    assert_eq!((focus(cx), at(cx).0), (None, 0));

    // The mouse opens and closes lists, folders in them, and files.
    part(cx, 1);
    row(cx, 1, 100., 1);
    assert_eq!(list(cx), "birds *cats tabby.txt notes.txt");
    draw(cx, "crumbs-files");
    part(cx, 1);
    assert_eq!(list(cx), "");
    part(cx, 2);
    row(cx, 1, 100., 1);
    assert_eq!((file(cx).as_str(), list(cx).as_str()), ("wren.txt", ""));
    wait_for!(|app: &Workbench, _: &App| parts(app) == "src birds wren.txt Wren");
    part(cx, 2);
    press(cx, "up");
    press(cx, "cmd-enter");
    let groups = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.groups.len());
    assert_eq!((groups(cx), file(cx).as_str()), (2, "robin.txt"));
    wait_for!(|app: &Workbench, _: &App| parts(app) == "src birds robin.txt Robin");
    draw(cx, "crumbs-groups");
    // A click on the breadcrumbs of another group goes there first.
    let other = view.read_with(cx, |app, _| {
        let pane = app.crumbs.pane(0).unwrap();
        pane.scroll.bounds_for_item(6).unwrap().center()
    });
    click(cx, other.x.into(), other.y.into(), 1, Modifiers::none());
    draw(cx, "");
    assert_eq!(
        (file(cx).as_str(), list(cx).as_str()),
        ("wren.txt", "*Wren")
    );
    press(cx, "escape");
    run(cx, "workbench.action.closeEditorsInOtherGroups");

    // Commands and settings.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let path = app.workspace.root.join("src/birds/robin.txt");
            app.open_file(&path, None, w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| parts(app).starts_with("src birds robin.txt R"));
    go(cx, 2);
    run(cx, "breadcrumbs.copyPath");
    let copied = |cx: &mut AsyncApp| {
        cx.update(|cx| clipboard::get(cx).and_then(|item| item.text()))
            .unwrap_or_default()
    };
    assert_eq!(copied(cx), "Robin.sing.tune");
    set(cx, "breadcrumbs.symbolPathSeparator", json!("::"));
    run(cx, "breadcrumbs.copyPath");
    assert_eq!(copied(cx), "Robin::sing::tune");
    set(cx, "breadcrumbs.showConstants", json!(false));
    assert_eq!(shown(cx).0, "src birds robin.txt Robin sing");
    set(cx, "breadcrumbs.symbolSortOrder", json!("name"));
    press(cx, "cmd-shift-.");
    assert_eq!(list(cx), "Nest Robin fly *sing zebra");
    press(cx, "escape");
    set(cx, "breadcrumbs.filePath", json!("last"));
    set(cx, "breadcrumbs.symbolPath", json!("last"));
    set(cx, "breadcrumbs.icons", json!(false));
    assert_eq!(shown(cx).0, "robin.txt sing");
    draw(cx, "crumbs-short");
    set(cx, "breadcrumbs.symbolPath", json!("off"));
    assert_eq!(shown(cx).0, "robin.txt");
    set(cx, "breadcrumbs.filePath", json!("off"));
    draw(cx, "crumbs-empty");
    set(cx, "breadcrumbs.filePath", json!("on"));
    set(cx, "breadcrumbs.symbolPath", json!("on"));
    run(cx, "breadcrumbs.toggle");
    assert!(view.read_with(cx, |app, _| !app.crumbs_shown().0));
    draw(cx, "crumbs-off");
    // The key turns them on again, and shows the last list.
    press(cx, "cmd-shift-.");
    assert_eq!(list(cx), "*robin.txt wren.txt");
    press(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| parts(app) == "src birds robin.txt Robin sing");

    // A new file has no breadcrumbs, so the key replaces the next value.
    run(cx, "new");
    for letter in ["t", "r", "u", "e"] {
        press(cx, letter);
    }
    press(cx, "cmd-shift-.");
    let text = view.read_with(cx, |app, cx| {
        let editor = app.tabs[app.active].editor().unwrap().read(cx);
        editor.text().to_string()
    });
    assert_eq!((text.as_str(), list(cx).as_str()), ("false", ""));
    draw(cx, "crumbs-untitled");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let path = app.workspace.root.join("src/birds/robin.txt");
            app.open_file(&path, None, w, cx);
        })
        .unwrap();
    draw(cx, "");

    // Several workspace folders are a part of their own. Without room the end
    // of the row stays in sight.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let other = app.workspace.root.with_file_name("meadow");
            fs::create_dir_all(other.join("hedge")).unwrap();
            app.folder_changes.decisions.push_back(true);
            app.change_folders(None, vec![other], w, cx);
        })
        .unwrap();
    let all = "crumbs src birds robin.txt Robin sing";
    wait_for!(|app: &Workbench, _: &App| parts(app) == all);
    part(cx, 0);
    assert_eq!(list(cx), "*crumbs meadow");
    row(cx, 1, 18., 1);
    assert_eq!(list(cx), "crumbs *meadow hedge");
    draw(cx, "crumbs-folders");
    press(cx, "escape");
    for _ in 0..3 {
        run(cx, "split");
    }
    wait_for!(|app: &Workbench, _: &App| parts(app) == all);
    draw(cx, "crumbs-narrow");
    let moved = view.read_with(cx, |app, _| {
        let pane = app.crumbs.pane(app.groups.focused()).unwrap();
        pane.scroll.offset().x
    });
    assert!(moved < px(0.), "{moved:?}");
    println!(
        "Verified breadcrumbs with folders, files and symbols, their lists with keys and the mouse, previews in the editor, groups, copying and settings."
    );
}
