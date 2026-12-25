//! Open Editors, the Outline of real symbol and problem providers, and the
//! Timeline around the files in Explorer: rows, keys, menus, sizes and what a
//! profile and a folder remember.
use super::*;
use explorer::sections::Section;
use gpui::{AsyncApp, Modifiers};
use open_editors::{Key, Row};

const ZOO: &str = "class Zoo {
  open() {}
  close() {}
}
function animals() {
  const count = 1;
}
const area = 2;
";

pub(super) fn launch(root: &Path) -> Launch {
    fs::write(root.join("zoo.js"), ZOO).unwrap();
    let extension = root.with_file_name("symbols-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"symbols","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
            "commands":[{"command":"symbols.list","title":"List This Editor"},{"command":"symbols.words","title":"Words"}],
            "menus":{"openEditors/context":[{"command":"symbols.list","when":"resourceExtname == .js"}]}
        }
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { commands, languages, window, Diagnostic, DiagnosticSeverity, DocumentSymbol, Range, SymbolKind, SymbolTag } = require('vscode');
const kinds = { class: SymbolKind.Class, function: SymbolKind.Function, const: SymbolKind.Constant };
function symbols(doc) {
  const roots = [];
  let parent;
  for (let line = 0; line < doc.lineCount; line++) {
    const { text } = doc.lineAt(line);
    const found = /^( *)(?:(class|function|const) )?(\w+)/.exec(text);
    if (!found) {
      if (text === '}') {
        parent.range = new Range(parent.range.start.line, 0, line, 1);
        parent = undefined;
      }
      continue;
    }
    const start = found[0].length - found[3].length;
    const all = new Range(line, found[1].length, line, text.length);
    const item = new DocumentSymbol(found[3], found[2] ?? '()', kinds[found[2]] ?? SymbolKind.Method,
      all, new Range(line, start, line, found[0].length));
    if (item.name === 'close') item.tags = [SymbolTag.Deprecated];
    (parent?.children ?? roots).push(item);
    if (text.endsWith('{')) parent = item;
  }
  return roots;
}
exports.activate = context => {
  const problems = languages.createDiagnosticCollection('zoo');
  context.subscriptions.push(problems,
    languages.registerDocumentSymbolProvider('javascript', { provideDocumentSymbols: symbols }),
    commands.registerCommand('symbols.words', () => {
      const words = doc => symbols(doc).filter(symbol => symbol.name === 'area');
      const provider = languages.registerDocumentSymbolProvider('javascript', { provideDocumentSymbols: words }, { label: 'Words' });
      context.subscriptions.push(provider, commands.registerCommand('symbols.fewer', () => provider.dispose()));
    }),
    commands.registerCommand('symbols.problems', () => {
      const at = (line, severity) => new Diagnostic(new Range(line, 2, line, 6), 'Fixture', severity);
      problems.set(window.activeTextEditor.document.uri, [
        at(2, DiagnosticSeverity.Error), at(5, DiagnosticSeverity.Warning), at(5, DiagnosticSeverity.Warning),
        at(1, DiagnosticSeverity.Information),
      ]);
    }),
    commands.registerCommand('symbols.list', (uri, editor) =>
      window.showInformationMessage(`listed ${uri.path.split('/').pop()} ${editor.groupId} ${editor.editorIndex}`)));
  window.showInformationMessage('symbols ready');
};
"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![root.to_owned()]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![extension],
    }
}

/// The rows of the Outline, indented, with `+` for a closed symbol.
fn outline(app: &Workbench) -> Vec<String> {
    let line = |row: &outline::model::Row| {
        let closed = if row.open == Some(false) { "+" } else { "" };
        let name = &app.outline.tree.item(row.item).symbol.name;
        format!("{}{closed}{name}", " ".repeat(row.depth))
    };
    app.outline.rows.iter().map(line).collect()
}

fn selected(app: &Workbench) -> Option<String> {
    let row = &app.outline.rows[app.outline.selected()?];
    Some(app.outline.tree.item(row.item).symbol.name.clone())
}

/// The rows of Open Editors: a group, or the name of an editor.
fn editors(app: &Workbench) -> Vec<String> {
    let line = |row: Row| match row {
        Row::Group(group) => format!("#{}", group + 1),
        Row::Editor { ix, .. } => app.tab_name(ix),
    };
    app.open_editor_rows().into_iter().map(line).collect()
}

fn caret(app: &Workbench) -> (Pos, Pos) {
    app.tabs[app.active].doc().unwrap().selection
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
) {
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&root.join(name), None, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let said = |text: &'static str| {
        move |app: &Workbench, _: &App| app.output.iter().any(|line| line == text)
    };
    let shows = |rows: &'static [&'static str]| {
        move |app: &Workbench, _: &App| {
            app.outline.status == outline::Status::Ready && outline(app) == rows
        }
    };
    // Where a row is, counted in the list of a section.
    let row_at = |cx: &mut AsyncApp, section: Section, row: usize| {
        view.read_with(cx, |app, _| {
            let list = match section {
                Section::Outline => app.outline.bounds[1],
                _ => app.open_editors.bounds[1],
            };
            let y = f32::from(list.top()) + row as f32 * 22. + 11.;
            (f32::from(list.left()), y)
        })
    };
    let click_row = |cx: &mut AsyncApp, section, row, x: f32, count, mods| {
        let (left, y) = row_at(cx, section, row);
        click(cx, left + x, y, count, mods);
        draw(cx, "");
    };
    let none = Modifiers::none();
    let focused = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, _| {
                [
                    app.outline.focus.is_focused(w),
                    app.open_editors.focus.is_focused(w),
                ]
            })
            .unwrap()
    };
    wait_until!(view, cx, said("symbols ready"));

    // Outline and Timeline wait below the files. Open Editors is hidden.
    open(cx, "zoo.js");
    view.read_with(cx, |app, _| {
        assert!(!app.sections.shown(Section::OpenEditors));
        assert!(app.sections.shown(Section::Outline) && !app.section_open(Section::Outline));
        assert!(app.outline.rows.is_empty() && app.timeline.label().is_none());
    });
    draw(cx, "explorer-views-closed");
    command(cx, outline::FOCUS);
    wait_until!(
        view,
        cx,
        shows(&["Zoo", " open", " close", "animals", " count", "area"])
    );
    assert_eq!(focused(cx), [true, false]);

    // Problems count for the innermost symbol and mark the ones around it.
    command(cx, "symbols.problems");
    view.update(cx, |app, _| app.execute("symbols.problems"));
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let rows = &app.outline.rows;
        let found = rows.iter().map(|row| app.outline.tree.item(row.item));
        let counts: Vec<_> = found
            .map(|item| item.trouble.map(|t| (t.count, t.error)))
            .collect();
        counts
            == [
                Some((0, true)),
                None,
                Some((1, true)),
                Some((0, false)),
                Some((2, false)),
                None,
            ]
    });
    draw(cx, "explorer-views-outline");

    // A click shows the symbol and keeps the keyboard. Two select all of it.
    click_row(cx, Section::Outline, 3, 90., 1, none);
    view.read_with(cx, |app, _| {
        let name = Pos {
            line: 4,
            character: 9,
        };
        assert_eq!(caret(app), (name, name));
        assert_eq!(selected(app).unwrap(), "animals");
    });
    assert_eq!(focused(cx), [true, false]);
    click_row(cx, Section::Outline, 3, 90., 2, none);
    view.read_with(cx, |app, _| {
        let place = |line, character| Pos { line, character };
        assert_eq!(caret(app), (place(4, 0), place(6, 1)));
    });
    assert_eq!(focused(cx), [false, false]);

    // Only the twistie and the keys open and close.
    click_row(cx, Section::Outline, 0, 18., 1, none);
    wait_until!(view, cx, shows(&["+Zoo", "animals", " count", "area"]));
    for (pressed, expected) in [
        ("down", "animals"),
        ("right", "count"),
        ("left", "animals"),
        ("left", "animals"),
        ("home", "Zoo"),
        ("end", "area"),
        ("z", "Zoo"),
    ] {
        key(cx, pressed);
        draw(cx, "");
        view.read_with(cx, |app, _| assert_eq!(selected(app).unwrap(), expected));
    }
    view.read_with(cx, |app, _| {
        assert_eq!(outline(app), ["+Zoo", "+animals", "area"]);
        assert!(app.outline.collapsed());
    });
    command(cx, outline::EXPAND);
    view.read_with(cx, |app, _| assert_eq!(app.outline.rows.len(), 6));

    // Other orders, and kinds that a setting hides.
    command(cx, outline::BY_NAME);
    view.read_with(cx, |app, _| {
        let rows = ["animals", " count", "area", "Zoo", " close", " open"];
        assert_eq!(outline(app), rows);
    });
    command(cx, outline::BY_CATEGORY);
    view.read_with(cx, |app, _| {
        let rows = ["Zoo", " close", " open", "animals", " count", "area"];
        assert_eq!(outline(app), rows);
    });
    command(cx, outline::BY_POSITION);
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.downgrade()
            .update_in(cx, |app, _, cx| {
                app.write_preference(false, name, value, cx).unwrap();
            })
            .unwrap();
        draw(cx, "");
    };
    set(cx, "outline.showMethods", json!(false));
    view.read_with(cx, |app, _| {
        assert_eq!(outline(app), ["Zoo", "animals", " count", "area"]);
    });
    set(cx, "outline.showMethods", json!(true));

    // Find shows the way to each match, or only marks them.
    command(cx, outline::FOCUS);
    key(cx, "f3");
    draw(cx, "");
    for ch in ["o", "e"] {
        key(cx, ch);
    }
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert_eq!(outline(app), ["Zoo", " open", " close"]);
        assert_eq!(app.outline.rows[1].hits, [0, 2]);
        assert_eq!(selected(app).unwrap(), "open");
    });
    draw(cx, "explorer-views-find");
    command(cx, tree_find::MATCH);
    view.read_with(cx, |app, _| assert!(app.outline.rows.is_empty()));
    command(cx, tree_find::MATCH);
    command(cx, tree_find::MODE);
    view.read_with(cx, |app, _| assert_eq!(app.outline.rows.len(), 6));
    // Enter goes back to the tree, where the arrows stop at matches only.
    for (pressed, expected) in [
        ("enter", "open"),
        ("up", "open"),
        ("down", "close"),
        ("down", "close"),
        ("f3", "close"),
    ] {
        assert_eq!(focused(cx)[0], pressed != "enter");
        key(cx, pressed);
        draw(cx, "");
        view.read_with(cx, |app, _| assert_eq!(selected(app).unwrap(), expected));
    }
    assert_eq!(focused(cx), [false, false]);
    key(cx, "escape");
    command(cx, outline::FILTER);
    view.read_with(cx, |app, _| {
        assert!(!app.outline.find.open && app.outline.memory.filter_on_type);
        assert!(app.outline.rows.iter().all(|row| row.hits.is_empty()));
    });

    // The Outline follows the cursor and the text.
    command(cx, outline::FOLLOW);
    key(cx, "escape");
    assert_eq!(focused(cx), [false, false]);
    view.update(cx, |app, cx| {
        let at = Pos {
            line: 5,
            character: 8,
        };
        app.set_selection(app.active, at, at, cx);
        cx.notify();
    });
    draw(cx, "");
    view.read_with(cx, |app, _| assert_eq!(selected(app).unwrap(), "count"));
    key(cx, "cmd-end");
    for ch in ["c", "l", "a", "s", "s", "space", "n", "e", "w"] {
        key(cx, ch);
    }
    wait_until!(
        view,
        cx,
        shows(&["Zoo", " open", " close", "animals", " count", "area", "new"])
    );
    view.read_with(cx, |app, _| assert_eq!(selected(app).unwrap(), "new"));
    command(cx, outline::FOLLOW);

    // A document keeps its closed symbols while others are shown.
    command(cx, outline::COLLAPSE);
    open(cx, "notes.txt");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.outline.status == outline::Status::Ready && app.outline.tree.is_empty()
    });
    draw(cx, "explorer-views-empty");
    open(cx, "zoo.js");
    wait_until!(view, cx, shows(&["+Zoo", "+animals", "area", "new"]));

    // A second provider gets a row with its name, and so does the first one.
    let ask = |cx: &mut AsyncApp, id: &str| {
        view.read_with(cx, |app, _| app.send(json!({"type":"command","id":id})));
    };
    ask(cx, "symbols.words");
    let place = |app: &Workbench, name: &str| outline(app).iter().position(|row| row == name);
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let next = place(app, "Words").map(|at| outline(app)[at + 1].clone());
        next.as_deref() == Some(" area") && place(app, " Zoo").is_some()
    });
    draw(cx, "explorer-views-providers");
    let row = view.read_with(cx, |app, _| place(app, "symbols").unwrap());
    let before = view.read_with(cx, |app, _| caret(app));
    click_row(cx, Section::Outline, row, 80., 1, none);
    view.read_with(cx, |app, _| {
        assert_eq!(caret(app), before);
        assert_eq!(selected(app).unwrap(), "symbols");
    });
    // The breadcrumbs have the names too, and Enter only opens and closes them.
    let list = |app: &Workbench, _: &App| crumbs_probe::rows(app);
    let path = |app: &Workbench, _: &App| crumbs_probe::parts(app).ends_with("symbols new");
    wait_until!(view, cx, path);
    command(cx, "breadcrumbs.focusAndSelect");
    let whole = "Words symbols Zoo animals area *new";
    assert_eq!(view.read_with(cx, list), whole);
    draw(cx, "explorer-views-crumbs");
    for pressed in ["home", "enter"] {
        key(cx, pressed);
        draw(cx, "");
    }
    assert_eq!(
        view.read_with(cx, list),
        "*Words area symbols Zoo animals area new"
    );
    key(cx, "escape");
    view.read_with(cx, |app, _| assert_eq!(caret(app), before));
    ask(cx, "symbols.fewer");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        outline(app).first().is_some_and(|row| row.ends_with("Zoo"))
    });
    command(cx, outline::COLLAPSE);

    // The edge above the Outline moves with the pointer.
    let (top, height) = view.read_with(cx, |app, _| {
        let header = app.outline.bounds[0];
        (header.top(), app.outline.bounds[1].size.height)
    });
    let top = f32::from(top);
    drag(cx, 120., top, 120., top - 66.);
    draw(cx, "");
    view.read_with(cx, |app, _| {
        let grown = f32::from(app.outline.bounds[1].size.height - height);
        assert!((grown - 66.).abs() < 2., "{grown}");
    });

    // Open Editors follows the active editor and counts unsaved ones once.
    command(cx, open_editors::FOCUS);
    assert_eq!(focused(cx), [false, true]);
    view.read_with(cx, |app, _| {
        assert_eq!(editors(app), ["zoo.js", "notes.txt"]);
        assert_eq!(app.unsaved_editors(), 1);
    });
    command(cx, "split");
    // The buttons of a view show for the pointer, the keyboard or always.
    view.read_with(cx, |app, _| {
        assert!(!app.section_tools(Section::OpenEditors));
    });
    set(cx, "workbench.view.alwaysShowHeaderActions", json!(true));
    draw(cx, "explorer-views-buttons");
    view.read_with(cx, |app, _| {
        let shown = Section::ALL.map(|section| app.section_tools(section));
        assert_eq!(shown, [true, true, false]);
    });
    set(cx, "workbench.view.alwaysShowHeaderActions", json!(false));
    view.read_with(cx, |app, _| {
        assert_eq!(editors(app), ["#1", "zoo.js", "notes.txt", "#2", "zoo.js"]);
        assert_eq!(app.unsaved_editors(), 1);
        let active = Key::Editor(app.tabs[app.active].tab_id());
        assert_eq!(app.open_editors.selected, Some(active));
    });
    draw(cx, "explorer-views-editors");
    click_row(cx, Section::OpenEditors, 2, 80., 1, none);
    assert_eq!(focused(cx), [false, true]);
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_path(), Some(&*root.join("notes.txt")));
        assert_eq!(app.groups.focused(), 0);
    });
    set(cx, "explorer.openEditors.sortOrder", json!("alphabetical"));
    view.read_with(cx, |app, _| {
        assert_eq!(editors(app), ["#1", "notes.txt", "zoo.js", "#2", "zoo.js"]);
    });
    for pressed in ["z", "enter"] {
        key(cx, pressed);
        draw(cx, "");
    }
    view.read_with(cx, |app, _| {
        assert_eq!(app.active_path(), Some(&*root.join("zoo.js")));
    });
    assert_eq!(focused(cx), [false, false]);
    set(cx, "explorer.openEditors.sortOrder", json!("editorOrder"));

    // Extensions add to the menu, and see which editor it is for.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let id = app.tabs[app.groups.indices(1)[0]].tab_id();
            let list = tabs::TabAction::Extension(id, "symbols.list".into(), true);
            app.tab_action(&list, w, cx);
        })
        .unwrap();
    wait_until!(view, cx, said("listed zoo.js 2 0"));

    // The badge opens the unsaved editor. Its group saves and closes at once.
    open(cx, "notes.txt");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_unsaved_editor(w, cx);
            assert_eq!(app.active_path(), Some(&*root.join("zoo.js")));
            let group = app.groups.id(1);
            let save = saving::commands::GROUP;
            app.group_action(&open_editors::GroupAction(group, save), w, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.unsaved_editors() == 0
    });
    let saved = fs::read_to_string(root.join("zoo.js")).unwrap();
    assert_eq!(saved, format!("{ZOO}class new"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let group = app.groups.id(1);
            app.group_action(
                &open_editors::GroupAction(group, closing::WHOLE_GROUP),
                w,
                cx,
            );
        })
        .unwrap();
    draw(cx, "");
    view.read_with(cx, |app, _| {
        assert_eq!(editors(app), ["zoo.js", "notes.txt"]);
    });
    // The cross of a row closes it.
    click_row(cx, Section::OpenEditors, 1, 18., 1, none);
    view.read_with(cx, |app, _| assert_eq!(editors(app), ["zoo.js"]));

    // The folder remembers sizes and orders, the profile which views it shows.
    command(cx, "timeline.toggleVisibility");
    command(cx, "outline.toggleVisibility");
    view.update(cx, |app, _| {
        assert!(!app.section_open(Section::Outline) && app.outline.rows.is_empty());
        let next = explorer::sections::Sections::load();
        let shown = Section::ALL.map(|section| next.shown(section));
        assert_eq!(shown, [true, false, false]);
        let memory = app.sections.memory();
        app.sections.recall(Default::default());
        assert!(app.sections.collapsed(Section::Outline));
        app.sections.recall(memory);
        assert!(!app.sections.collapsed(Section::Outline));
    });
    draw(cx, "explorer-views-hidden");
    println!(
        "Verified Open Editors, the Outline with problems, orders, find, cursor and text changes, section sizes, extension menus and remembered views."
    );
}
