//! How selections look, and what the mouse does in an editor.
use super::*;
use gpui::{
    AsyncApp, Bounds, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point, size,
};
use gpui_kit::component::input::RopeExt;

const SOURCE: &str = "fn one(alpha: u8) {
    let name = \"alpha beta\";
}
ALPHA alpha alphabet
short
a longer line here
fooBar other
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("selecting");
    fs::create_dir_all(&base).unwrap();
    let target = url::Url::from_file_path(base.join("other.txt")).unwrap();
    let rows = (1..=200).map(|row| format!("row {row}\n"));
    let text = format!("{SOURCE}{target}\n{}", rows.collect::<String>());
    fs::write(base.join("main.rs"), text).unwrap();
    fs::write(base.join("other.txt"), "target").unwrap();
    fs::write(base.join("book.cells"), "alpha = alpha").unwrap();
    let extension = root.with_file_name("selecting-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"selecting","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"notebooks":[
            {"type":"cells","displayName":"Cells","selector":[{"filenamePattern":"*.cells"}]}
        ]}
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r#"
const { commands, window, workspace, NotebookCellData, NotebookCellKind, NotebookData } = require('vscode');
exports.activate = context => context.subscriptions.push(
  commands.registerCommand('selecting.toggle', async () => {
    const commands_ = ['editor.action.toggleColumnSelection', 'workbench.action.toggleMultiCursorModifier'];
    const known = (await commands.getCommands()).filter(id => commands_.includes(id)).length;
    await commands.executeCommand(commands_[0]);
    window.showInformationMessage('toggled ' + known);
  }),
  workspace.registerNotebookSerializer('cells', {
    deserializeNotebook: bytes => new NotebookData(
      [new NotebookCellData(NotebookCellKind.Code, Buffer.from(bytes).toString(), 'python')]),
    serializeNotebook: data => Buffer.from(data.cells[0].value),
  }));
"#,
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.rs").into()],
        extensions: vec![extension],
    }
}

fn editor(app: &Workbench) -> &Entity<EditorState> {
    app.tabs[app.active].editor().unwrap()
}

/// The part of the window with a text. The number says which one of them.
fn area(app: &Workbench, cx: &App, text: &str, nth: usize) -> Bounds<Pixels> {
    let state = editor(app).read(cx);
    let all = state.text().to_string();
    let (at, _) = all.match_indices(text).nth(nth).unwrap();
    state.range_to_bounds(&(at..at + text.len())).unwrap()
}

fn selected(app: &Workbench, cx: &App) -> Vec<String> {
    let state = editor(app).read(cx);
    let read = |(range, _): (std::ops::Range<usize>, bool)| state.text().slice(range).to_string();
    state.selections().into_iter().map(read).collect()
}

fn message(app: &Workbench) -> String {
    let toast = app.toast.as_ref();
    toast.map(|(_, text)| text.clone()).unwrap_or_default()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("selecting");
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    w.dispatch_event(event, cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let hover = |cx: &mut AsyncApp, at, button, modifiers| {
        let event = MouseMoveEvent {
            position: at,
            pressed_button: button,
            modifiers,
        };
        send(cx, PlatformInput::MouseMove(event));
    };
    let press = |cx: &mut AsyncApp, at, button, modifiers, click_count| {
        hover(cx, at, None, modifiers);
        let event = MouseDownEvent {
            position: at,
            button,
            modifiers,
            click_count,
            first_mouse: false,
        };
        send(cx, PlatformInput::MouseDown(event));
    };
    let release = |cx: &mut AsyncApp, at, button, modifiers| {
        let event = MouseUpEvent {
            position: at,
            button,
            modifiers,
            click_count: 1,
        };
        send(cx, PlatformInput::MouseUp(event));
    };
    let (left, middle) = (MouseButton::Left, MouseButton::Middle);
    let none = Modifiers::default();
    let secondary = view.read_with(cx, |_, cx| Modifiers::secondary_key(cx));
    let click = |cx: &mut AsyncApp, at, modifiers, count| {
        press(cx, at, left, modifiers, count);
        release(cx, at, left, modifiers);
    };
    let drag = |cx: &mut AsyncApp, from, to, button, modifiers| {
        press(cx, from, button, none, 1);
        hover(cx, to, Some(button), modifiers);
        release(cx, to, button, modifiers);
    };
    let select = |cx: &mut AsyncApp, text: &str, nth: usize| {
        view.update(cx, |app, cx| {
            editor(app).clone().update(cx, |state, cx| {
                let all = state.text().to_string();
                let (at, _) = all.match_indices(text).nth(nth).unwrap();
                state.set_selections(vec![(at..at + text.len(), false)], cx);
            });
        });
        draw(cx, "");
        draw(cx, "");
    };
    let caret = |cx: &mut AsyncApp, text: &str, nth: usize, by: usize| {
        view.update(cx, |app, cx| {
            editor(app).clone().update(cx, |state, cx| {
                let all = state.text().to_string();
                let (at, _) = all.match_indices(text).nth(nth).unwrap();
                state.set_selections(vec![(at + by..at + by, false)], cx);
            });
        });
        draw(cx, "");
        draw(cx, "");
    };
    let place =
        |cx: &mut AsyncApp, text: &str, nth| view.read_with(cx, |app, cx| area(app, cx, text, nth));
    // Halfway up the row, at the left edge of a text.
    let start = |cx: &mut AsyncApp, text: &str, nth| {
        let area = place(cx, text, nth);
        point(area.left() + px(1.), area.center().y)
    };
    let pixels = |cx: &mut AsyncApp, area: Bounds<Pixels>| {
        draw(cx, "");
        view.downgrade()
            .update_in(cx, |_, w, _| {
                let scale = w.scale_factor();
                let at = |value: Pixels| (f32::from(value) * scale).round() as u32;
                let image = w.render_to_image().unwrap();
                let (x, y) = (at(area.left()), at(area.top()));
                let (wide, tall) = (at(area.right()) - x, at(area.bottom()) - y);
                (0..wide * tall)
                    .map(|i| image.get_pixel(x + i % wide, y + i / wide).0)
                    .collect::<Vec<_>>()
            })
            .unwrap()
    };
    let count = |cx: &mut AsyncApp, area, color: [u8; 3]| {
        let color = [color[0], color[1], color[2], 255];
        pixels(cx, area)
            .iter()
            .filter(|pixel| **pixel == color)
            .count()
    };
    let on = |cx: &mut AsyncApp, text: &str, nth, color| {
        let area = place(cx, text, nth);
        count(cx, area, color)
    };
    let all = |cx: &mut AsyncApp| view.read_with(cx, selected);
    let text =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| editor(app).read(cx).text().to_string());
    let first = |cx: &mut AsyncApp, line: usize| text(cx).lines().nth(line).unwrap().to_owned();

    wait_for!(
        |app: &Workbench, cx: &App| app.is_loaded("fixture.selecting")
            && app
                .active_path()
                .is_some_and(|path| path.ends_with("main.rs"))
            && editor(app).read(cx).text().len() > SOURCE.len()
    );
    const FILL: [u8; 3] = [0, 0, 160];
    const ECHO: [u8; 3] = [0, 80, 80];
    const FOUND: [u8; 3] = [80, 0, 80];
    const CURRENT: [u8; 3] = [160, 80, 0];
    const MARK: [u8; 3] = [0, 255, 255];
    draw(cx, "selecting");
    set(
        cx,
        "workbench.colorCustomizations",
        json!({
            "editor.selectionBackground": "#0000a0", "editor.selectionHighlightBackground": "#005050",
            "editor.inactiveSelectionBackground": "#a00000", "editor.wordHighlightBackground": "#00000000",
            "editor.findMatchBackground": "#a05000", "editor.findMatchHighlightBackground": "#500050",
            "editorOverviewRuler.selectionHighlightForeground": "#00ffff"
        }),
    );
    set(cx, "editor.occurrencesHighlight", json!("off"));
    run(cx, "workbench.action.focusActiveEditorGroup");

    // The selected text, and other places with the same text.
    select(cx, "alpha", 0);
    draw(cx, "selecting-echoes");
    assert!(on(cx, "alpha", 0, FILL) > 200);
    for nth in [1, 2, 3] {
        assert!(on(cx, "alpha", nth, ECHO) > 200, "{nth}");
    }
    assert!(on(cx, "ALPHA", 0, ECHO) > 200);
    let ruler = view.read_with(cx, |app, cx| {
        let view = editor(app).read(cx).input_bounds();
        Bounds::from_corners(
            point(view.right() - px(14.), view.top()),
            view.bottom_right(),
        )
    });
    assert!(count(cx, ruler, MARK) > 10);
    // Its corners are round.
    let corner = |cx: &mut AsyncApp| {
        let area = place(cx, "alpha", 0);
        count(cx, Bounds::new(area.origin, size(px(1.), px(1.))), FILL)
    };
    assert_eq!(corner(cx), 0);
    set(cx, "editor.roundedSelection", json!(false));
    assert!(corner(cx) > 0);
    set(cx, "editor.roundedSelection", json!(true));
    for (name, value, other) in [
        ("editor.selectedTextMatchMode", "caseSensitive", 0),
        ("editor.selectedTextMatchMode", "caseInsensitive", 1),
    ] {
        set(cx, name, json!(value));
        assert_eq!(usize::from(on(cx, "ALPHA", 0, ECHO) > 200), other);
        assert!(on(cx, "alpha", 1, ECHO) > 200);
    }
    set(cx, "editor.selectedTextMatchMode", json!("findOptions"));
    set(cx, "editor.selectionHighlightMaxLength", json!(4));
    assert_eq!(on(cx, "alpha", 1, ECHO) + count(cx, ruler, MARK), 0);
    set(cx, "editor.selectionHighlightMaxLength", json!(200));
    set(cx, "editor.selectionHighlight", json!(false));
    assert_eq!(on(cx, "alpha", 1, ECHO), 0);
    set(cx, "editor.selectionHighlight", json!(true));
    assert!(on(cx, "alpha", 1, ECHO) > 200);
    // Several rows have one outline, and other colors without the focus.
    select(cx, "ALPHA alpha alphabet\nshort\na longer line", 0);
    draw(cx, "selecting-rows");
    assert!(on(cx, "short", 0, FILL) > 200 && on(cx, "a longer line", 0, FILL) > 500);
    run(cx, "explorer");
    draw(cx, "selecting-idle");
    assert_eq!(on(cx, "short", 0, FILL), 0);
    assert!(on(cx, "short", 0, [160, 0, 0]) > 200);
    run(cx, "workbench.action.focusActiveEditorGroup");
    // The find box marks what it finds in colors of its own.
    select(cx, "alpha", 0);
    key(cx, "cmd-f");
    wait_for!(|app: &Workbench, cx: &App| app
        .active_finder(cx)
        .is_some_and(|finder| finder.count() == 5));
    draw(cx, "selecting-found");
    assert!(on(cx, "alpha", 1, FOUND) > 200);
    assert!(on(cx, "alpha", 0, CURRENT) + on(cx, "alpha", 0, [160, 0, 0]) > 200);
    key(cx, "escape");
    draw(cx, "");
    assert_eq!(on(cx, "alpha", 1, FOUND), 0);
    // Without the box, Escape ends the selection. The cursor stays.
    assert_eq!(all(cx), ["alpha"]);
    let cursor = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = editor(app).read(cx);
            (state.cursor(), state.selections().len())
        })
    };
    for (name, backwards) in [("escape", false), ("shift-escape", true)] {
        select(cx, "ALPHA ", 0);
        let from = text(cx).find("ALPHA ").unwrap();
        if backwards {
            view.update(cx, |app, cx| {
                editor(app).clone().update(cx, |state, cx| {
                    state.set_selections(vec![(from..from + 6, true)], cx);
                });
            });
            draw(cx, "");
        }
        let at = if backwards { from } else { from + 6 };
        key(cx, name);
        assert_eq!((all(cx), cursor(cx)), (vec![String::new()], (at, 1)));
        key(cx, name);
        assert_eq!(cursor(cx), (at, 1));
    }

    // Selected text moves with the mouse. A key makes a copy.
    let before = text(cx);
    let copy = if cfg!(target_os = "macos") {
        Modifiers::alt()
    } else {
        Modifiers::control()
    };
    select(cx, "ALPHA ", 0);
    let (from, to) = (start(cx, "LPHA", 0), start(cx, "alphabet", 0));
    press(cx, from, left, none, 1);
    hover(cx, to, Some(left), none);
    draw(cx, "selecting-drag");
    release(cx, to, left, none);
    assert_eq!(first(cx, 3), "alpha ALPHA alphabet");
    // Brackets keep their colors, also before the text is read again.
    const GOLD: [u8; 3] = [255, 215, 0];
    assert!(on(cx, "{", 0, GOLD) > 5);
    assert_eq!(all(cx), ["ALPHA "]);
    key(cx, "cmd-z");
    draw(cx, "");
    assert_eq!(text(cx), before);
    select(cx, "ALPHA ", 0);
    let to = start(cx, "a longer", 0);
    drag(cx, from, to, left, copy);
    assert_eq!(first(cx, 5), "ALPHA a longer line here");
    key(cx, "cmd-z");
    draw(cx, "");
    // Escape ends it, and so does a place inside of the selection.
    select(cx, "ALPHA ", 0);
    press(cx, from, left, none, 1);
    hover(cx, to, Some(left), none);
    key(cx, "escape");
    release(cx, to, left, none);
    assert_eq!(text(cx), before);
    click(cx, from, none, 1);
    assert_eq!(all(cx), [""]);
    // Without the setting, the mouse selects other text.
    set(cx, "editor.dragAndDrop", json!(false));
    select(cx, "ALPHA ", 0);
    let to = start(cx, "alphabet", 0);
    drag(cx, from, to, left, none);
    assert_eq!(text(cx), before);
    assert_eq!(all(cx), ["LPHA alpha "]);
    set(cx, "editor.dragAndDrop", json!(true));

    // Line numbers.
    let number = |cx: &mut AsyncApp, line: usize| {
        view.read_with(cx, |app, cx| {
            let state = editor(app).read(cx);
            let row = state.row_bounds(line).unwrap();
            let offset = state.text_origin_offset().unwrap();
            point(row.left() + offset - px(34.), row.center().y)
        })
    };
    let (third, fifth) = (number(cx, 3), number(cx, 5));
    click(cx, third, none, 1);
    draw(cx, "selecting-line");
    assert_eq!(all(cx), ["ALPHA alpha alphabet\n"]);
    click(cx, fifth, Modifiers::shift(), 1);
    assert_eq!(
        all(cx),
        ["ALPHA alpha alphabet\nshort\na longer line here\n"]
    );
    drag(cx, fifth, third, left, none);
    assert_eq!(
        all(cx),
        ["ALPHA alpha alphabet\nshort\na longer line here\n"]
    );
    click(cx, third, none, 1);
    click(cx, fifth, Modifiers::alt(), 1);
    assert_eq!(all(cx), ["a longer line here\n", "ALPHA alpha alphabet\n"]);
    set(cx, "editor.selectOnLineNumbers", json!(false));
    let fourth = number(cx, 4);
    click(cx, fourth, none, 1);
    assert_eq!(all(cx).len(), 2);
    set(cx, "editor.selectOnLineNumbers", json!(true));

    // Two clicks beside a quote or a bracket take what is inside.
    let quote = start(cx, "alpha beta", 0);
    click(cx, quote, none, 2);
    assert_eq!(all(cx), ["alpha beta"]);
    let bracket = start(cx, "alpha: u8", 0);
    click(cx, bracket, none, 2);
    assert_eq!(all(cx), ["alpha: u8"]);
    set(cx, "editor.doubleClickSelectsBlock", json!(false));
    click(cx, quote, none, 2);
    assert_eq!(all(cx), ["alpha"]);
    set(cx, "editor.doubleClickSelectsBlock", json!(true));
    click(cx, quote, none, 4);
    assert_eq!(all(cx).concat(), before);

    // The middle button selects columns, or scrolls.
    let (from, to) = (start(cx, "LPHA", 0), start(cx, "nger line", 0));
    if !cfg!(target_os = "linux") {
        drag(cx, from, to, middle, none);
        draw(cx, "selecting-columns");
        assert_eq!(all(cx), ["LPH", "hor", " lo"]);
    }
    set(cx, "editor.scrollOnMiddleClick", json!(true));
    let scroll = |app: &Workbench, cx: &App| -editor(app).read(cx).scroll_y_f64();
    press(cx, from, middle, none, 1);
    release(cx, from, middle, none);
    let far = from + point(px(0.), px(300.));
    hover(cx, far, None, none);
    draw(cx, "selecting-scroll");
    wait_for!(|app: &Workbench, cx: &App| scroll(app, cx) > 100.);
    click(cx, far, none, 1);
    let still = view.read_with(cx, scroll);
    cx.background_executor()
        .timer(Duration::from_millis(150))
        .await;
    assert!((view.read_with(cx, scroll) - still).abs() < 0.5);
    set(cx, "editor.scrollOnMiddleClick", json!(false));

    // The other key adds a cursor, and Alt opens a link.
    caret(cx, "short", 0, 0);
    view.update(cx, |app, cx| {
        editor(app)
            .clone()
            .update(cx, |state, cx| state.set_scroll_y_f64(0., cx));
    });
    draw(cx, "");
    let other = start(cx, "fooBar", 0);
    click(cx, other, Modifiers::alt(), 1);
    assert_eq!(all(cx).len(), 2);
    run(cx, "workbench.action.toggleMultiCursorModifier");
    assert!(view.read_with(cx, |app, _| app.adds_with_secondary()));
    // The host asks for links again after a setting has changed.
    cx.background_executor()
        .timer(Duration::from_millis(800))
        .await;
    caret(cx, "short", 0, 0);
    click(cx, other, secondary, 1);
    assert_eq!(all(cx).len(), 2);
    wait_for!(|app: &Workbench, cx: &App| {
        let at = editor(app)
            .read(cx)
            .text()
            .to_string()
            .find("file:")
            .unwrap();
        app.has_link(editor(app).entity_id(), at + 3)
    });
    let link = start(cx, "ile:", 0);
    click(cx, link, secondary, 1);
    assert_eq!(all(cx).len(), 3);
    click(cx, link, Modifiers::alt(), 1);
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("other.txt")));
    run(cx, "close");
    run(cx, "workbench.action.toggleMultiCursorModifier");
    assert!(!view.read_with(cx, |app, _| app.adds_with_secondary()));

    // Columns with the mouse and the keys, until the mode ends.
    run(cx, "workbench.action.focusActiveEditorGroup");
    caret(cx, "LPHA", 0, 0);
    run(cx, "editor.action.toggleColumnSelection");
    draw(cx, "selecting-mode");
    assert_eq!(all(cx), [""]);
    key(cx, "shift-down");
    key(cx, "shift-right");
    key(cx, "shift-right");
    assert_eq!(all(cx), ["LP", "ho"]);
    let (from, to) = (start(cx, "LPHA", 0), start(cx, "nger line", 0));
    drag(cx, from, to, left, none);
    assert_eq!(all(cx), ["LPH", "hor", " lo"]);
    assert!(view.read_with(cx, |app, _| app.selects_columns(editor(app))));
    key(cx, "shift-up");
    assert_eq!(all(cx), ["LPH", "hor"]);
    key(cx, "shift-down");
    assert_eq!(all(cx), ["LPH", "hor", " lo"]);
    drag(cx, from, to, left, none);
    // Extensions use the same command.
    view.read_with(cx, |app, _| {
        app.send(json!({"type":"command","id":"selecting.toggle","args":[]}));
    });
    wait_for!(|app: &Workbench, _: &App| message(app) == "toggled 2");
    assert_eq!(all(cx), ["LPHA alpha alphabet\nshort\na lo"]);
    assert!(!view.read_with(cx, |app, _| app.selects_columns(editor(app))));

    // A cursor in a word finds whole words. A selection finds all text.
    caret(cx, "alpha", 0, 2);
    let next = "editor.action.addSelectionToNextFindMatch";
    for _ in 0..4 {
        run(cx, next);
    }
    assert_eq!(all(cx), ["alpha", "alpha", "alpha"]);
    draw(cx, "selecting-words");
    assert_eq!(on(cx, "alpha", 3, ECHO), 0);
    select(cx, "alpha", 0);
    run(cx, "editor.action.selectHighlights");
    assert_eq!(all(cx).len(), 5);
    set(cx, "editor.selectedTextMatchMode", json!("caseSensitive"));
    select(cx, "alpha", 0);
    run(cx, "editor.action.selectHighlights");
    assert_eq!(all(cx).len(), 4);
    set(cx, "editor.multiCursorLimit", json!(2));
    select(cx, "alpha", 0);
    run(cx, "editor.action.selectHighlights");
    assert_eq!(all(cx).len(), 2);
    assert!(
        view.read_with(cx, |app, _| message(app))
            .contains("limited to 2")
    );
    click(cx, other, Modifiers::alt(), 1);
    assert_eq!(all(cx).len(), 2);
    set(cx, "editor.multiCursorLimit", json!(10_000));

    // The right button only moves the cursor if there is no menu.
    let right = MouseButton::Right;
    let menu = |app: &Workbench, cx: &App| editor(app).read(cx).context_menu_offset();
    set(cx, "editor.contextmenu", json!(false));
    caret(cx, "short", 0, 0);
    press(cx, other, right, none, 1);
    release(cx, other, right, none);
    let moved = view.read_with(cx, |app, cx| {
        let state = editor(app).read(cx);
        let line = state.text().offset_to_point(state.cursor()).row;
        (line, menu(app, cx))
    });
    assert_eq!(moved, (6, None));
    set(cx, "editor.contextmenu", json!(true));

    // Expand Selection can leave out parts of words.
    for (parts, expected) in [(true, "foo"), (false, "fooBar")] {
        set(cx, "editor.smartSelect.selectSubwords", json!(parts));
        cx.background_executor()
            .timer(Duration::from_millis(600))
            .await;
        caret(cx, "fooBar", 0, 1);
        run(cx, "expandSelection");
        wait_for!(|app: &Workbench, cx: &App| selected(app, cx) == [expected]);
    }
    // With several cursors, all of them grow and go back.
    view.update(cx, |app, cx| {
        editor(app).clone().update(cx, |state, cx| {
            let all = state.text().to_string();
            let places = ["alpha", "fooBar"].map(|word| all.find(word).unwrap() + 1);
            state.set_selections(places.map(|at| (at..at, false)).into(), cx);
        });
    });
    draw(cx, "");
    let sorted = |app: &Workbench, cx: &App| {
        let mut words = selected(app, cx);
        words.sort();
        words
    };
    run(cx, "expandSelection");
    wait_for!(|app: &Workbench, cx: &App| sorted(app, cx) == ["alpha", "fooBar"]);
    draw(cx, "selecting-several");
    run(cx, "shrinkSelection");
    wait_for!(|app: &Workbench, cx: &App| sorted(app, cx) == ["", ""]);

    // A separate window and a cell do the same.
    set(cx, "editor.selectedTextMatchMode", json!("findOptions"));
    run(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    window
        .update(cx, |_, w, cx| {
            input.update(cx, |state, cx| {
                let at = state.text().to_string().find("alpha").unwrap();
                state.set_selections(vec![(at..at + 5, false)], cx);
            });
            w.draw(cx).clear(cx);
            w.draw(cx).clear(cx);
            let image = w.render_to_image().unwrap();
            image.save("target/smoke/selecting-window.png").unwrap();
            let of = |colors: &[[u8; 3]]| {
                let pixels = image.pixels();
                let is_one = |pixel: &[u8; 4]| colors.iter().any(|c| pixel[..3] == *c);
                pixels.filter(|pixel| is_one(&pixel.0)).count()
            };
            assert!(of(&[FILL, [160, 0, 0]]) > 200);
            assert!(of(&[ECHO]) > 1000);
        })
        .unwrap();

    let path = base.join("book.cells");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.turn_home(w, cx);
            app.open_notebook(&path, w, cx)
        })
        .unwrap();
    let cell = |app: &Workbench| match app.tabs.get(app.active) {
        Some(Tab::Notebook(book)) => book.code().next().map(|(editor, _)| editor.clone()),
        _ => None,
    };
    wait_for!(|app: &Workbench, _: &App| cell(app).is_some());
    draw(cx, "");
    let cell = view.read_with(cx, |app, _| cell(app).unwrap());
    let part = |cx: &mut AsyncApp, range| {
        cell.read_with(cx, |state, _| state.range_to_bounds(&range).unwrap())
    };
    let first_word = part(cx, 0..5);
    let second = part(cx, 8..13);
    click(cx, first_word.center(), none, 2);
    draw(cx, "selecting-cell");
    assert!(count(cx, first_word, FILL) > 200 && count(cx, second, ECHO) > 200);
    let inside = point(first_word.left() + px(10.), first_word.center().y);
    let end: Point<Pixels> = point(second.right() + px(30.), second.center().y);
    drag(cx, inside, end, left, none);
    let value = cell.read_with(cx, |state, _| state.text().to_string());
    assert_eq!(value, " = alphaalpha");

    println!(
        "Verified how selections, repeated text and found text look, dragging text, line numbers, double and middle clicks, column selection, cursor keys and limits."
    );
}
