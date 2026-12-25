//! Tabs and groups without a mouse: a stop for the active tab, keys that go
//! from tab to tab, the menus of tabs and of empty groups, locks of groups
//! that are alone, and Reopen Editor With… for several tabs.
use super::*;
use crate::workbench::{group_merge, tabs::TabAction};
use editor_windows_probe::{picture, strike};
use gpui::{AnyWindowHandle, AsyncApp, KeyUpEvent, PlatformInput};
use menu_key_probe::{items, opened};
use screen_reader_probe::read;

const PINNED_ROW: &str = "workbench.editor.pinnedTabsOnSeparateRow";
const RIGHT: &str = "workbench.action.newGroupRight";
const TABS: &str = "workbench.editor.showTabs";

pub(super) fn launch(root: &Path) -> Launch {
    for name in ["a", "b", "c", "d", "e", "f"] {
        fs::write(root.join(name).with_extension("txt"), format!("{name}\n")).unwrap();
    }
    for ix in 0..20 {
        fs::write(root.join(format!("long-name-{ix:02}.txt")), "long\n").unwrap();
    }
    for name in ["x", "y"] {
        fs::write(root.join(name).with_extension("md"), "- [ ] one\n").unwrap();
    }
    image::RgbImage::new(4, 4).save(root.join("p.png")).unwrap();
    let extension = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/custom-editors");
    Launch::from_args([
        root.to_owned().into_os_string(),
        "--extension".into(),
        extension.into_os_string(),
    ])
    .unwrap()
}

/// The names in each group, with a star for the tab that shows and a plus for
/// those that are chosen beside it.
fn strips(app: &Workbench) -> String {
    let groups = (0..app.groups.len()).map(|group| {
        let names = app.groups.indices(group).iter().map(|&ix| {
            let name = app.tab_name(ix);
            let name = name.split('.').next().unwrap();
            match app.groups.selected(group) == Some(ix) {
                true => format!("{name}*"),
                false if app.groups.is_chosen(group, ix) => format!("{name}+"),
                false => name.to_owned(),
            }
        });
        names.collect::<Vec<_>>().join(" ")
    });
    groups.collect::<Vec<_>>().join(" | ")
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let root = &workspace::canonicalize(root).unwrap();
    let main = cx.update(|cx| bound::main_window(view.entity_id()).unwrap_or(cx.windows()[0]));
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    macro_rules! expect {
        ($text:expr) => {
            draw(cx, "");
            view.read_with(cx, |app, _| assert_eq!(strips(app), $text));
        };
    }
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, names: &str| {
        for name in names.split(' ') {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    app.open_file(&root.join(name), None, w, cx);
                    app.keep_preview(app.active, cx);
                })
                .unwrap();
        }
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    // Buttons listen to the key coming up.
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        let keystroke = view.read_with(cx, |_, cx| keystroke(name, cx));
        main.update(cx, |_, w, cx| {
            w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke }), cx);
        })
        .unwrap();
        draw(cx, "");
    };
    let here = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, _| app.parts.links.focused(w))
            .unwrap()
            .map(|id| id.to_string())
    };
    // The stop of the active tab in a group.
    let stop = |cx: &mut AsyncApp, group: usize| {
        view.read_with(cx, |app, _| format!("tab-{}", app.groups.id(group)))
    };
    let seek = |cx: &mut AsyncApp, name: &'static str, id: &str| {
        let mut seen = vec![];
        for _ in 0..80 {
            press(cx, name);
            let at = here(cx);
            if at.as_deref() == Some(id) {
                return;
            }
            seen.push(at);
        }
        panic!("{id} is not among {seen:?}");
    };
    let explorer = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.show_side(Sidebar::Explorer, w, cx);
                w.focus(&app.explorer.focus, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let typing = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[app.active].editor().unwrap();
                editor.read(cx).focus_handle(cx).is_focused(w)
            })
            .unwrap()
    };
    let choose = |cx: &mut AsyncApp, group: usize, names: &str| {
        view.update(cx, |app, cx| {
            let tabs = app.groups.indices(group).iter().copied();
            let tabs: Vec<_> = tabs
                .filter(|ix| {
                    let name = app.tab_name(*ix);
                    let name = name.split('.').next().unwrap();
                    names.split(' ').any(|own| own == name)
                })
                .collect();
            app.groups.choose_all(&tabs);
            cx.notify();
        });
        draw(cx, "");
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.custom-editors"));

    // Tab comes to the active tab only, and the arrow keys go on from there.
    open(cx, "a.txt b.txt c.txt d.txt e.txt f.txt");
    explorer(cx);
    let tab = stop(cx, 0);
    seek(cx, "tab", &tab);
    expect!("a b c d e f*");
    draw(cx, "tab-keys");
    for (name, text) in [
        ("left", "a b c d e* f"),
        ("up", "a b c d* e f"),
        ("home", "a* b c d e f"),
        ("left", "a* b c d e f"),
        ("right", "a b* c d e f"),
        ("down", "a b c* d e f"),
        ("shift-right", "a b c* d e f"),
        ("end", "a b c d e f*"),
        ("right", "a b c d e f*"),
        ("left", "a b c d e* f"),
    ] {
        press(cx, name);
        expect!(text);
        assert_eq!(here(cx).as_deref(), Some(&*tab), "{name}");
    }
    let tree = read(view, cx, &draw).await;
    let line = tree.at("gpui_focus").unwrap();
    assert_eq!(
        (&line["role"], &line["label"], &line["selected"]),
        (&json!("Tab"), &json!("e.txt"), &json!(true))
    );

    // The keyboard goes to the text, and the choice ends.
    for name in ["enter", "space"] {
        choose(cx, 0, "b d e");
        run(cx, editor_walk::NEXT);
        choose(cx, 0, "b d e");
        expect!("a b* c d+ e+ f");
        explorer(cx);
        seek(cx, "tab", &tab);
        expect!("a b* c d+ e+ f");
        press(cx, name);
        expect!("a b* c d e f");
        assert!(typing(cx), "{name}");
    }
    choose(cx, 0, "b d e");
    explorer(cx);
    seek(cx, "tab", &tab);
    press(cx, "right");
    expect!("a b c* d e f");

    // The menu opens below the tab, and its button is the next stop.
    let bounds = view.read_with(cx, |app, _| {
        let scroll = app.groups.scroll(0);
        let mut bounds = scroll.bounds_for_item(2).unwrap();
        bounds.origin += scroll.offset();
        bounds
    });
    opened();
    for name in ["menu", "shift-f10"] {
        press(cx, name);
        let [(about, at)] = &opened()[..] else {
            panic!("{name} opens one menu");
        };
        assert_eq!(about, "c.txt");
        assert!(
            at.x >= bounds.left() && at.x < bounds.right() && at.y > bounds.center().y,
            "{at:?} {bounds:?}"
        );
    }
    press(cx, "tab");
    let button = here(cx).unwrap();
    assert!(button.starts_with("tab-button-"), "{button}");
    draw(cx, "tab-keys-button");
    press(cx, "menu");
    assert_eq!(opened()[0].0, "c.txt");
    press(cx, "right");
    expect!("a b c d* e f");
    assert_eq!(here(cx).as_deref(), Some(&*tab));
    press(cx, "tab");
    press(cx, "shift-tab");
    assert_eq!(here(cx).as_deref(), Some(&*tab));
    press(cx, "tab");
    press(cx, "enter");
    expect!("a b c* e f");
    assert!(typing(cx));

    // A picture and a page don't take the keyboard from the tabs.
    open(cx, "p.png");
    run(cx, crate::workbench::menus::shortcuts::OPEN);
    open(cx, "c.txt");
    explorer(cx);
    seek(cx, "tab", &tab);
    press(cx, "end");
    for _ in 0..6 {
        assert_eq!(here(cx).as_deref(), Some(&*tab));
        press(cx, "left");
    }
    expect!("a* b c p Keyboard Shortcuts e f");

    // Pinned tabs with a row of their own are the first ones.
    run(cx, closing::ALL_GROUPS);
    open(cx, "a.txt b.txt c.txt");
    set(cx, PINNED_ROW, json!(true));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let id = app.tabs[app.groups.indices(0)[1]].tab_id();
            app.tab_action(&TabAction::Pin(id, true), w, cx);
        })
        .unwrap();
    expect!("b a c*");
    explorer(cx);
    seek(cx, "tab", &tab);
    press(cx, "left");
    press(cx, "left");
    expect!("b* a c");
    assert_eq!(here(cx).as_deref(), Some(&*tab));
    draw(cx, "tab-keys-pinned");
    press(cx, "end");
    expect!("b a c*");
    set(cx, PINNED_ROW, json!(false));

    // A tab that is scrolled away comes back with the keyboard.
    run(cx, closing::ALL_GROUPS);
    let names: Vec<_> = (0..20).map(|ix| format!("long-name-{ix:02}.txt")).collect();
    open(cx, &names.join(" "));
    let shown = |cx: &mut AsyncApp, slot: usize| {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let scroll = app.groups.scroll(0);
            let mut tab = scroll.bounds_for_item(slot).unwrap();
            tab.origin += scroll.offset();
            let strip = scroll.bounds();
            tab.left() >= strip.left() - px(1.) && tab.right() <= strip.right() + px(1.)
        })
    };
    explorer(cx);
    assert!(shown(cx, 19));
    view.read_with(cx, |app, _| {
        app.groups.scroll(0).set_offset(Default::default());
    });
    assert!(!shown(cx, 19));
    seek(cx, "tab", &tab);
    assert!(shown(cx, 19));
    press(cx, "home");
    assert!(shown(cx, 0) && !shown(cx, 19));
    draw(cx, "tab-keys-far");

    // An empty group has a stop and a menu, and a line while it has the
    // keyboard. The other groups are dim if they are empty too.
    run(cx, closing::ALL_GROUPS);
    open(cx, "a.txt");
    run(cx, RIGHT);
    run(cx, RIGHT);
    expect!("a* |  | ");
    draw(cx, "tab-keys-empty");
    opened();
    press(cx, "menu");
    let [(about, at)] = &opened()[..] else {
        panic!("an empty group opens one menu");
    };
    assert_eq!(about, crate::workbench::view::EMPTY_GROUP_MENU);
    let area = view.read_with(cx, |app, _| app.parts.empty.get());
    assert!(area.contains(at), "{at:?} {area:?}");
    let names: Vec<_> = items().into_iter().map(|(name, _)| name).collect();
    for name in ["Open File…", "New Terminal", "Lock Group", "Close"] {
        assert!(names.iter().any(|own| own == name), "{name} in {names:?}");
    }
    let focused = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.groups.focused());
    assert_eq!(focused(cx), 2);
    let other = view.read_with(cx, |app, _| format!("empty-group-{}", app.groups.id(1)));
    for _ in 0..40 {
        press(cx, "shift-tab");
        if focused(cx) == 1 {
            break;
        }
    }
    draw(cx, "tab-keys-empty-focus");
    assert_eq!(focused(cx), 1, "{other}");
    let front = view
        .downgrade()
        .update_in(cx, |app, w, _| app.has_empty_keys(w))
        .unwrap();
    assert!(front);
    let tree = read(view, cx, &draw).await;
    let line = tree.at("gpui_focus").unwrap();
    assert_eq!(line["label"], "Editor Group 2 (empty)");
    // Only high contrast themes have a color for its line.
    for (theme, name) in [
        (json!("Default High Contrast"), "tab-keys-empty-line"),
        (Value::Null, ""),
    ] {
        set(cx, "workbench.colorTheme", theme);
        cx.background_executor()
            .timer(Duration::from_millis(600))
            .await;
        draw(cx, name);
    }
    press(cx, "menu");
    assert_eq!(opened().len(), 1);

    // The buttons of an empty group stay without tabs.
    set(cx, TABS, json!("none"));
    draw(cx, "tab-keys-no-tabs");
    set(cx, TABS, json!("multiple"));

    // The only group can be locked. Files open beside it, and it stays.
    run(cx, closing::ALL_GROUPS);
    expect!("");
    run(cx, group_merge::TOGGLE);
    draw(cx, "tab-keys-lone-lock");
    view.read_with(cx, |app, _| assert!(app.groups.locked(0)));
    open(cx, "a.txt b.txt");
    expect!(" | a b*");
    run(cx, closing::ALL_GROUPS);
    expect!("");
    view.read_with(cx, |app, _| assert!(!app.groups.locked(0)));

    // In a window of its own, a group alone has the button for that.
    run(cx, auxiliary::EMPTY);
    wait_for!(|app: &Workbench, _: &App| {
        app.auxiliary_windows()
            .first()
            .is_some_and(|found| found.window.is_some())
    });
    let window: AnyWindowHandle =
        view.read_with(cx, |app, _| app.auxiliary_windows()[0].window.unwrap());
    // No window of a test is the active one, so say which one has the keyboard.
    window
        .update(cx, |_, w, cx| {
            view.update(cx, |app, cx| app.focus_group_at(1, w, cx));
        })
        .unwrap();
    let mut seen = vec![];
    let id = loop {
        strike(cx, window, "tab");
        picture(cx, window, "");
        let at = window
            .update(cx, |_, w, cx| view.read(cx).parts.links.focused(w))
            .unwrap();
        match at {
            Some(id) if id.contains("lock") => break id,
            at => seen.push(at),
        }
        assert!(seen.len() < 60, "no padlock in {seen:?}");
    };
    picture(cx, window, "tab-keys-window");
    strike(cx, window, "enter");
    let enter = cx.update(|cx| keystroke("enter", cx));
    window
        .update(cx, |_, w, cx| {
            w.dispatch_event(PlatformInput::KeyUp(KeyUpEvent { keystroke: enter }), cx);
        })
        .unwrap();
    picture(cx, window, "tab-keys-window-locked");
    view.read_with(cx, |app, _| assert!(app.groups.locked(1), "{id}"));
    window
        .update(cx, |_, w, cx| {
            let path = root.join("c.txt");
            view.update(cx, |app, cx| app.open_file(&path, None, w, cx));
        })
        .unwrap();
    expect!("c* | ");
    view.read_with(cx, |app, _| assert!(app.groups.locked(1)));
    window.update(cx, |_, w, _| w.remove_window()).unwrap();
    wait_for!(|app: &Workbench, _: &App| app.auxiliary_windows().is_empty());

    // Each file has a list, and all of them open after the last one.
    run(cx, closing::ALL_GROUPS);
    open(cx, "a.txt x.md y.md");
    choose(cx, 0, "x y");
    expect!("a x* y+");
    let reopen = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let mut tabs = app.groups.indices(0).iter();
                let ix = tabs.find(|ix| app.tab_name(**ix) == name).unwrap();
                let id = app.tabs[*ix].tab_id();
                app.tab_action(&TabAction::File(id, file_commands::OPEN_WITH), w, cx);
            })
            .unwrap();
    };
    let asks = |name: &'static str| {
        move |app: &Workbench, _: &App| {
            let about = format!("Select editor for {name}");
            matches!(&app.picker, Some(Picker::Extension { placeholder: Some(text), .. }) if *text == about)
        }
    };
    let custom = |app: &Workbench| {
        let tabs = app.groups.indices(0).iter();
        tabs.filter(|ix| matches!(app.tabs[**ix], Tab::Custom(_)))
            .count()
    };
    // Nothing happens to the first one if the second list is closed.
    reopen(cx, "y.md");
    wait_for!(asks("y.md"));
    draw(cx, "tab-keys-reopen");
    press(cx, "enter");
    wait_for!(asks("x.md"));
    press(cx, "escape");
    expect!("a x* y+");
    view.read_with(cx, |app, _| assert_eq!(custom(app), 0));
    reopen(cx, "y.md");
    wait_for!(asks("y.md"));
    press(cx, "enter");
    wait_for!(asks("x.md"));
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| custom(app) == 2);
    wait_for!(|app: &Workbench, _: &App| strips(app) == "a x y*");
    draw(cx, "tab-keys-reopened");
    println!(
        "Verified tabs without a mouse: their stop, keys from tab to tab, menus, buttons, pinned and far tabs, empty groups, locks of single groups in two windows, and other editors for several files."
    );
}
