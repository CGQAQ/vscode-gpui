//! Comparisons that are only to be read: marks of a name and beside the scroll
//! bar, hints with hovers and links, the middle button, lines around the
//! cursor. Then other editors for a comparison, and one that comes back.
use super::{hovers_probe::says, *};
use crate::workbench::{browsers, media::Kind};
use gpui::{
    AsyncApp, InputEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, PlatformInput, Point, point,
};
use source_control::git_fixture::run as git;

/// Two hints in the first line. Every 25th line has the name again.
const HINTS: &str = r##"
const { commands, languages, window, DocumentHighlight, Hover, InlayHint, InlayHintKind: Kind,
  InlayHintLabelPart: Part, Position, Range } = require('vscode');
const part = (text, more) => Object.assign(new Part(text), more);
const told = { title: 'Tell It', command: 'reading.told', arguments: ['factor'] };
exports.activate = context => context.subscriptions.push(
  commands.registerCommand('reading.told', name => window.showInformationMessage('told ' + name)),
  languages.registerHoverProvider('tale', { provideHover: () => new Hover('a hover') }),
  languages.registerDocumentHighlightProvider('tale', { provideDocumentHighlights(doc, position) {
    const name = doc.getText(doc.getWordRangeAtPosition(position));
    if (name !== 'size') return [];
    return [...doc.getText().matchAll(/size/g)].map(({ index }, i) =>
      new DocumentHighlight(new Range(doc.positionAt(index), doc.positionAt(index + 4)), i ? 1 : 2));
  } }),
  languages.registerInlayHintsProvider('tale', { provideInlayHints() {
    const type = new InlayHint(new Position(0, 8), [part(': '), part('Size', { tooltip: 'a size' })], Kind.Type);
    return [type, new InlayHint(new Position(0, 17), [part('factor:', { command: told })], Kind.Parameter)];
  } }),
);
"##;

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("compared-reading")
}

fn drawing(color: &str) -> String {
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"80\" height=\"80\">\n\
        <circle cx=\"40\" cy=\"40\" r=\"30\" fill=\"{color}\"/>\n</svg>\n"
    )
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    fs::create_dir(&base).unwrap();
    let write = |name: &str, text: &str| fs::write(base.join(name), text).unwrap();
    let line = |at: usize| match at % 25 {
        0 => "    use(size)\n".to_owned(),
        _ => format!("    row {at} and more\n"),
    };
    let mut lines: Vec<_> = (1..=100).map(line).collect();
    lines.insert(0, "let size = scale(42)\n".into());
    write("left.tale", &lines.concat());
    lines[4] = "    row four is new\n".into();
    lines[90] = "    row ninety is new\n".into();
    write("right.tale", &lines.concat());
    write("first.txt", "first\n");
    write("last.txt", "last\n");
    write("a.svg", &drawing("green"));
    write("b.svg", &drawing("teal"));
    for (name, code) in [("a.ipynb", "x = 1"), ("b.ipynb", "x = 2")] {
        let cell = json!({"cell_type": "code", "execution_count": null, "id": "one", "metadata": {},
            "outputs": [], "source": [code]});
        let book = json!({"cells": [cell], "metadata": {}, "nbformat": 4, "nbformat_minor": 5});
        write(name, &book.to_string());
    }
    write("a.sheet", "one");
    write("b.sheet", "one two");
    git(&base, &["init", "--template=", "-b", "main"]);
    git(&base, &["config", "core.autocrlf", "false"]);
    git(&base, &["add", "--all"]);
    git(&base, &["commit", "-m", "first"]);
    write("a.svg", &drawing("orange"));
    write("new.svg", &drawing("red"));
    let extension = root.with_file_name("reading-extension");
    fs::create_dir(&extension).unwrap();
    let manifest = json!({
        "name": "reading", "publisher": "fixture", "version": "1.0.0", "engines": { "vscode": "*" },
        "main": "./extension.cjs", "activationEvents": ["*"],
        "contributes": { "languages": [{ "id": "tale", "extensions": [".tale"] }] },
    });
    fs::write(extension.join("package.json"), manifest.to_string()).unwrap();
    fs::write(extension.join("extension.cjs"), HINTS).unwrap();
    let mut launch = Launch::from_args([base.into_os_string()]).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test");
    launch.extensions = vec![extension, here.join("sheets-fixture")];
    launch
}

/// What compares two files in front: the texts, cells, pictures or pages.
fn shown(app: &Workbench) -> &'static str {
    match app.front_tab() {
        Some(Tab::Diff(diff, _)) if diff.is_waiting() => "waiting",
        Some(Tab::Diff(diff, _)) if diff.cells.is_some() => "cells",
        Some(Tab::Diff(..)) => "text",
        Some(Tab::Images(pair)) if pair.pages.is_some() => "pages",
        Some(Tab::Images(_)) => "pictures",
        _ => "nothing",
    }
}

fn titles(app: &Workbench) -> Vec<String> {
    let tabs = app.groups.indices(app.groups.focused()).iter();
    tabs.map(|&ix| app.tabs[ix].title().to_owned()).collect()
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let base = workspace::canonicalize(folder(root)).unwrap();
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..375 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    let update =
        |cx: &mut AsyncApp, act: &dyn Fn(&mut Workbench, &mut Window, &mut Context<Workbench>)| {
            view.downgrade()
                .update_in(cx, |app, w, cx| act(app, w, cx))
                .unwrap();
            draw(cx, "");
            draw(cx, "");
        };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        update(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        update(cx, &|app, _, cx| {
            app.write_preference(false, name, value.clone(), cx)
                .unwrap();
            app.apply_settings(cx);
        });
    };
    let compare = |cx: &mut AsyncApp, old: &str, new: &str| {
        let sides = [old, new].map(|name| base.join(name));
        update(cx, &|app, w, cx| {
            let [old, new] = sides.clone();
            app.compare_files(old, new, w, cx);
        });
    };
    let event = |cx: &mut AsyncApp, input: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(input, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let mouse = |cx: &mut AsyncApp, position, pressed_button, modifiers| {
        let moved = MouseMoveEvent {
            position,
            pressed_button,
            modifiers,
        };
        event(cx, moved.to_platform_input());
    };
    let down = |cx: &mut AsyncApp, button, position, modifiers| {
        let down = MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        };
        event(cx, down.to_platform_input());
    };
    let up = |cx: &mut AsyncApp, button, position, modifiers| {
        let up = MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: 1,
        };
        event(cx, up.to_platform_input());
        draw(cx, "");
    };
    let click = |cx: &mut AsyncApp, position: Point<Pixels>, modifiers| {
        mouse(cx, position, None, modifiers);
        down(cx, MouseButton::Left, position, modifiers);
        up(cx, MouseButton::Left, position, modifiers);
    };
    // The left half of the letter, so the cursor is before it.
    let letter = |cx: &AsyncApp, old: bool, line: usize, byte: usize| {
        view.read_with(cx, |app, _| {
            let diff = app.compared().expect("a comparison");
            diff.letter(old, line, byte).expect("in sight") - point(px(2.), px(0.))
        })
    };
    let plain = Modifiers::default();
    let held = cx.update(|cx| Modifiers::secondary_key(cx));
    let sight =
        |cx: &AsyncApp| view.read_with(cx, |app, _| app.compared().unwrap().in_sight(false));

    wait_for!(|app: &Workbench, _: &App| {
        ["fixture.reading", "test.sheets"]
            .iter()
            .all(|id| app.is_loaded(id))
    });
    run(cx, "sidebar");
    view.update(cx, |app, cx| {
        app.read_comparisons_only(true);
        cx.notify();
    });
    compare(cx, "left.tale", "right.tale");
    wait_for!(|app: &Workbench, _: &App| {
        app.compared()
            .is_some_and(|diff| diff.known() == [true; 2] && diff.drawn_texts().len() >= 2)
    });
    draw(cx, "compared-reading");

    // The name under the cursor has marks in its side, also beside the scroll
    // bar.
    let symbols = |app: &Workbench, cx: &App| {
        let diff = app.compared()?;
        let doc = diff.chosen_text()?;
        let marks = ruler::known(doc.editor.entity_id(), cx);
        Some((app.symbols_in(doc, cx).len(), marks.len()))
    };
    for old in [false, true] {
        let at = letter(cx, old, 0, 5);
        click(cx, at, plain);
        wait_for!(|app: &Workbench, cx: &App| {
            app.compared().unwrap().cursor(cx).0 == old && symbols(app, cx) == Some((5, 5))
        });
        draw(
            cx,
            ["compared-names", "compared-names-old"][usize::from(old)],
        );
    }
    let at = letter(cx, false, 1, 9);
    click(cx, at, plain);
    wait_for!(|app: &Workbench, cx: &App| symbols(app, cx) == Some((0, 0)));

    // A hint has a hover and leads to a command.
    let hints = view.read_with(cx, |app, _| app.compared().unwrap().drawn_texts());
    let middle = |part: usize| hints[part].1.center();
    let last = hints.len() - 1;
    mouse(cx, middle(last - 1), None, plain);
    wait_for!(|app: &Workbench, _: &App| { says(app).iter().any(|text| text.contains("size")) });
    draw(cx, "compared-hint");
    mouse(cx, middle(last), None, held);
    wait_for!(|app: &Workbench, _: &App| {
        let doc = app.compared().and_then(|diff| diff.chosen_text()).unwrap();
        let lit = app.decorations.lit(doc.editor.entity_id());
        lit.is_some_and(|(_, follows)| follows)
    });
    draw(cx, "compared-hint-link");
    click(cx, middle(last), held);
    wait_for!(|app: &Workbench, _: &App| {
        let mut notices = app.notices.list.items().iter();
        notices.any(|notice| notice.text.shown.contains("told factor"))
    });
    run(cx, "notifications.clearAll");

    // The middle button selects columns, or scrolls.
    let (from, to) = (letter(cx, false, 5, 4), letter(cx, false, 8, 7));
    let drag = |cx: &mut AsyncApp, from: Point<Pixels>, to: Point<Pixels>| {
        down(cx, MouseButton::Middle, from, plain);
        for position in [(from + to) / 2., to] {
            mouse(cx, position, Some(MouseButton::Middle), plain);
        }
    };
    drag(cx, from, to);
    up(cx, MouseButton::Middle, to, plain);
    let selected =
        |cx: &AsyncApp| view.read_with(cx, |app, cx| app.compared().unwrap().selected_text(cx));
    assert_eq!(selected(cx), (false, "row|row|row|row".into()));
    draw(cx, "compared-middle");
    key(cx, "escape");
    draw(cx, "");
    set(cx, "editor.scrollOnMiddleClick", json!(true));
    drag(cx, from, from + point(px(0.), px(120.)));
    let scrolled = |app: &Workbench, cx: &App| {
        app.compared()
            .is_some_and(|diff| diff.scrolled(cx).down > 100.)
    };
    wait_for!(scrolled);
    draw(cx, "compared-pulled");
    up(cx, MouseButton::Middle, to, plain);
    let now = sight(cx);
    for _ in 0..5 {
        let pause = Duration::from_millis(30);
        cx.background_executor().timer(pause).await;
        draw(cx, "");
    }
    assert_eq!(sight(cx), now, "it stops with the button");
    set(cx, "editor.scrollOnMiddleClick", json!(false));

    // Some lines stay around the cursor.
    let caret =
        |cx: &AsyncApp| view.read_with(cx, |app, cx| app.compared().unwrap().cursor(cx).1.line);
    key(cx, "cmd-home");
    draw(cx, "");
    let count = sight(cx).1;
    for _ in 0..count + 5 {
        key(cx, "down");
        draw(cx, "");
    }
    draw(cx, "");
    assert!(
        sight(cx).1 - caret(cx) <= 1,
        "{:?} {}",
        sight(cx),
        caret(cx)
    );
    set(cx, "editor.cursorSurroundingLines", json!(6));
    for name in ["down", "down"] {
        key(cx, name);
        draw(cx, "");
    }
    draw(cx, "compared-around");
    let below = sight(cx).1 - caret(cx);
    assert!((5..=7).contains(&below), "{:?} {}", sight(cx), caret(cx));
    for _ in 0..count {
        key(cx, "up");
        draw(cx, "");
    }
    draw(cx, "");
    let above = caret(cx) - sight(cx).0;
    assert!((5..=7).contains(&above), "{:?} {}", sight(cx), caret(cx));
    set(cx, "editor.cursorSurroundingLines", json!(0));
    run(cx, "close");

    // Another editor for a comparison takes the place of its tab.
    view.update(cx, |app, _| app.read_comparisons_only(false));
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        update(cx, &|app, w, cx| {
            let placement = host::Placement {
                preview: Some(false),
                ..Default::default()
            };
            app.open_file_as(&path, None, false, placement, w, cx);
        });
    };
    open(cx, "first.txt");
    compare(cx, "a.svg", "b.svg");
    wait_for!(|app: &Workbench, _: &App| shown(app) == "pictures");
    open(cx, "last.txt");
    let order = ["first.txt", "a.svg ↔ b.svg", "last.txt"];
    assert_eq!(view.read_with(cx, |app, _| titles(app)), order);
    let front = |cx: &mut AsyncApp| {
        update(cx, &|app, w, cx| {
            let ix = app.tabs.iter().position(|tab| tab.title() == order[1]);
            app.activate(ix.unwrap(), w, cx);
        });
    };
    let rows = |cx: &AsyncApp| -> Vec<(String, String)> {
        view.read_with(cx, |app, _| {
            assert!(matches!(app.picker, Some(Picker::Editor(_))));
            let rows = app.choices.iter();
            rows.map(|row| (row.title.clone(), row.detail.clone()))
                .collect()
        })
    };
    let choose = |cx: &mut AsyncApp, title: &str| {
        let row = rows(cx).iter().position(|(own, _)| own == title);
        let row = row.unwrap_or_else(|| panic!("{title} is not in {:?}", rows(cx)));
        update(cx, &|app, w, cx| app.choose(row, w, cx));
    };
    let row = |title: &str, detail: &str| (title.to_owned(), detail.to_owned());
    front(cx);
    run(cx, "openWith");
    assert_eq!(
        rows(cx),
        [
            row("Text Editor", ""),
            row("Image Preview", "Active and Default"),
            row("Configure default editor for '*.svg'...", ""),
            row("Configure default editor (diff only) for '*.svg'...", ""),
        ]
    );
    draw(cx, "compared-editors");
    choose(cx, "Text Editor");
    wait_for!(|app: &Workbench, _: &App| shown(app) == "text");
    draw(cx, "compared-as-text");
    view.read_with(cx, |app, _| {
        assert_eq!(titles(app), order);
        assert_eq!(app.compared().unwrap().shown().changes, 1);
    });
    // Unsaved text stays in a tab when its comparison becomes a picture.
    wait_for!(|app: &Workbench, _: &App| app.compared().unwrap().is_live());
    update(cx, &|app, w, cx| app.focus_editor(w, cx));
    key(cx, "cmd-home");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.has_changes(app.front_index()));
    run(cx, "openWith");
    choose(cx, "Image Preview");
    wait_for!(|app: &Workbench, _: &App| shown(app) == "pictures");
    view.read_with(cx, |app, _| {
        let all = titles(app);
        assert_eq!(all.len(), 4, "{all:?}");
        assert!(all.contains(&"b.svg".into()), "{all:?}");
        let text = app.index(&base.join("b.svg")).unwrap();
        assert!(app.tabs[text].dirty());
    });
    draw(cx, "compared-as-pictures");
    update(cx, &|app, w, cx| {
        let text = app.index(&base.join("b.svg")).unwrap();
        app.remove(text, w, cx);
    });

    // The defaults, for comparisons only or for all editors.
    front(cx);
    run(cx, "openWith");
    choose(cx, "Configure default editor (diff only) for '*.svg'...");
    assert_eq!(
        rows(cx),
        [
            row("Text Editor", ""),
            row("Image Preview", "Active and Default")
        ]
    );
    choose(cx, "Text Editor");
    wait_for!(|app: &Workbench, _: &App| shown(app) == "text");
    let rule = |cx: &AsyncApp, key: &str| {
        view.read_with(cx, |app, _| app.settings.user[key]["*.svg"].clone())
    };
    let keys = [
        "workbench.diffEditorAssociations",
        "workbench.editorAssociations",
    ];
    assert_eq!(
        keys.map(|key| rule(cx, key)),
        [json!("default"), Value::Null]
    );
    run(cx, "openWith");
    choose(cx, "Configure default editor for '*.svg'...");
    choose(cx, "Image Preview");
    wait_for!(|app: &Workbench, _: &App| shown(app) == "pictures");
    let image = json!(Kind::Picture.id());
    assert_eq!(keys.map(|key| rule(cx, key)), [Value::Null, image]);

    // A closed comparison comes back to its place, in the same editor.
    for (id, wanted) in [("", "pictures"), (editor_types::AS_TEXT, "text")] {
        if !id.is_empty() {
            run(cx, id);
        }
        wait_for!(|app: &Workbench, _: &App| shown(app) == wanted);
        run(cx, "close");
        assert_eq!(view.read_with(cx, |app, _| titles(app).len()), 2);
        run(cx, "reopenClosed");
        wait_for!(|app: &Workbench, _: &App| shown(app) == wanted);
        assert_eq!(view.read_with(cx, |app, _| titles(app)), order);
    }

    // The versions of Git, of which one can be missing.
    wait_for!(|app: &Workbench, _: &App| app.git.changes.len() == 2);
    for (name, sides) in [("a.svg", [true, true]), ("new.svg", [false, true])] {
        update(cx, &|app, w, cx| {
            let mut changes = app.git.changes.iter();
            let change = changes.find(|change| change.path == base.join(name));
            app.compare_change(change.unwrap().clone(), false, w, cx);
        });
        let title = format!("{name} (Working Tree)");
        wait_for!(|app: &Workbench, _: &App| {
            shown(app) == "pictures" && app.front_tab().unwrap().title() == title
        });
        run(cx, editor_types::AS_TEXT);
        wait_for!(|app: &Workbench, _: &App| shown(app) == "text");
        view.read_with(cx, |app, _| {
            let (before, after) = app.compared().unwrap().both_texts();
            assert_eq!([!before.is_empty(), !after.is_empty()], sides, "{name}");
            assert!(app.compared().unwrap().git.is_some());
        });
        run(cx, "openWith");
        choose(cx, "Image Preview");
        wait_for!(|app: &Workbench, _: &App| shown(app) == "pictures");
        view.read_with(cx, |app, cx| {
            let Some(Tab::Images(pair)) = app.front_tab() else {
                panic!("no pictures");
            };
            let there = [0, 1].map(|side| pair.sides.read(cx).source(side).is_some());
            assert_eq!(there, sides, "{name}");
        });
    }
    draw(cx, "compared-new-picture");

    // A notebook has its cells again.
    compare(cx, "a.ipynb", "b.ipynb");
    wait_for!(|app: &Workbench, _: &App| shown(app) == "cells");
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| shown(app) != "cells");
    run(cx, "reopenClosed");
    wait_for!(|app: &Workbench, _: &App| shown(app) == "cells");
    run(cx, "openWith");
    assert_eq!(rows(cx)[0], row("Text Editor", ""));
    choose(cx, "Text Editor");
    wait_for!(|app: &Workbench, _: &App| shown(app) == "text");

    // An extension compares its files in pages.
    if browsers::HERE {
        compare(cx, "a.sheet", "b.sheet");
        wait_for!(|app: &Workbench, _: &App| shown(app) == "pages");
        run(cx, "openWith");
        assert_eq!(
            rows(cx)[..2],
            [
                row("Text Editor", ""),
                row("Sheet - Sheets", "Active and Default")
            ]
        );
        choose(cx, "Text Editor");
        wait_for!(|app: &Workbench, _: &App| shown(app) == "text");
        draw(cx, "compared-sheet-text");
        run(cx, "openWith");
        choose(cx, "Sheet - Sheets");
        wait_for!(|app: &Workbench, _: &App| {
            let ix = app.front_index();
            shown(app) == "pages" && app.pages_in(ix).iter().all(Option::is_some)
        });
    }
    println!(
        "Verified comparisons to read: marks of a name and beside the scroll bar, hints with hovers and links, the middle button, lines around the cursor, other editors for a comparison, and closed ones that come back."
    );
}
