//! Going to definitions and references, and the view that peeks at them.
use super::{pairs_probe::editor, *};
use crate::workbench::peek::{Part, Peek, Row};
use gpui::{AsyncApp, Modifiers, MouseMoveEvent, Pixels, PlatformInput, Point, point};

const MAIN: &str = "note main
call helper here
call lonely here
call nowhere here
define lonely now
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notes");
    fs::create_dir_all(base.join("lib")).unwrap();
    let rest: String = (0..80).map(|line| format!("line {line}\n")).collect();
    fs::write(base.join("main.note"), format!("{MAIN}{rest}")).unwrap();
    fs::write(
        base.join("lib/helper.note"),
        format!("note helper\ndefine helper with care\n{rest}call helper again\n"),
    )
    .unwrap();
    fs::write(
        base.join("other.note"),
        format!("note other\n{rest}  define helper once more\n"),
    )
    .unwrap();
    let extension = root.with_file_name("notes-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"notes","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"languages":[{"id":"note","extensions":[".note"]}]}
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, languages, window, workspace, Location, Position, Range, Uri } = require('vscode');
const fs = require('fs');
const files = ['other.note', 'lib/helper.note', 'main.note'];
function find(pattern) {
  const folder = workspace.workspaceFolders[0].uri;
  return files.flatMap(name => {
    const uri = Uri.joinPath(folder, name);
    return fs.readFileSync(uri.fsPath, 'utf8').split('\n').flatMap((text, line) => {
      const match = pattern.exec(text);
      if (!match) return [];
      const start = match.index + match[0].length - match[1].length;
      return [new Location(uri, new Range(line, start, line, start + match[1].length))];
    });
  });
}
const word = (doc, at) => doc.getText(doc.getWordRangeAtPosition(at));
const definitions = (doc, at) => find(new RegExp('define (' + word(doc, at) + ')'));
exports.activate = context => {
  const main = () => window.activeTextEditor.document.uri;
  context.subscriptions.push(
    languages.registerDefinitionProvider('note', { provideDefinition: definitions }),
    languages.registerDeclarationProvider('note', { provideDeclaration: definitions }),
    languages.registerTypeDefinitionProvider('note', { provideTypeDefinition: definitions }),
    languages.registerImplementationProvider('note', { provideImplementation: definitions }),
    languages.registerReferenceProvider('note', { provideReferences(doc, at, options) {
      const name = word(doc, at);
      return find(new RegExp((options.includeDeclaration ? '(?:call|define)' : 'call') + ' (' + name + ')'));
    } }),
    commands.registerCommand('notes.show', async () => {
      await commands.executeCommand('editor.action.showReferences', main(), new Position(2, 5), find(/call (lonely|helper)/));
      window.showInformationMessage('shown');
    }),
    commands.registerCommand('notes.go', () => commands.executeCommand('editor.action.goToLocations',
      main(), new Position(1, 5), find(/define (helper)/), 'goto')),
    commands.registerCommand('notes.none', () => commands.executeCommand('editor.action.goToLocations',
      main(), new Position(1, 5), [], 'peek', 'Nothing here')),
  );
};
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.note").into()],
        extensions: vec![extension],
    }
}

fn file(app: &Workbench) -> String {
    let path = app.active_path().unwrap();
    path.file_name().unwrap().to_string_lossy().into_owned()
}

fn peek(app: &Workbench) -> &Peek {
    app.peek.as_ref().unwrap()
}

/// The title and the count of an open view that has been drawn.
fn is_open(app: &Workbench, title: &str, count: usize) -> bool {
    app.peek
        .as_ref()
        .is_some_and(|peek| peek.title == title && peek.places.list.len() == count)
}

/// The file and the marked text of the selected row.
fn selected(app: &Workbench) -> (String, String) {
    let peek = peek(app);
    match peek.selected {
        Row::Place(ix) => {
            let place = &peek.places.list[ix];
            let (text, _) = peek.line(ix).unwrap();
            let file = place.path.file_name().unwrap().to_string_lossy();
            (file.into_owned(), text)
        }
        Row::File(ix) => (format!("file {ix}"), String::new()),
    }
}

fn cursor(app: &Workbench, cx: &App) -> (Pos, Pos) {
    app.tabs[app.active].doc().unwrap().current_selection(cx)
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            wait_until!(view, cx, $condition);
            draw(cx, "");
            draw(cx, "");
        }};
    }
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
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
    let part = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.peek_part(w, cx))
            .unwrap()
    };
    let click_at = |cx: &mut AsyncApp, at: Point<Pixels>, count: usize| {
        click(cx, at.x.into(), at.y.into(), count, Modifiers::default());
        draw(cx, "");
        draw(cx, "");
    };
    // The cursor in the main file, with nothing else open.
    wait_for!(|app: &Workbench, _: &App| app.active_path().is_some());
    let main = view.read_with(cx, |app, _| app.active_path().unwrap().to_owned());
    let start = |cx: &mut AsyncApp, line: usize, character: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.close_peek(w, cx);
                let at = Pos { line, character };
                app.open_file(&main, Some(at), w, cx);
                app.focus_editor(w, cx);
                app.toast = None;
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let message = |cx: &mut AsyncApp| {
        view.update(cx, |app, _| app.toast.take())
            .map(|(_, text)| text)
    };
    let row = |app: &Workbench, ix: usize| {
        let list = peek(app).scroll.0.borrow().base_handle.bounds();
        point(
            list.left() + px(60.),
            list.top() + px(23. * ix as f32 + 11.),
        )
    };
    let at = |line, character| Pos { line, character };
    wait_for!(
        |app: &Workbench, _: &App| app.is_loaded("fixture.notes") && app.active_path().is_some()
    );

    // Several definitions open below the line, and the text makes room.
    start(cx, 1, 6);
    press(cx, "f12");
    wait_for!(|app: &Workbench, _: &App| is_open(app, "Definitions", 2));
    draw(cx, "peek-definitions");
    assert_eq!(part(cx), Some(Part::List));
    view.read_with(cx, |app, cx| {
        assert_eq!(file(app), "main.note");
        let state = editor(app).read(cx);
        let (above, below) = (state.row_bounds(1).unwrap(), state.row_bounds(2).unwrap());
        let area = peek(app).area.get();
        assert!(area.top() >= above.bottom() && area.bottom() <= below.top() + px(1.));
        assert!(area.size.height > px(200.), "{area:?}");
        assert_eq!(peek(app).rows().len(), 3);
        let shown = peek(app).preview.as_ref().unwrap().editor.read(cx);
        assert!(shown.text().to_string().contains("helper"));
    });
    let first = view.read_with(cx, |app, _| selected(app));
    let other = view.read_with(cx, |app, _| {
        let list = &peek(app).places.list;
        let is_main = |path: &PathBuf| path.ends_with("other.note");
        list.iter().position(|place| is_main(&place.path)).unwrap()
    });

    // The list has its keys.
    press(cx, "home");
    view.read_with(cx, |app, _| {
        assert!(matches!(peek(app).selected, Row::File(0)));
    });
    press(cx, "end");
    press(cx, "right");
    press(cx, "down");
    draw(cx, "peek-list");
    let second = view.read_with(cx, |app, _| selected(app));
    assert_ne!(first, second);
    let mut texts = [first.1.as_str(), second.1.as_str()];
    texts.sort_unstable();
    assert_eq!(
        texts,
        ["define helper once more", "define helper with care"]
    );

    // The focus goes to the preview and back, where keys move its own cursor.
    press(cx, "cmd-k");
    press(cx, "f2");
    assert_eq!(part(cx), Some(Part::Preview));
    let before = view.read_with(cx, |app, cx| {
        peek(app).preview.as_ref().unwrap().editor.read(cx).cursor()
    });
    press(cx, "right");
    press(cx, "x");
    press(cx, "enter");
    view.read_with(cx, |app, cx| {
        let shown = peek(app).preview.as_ref().unwrap().editor.read(cx);
        assert_eq!(shown.cursor(), before + 1);
        assert_eq!(cursor(app, cx).1, at(1, 6));
        assert!(!app.tabs[app.active].dirty());
    });
    // Without a selection, this copies the line, as in other editors.
    press(cx, "cmd-c");
    let copied = cx.update(|cx| clipboard::get(cx).and_then(|item| item.text()));
    assert_eq!(copied.unwrap().trim(), "define helper once more");
    draw(cx, "peek-preview");
    press(cx, "cmd-k");
    press(cx, "f2");
    assert_eq!(part(cx), Some(Part::List));
    press(cx, "escape");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.peek.is_none());
            assert!(editor(app).focus_handle(cx).is_focused(w));
            let state = editor(app).read(cx);
            let (above, below) = (state.row_bounds(1).unwrap(), state.row_bounds(2).unwrap());
            assert_eq!(above.bottom(), below.top());
        })
        .unwrap();

    // The same command at the same place closes the view.
    press(cx, "alt-f12");
    wait_for!(|app: &Workbench, _: &App| is_open(app, "Definitions", 2));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.focus_editor(w, cx))
        .unwrap();
    assert_eq!(part(cx), Some(Part::Host));
    press(cx, "alt-f12");
    wait_for!(|app: &Workbench, _: &App| app.peek.is_none());

    // Enter goes to a place.
    press(cx, "f12");
    wait_for!(|app: &Workbench, _: &App| is_open(app, "Definitions", 2));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.select_reference(other, w, cx))
        .unwrap();
    press(cx, "enter");
    view.read_with(cx, |app, cx| {
        assert_eq!(file(app), "other.note");
        assert_eq!(cursor(app, cx), (at(81, 9), at(81, 15)));
        assert!(app.peek.is_none());
        assert!(!app.groups.is_preview(app.active));
    });

    // F4 walks along the references and takes the view along.
    start(cx, 1, 6);
    command(cx, "editor.action.referenceSearch.trigger");
    wait_for!(|app: &Workbench, _: &App| is_open(app, "References", 4));
    view.read_with(cx, |app, _| assert_eq!(selected(app).0, "main.note"));
    let mut seen = vec![];
    for _ in 0..4 {
        press(cx, "f4");
        view.read_with(cx, |app, cx| {
            assert!(is_open(app, "References", 4));
            assert_eq!(selected(app).0, file(app));
            let place = &peek(app).places.list[peek(app).shown];
            assert_eq!(cursor(app, cx).1, place.start);
            assert!(peek(app).area.get().size.height > px(200.));
            seen.push((file(app), place.start.line));
        });
        assert_eq!(part(cx), Some(Part::List));
    }
    draw(cx, "peek-references");
    assert_eq!(seen[3], ("main.note".to_owned(), 1));
    press(cx, "shift-f12");
    view.read_with(cx, |app, _| assert_eq!(file(app), seen[2].0));
    press(cx, "shift-escape");
    view.read_with(cx, |app, _| assert!(app.peek.is_none()));

    // One other reference needs no view, and neither does one definition.
    start(cx, 4, 8);
    press(cx, "f12");
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx).1 == at(2, 5));
    view.read_with(cx, |app, _| assert!(app.peek.is_none()));
    draw(cx, "definition-flash");
    press(cx, "f12");
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx).1 == at(4, 7));
    // Without another command the cursor goes to the start of the name.
    set(
        cx,
        "editor.gotoLocation.alternativeDefinitionCommand",
        json!(""),
    );
    start(cx, 4, 9);
    press(cx, "f12");
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx).1 == at(4, 7));
    start(cx, 3, 6);
    press(cx, "f12");
    wait_for!(|app: &Workbench, _: &App| app.toast.is_some());
    assert_eq!(
        message(cx).as_deref(),
        Some("No definition found for 'nowhere'")
    );

    // Going without a view: F12 leads to the next one until Escape.
    set(cx, "editor.gotoLocation.multipleDefinitions", json!("goto"));
    start(cx, 1, 6);
    press(cx, "f12");
    wait_for!(|app: &Workbench, _: &App| app.has_symbols());
    draw(cx, "next-symbol");
    let status = |app: &Workbench| {
        let entry = app
            .status
            .iter()
            .find(|item| item.entry.id == "goto.symbol");
        entry.map(|item| item.entry.text.clone())
    };
    let went = view.read_with(cx, |app, _| {
        let text = status(app).unwrap();
        assert!(
            text.starts_with("Symbol ") && text.ends_with(" of 2, F12 for next"),
            "{text}"
        );
        file(app)
    });
    assert_ne!(went, "main.note");
    press(cx, "f12");
    let next = view.read_with(cx, |app, _| file(app));
    assert!(next != went && next != "main.note", "{next}");
    press(cx, "escape");
    view.read_with(cx, |app, _| {
        assert!(!app.has_symbols());
        assert_eq!(status(app), None);
    });
    set(
        cx,
        "editor.gotoLocation.multipleDefinitions",
        json!("gotoAndPeek"),
    );
    start(cx, 1, 6);
    press(cx, "f12");
    wait_for!(|app: &Workbench, _: &App| is_open(app, "Definitions", 2));
    view.read_with(cx, |app, _| assert_eq!(file(app), went));
    set(cx, "editor.gotoLocation.multipleDefinitions", json!("peek"));

    // The mouse opens files of the list, selects places and goes to them.
    start(cx, 1, 6);
    command(cx, "editor.action.peekDefinition");
    wait_for!(|app: &Workbench, _: &App| is_open(app, "Definitions", 2));
    let (rows, last) = view.read_with(cx, |app, _| {
        let rows = peek(app).rows();
        (rows.len(), row(app, rows.len() - 1))
    });
    let closed = view.read_with(cx, |app, _| match peek(app).rows().last() {
        Some(Row::File(_)) => last,
        _ => row(app, 0),
    });
    click_at(cx, closed, 1);
    view.read_with(cx, |app, _| assert_eq!(peek(app).rows().len(), rows + 1));
    let place = view.read_with(cx, |app, _| {
        let rows = peek(app).rows();
        let ix = rows.iter().position(|row| *row == Row::Place(other));
        row(app, ix.unwrap())
    });
    click_at(cx, place, 1);
    view.read_with(cx, |app, _| {
        assert_eq!(peek(app).selected, Row::Place(other));
        assert_eq!(peek(app).shown, other);
        assert_eq!(file(app), "main.note");
    });
    draw(cx, "peek-clicked");

    // Both edges move, and the size stays.
    let area = view.read_with(cx, |app, _| peek(app).area.get());
    let split = |app: &Workbench, _: &App| {
        let area = peek(app).area.get();
        let width = app.peek_layout.split(area.size.width.into());
        f32::from(area.left()) + width
    };
    let x = view.read_with(cx, split);
    let y = f32::from(area.bottom()) - 2.;
    drag(
        cx,
        area.center().x.into(),
        y,
        area.center().x.into(),
        y - 61.,
    );
    draw(cx, "");

    drag(
        cx,
        x,
        area.center().y.into(),
        x - 100.,
        area.center().y.into(),
    );
    draw(cx, "");
    draw(cx, "peek-resized");
    let layout = view.read_with(cx, |app, cx| {
        let now = peek(app).area.get();
        let by = f32::from(area.bottom() - now.bottom());
        assert!((40. ..=70.).contains(&by), "{by}");
        let by = x - split(app, cx);
        assert!((98. ..=102.).contains(&by), "{by}");
        app.peek_layout
    });
    assert_eq!(crate::workbench::peek::Layout::load(), layout);

    // The button closes it, a double click goes there.
    let area = view.read_with(cx, |app, _| peek(app).area.get());
    click_at(cx, point(area.right() - px(14.), area.top() + px(12.)), 1);
    view.read_with(cx, |app, _| assert!(app.peek.is_none()));
    command(cx, "editor.action.peekDefinition");
    wait_for!(|app: &Workbench, _: &App| is_open(app, "Definitions", 2));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.select_reference(other, w, cx))
        .unwrap();
    draw(cx, "");
    let place = view.read_with(cx, |app, _| {
        let rows = peek(app).rows();
        row(
            app,
            rows.iter()
                .position(|row| *row == Row::Place(other))
                .unwrap(),
        )
    });
    click_at(cx, place, 1);
    click_at(cx, place, 2);
    // A peek command keeps the view when it goes somewhere.
    view.read_with(cx, |app, _| {
        assert_eq!(file(app), "other.note");
        assert!(is_open(app, "Definitions", 2));
    });
    let text = view.read_with(cx, |app, cx| {
        let shown = peek(app).preview.as_ref().unwrap().editor.read(cx);
        shown
            .range_to_bounds(&(shown.cursor()..shown.cursor() + 6))
            .unwrap()
    });
    set(cx, "editor.stablePeek", json!(true));
    click_at(cx, text.center(), 1);
    click_at(cx, text.center(), 2);
    press(cx, "escape");
    view.read_with(cx, |app, _| assert!(app.peek.is_some()));
    set(cx, "editor.stablePeek", json!(false));
    click_at(cx, text.center(), 1);
    click_at(cx, text.center(), 2);
    view.read_with(cx, |app, cx| {
        assert!(app.peek.is_none());
        assert_eq!(cursor(app, cx), (at(81, 9), at(81, 15)));
    });

    // The preview can have the focus from the start.
    set(cx, "editor.peekWidgetDefaultFocus", json!("editor"));
    start(cx, 1, 6);
    press(cx, "alt-f12");
    wait_for!(|app: &Workbench, _: &App| is_open(app, "Definitions", 2));
    assert_eq!(part(cx), Some(Part::Preview));
    // Text above the view moves it.
    let text = view.read_with(cx, |app, cx| editor(app).read(cx).value());
    let restore = |cx: &mut AsyncApp| {
        let text = text.clone();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                editor(app)
                    .clone()
                    .update(cx, |state, cx| state.replace_all(text, w, cx));
            })
            .unwrap();
        press(cx, "cmd-s");
    };
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            editor(app).clone().update(cx, |state, cx| {
                state.set_selected_range(0..0, cx);
                state.insert("new\nlines\n", w, cx);
            });
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        assert_eq!(app.peek_anchor(cx), Some(at(3, 6)));
        let above = editor(app).read(cx).row_bounds(3).unwrap();
        assert!(peek(app).area.get().top() >= above.bottom());
    });
    press(cx, "escape");
    restore(cx);
    set(cx, "editor.peekWidgetDefaultFocus", json!("tree"));
    // The preview of an open file follows its edits, and so do the places.
    start(cx, 1, 6);
    command(cx, "editor.action.referenceSearch.trigger");
    wait_for!(|app: &Workbench, _: &App| is_open(app, "References", 4));
    let shown = |app: &Workbench| {
        let place = &peek(app).places.list[peek(app).shown];
        (place.path.ends_with("main.note"), place.start)
    };
    view.read_with(cx, |app, _| assert_eq!(shown(app), (true, at(1, 5))));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            editor(app).clone().update(cx, |state, cx| {
                state.set_selected_range(0..0, cx);
                state.insert("one more\n", w, cx);
            });
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        assert_eq!(shown(app), (true, at(2, 5)));
        let preview = peek(app).preview.as_ref().unwrap().editor.read(cx);
        assert_eq!(preview.text(), editor(app).read(cx).text());
        assert_eq!(selected(app).1, "call helper here");
    });
    press(cx, "escape");
    restore(cx);

    // Ctrl and a click on a name.
    let follow = async |cx: &mut AsyncApp, line: usize, hover: bool, alt: bool| {
        let position = view.read_with(cx, |app, cx| {
            let state = editor(app).read(cx);
            let start = at(line, 6).byte(state.text());
            state.range_to_bounds(&(start..start + 1)).unwrap().center()
        });
        let modifiers = Modifiers {
            alt,
            ..cx.update(|cx| Modifiers::secondary_key(cx))
        };
        if hover {
            view.downgrade()
                .update_in(cx, |_, w, cx| {
                    let event = MouseMoveEvent {
                        position,
                        modifiers,
                        ..Default::default()
                    };
                    w.defer(cx, move |w, cx| {
                        w.dispatch_event(PlatformInput::MouseMove(event), cx);
                    });
                })
                .unwrap();
            for _ in 0..10 {
                draw(cx, "");
                cx.background_executor()
                    .timer(Duration::from_millis(50))
                    .await;
            }
        }
        click(cx, position.x.into(), position.y.into(), 1, modifiers);
        draw(cx, "");
    };
    // A quick click comes before the name is underlined.
    for hover in [false, true] {
        start(cx, 0, 0);
        follow(cx, 2, hover, false).await;
        wait_for!(|app: &Workbench, cx: &App| cursor(app, cx).1 == at(4, 7));
    }
    set(cx, "editor.definitionLinkOpensInPeek", json!(true));
    start(cx, 0, 0);
    follow(cx, 2, true, false).await;
    wait_for!(|app: &Workbench, _: &App| is_open(app, "Definitions", 1));
    view.read_with(cx, |app, cx| assert_eq!(cursor(app, cx).1, at(2, 6)));
    draw(cx, "peek-one");
    start(cx, 0, 0);
    let groups = view.read_with(cx, |app, _| app.groups.len());
    follow(cx, 2, true, true).await;
    wait_for!(|app: &Workbench, _: &App| app.groups.len() == groups + 1);
    view.read_with(cx, |app, cx| {
        assert!(app.peek.is_none());
        assert_eq!(cursor(app, cx).1, at(4, 7));
    });
    command(cx, "close");
    // So do a chord, and the list of the view.
    for from in ["chord", "key", "mouse"] {
        start(cx, 2, 6);
        view.read_with(cx, |app, _| assert_eq!(app.groups.len(), groups));
        if from == "chord" {
            press(cx, "cmd-k");
            press(cx, "f12");
        } else {
            command(cx, "editor.action.peekDefinition");
            wait_for!(|app: &Workbench, _: &App| is_open(app, "Definitions", 1));
            draw(cx, "");
        }
        if from == "key" {
            press(cx, "ctrl-enter");
        } else if from == "mouse" {
            let place = view.read_with(cx, |app, _| row(app, 0));
            let keys = cx.update(|cx| Modifiers::secondary_key(cx));
            click(cx, place.x.into(), place.y.into(), 1, keys);
            draw(cx, "");
        }
        wait_for!(|app: &Workbench, _: &App| app.groups.len() == groups + 1);
        // The list selects the name.
        let end = if from == "chord" { 7 } else { 13 };
        view.read_with(cx, |app, cx| {
            assert_eq!(cursor(app, cx), (at(4, 7), at(4, end)), "{from}");
        });
        command(cx, "close");
    }

    // Extensions show the places that they know.
    start(cx, 0, 0);
    view.read_with(cx, |app, _| app.execute("notes.show"));
    wait_for!(|app: &Workbench, _: &App| is_open(app, "Locations", 3));
    wait_for!(|app: &Workbench, _: &App| app.toast.is_some());
    assert_eq!(message(cx).as_deref(), Some("shown"));
    view.read_with(cx, |app, cx| {
        assert_eq!(cursor(app, cx).1, at(2, 5));
        assert_eq!(
            selected(app),
            ("main.note".into(), "call lonely here".into())
        );
    });
    draw(cx, "peek-locations");
    press(cx, "escape");
    view.read_with(cx, |app, _| app.execute("notes.go"));
    wait_for!(|app: &Workbench, _: &App| app.has_symbols() && file(app) != "main.note");
    start(cx, 0, 0);
    view.read_with(cx, |app, _| app.execute("notes.none"));
    wait_for!(|app: &Workbench, _: &App| app.toast.is_some());
    assert_eq!(message(cx).as_deref(), Some("Nothing here"));
    println!(
        "Verified definitions and references below a line, their list, preview, keys, mouse and size, F12 through several places, the settings, and extensions that show places."
    );
}
