//! The menus of terminals: of their text, of their rows, of the space below,
//! of the tabs of editors, and those behind the buttons for new ones. Every
//! shell here waits for input and is closed at the end.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::*;
use crate::workbench::{
    toolbars::{ButtonAction, EDITOR, VIEW},
    view::popup_menu,
};
use gpui::{
    App, AsyncApp, Modifiers, MouseMoveEvent, MouseUpEvent, Pixels, PlatformInput, Point, point,
};
use std::fs;

const NEW: &str = "workbench.action.terminal.new";
const CLEAR: &str = "workbench.action.terminal.clear";
const RUN_FILE: &str = "workbench.action.terminal.runActiveFile";

pub(in crate::workbench) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("menus");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("notes.txt"), "").unwrap();
    let (command, args) = match cfg!(windows) {
        true => (std::env::var("ComSpec").unwrap(), vec!["/d", "/c", "ver"]),
        false => ("/bin/echo".to_owned(), vec!["Hello"]),
    };
    let task = json!({
        "label":"Greet","type":"process","command":command,"args":args,"problemMatcher":[]
    });
    let tasks = json!({"version":"2.0.0","tasks":[task]}).to_string();
    fs::create_dir_all(base.join(".vscode")).unwrap();
    fs::write(base.join(".vscode/tasks.json"), tasks).unwrap();
    let profile = root.with_file_name("terminal-menus-profile");
    fs::create_dir(&profile).unwrap();
    let shell = match cfg!(windows) {
        true => json!({"path": std::env::var("ComSpec").unwrap(), "args": ["/d", "/q"]}),
        false => json!({"path": "/bin/sh"}),
    };
    // The system would draw its menus in windows of their own.
    let settings = json!({
        "window.menuStyle": "custom",
        (profiles::key("defaultProfile")): "Plain",
        (profiles::key("profiles")): {"Plain": shell, "Another": shell, "Ask Claude": shell},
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
) {
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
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
    };
    let click = |cx: &mut AsyncApp, position: Point<Pixels>, button, modifiers: Modifiers| {
        let down = MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseDown(down));
        let up = MouseUpEvent {
            button,
            position,
            modifiers,
            click_count: 1,
        };
        send(cx, PlatformInput::MouseUp(up));
    };
    let plain = Modifiers::default();
    let (left, right) = (MouseButton::Left, MouseButton::Right);
    // The lines of the open menu, which goes away.
    let lines = |cx: &mut AsyncApp, picture: &str| {
        draw(cx, picture);
        let lines = view
            .downgrade()
            .update_in(cx, |_, w, cx| popup_menu::shown(w, cx))
            .unwrap();
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, |w, cx| {
                    let escape = gpui::Keystroke::parse("escape").unwrap();
                    w.dispatch_keystroke(escape, cx);
                });
            })
            .unwrap();
        draw(cx, "");
        lines.unwrap_or_default().join("|")
    };
    let button = |cx: &mut AsyncApp, menu: &'static str, name: &str| {
        draw(cx, "");
        view.read_with(cx, |app, _| app.parts.links.button_at(menu, name))
    };
    let places = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let groups = app.terminals.layout.groups.iter();
            let editors = app
                .tabs
                .iter()
                .filter(|tab| matches!(tab, Tab::Terminal(_)));
            let groups = groups.map(|group| group.len()).collect::<Vec<_>>();
            (groups, editors.count())
        })
    };
    let choose = |cx: &mut AsyncApp, action: offers::NewShell| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.start_offered(&action, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let offer = |name: &str, editor, split| offers::NewShell::Of {
        profile: Some(name.to_owned()),
        editor,
        split,
    };

    // One terminal: its name is in the header, and opens the menu of its row.
    run(cx, "terminalNew");
    assert_eq!(places(cx), (vec![1], 0));
    let plus = button(cx, VIEW, NEW).expect("the header has a plus");
    let name = point(plus.left() - px(24.), plus.center().y);
    click(cx, name, left, plain);
    let tab_menu = "Split Terminal|Move Terminal into Editor Area|Move Terminal into New Window|-|Change Color…|Change Icon…|Rename…|Toggle Size to Content Width|-|Kill Terminal";
    assert_eq!(lines(cx, "terminal-menus-name"), tab_menu);

    // The arrow beside the plus.
    let arrow = point(plus.right() + px(8.), plus.center().y);
    click(cx, arrow, left, plain);
    let offers = lines(cx, "terminal-menus-new");
    let expected = [
        "New Terminal|New Terminal Window|Split Terminal|-|Ask Claude|-|",
        "|Plain (Default)|",
        "|Split Terminal with Profile|-|Configure Terminal Settings|Select Default Profile|-|Run Task…|Configure Tasks…",
    ];
    assert!(
        expected.iter().all(|part| offers.contains(part)),
        "{offers}"
    );
    choose(cx, offer("Another", false, true));
    choose(cx, offer("Plain", false, false));
    assert_eq!(places(cx), (vec![2, 1], 0));
    // Alt splits with the plus.
    let alt = Modifiers {
        alt: true,
        ..Default::default()
    };
    let plus = button(cx, VIEW, NEW).unwrap();
    click(cx, plus.center(), left, alt);
    assert_eq!(places(cx), (vec![2, 2], 0));

    // Rows, one and several of them, and the space below.
    let area = view.read_with(cx, |app, _| app.terminal_list_area());
    let row = |ix: usize| area.origin + point(px(24.), px(22. * (ix as f32 + 0.5)));
    click(cx, row(0), left, plain);
    click(cx, row(0), right, plain);
    let split_menu = format!("{tab_menu}|-|Unsplit Terminal");
    assert_eq!(lines(cx, "terminal-menus-row"), split_menu);
    let ctrl = cx.update(|cx| Modifiers::secondary_key(cx));
    click(cx, row(2), left, ctrl);
    click(cx, row(2), right, plain);
    let several = format!("{tab_menu}|-|Join Terminals");
    assert_eq!(lines(cx, "terminal-menus-rows"), several);
    let below = point(area.center().x, area.bottom() - px(12.));
    click(cx, below, right, plain);
    assert_eq!(
        lines(cx, "terminal-menus-list"),
        "New Terminal|New Terminal With Profile…|-|Move Tabs Left|Hide Tabs"
    );
    click(cx, row(0), left, plain);

    // The text of a terminal.
    let selected = view.read_with(cx, |app, _| app.terminals.layout.selected.unwrap());
    let term = view.read_with(cx, |app, _| app.terminals.panes[&selected].terminal.clone());
    let text = term.read_with(cx, |term, _| term.area().center());
    let text_menu =
        "Copy|Copy as HTML|Paste|Select All|-|Clear|-|Kill Terminal|-|Toggle Size to Content Width";
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let menu = app.menu_of(app.terminal_menu(selected), None, w, cx);
            menu.show(text, w, cx);
        })
        .unwrap();
    assert_eq!(lines(cx, "terminal-menus-text"), text_menu);

    // Panes stand below each other in a panel at the side.
    let areas = |cx: &mut AsyncApp| {
        draw(cx, "");
        view.read_with(cx, |app, cx| {
            let slots = app.terminals.layout.visible().iter();
            let terms = slots.map(|slot| app.terminals.panes[&slot.id].terminal.read(cx).area());
            terms.collect::<Vec<_>>()
        })
    };
    let beside = areas(cx);
    assert!(beside[1].left() >= beside[0].right(), "{beside:?}");
    run(cx, "workbench.action.positionPanelRight");
    let below = areas(cx);
    assert!(below[1].top() >= below[0].bottom(), "{below:?}");
    assert_eq!(below[1].left(), below[0].left());
    let [upper, width] = [below[0].size.height, below[0].size.width];
    run(cx, "workbench.action.terminal.resizePaneUp");
    run(cx, "workbench.action.terminal.resizePaneLeft");
    let below = areas(cx);
    assert!(
        below[0].size.height < upper && below[0].size.width > width,
        "{below:?}"
    );
    draw(cx, "terminal-menus-side");
    // The line between them follows the mouse. Its text begins 5 pixels below.
    let line = point(below[1].center().x, below[1].top() - px(5.));
    let hold = |position: Point<Pixels>, click_count| MouseDownEvent {
        button: left,
        position,
        click_count,
        ..Default::default()
    };
    let release = |position: Point<Pixels>| MouseUpEvent {
        button: left,
        position,
        ..Default::default()
    };
    send(cx, PlatformInput::MouseDown(hold(line, 1)));
    let target = line + point(px(0.), px(60.));
    let drag = MouseMoveEvent {
        position: target,
        pressed_button: Some(left),
        ..Default::default()
    };
    send(cx, PlatformInput::MouseMove(drag));
    send(cx, PlatformInput::MouseUp(release(target)));
    let moved = areas(cx)[1].top() - below[1].top();
    assert!((f32::from(moved) - 60.).abs() < 3., "{moved:?}");
    send(cx, PlatformInput::MouseDown(hold(target, 2)));
    send(cx, PlatformInput::MouseUp(release(target)));
    view.read_with(cx, |app, _| {
        let widths = app.terminals.layout.visible().iter().map(|slot| slot.width);
        assert_eq!(widths.collect::<Vec<_>>(), [0.5, 0.5]);
    });
    run(cx, "workbench.action.positionPanelBottom");

    // More buttons wait behind the dots until somebody wants them.
    assert!(button(cx, VIEW, CLEAR).is_none());
    let plus = button(cx, VIEW, NEW).unwrap();
    click(
        cx,
        point(plus.right() + px(30.), plus.center().y),
        left,
        plain,
    );
    let rest = "Scroll to Previous Command|Scroll to Next Command|Clear Terminal|Run Active File|Run Selected Text|Move Terminal into Editor Area|-|Go to Recent Directory...|Run Recent Command...";
    assert_eq!(lines(cx, "terminal-menus-rest"), rest);
    let show = ButtonAction::Toggle {
        menu: VIEW,
        name: CLEAR.to_owned(),
    };
    view.downgrade()
        .update_in(cx, |app, w, cx| app.button_action(&show, w, cx))
        .unwrap();
    let clear = button(cx, VIEW, CLEAR).expect("the button is back");
    click(
        cx,
        point(clear.right() + px(14.), clear.center().y),
        left,
        plain,
    );
    assert_eq!(
        lines(cx, "terminal-menus-shown"),
        rest.replace("Clear Terminal|", "")
    );

    // In the editor area.
    choose(cx, offer("Another", true, false));
    assert_eq!(places(cx), (vec![2, 2], 1));
    assert!(button(cx, EDITOR, "workbench.action.createTerminalEditor").is_some());
    assert!(button(cx, EDITOR, RUN_FILE).is_none());
    // Its plus is the only one.
    view.read_with(cx, |app, _| {
        let tools = app.own_title_tools();
        assert!(tools.iter().any(|(id, _)| *id == "split"));
        assert!(!tools.iter().any(|(id, _)| *id == "new"));
    });
    choose(cx, offer("Plain", true, true));
    assert_eq!(places(cx), (vec![2, 2], 2));
    draw(cx, "terminal-menus-editors");
    let term = view.read_with(cx, |app, _| app.tab_terminal(app.active).unwrap());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let menu = app.menu_of(app.terminal_menu(term), None, w, cx);
            menu.show(text, w, cx);
        })
        .unwrap();
    assert_eq!(
        lines(cx, "terminal-menus-editor-text"),
        format!("New Terminal|Split Terminal|-|{text_menu}")
    );
    let tab = view.read_with(cx, |app, _| {
        let group = app.groups.focused();
        app.groups
            .scroll(group)
            .bounds_for_item(0)
            .unwrap()
            .center()
    });
    click(cx, tab, right, plain);
    let tab_lines = lines(cx, "terminal-menus-tab");
    let own =
        "Change Color…|Change Icon…|Move Terminal into Panel|Rename…|Toggle Size to Content Width";
    assert!(tab_lines.contains(own), "{tab_lines}");
    assert!(
        tab_lines.ends_with("|-|Move into New Window"),
        "{tab_lines}"
    );
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.title_items(700., 0, w, cx).show(text, w, cx)
        })
        .unwrap();
    let title = lines(cx, "terminal-menus-title");
    let own = "Clear Terminal|Run Active File|Run Selected Text|-|Go to Recent Directory…|Run Recent Command…|Scroll to Previous Command|Scroll to Next Command|-|";
    assert!(title.starts_with(own), "{title}");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.terminal_tab_action(&list::ListAction(term, "rename"), w, cx);
        })
        .unwrap();
    draw(cx, "terminal-menus-rename");

    run(cx, "workbench.action.closeQuickOpen");

    // The row of a task runs it again.
    macro_rules! wait_for {
        ($condition:expr) => {
            for turn in 0.. {
                if view.read_with(cx, $condition) {
                    break;
                }
                assert!(turn < 375, stringify!($condition));
                let pause = std::time::Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
        };
    }
    let ended = |count: usize| {
        move |app: &Workbench, _: &App| {
            let log = app.channels.items.get("tasks");
            log.is_some_and(|log| log.text().matches("Greet ended").count() == count)
        }
    };
    let allow = |cx: &mut AsyncApp| {
        view.update(cx, |app, cx| {
            app.answer_task(app.tasks.reviewing().unwrap(), true, cx)
        });
    };
    run(cx, "runTask");
    wait_for!(|app: &Workbench, _: &App| app.choices.len() == 1);
    view.downgrade()
        .update_in(cx, |app, w, cx| app.choose(0, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
    allow(cx);
    wait_for!(ended(1));
    draw(cx, "");
    let (area, at) = view.read_with(cx, |app, _| {
        let mut slots = app.terminals.layout.groups.iter().flatten();
        let at = slots.position(|slot| app.task_of(slot.id).is_some());
        (app.terminal_list_area(), at.unwrap())
    });
    let middle = area.top() + px(22. * (at as f32 + 0.5));
    // A right click pastes on Windows.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let task = app.terminals.layout.selected.unwrap();
            let menu = app.menu_of(app.terminal_menu(task), None, w, cx);
            menu.show(text, w, cx);
        })
        .unwrap();
    assert!(lines(cx, "terminal-menus-task").ends_with("|-|Rerun Task"));
    let again = point(area.right() - px(42.), middle);
    let hover = MouseMoveEvent {
        position: again,
        ..Default::default()
    };
    send(cx, PlatformInput::MouseMove(hover));
    draw(cx, "terminal-menus-again");
    click(cx, again, left, plain);
    wait_for!(|app: &Workbench, _: &App| app.tasks.reviewing().is_some());
    allow(cx);
    wait_for!(ended(2));

    // Hide Tabs is the setting.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.set_terminal_list(&list::ListSetting("enabled", json!(false)), w, cx)
        })
        .unwrap();
    draw(cx, "terminal-menus-hidden");
    view.read_with(cx, |app, _| {
        assert_eq!(
            app.settings.get("terminal.integrated.tabs.enabled", ""),
            false
        );
    });
    // A field with a menu takes the place of the list.
    let plus = button(cx, VIEW, NEW).unwrap();
    let field = point(plus.left() - px(40.), plus.center().y);
    click(cx, field, left, plain);
    let names = lines(cx, "terminal-menus-switch");
    assert!(
        names.starts_with("1: cmd, cmd|2: cmd, cmd|3: Greet"),
        "{names}"
    );
    assert!(names.ends_with("|-|Show Tabs"), "{names}");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let first = app.terminals.layout.groups[0][0].id;
            app.terminal_tab_action(&list::ListAction(first, "group"), w, cx);
            let layout = &app.terminals.layout;
            assert_eq!(layout.location(layout.selected.unwrap()).unwrap().0, 0);
            app.set_terminal_list(&list::ListSetting("enabled", json!(true)), w, cx);
            assert!(app.lists_terminals());
        })
        .unwrap();

    // A terminal in a window of its own has the same buttons there.
    let alone = view.downgrade().update_in(cx, |app, w, cx| {
        let id = app
            .tabs
            .iter()
            .position(|tab| matches!(tab, Tab::Terminal(_)));
        app.activate(id.unwrap(), w, cx);
    });
    alone.unwrap();
    run(cx, crate::workbench::auxiliary::MOVE_TERMINAL);
    let window = |app: &Workbench| {
        app.auxiliary_windows()
            .first()
            .and_then(|found| found.window)
    };
    wait_for!(move |app: &Workbench, _: &App| window(app).is_some());
    let other = view.read_with(cx, |app, _| window(app).unwrap());
    let there = |cx: &mut AsyncApp, action: offers::NewShell| {
        let view = view.clone();
        let start = other.update(cx, |_, w, cx| {
            view.update(cx, |app, cx| app.start_offered(&action, w, cx))
        });
        start.unwrap();
    };
    let count = |groups: &'static [usize]| {
        move |app: &Workbench, _: &App| {
            let windows = app.auxiliary_windows();
            let found = windows
                .first()
                .map(|found| found.groups.iter().map(Vec::len));
            found.is_some_and(|found| found.eq(groups.iter().copied()))
        }
    };
    there(cx, offer("Another", true, false));
    wait_for!(count(&[2]));
    there(cx, offer("Plain", true, true));
    wait_for!(count(&[2, 1]));
    let image = other.update(cx, |_, w, cx| {
        w.draw(cx).clear(cx);
        w.render_to_image().unwrap()
    });
    let path = "target/smoke/terminal-menus-window.png";
    image.unwrap().save(path).unwrap();

    run(cx, "workbench.action.closeAllEditors");
    run(cx, "workbench.action.terminal.killAll");
    println!(
        "Verified the menus of terminals, their rows, their tabs and their buttons, new ones with profiles, a task that its row runs again, buttons that wait behind the dots, and new ones in another window."
    );
}
