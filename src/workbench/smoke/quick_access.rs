//! Quick Open: ranked files, recent files and commands, prefixes, text and
//! symbols with previews, views, and the keys of the list.
use super::*;
use gpui::{AsyncApp, Modifiers};
use quick_access::{Button, Mode, Row};

const CART: &str = "export class Cart {\n  basket = 1;\n  total = 2;\n}\n";
const LIST: &str = "export class CartList {}\n// a basket for each cart\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("shop");
    let lines = |count| {
        (0..count)
            .map(|n| format!("line {n}\n"))
            .collect::<String>()
    };
    let many = (0..12).map(|n| format!("basket {n}\n")).collect::<String>();
    for (path, text) in [
        ("src/cart.ts", CART.to_owned()),
        ("src/list/cartList.ts", LIST.to_owned()),
        ("src/scart.ts", "// nothing\n".to_owned()),
        ("cart/readme.md", "# Shop\n".to_owned()),
        ("docs/long.txt", lines(200)),
        ("docs/many.txt", many),
        ("hidden/cart.js", "basket\n".to_owned()),
        (
            ".vscode/settings.json",
            r#"{ "search.exclude": { "hidden": true } }"#.to_owned(),
        ),
    ] {
        let path = base.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let extension = root.with_file_name("quick-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"quick","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
            "commands":[
                {"command":"quick.wash","title":"Wash the Dishes","category":"House"},
                {"command":"quick.open","title":"Open a List","category":"House"}
            ],
            "viewsContainers":{"activitybar":[{"id":"house","title":"House","icon":"icon.svg"}]},
            "views":{"house":[{"id":"quick.rooms","name":"Rooms"}]}
        }
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("icon.svg"),
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'><path d='M2 2h12v12H2z'/></svg>",
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const vscode = require('vscode');
const { window, languages, commands, SymbolInformation, SymbolKind, Location, Range } = vscode;
const symbol = (uri, name, kind, line, start) =>
  new SymbolInformation(name, kind, '', new Location(uri, new Range(line, start, line, start + name.length)));
exports.activate = context => {
  const washed = window.createOutputChannel('Dishes');
  context.subscriptions.push(
    washed,
    commands.registerCommand('quick.wash', () => washed.appendLine('clean')),
    commands.registerCommand('quick.open', () => commands.executeCommand('workbench.action.quickOpen', 'view out')),
    window.registerTreeDataProvider('quick.rooms', { getChildren: () => ['Kitchen'], getTreeItem: label => ({ label }) }),
    languages.registerDocumentSymbolProvider({ pattern: '**/cart.ts' }, {
      provideDocumentSymbols: ({ uri }) => [
        symbol(uri, 'Cart', SymbolKind.Class, 0, 13),
        symbol(uri, 'basket', SymbolKind.Field, 1, 2),
        symbol(uri, 'total', SymbolKind.Field, 2, 2),
      ],
    }),
    languages.registerWorkspaceSymbolProvider({
      provideWorkspaceSymbols: () => {
        const uri = vscode.Uri.joinPath(vscode.workspace.workspaceFolders[0].uri, 'src/cart.ts');
        return [symbol(uri, 'cartTotal', SymbolKind.Field, 2, 2)];
      },
    }),
  );
  window.showInformationMessage('quick ready');
};
"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![extension],
    }
}

/// The rows, with the names of the groups that start there in front.
fn rows(app: &Workbench) -> Vec<String> {
    let line = |choice: &Choice| match (&choice.group, choice.header) {
        (Some(group), _) => format!("[{group}] {}", choice.title),
        (_, true) => format!("{}:", choice.title),
        _ => choice.title.clone(),
    };
    app.choices.iter().map(line).collect()
}

fn picked(app: &Workbench) -> &str {
    app.choices.get(app.selected).map_or("", |row| &row.title)
}

fn marked(choice: &Choice) -> Vec<&str> {
    let part = |range: &std::ops::Range<usize>| &choice.title[range.clone()];
    choice.marks.iter().map(part).collect()
}

/// The names of the open tabs. A preview has a question mark.
fn tabs(app: &Workbench) -> Vec<String> {
    let name = |(ix, tab): (usize, &Tab)| {
        let mark = if app.groups.is_preview(ix) { "?" } else { "" };
        format!("{}{mark}", tab.title())
    };
    app.tabs.iter().enumerate().map(name).collect()
}

fn place(app: &Workbench, cx: &App) -> (String, Pos, Pos) {
    let tab = &app.tabs[app.active];
    let (start, end) = tab.doc().unwrap().current_selection(cx);
    (tab.title().to_owned(), start, end)
}

fn pos(line: usize, character: usize) -> Pos {
    Pos { line, character }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    handle: gpui::AnyWindowHandle,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let hold = |cx: &mut AsyncApp, control: bool| {
        let modifiers = Modifiers {
            control,
            ..Default::default()
        };
        let event = gpui::ModifiersChangedEvent {
            modifiers,
            ..Default::default()
        };
        let event = gpui::PlatformInput::ModifiersChanged(event);
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(event, cx);
            })
            .unwrap();
    };
    cx.update(answers::install);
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
    // The text of the field, as if it was typed.
    let typed = |cx: &mut AsyncApp, text: &str| {
        let text = text.to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let query = app.query.clone();
                query.update(cx, |query, cx| query.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let query =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| app.query.read(cx).value().to_string());
    let read = |cx: &mut AsyncApp| view.read_with(cx, |app, _| rows(app));
    let choose = |cx: &mut AsyncApp, title: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.choices.iter().position(|row| row.title == title);
                let ix = ix.unwrap_or_else(|| panic!("{title} is not in {:?}", rows(app)));
                app.choose(ix, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, title: &str, button: Button| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let ix = app.choices.iter().position(|row| row.title == title);
                let ix = ix.unwrap_or_else(|| panic!("{title} is not in {:?}", rows(app)));
                let choice = app.choices[ix].clone();
                assert!(app.quick_buttons(&choice).contains(&button));
                app.press_quick_button(ix, button, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };

    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.output.iter().any(|line| line.contains("quick ready"))
    });

    // Without a history there are files. The best match comes first.
    key(cx, "cmd-p");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.choices.len() >= 6);
    typed(cx, "cart");
    draw(cx, "quick-files");
    let found = read(cx);
    assert_eq!(found[0], "[file results] cart.ts");
    assert!(
        !found.iter().any(|row| row.contains("cart.js")),
        "{found:?}"
    );
    view.read_with(cx, |app, _| {
        assert_eq!(marked(&app.choices[0]), ["cart"]);
        let readme = app.choices.iter().find(|row| row.title == "readme.md");
        assert!(!readme.unwrap().detail_marks.is_empty());
    });
    typed(cx, "cl");
    let first = read(cx)[0].clone();
    assert_eq!(first, "[file results] cartList.ts");

    // A file that searches leave out opens by its path, at a place in it.
    typed(cx, "hidden/cart.js:1:3");
    wait_until!(view, cx, |app: &Workbench, _: &App| picked(app)
        == "cart.js");
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, cx: &App| app.picker.is_none()
        && !app.tabs.is_empty()
        && place(app, cx) == ("cart.js".into(), pos(0, 2), pos(0, 2)));

    // Files open next to each other while the list stays.
    key(cx, "cmd-p");
    typed(cx, "cart.ts");
    key(cx, "end");
    key(cx, "right");
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.picker.is_some() && app.tabs.iter().any(|tab| tab.title() == "cart.ts")
    });
    typed(cx, "long");
    key(cx, "right");
    wait_until!(view, cx, |app: &Workbench, cx: &App| app.picker.is_some()
        && app.tabs.iter().any(|tab| tab.title() == "long.txt")
        && app.query.read(cx).value() == "long");
    key(cx, "escape");
    view.read_with(cx, |app, _| {
        assert!(app.picker.is_none());
        assert_eq!(app.tabs[app.active].title(), "long.txt");
    });
    typed_in_group(view, cx, &draw).await;

    // Holding the modifier key: the keys walk through the history, and
    // letting go opens the file.
    key(cx, "cmd-p");
    assert_eq!(read(cx)[..2], ["[recently opened] long.txt", "cart.ts"]);
    draw(cx, "quick-recent");
    hold(cx, true);
    key(cx, "cmd-p");
    view.read_with(cx, |app, _| assert_eq!(picked(app), "cart.ts"));
    hold(cx, false);
    wait_until!(view, cx, |app: &Workbench, _: &App| app.picker.is_none()
        && app.tabs[app.active].title() == "cart.ts");
    key(cx, "cmd-p");
    press(cx, "long.txt", Button::Forget);
    assert!(!read(cx).iter().any(|row| row == "long.txt"));
    assert!(query(cx).is_empty());
    key(cx, "escape");

    // Commands that ran come first, and words in any order find others.
    key(cx, "cmd-shift-p");
    assert_eq!(query(cx), ">");
    typed(cx, ">wash dish");
    wait_until!(view, cx, |app: &Workbench, _: &App| picked(app)
        == "House: Wash the Dishes");
    key(cx, "enter");
    key(cx, "cmd-shift-p");
    wait_until!(view, cx, |app: &Workbench, _: &App| rows(app)[0]
        == "[recently used] House: Wash the Dishes");
    view.read_with(cx, |app, _| {
        let keys = app.choices.iter().find(|row| row.title == "File: Save");
        assert!(keys.is_none_or(|row| row.keys.ends_with('S')));
        assert!(rows(app)[1].starts_with("[other commands] "));
        assert!(!rows(app).iter().any(|row| row.contains("Quick Input: ")));
    });
    draw(cx, "quick-commands");
    key(cx, "alt-down");
    view.read_with(cx, |app, _| assert_eq!(app.selected, 1));
    typed(cx, ">dishes cleaning wash");
    view.read_with(cx, |app, _| {
        assert_eq!(rows(app)[0], "[similar commands] House: Wash the Dishes");
    });
    typed(cx, ">wash");
    press(cx, "House: Wash the Dishes", Button::Forget);
    typed(cx, ">");
    assert!(!read(cx)[0].starts_with("[recently used]"));
    typed(cx, ">wash dish");
    press(cx, "House: Wash the Dishes", Button::Keys);
    view.read_with(cx, |app, cx| {
        let Tab::Shortcuts(page) = &app.tabs[app.active] else {
            panic!("no shortcuts")
        };
        assert_eq!(page.query.read(cx).value(), "@command:quick.wash");
    });
    command(cx, "close");

    // Lines and offsets show while typing. Escape goes back.
    let open = |cx: &mut AsyncApp, name: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.show_quick(name, w, cx))
            .unwrap();
        draw(cx, "");
    };
    open(cx, "long.txt");
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.picker.is_none()
        && app.tabs[app.active].title() == "long.txt");
    key(cx, "ctrl-g");
    assert_eq!(query(cx), ":");
    typed(cx, ":150:3");
    draw(cx, "quick-line");
    let top = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let editor = app.tabs[app.active].editor().unwrap();
            f32::from(editor.read(cx).scroll_offset().y)
        })
    };
    assert!(top(cx) < -1000.);
    view.read_with(cx, |app, _| {
        assert_eq!(app.found.marks.band(), Some(149..150))
    });
    assert_eq!(read(cx), ["Press 'Enter' to go to line 150 at column 3."]);
    key(cx, "escape");
    draw(cx, "");
    assert_eq!(top(cx), 0.);
    view.read_with(cx, |app, cx| assert_eq!(place(app, cx).1, pos(0, 0)));
    key(cx, "ctrl-g");
    typed(cx, ":-1");
    key(cx, "enter");
    view.read_with(cx, |app, cx| assert_eq!(place(app, cx).1, pos(200, 0)));
    command(cx, "workbench.action.gotoOffset");
    typed(cx, "::8");
    draw(cx, "quick-offset");
    let first = read(cx)[0].clone();
    press(cx, &first, Button::Zero);
    key(cx, "enter");
    view.read_with(cx, |app, cx| assert_eq!(place(app, cx).1, pos(1, 1)));

    // Text in all files, the open one first. A preview does not stay.
    command(cx, "workbench.action.quickTextSearch");
    typed(cx, "%basket");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.choices.len() > 10);
    let found = read(cx);
    draw(cx, "quick-text");
    assert_eq!(
        found.iter().filter(|row| row.ends_with(':')).count(),
        3,
        "{found:?}"
    );
    assert!(found.contains(&"More".to_owned()));
    let before = view.read_with(cx, |app, _| (tabs(app), app.closed_editors.snapshot()));
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        app.tabs[app.active].title() != "long.txt"
    });
    key(cx, "pagedown");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .quick
        .preview
        .opened()
        == 1);
    key(cx, "escape");
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        assert_eq!(tabs(app), before.0);
        assert_eq!(place(app, cx), ("long.txt".into(), pos(1, 1), pos(1, 1)));
        assert!(app.closed_editors.snapshot() == before.1);
    });
    command(cx, "workbench.action.quickTextSearch");
    typed(cx, "%total = 2");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.choices.len() == 2);
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, cx: &App| app.picker.is_none()
        && place(app, cx) == ("cart.ts".into(), pos(2, 2), pos(2, 11)));
    // The selected text is the next search. The Search view shows the rest.
    command(cx, "workbench.action.quickTextSearch");
    assert_eq!(query(cx), "%total = 2");
    typed(cx, "%basket");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.choices.len() > 10);
    choose(cx, "More");
    wait_until!(view, cx, |app: &Workbench, cx: &App| app.picker.is_none()
        && app.side_visible(Sidebar::Search)
        && app.search.query.read(cx).value() == "basket"
        && app.search.matches.len() == 14);
    draw(cx, "quick-search-view");

    // Symbols of a file that is not open yet, and of the whole folder.
    key(cx, "cmd-p");
    typed(cx, "cart.ts");
    typed(cx, "cart.ts@");
    typed(cx, "cart.ts@tot");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.quick_mode()
        == Some(Mode::Symbols)
        && rows(app) == ["[symbols (1)] total"]);
    draw(cx, "quick-file-symbols");
    typed(cx, "cart.ts@bas");
    wait_until!(view, cx, |app: &Workbench, _: &App| rows(app)
        == ["[symbols (1)] basket"]);
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, cx: &App| app.picker.is_none()
        && place(app, cx).1 == pos(1, 2));
    set(cx, "search.quickOpen.includeSymbols", json!(true));
    key(cx, "cmd-p");
    typed(cx, "carttot");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .choices
        .iter()
        .any(|row| row.title == "cartTotal" && row.glyph.is_some()));
    draw(cx, "quick-symbols");
    view.read_with(cx, |app, _| {
        assert!(rows(app)[0].starts_with("[file and symbol results]"));
        assert!(
            app.quick
                .rows
                .iter()
                .any(|row| matches!(row, Row::Symbol(_)))
        );
    });

    // Other prefixes, and what the question mark tells about them.
    typed(cx, "?");
    assert_eq!(read(cx).len(), 18);
    draw(cx, "quick-help");
    typed(cx, "?category");
    choose(cx, "@:");
    assert_eq!(query(cx), "@:");
    wait_until!(view, cx, |app: &Workbench, _: &App| rows(app)
        == ["[classes (1)] Cart", "[fields (2)] basket", "total"]);
    typed(cx, "view rooms");
    assert_eq!(read(cx), ["[House] Rooms"]);
    typed(cx, "view dish");
    assert_eq!(read(cx), ["[Output] Dishes"]);
    key(cx, "enter");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.bottom
        == Bottom::Output
        && app.bottom_visible
        && app.channels.selected.is_some());
    command(cx, "terminalNew");
    open(cx, "term ");
    view.read_with(cx, |app, _| {
        let found = rows(app);
        assert!(found[0].starts_with("1: "), "{found:?}");
        assert_eq!(found[1], "[] Create New Terminal");
    });
    draw(cx, "quick-terminals");
    key(cx, "escape");
    // An extension chooses the list with its first text.
    view.update(cx, |app, _| app.execute("quick.open"));
    wait_until!(view, cx, |app: &Workbench, cx: &App| app.quick_mode()
        == Some(Mode::Views)
        && app.query.read(cx).value() == "view out");
    draw(cx, "quick-views");
    key(cx, "escape");

    // Shortcuts of the user for a list, one that never opened a list, and
    // the text of the last list.
    let file = settings::profile().unwrap().join("keybindings.json");
    let map = json!([
        {"key":"ctrl+j", "command":"quickInput.next", "when":"inFilesPicker"},
        {"key":"ctrl+j", "command":"workbench.action.closeQuickOpen", "when":"inCommandsPicker"}
    ]);
    fs::write(&file, map.to_string()).unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .contributions
        .has_user_keys());
    set(cx, "workbench.quickOpen.preserveInput", json!(true));
    key(cx, "cmd-p");
    typed(cx, "cart");
    key(cx, "ctrl-j");
    view.read_with(cx, |app, _| assert_eq!(app.selected, 1));
    key(cx, "enter");
    key(cx, "cmd-shift-p");
    key(cx, "ctrl-j");
    view.read_with(cx, |app, _| assert!(app.picker.is_none()));
    key(cx, "cmd-p");
    assert_eq!(query(cx), "cart");
    key(cx, "escape");
    set(cx, "workbench.quickOpen.preserveInput", json!(false));

    // A file with changes has a dot, and rows can open below.
    set(
        cx,
        "workbench.editor.openSideBySideDirection",
        json!("down"),
    );
    let changed = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = app.tabs[app.active].source_editor().unwrap().clone();
            editor.update(cx, |state, cx| state.insert("x", w, cx));
            app.tabs[app.active].title().to_owned()
        })
        .unwrap();
    draw(cx, "");
    key(cx, "cmd-p");
    draw(cx, "quick-unsaved");
    view.read_with(cx, |app, _| {
        let unsaved = |choice: &&Choice| app.is_unsaved_choice(choice);
        let found: Vec<_> = app.choices.iter().filter(unsaved).collect();
        assert_eq!(found.len(), 1);
        assert_eq!(
            app.choice_name(found[0]),
            format!("{changed} unsaved changes")
        );
    });
    key(cx, "escape");
    key(cx, "cmd-z");
    set(
        cx,
        "workbench.editor.openSideBySideDirection",
        json!("right"),
    );

    // The history goes away after a question.
    let question = "Do you want to clear the history of recently opened editors?";
    cx.update(|cx| answers::expect(cx, question, "Clear"));
    command(cx, "workbench.action.clearEditorHistory");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .quick
        .opened
        .files()
        .is_empty());
    let question = "Do you want to clear the history of recently used commands?";
    cx.update(|cx| answers::expect(cx, question, "Cancel"));
    command(cx, "workbench.action.clearCommandHistory");
    assert!(cx.update(|cx| answers::done(cx)));

    // Every list has a second place, and keeps it.
    key(cx, "cmd-p");
    command(cx, "workbench.action.alignQuickInputCenter");
    view.read_with(cx, |app, cx| {
        assert!(app.picker.is_some() && app.quick.stored.centered);
        let context = app.quick_context(cx);
        assert_eq!(context.get("quickInputAlignment"), Some("center"));
        assert_eq!(context.get("inFilesPicker"), Some("true"));
    });
    draw(cx, "quick-center");
    command(cx, "workbench.action.alignQuickInputTop");
    key(cx, "escape");

    // The search field in the title bar also explains the prefixes.
    command(cx, "workbench.action.quickOpenWithModes");
    view.read_with(cx, |app, _| assert_eq!(rows(app)[0], "…"));
    draw(cx, "quick-modes");
    key(cx, "escape");
    cx.update(|cx| cx.reset_prompt_builder());
    println!(
        "Verified Quick Open files, history, commands, lines, text with previews, symbols, views, terminals, shortcuts and remembered text."
    );
}

/// Alt opens at the side.
async fn typed_in_group(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp, &str),
) {
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_quick("scart", w, cx);
            let how = quick_access::How::pressed(Modifiers::alt(), cx);
            let ix = app.choices.iter().position(|row| row.title == "scart.ts");
            app.choose_with(ix.unwrap(), how, w, cx);
        })
        .unwrap();
    draw(cx, "");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.groups.len() == 2
        && app.tabs[app.active].title() == "scart.ts");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("close"), w, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app.groups.len() == 1);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let ix = app.tabs.iter().position(|tab| tab.title() == "cart.ts");
            app.activate(ix.unwrap(), w, cx);
            let ix = app.tabs.iter().position(|tab| tab.title() == "long.txt");
            app.activate(ix.unwrap(), w, cx);
        })
        .unwrap();
    draw(cx, "");
}
