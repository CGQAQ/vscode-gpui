//! Terminals that are dragged within their list, beside others and into the
//! editor area, and files that fall on them. Every shell here waits for input
//! and is closed at the end.
#![allow(clippy::disallowed_methods, reason = "the main window draws last")]
use super::*;
use crate::workbench::smoke::answers;
use gpui::{
    AsyncApp, ExternalPaths, FileDropEvent, Modifiers, ModifiersChangedEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, point,
};
use std::fs;

const NEW: &str = "terminalNew";
const ROW: f32 = 22.;

pub(in crate::workbench) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("drag");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("notes.txt"), "").unwrap();
    fs::write(base.join("read me.txt"), "").unwrap();
    let profile = root.with_file_name("terminal-drag-profile");
    fs::create_dir(&profile).unwrap();
    let shell = match cfg!(windows) {
        true => json!({"path": std::env::var("ComSpec").unwrap(), "args": ["/d", "/q"]}),
        false => json!({"path": "/bin/sh"}),
    };
    let settings = json!({
        (profiles::key("defaultProfile")): "Plain",
        (profiles::key("profiles")): {"Plain": shell},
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
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    let base = root.with_file_name("drag");
    let left = MouseButton::Left;
    cx.update(answers::install);
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    for _ in 0..3 {
        run(cx, NEW);
    }
    let made = view.read_with(cx, |app, _| app.terminal_ids());
    let number = |id: Id| made.iter().position(|made| *made == id).unwrap() + 1;
    // "12 3" has 1 and 2 beside each other, and 3 alone. A star marks the
    // selected one.
    let groups = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let layout = &app.terminals.layout;
            let groups = layout.groups.iter().map(|group| {
                let names = group.iter().map(|slot| {
                    let active = layout.selected == Some(slot.id);
                    format!("{}{}", number(slot.id), if active { "*" } else { "" })
                });
                names.collect::<String>()
            });
            groups.collect::<Vec<_>>().join(" ")
        })
    };
    // The terminals and files of each group of editors.
    let editors = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let groups = (0..app.groups.len()).map(|group| {
                let names = app.groups.indices(group).iter().map(|ix| {
                    let star = if *ix == app.active { "*" } else { "" };
                    match app.tab_terminal(*ix) {
                        Some(id) => format!("{}{star}", number(id)),
                        _ => format!("{}{star}", app.tab_name(*ix)),
                    }
                });
                names.collect::<Vec<_>>().join(" ")
            });
            groups.collect::<Vec<_>>().join(" | ")
        })
    };
    let row = |cx: &mut AsyncApp, row: usize| {
        let place = view.read_with(cx, |app, _| app.terminal_list_area().origin);
        place + point(px(24.), px(ROW * (row as f32 + 0.5)))
    };
    let term = |cx: &mut AsyncApp, number: usize| {
        view.read_with(cx, |app, _| {
            app.terminals.panes[&made[number - 1]].terminal.clone()
        })
    };
    let pane = |cx: &mut AsyncApp, number: usize| {
        let term = term(cx, number);
        term.read_with(cx, |term, _| term.area())
    };
    let side = |cx: &mut AsyncApp, id: usize, part: f32| {
        let area = pane(cx, id);
        point(area.left() + area.size.width * part, area.center().y)
    };
    let tab = |cx: &mut AsyncApp, group: usize, slot: usize, part: f32| {
        view.read_with(cx, |app, _| {
            let area = app.groups.scroll(group).bounds_for_item(slot).unwrap();
            point(area.left() + area.size.width * part, area.center().y)
        })
    };
    // A place below the tabs, in the middle or near an edge.
    let editor = |cx: &mut AsyncApp, part: f32| {
        let top = tab(cx, 0, 0, 0.).y;
        view.downgrade()
            .update_in(cx, |app, w, _| {
                let (x, extent) = app.editor_area(w);
                point(px(x + extent[0] * part), top + px(extent[1] / 2.))
            })
            .unwrap()
    };
    let text = |cx: &mut AsyncApp, number: usize| {
        let term = term(cx, number);
        term.read_with(cx, |term, _| term.contents().replace('\n', ""))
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
    let press = |cx: &mut AsyncApp, position, modifiers| {
        let event = MouseDownEvent {
            position,
            button: left,
            modifiers,
            click_count: 1,
            first_mouse: false,
        };
        send(cx, PlatformInput::MouseDown(event));
    };
    let release = |cx: &mut AsyncApp, position, modifiers| {
        let event = MouseUpEvent {
            position,
            button: left,
            modifiers,
            click_count: 1,
        };
        send(cx, PlatformInput::MouseUp(event));
    };
    let hover = |cx: &mut AsyncApp, position, pressed_button| {
        let event = MouseMoveEvent {
            position,
            pressed_button,
            modifiers: Modifiers::default(),
        };
        send(cx, PlatformInput::MouseMove(event));
    };
    let click = |cx: &mut AsyncApp, place: Point<Pixels>, modifiers| {
        hover(cx, place, None);
        press(cx, place, modifiers);
        release(cx, place, modifiers);
    };
    // Take something and hold it over another place.
    let drag = |cx: &mut AsyncApp, from: Point<Pixels>, to: Point<Pixels>| {
        hover(cx, from, None);
        press(cx, from, Modifiers::default());
        hover(cx, from + point(px(6.), px(2.)), Some(left));
        hover(cx, to - point(px(3.), px(2.)), Some(left));
        hover(cx, to, Some(left));
        assert!(cx.update(|cx| cx.has_active_drag()));
    };
    let drop = |cx: &mut AsyncApp, at: Point<Pixels>| {
        release(cx, at, Modifiers::default());
        assert!(!cx.update(|cx| cx.has_active_drag()));
    };
    let types = async |cx: &mut AsyncApp, id: usize, end: &str| {
        for _ in 0..250 {
            if text(cx, id).trim_end().ends_with(end) {
                break;
            }
            pause(cx, 40).await;
        }
        let text = text(cx, id);
        assert!(text.trim_end().ends_with(end), "{text} has no {end}");
    };

    assert_eq!(groups(cx), "1 2 3*");

    // Rows take the place of the one below the mouse.
    let (from, to) = (row(cx, 2), row(cx, 0));
    drag(cx, from, to);
    draw(cx, "terminal-drag-row");
    drop(cx, to);
    assert_eq!(groups(cx), "3* 1 2");
    let (from, to) = (row(cx, 0), row(cx, 2));
    drag(cx, from, to);
    drop(cx, to);
    assert_eq!(groups(cx), "1 2 3*");

    // A half of a terminal makes a split, on either side.
    let place = row(cx, 0);
    click(cx, place, Modifiers::default());
    let (from, to) = (row(cx, 2), side(cx, 1, 0.8));
    drag(cx, from, to);
    draw(cx, "terminal-drag-split");
    drop(cx, to);
    assert_eq!(groups(cx), "13* 2");
    draw(cx, "terminal-drag-beside");
    let (from, to) = (row(cx, 1), side(cx, 1, 0.2));
    drag(cx, from, to);
    drop(cx, to);
    assert_eq!(groups(cx), "3*1 2");

    // A terminal shows up when the mouse rests on its row. Below the rows is
    // the end, and a split goes there as a whole.
    let (from, to) = (row(cx, 0), row(cx, 2));
    drag(cx, from, to);
    assert_eq!(groups(cx), "3*1 2");
    pause(cx, 700).await;
    draw(cx, "");
    assert_eq!(groups(cx), "31 2*");
    let to = row(cx, 5);
    hover(cx, to, Some(left));
    draw(cx, "terminal-drag-end");
    drop(cx, to);
    assert_eq!(groups(cx), "2 3*1");

    // All chosen rows go together, also into the editor area.
    let place = row(cx, 0);
    click(cx, place, Modifiers::default());
    let place = row(cx, 1);
    let adds = cx.update(|cx| Modifiers::secondary_key(cx));
    click(cx, place, adds);
    let (from, to) = (place, editor(cx, 0.5));
    drag(cx, from, to);
    draw(cx, "terminal-drag-several");
    drop(cx, to);
    assert_eq!(groups(cx), "1*");
    assert_eq!(editors(cx), "notes.txt 2 3*");
    draw(cx, "terminal-drag-editors");

    // The tab of an editor goes back, beside a terminal or into the list.
    let (from, to) = (tab(cx, 0, 2, 0.4), side(cx, 1, 0.8));
    drag(cx, from, to);
    draw(cx, "terminal-drag-back");
    drop(cx, to);
    assert_eq!(groups(cx), "13*");
    let (from, to) = (tab(cx, 0, 1, 0.4), row(cx, 0));
    drag(cx, from, to);
    drop(cx, to);
    assert_eq!(
        (groups(cx), editors(cx)),
        ("2* 13".into(), "notes.txt*".into())
    );

    // An edge of the editor area opens a group, and tabs take a terminal
    // between them.
    let (from, to) = (row(cx, 2), editor(cx, 0.98));
    drag(cx, from, to);
    drop(cx, to);
    assert_eq!(
        (groups(cx), editors(cx)),
        ("2* 1".into(), "notes.txt | 3*".into())
    );
    let (from, to) = (row(cx, 1), tab(cx, 0, 0, 0.2));
    drag(cx, from, to);
    draw(cx, "terminal-drag-tab");
    drop(cx, to);
    assert_eq!(
        (groups(cx), editors(cx)),
        ("2*".into(), "1* notes.txt | 3".into())
    );

    // Files type their path, from the tab of an editor, from the Explorer and
    // from other programs. Nothing runs.
    let shell = term(cx, 2);
    let spelled = |cx: &AsyncApp, name: &str| {
        let path = base.join(name);
        shell.read_with(cx, |term, _| term.quote(&path))
    };
    let (from, to) = (tab(cx, 0, 1, 0.4), side(cx, 2, 0.5));
    drag(cx, from, to);
    drop(cx, to);
    let notes = spelled(cx, "notes.txt");
    types(cx, 2, &notes).await;
    let outside = |cx: &mut AsyncApp, at: Point<Pixels>, shift: bool| {
        let modifiers = Modifiers {
            shift,
            ..Default::default()
        };
        let paths = [base.join("read me.txt"), base.join("notes.txt")];
        let paths = ExternalPaths(paths.into_iter().collect());
        let position = at;
        let entered = FileDropEvent::Entered { position, paths };
        send(cx, PlatformInput::FileDrop(entered));
        let changed = |modifiers| {
            PlatformInput::ModifiersChanged(ModifiersChangedEvent {
                modifiers,
                capslock: Default::default(),
            })
        };
        send(cx, changed(modifiers));
        for event in [
            FileDropEvent::Pending { position },
            FileDropEvent::Pending { position },
        ] {
            send(cx, PlatformInput::FileDrop(event));
        }
        draw(
            cx,
            if shift {
                "terminal-drag-shift"
            } else {
                "terminal-drag-file"
            },
        );
        send(
            cx,
            PlatformInput::FileDrop(FileDropEvent::Submit { position }),
        );
        send(cx, changed(Modifiers::default()));
    };
    let place = side(cx, 2, 0.5);
    outside(cx, place, false);
    let read_me = spelled(cx, "read me.txt");
    types(cx, 2, &format!("{notes}{read_me}")).await;

    // The terminal of an editor takes them with Shift, and opens them without.
    // The press on the other tab above showed that one.
    assert_eq!(editors(cx), "1 notes.txt* | 3");
    let place = tab(cx, 0, 0, 0.4);
    click(cx, place, Modifiers::default());
    let place = editor(cx, 0.2);
    outside(cx, place, true);
    types(cx, 1, &read_me).await;
    assert_eq!(editors(cx), "1* notes.txt | 3");
    outside(cx, place, false);
    assert_eq!(editors(cx), "1 read me.txt notes.txt* | 3");

    run(cx, "workbench.action.closeAllEditors");
    run(cx, "workbench.action.terminal.killAll");
    assert_eq!(groups(cx), "");
    println!(
        "Verified terminals dragged within their list, beside others, into editors and back, and files dropped on terminals."
    );
}

async fn pause(cx: &mut AsyncApp, millis: u64) {
    let time = Duration::from_millis(millis);
    cx.background_executor().timer(time).await;
}
