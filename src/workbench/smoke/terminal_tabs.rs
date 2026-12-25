//! The list of terminals: its rows, names and icons, the mouse and the keys.
//! Every shell here waits for input and is closed at the end.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::*;
use crate::workbench::smoke::answers;
use gpui::{
    AsyncApp, Modifiers, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, point,
};
use std::fs;

const NEW: &str = "terminalNew";
const KILL_ALL: &str = "workbench.action.terminal.killAll";

pub(in crate::workbench) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("tabs");
    fs::create_dir_all(base.join("server")).unwrap();
    fs::write(base.join("notes.txt"), "").unwrap();
    let profile = root.with_file_name("terminal-tabs-profile");
    fs::create_dir(&profile).unwrap();
    let mut shell = match cfg!(windows) {
        true => json!({"path": std::env::var("ComSpec").unwrap(), "args": ["/d", "/q"]}),
        false => json!({"path": "/bin/sh"}),
    };
    let plain = shell.clone();
    shell["icon"] = json!("rocket");
    shell["color"] = json!("terminal.ansiRed");
    shell["overrideName"] = json!(true);
    let settings = json!({
        (profiles::key("defaultProfile")): "Plain",
        (profiles::key("profiles")): {"Plain": plain, "Launcher": shell},
    });
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    Launch::from_args([
        "--disable-extensions".into(),
        base.join("notes.txt").into_os_string(),
        base.into_os_string(),
    ])
    .unwrap()
}

pub(in crate::workbench) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let mac = cfg!(target_os = "macos");
    let program = if cfg!(windows) { "cmd" } else { "sh" };
    let none = Modifiers::default();
    let (left, middle) = (MouseButton::Left, MouseButton::Middle);
    cx.update(answers::install);
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            let name = format!("terminal.integrated.{name}");
            app.write_preference(false, &name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let typing = |cx: &mut AsyncApp, text: &str| {
        let text = text.to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let query = app.query.clone();
                query.update(cx, |query, cx| query.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let ids = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| app.terminals.layout.ids().collect::<Vec<_>>())
    };
    let selected = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.terminals.layout.selected);
    let row = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.terminals.list.at);
    let lists = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.lists_terminals());
    let width = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.list_width());
    let label = |cx: &mut AsyncApp, id: Id| {
        view.read_with(cx, |app, _| app.terminals.panes[&id].face.label.clone())
    };
    // Whether the list, and whether a terminal has the keyboard.
    let focus = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let list = app.terminals.list.focus.is_focused(w);
                let term = app.active_terminal().cloned();
                (
                    list,
                    term.is_some_and(|term| term.focus_handle(cx).is_focused(w)),
                )
            })
            .unwrap()
    };
    const LIST: (bool, bool) = (true, false);
    const TERMINAL: (bool, bool) = (false, true);
    let area = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.terminals.list.scroll.0.borrow().base_handle.bounds()
        })
    };
    let at = |cx: &mut AsyncApp, row: usize| {
        let place = area(cx).origin;
        place + point(px(24.), px(ROW * (row as f32 + 0.5)))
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
    };
    let down = |cx: &mut AsyncApp, position, button, modifiers, click_count| {
        let event = MouseDownEvent {
            position,
            button,
            modifiers,
            click_count,
            first_mouse: false,
        };
        send(cx, PlatformInput::MouseDown(event));
    };
    let up = |cx: &mut AsyncApp, position, button, modifiers, click_count| {
        let event = MouseUpEvent {
            position,
            button,
            modifiers,
            click_count,
        };
        send(cx, PlatformInput::MouseUp(event));
    };
    let hover = |cx: &mut AsyncApp, position, pressed_button| {
        let event = MouseMoveEvent {
            position,
            pressed_button,
            modifiers: none,
        };
        send(cx, PlatformInput::MouseMove(event));
    };
    let click = |cx: &mut AsyncApp, place: Point<Pixels>, button, modifiers, count| {
        hover(cx, place, None);
        for count in 1..=count {
            down(cx, place, button, modifiers, count);
            up(cx, place, button, modifiers, count);
        }
    };

    // A single terminal has its name in the header and no list.
    run(cx, NEW);
    let first = selected(cx).unwrap();
    assert!(!lists(cx));
    view.read_with(cx, |app, _| {
        assert!(app.header_has("showActiveTerminal") && app.header_has_terminal_actions());
    });
    assert_eq!(label(cx, first).title, program);
    draw(cx, "terminal-tabs-one");

    run(cx, NEW);
    let second = selected(cx).unwrap();
    assert!(lists(cx));
    assert_eq!((ids(cx), width(cx)), (vec![first, second], 120.));
    assert_eq!(f32::from(area(cx).size.width).round(), 119.);
    view.read_with(cx, |app, _| {
        assert!(!app.header_has("showActiveTerminal") && !app.header_has_terminal_actions());
    });
    draw(cx, "terminal-tabs-two");

    // One click chooses, two go there.
    let place = at(cx, 0);
    click(cx, place, left, none, 1);
    assert_eq!((selected(cx), focus(cx)), (Some(first), LIST));
    draw(cx, "terminal-tabs-chosen");
    let place = at(cx, 1);
    click(cx, place, left, none, 2);
    assert_eq!((selected(cx), focus(cx)), (Some(second), TERMINAL));
    set(cx, "tabs.focusMode", json!("singleClick"));
    let place = at(cx, 0);
    click(cx, place, left, none, 1);
    assert_eq!((selected(cx), focus(cx)), (Some(first), TERMINAL));
    set(cx, "tabs.focusMode", json!("doubleClick"));

    // Alt splits, as does the key. The new one stands behind the other.
    let place = at(cx, 0);
    click(cx, place, left, Modifiers::alt(), 1);
    let split = selected(cx).unwrap();
    assert_eq!(ids(cx), [first, split, second]);
    press(cx, if mac { "cmd-shift-\\" } else { "ctrl-shift-\\" });
    assert_eq!((row(cx), focus(cx)), (Some(split), LIST));
    press(cx, "down");
    assert_eq!((row(cx), selected(cx)), (Some(second), Some(split)));
    draw(cx, "terminal-tabs-keys");
    press(cx, if mac { "cmd-\\" } else { "ctrl-shift-5" });
    let fourth = selected(cx).unwrap();
    assert_eq!(ids(cx), [first, split, second, fourth]);
    view.read_with(cx, |app, _| {
        let lines = rows(&app.terminals.layout).into_iter();
        assert_eq!(
            lines.map(|(_, line)| line).collect::<Vec<_>>(),
            ["┌", "└", "┌", "└"]
        );
    });
    run(cx, "workbench.action.terminal.focusTabs");
    press(cx, "home");
    assert_eq!((row(cx), selected(cx)), (Some(first), Some(fourth)));
    press(cx, "space");
    assert_eq!((selected(cx), focus(cx)), (Some(first), LIST));
    press(cx, "end");
    press(cx, if mac { "cmd-down" } else { "enter" });
    assert_eq!((selected(cx), focus(cx)), (Some(fourth), TERMINAL));

    // Another name, icon and color.
    let place = at(cx, 0);
    click(cx, place, left, none, 1);
    let field = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let naming = app.terminals.naming.as_ref();
            naming.map(|naming| naming.input.read(cx).value().to_string())
        })
    };
    let name = |cx: &mut AsyncApp, text: &str| {
        let text = text.to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let input = app.terminals.naming.as_ref().unwrap().input.clone();
                assert!(input.focus_handle(cx).is_focused(w));
                input.update(cx, |input, cx| input.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let rename = if mac { "enter" } else { "f2" };
    let usual = label(cx, first).title;
    press(cx, rename);
    assert_eq!(field(cx).as_ref(), Some(&usual));
    name(cx, "Other");
    press(cx, "escape");
    assert_eq!((field(cx), focus(cx)), (None, LIST));
    assert_eq!(label(cx, first).title, usual, "Escape keeps the name");
    press(cx, rename);
    name(cx, "Server");
    draw(cx, "terminal-tabs-rename");
    press(cx, "enter");
    assert_eq!((field(cx), focus(cx)), (None, LIST));
    assert_eq!(label(cx, first).title, "Server");
    press(cx, rename);
    press(cx, "delete");
    assert_eq!(field(cx).as_deref(), Some(""), "it deletes text");
    assert_eq!(ids(cx).len(), 4);
    draw(cx, "terminal-tabs-nameless");
    press(cx, "enter");
    assert_eq!(label(cx, first).title, usual, "no name is the usual one");
    press(cx, rename);
    name(cx, "Server");
    let other = at(cx, 1);
    click(cx, other, left, none, 1);
    assert_eq!(field(cx), None);
    assert_eq!(label(cx, first).title, "Server", "a click takes the name");
    let place = at(cx, 0);
    click(cx, place, left, none, 1);
    for (id, text, picture) in [
        (
            "workbench.action.terminal.changeIcon",
            "flame",
            "terminal-tabs-icons",
        ),
        (
            "workbench.action.terminal.changeColor",
            "Green",
            "terminal-tabs-colors",
        ),
    ] {
        run(cx, id);
        draw(cx, picture);
        typing(cx, text);
        press(cx, "enter");
    }
    view.read_with(cx, |app, _| {
        let face = &app.terminals.panes[&first].face;
        let look = [&face.icon, &face.color].map(|name| name.as_deref().unwrap_or_default());
        assert_eq!(look, ["flame", "terminal.ansiGreen"]);
    });
    run(cx, "workbench.action.terminal.focusTabs");
    press(cx, "end");
    press(cx, "s");
    assert_eq!(row(cx), Some(first), "letters go to a name");

    // A middle click and a key kill. The list keeps the keyboard.
    let place = at(cx, 3);
    click(cx, place, middle, none, 1);
    assert_eq!((ids(cx), focus(cx)), (vec![first, split, second], LIST));
    press(cx, "down");
    press(cx, "delete");
    assert_eq!((ids(cx), row(cx)), (vec![first, second], Some(second)));
    assert_eq!(focus(cx), LIST);

    // A profile brings its own name, icon and color.
    view.update(cx, |app, cx| {
        let name = profiles::key("defaultProfile");
        app.write_preference(false, &name, json!("Launcher"), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    let empty = {
        let area = area(cx);
        point(area.center().x, area.bottom() - px(8.))
    };
    click(cx, empty, left, none, 2);
    let rocket = selected(cx).unwrap();
    assert_eq!(ids(cx), [first, second, rocket]);
    assert_eq!(label(cx, rocket).title, "Launcher");
    draw(cx, "terminal-tabs-faces");

    // The names come from templates. Programs can ask for a title.
    let term = view.read_with(cx, |app, _| app.terminals.panes[&second].terminal.clone());
    let tell = match cfg!(windows) {
        true => "title Tests are green\r",
        false => "printf '\\033]0;Tests are green\\007'\r",
    };
    let input = |cx: &mut AsyncApp, text: &str| {
        term.update(cx, |term, cx| term.send_text(text.to_owned(), cx));
    };
    input(cx, tell);
    set(cx, "tabs.title", json!("${sequence}${separator}${process}"));
    set(cx, "tabs.description", json!("in ${workspaceFolder}"));
    set(cx, "tabs.separator", json!(" · "));
    let becomes = async |cx: &mut AsyncApp, end: &str| {
        for _ in 0..250 {
            if label(cx, second).title.ends_with(end) {
                break;
            }
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
        }
        let label = label(cx, second);
        assert!(label.title.ends_with(end), "{} has no {end}", label.title);
        label
    };
    // Windows can put a word for administrators in front.
    let title = format!("Tests are green · {program}");
    assert_eq!(becomes(cx, &title).await.detail, "in tabs");
    assert_eq!(label(cx, first).title, "Server");

    // The name follows the program in front, and on Windows a shell in a shell.
    let (start, inner, end) = match cfg!(windows) {
        true => ("powershell -NoProfile -NoLogo\r", "powershell", "exit\r"),
        false => ("sleep 2\r", "sleep", ""),
    };
    input(cx, start);
    becomes(cx, inner).await;
    draw(cx, "terminal-tabs-inner");
    input(cx, end);
    becomes(cx, program).await;
    input(cx, tell);
    becomes(cx, &title).await;

    // The border moves the list, down to icons alone.
    let edge = |cx: &mut AsyncApp| {
        let area = area(cx);
        point(area.origin.x, area.center().y)
    };
    let drag = |cx: &mut AsyncApp, by: f32| {
        let from = edge(cx);
        let to = from + point(px(by), px(0.));
        hover(cx, from, None);
        down(cx, from, left, none, 1);
        hover(cx, to, Some(left));
        up(cx, to, left, none, 1);
        draw(cx, "");
    };
    drag(cx, -130.);
    assert_eq!(width(cx).round(), 250.);
    draw(cx, "terminal-tabs-wide");
    let second_row = at(cx, 1);
    hover(cx, second_row, None);
    draw(cx, "terminal-tabs-hover");
    drag(cx, 230.);
    assert_eq!(width(cx), 46.);
    view.read_with(cx, |app, _| {
        assert!(app.header_has("showActiveTerminal") && app.header_has_terminal_actions());
        assert_eq!(app.terminal_list_widths(), Some([46., 46.]));
    });
    draw(cx, "terminal-tabs-narrow");
    let border = edge(cx);
    hover(cx, border, None);
    for count in 1..=2 {
        down(cx, border, left, none, count);
        up(cx, border, left, none, count);
    }
    draw(cx, "");
    let ideal = width(cx);
    assert!(ideal > 160. && ideal < 400., "{ideal}");
    draw(cx, "terminal-tabs-ideal");
    set(cx, "tabs.location", json!("left"));
    draw(cx, "terminal-tabs-left");
    let (list, panes) = view.read_with(cx, |app, cx| {
        let term = app.active_terminal().unwrap().read(cx);
        let list = app.terminals.list.scroll.0.borrow().base_handle.bounds();
        (list, term.area())
    });
    assert!(list.right() <= panes.left());

    // Without a list, the header has a menu with all names.
    set(cx, "tabs.enabled", json!(false));
    assert!(!lists(cx));
    draw(cx, "terminal-tabs-header");
    set(cx, "tabs.enabled", json!(true));
    set(cx, "tabs.location", json!("right"));
    run(cx, KILL_ALL);
    assert_eq!(ids(cx), []);
    set(cx, "tabs.hideCondition", json!("never"));
    run(cx, NEW);
    assert!(lists(cx));
    view.read_with(cx, |app, _| assert!(!app.header_has_terminal_actions()));
    draw(cx, "terminal-tabs-always");
    set(cx, "tabs.hideCondition", json!("singleGroup"));
    run(cx, "terminalSplitPanel");
    assert!(!lists(cx) && ids(cx).len() == 2);
    run(cx, NEW);
    assert!(lists(cx));
    // A panel at the side has a width of its own for the list.
    run(cx, "workbench.action.positionPanelRight");
    draw(cx, "terminal-tabs-side");
    assert_eq!(width(cx), 46.);
    run(cx, "workbench.action.positionPanelBottom");
    assert_eq!(width(cx), ideal);
    set(cx, "tabs.showActiveTerminal", json!("never"));
    set(cx, "tabs.showActions", json!("always"));
    view.read_with(cx, |app, _| {
        assert!(!app.header_has("showActiveTerminal") && app.header_has_terminal_actions());
    });

    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_settings(Some("terminal.integrated.tabs"), w, cx)
        })
        .unwrap();
    draw(cx, "");
    draw(cx, "terminal-tabs-settings");
    run(cx, KILL_ALL);
    assert_eq!(ids(cx), []);
    println!(
        "Verified the list of terminals, its width, mouse and keys, names from templates, and icons and colors of terminals."
    );
}
