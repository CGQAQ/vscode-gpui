//! Several tabs chosen with Ctrl and Shift: how they look, dragging them, and
//! the commands and menu entries that act on all of them.
use super::*;
use crate::workbench::{menus::items::Fact, open_editors::Key, tabs::TabAction};
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point,
};

const HIGHLIGHT: &str = "workbench.editor.highlightModifiedTabs";
const LABELS: &str = "workbench.editor.customLabels.patterns";
const PINNED_ROW: &str = "workbench.editor.pinnedTabsOnSeparateRow";

pub(super) fn launch(root: &Path) -> Launch {
    for name in ["a", "b", "c", "d", "e", "f"] {
        fs::write(root.join(name).with_extension("txt"), format!("{name}\n")).unwrap();
    }
    fs::write(root.join("g.md"), "# G\n").unwrap();
    let mut launch = Launch::from_args([root.as_os_str().to_owned()]).unwrap();
    launch.disable_extensions = true;
    launch
}

/// The names in each group, with a star for the tab that shows and a plus for
/// those that are chosen beside it. Pinned ones are in brackets.
fn strips(app: &Workbench) -> String {
    let groups = (0..app.groups.len()).map(|group| {
        let names = app.groups.indices(group).iter().map(|&ix| {
            let name = app.tab_name(ix);
            let name = name.split('.').next().unwrap();
            let sign = match app.groups.selected(group) == Some(ix) {
                true => "*",
                false if app.groups.is_chosen(group, ix) => "+",
                false => "",
            };
            match app.groups.is_pinned(ix) {
                true => format!("[{name}]{sign}"),
                false => format!("{name}{sign}"),
            }
        });
        names.collect::<Vec<_>>().join(" ")
    });
    groups.collect::<Vec<_>>().join(" | ")
}

fn named(app: &Workbench, group: usize, name: &str) -> usize {
    let mut tabs = app.groups.indices(group).iter().copied();
    let found = tabs.find(|ix| app.tab_name(*ix).split('.').next() == Some(name));
    found.unwrap_or_else(|| panic!("{name} in {}", strips(app)))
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
                    let path = root.join(name).with_extension("txt");
                    assert!(app.open_file(&path, None, w, cx));
                    app.keep_preview(app.active, cx);
                })
                .unwrap();
        }
        draw(cx, "");
    };
    let fresh = |cx: &mut AsyncApp, names: &str| {
        run(cx, closing::ALL_GROUPS);
        open(cx, names);
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        main.update(cx, |_, w, cx| w.dispatch_event(event, cx))
            .unwrap();
    };
    let press = |cx: &mut AsyncApp, button, position, modifiers, click_count| {
        let event = MouseDownEvent {
            button,
            position,
            modifiers,
            click_count,
            ..Default::default()
        };
        send(cx, PlatformInput::MouseDown(event));
    };
    let release = |cx: &mut AsyncApp, button, position, modifiers, click_count| {
        let event = MouseUpEvent {
            button,
            position,
            modifiers,
            click_count,
        };
        send(cx, PlatformInput::MouseUp(event));
        draw(cx, "");
    };
    let hover = |cx: &mut AsyncApp, position, modifiers, pressed_button| {
        let event = MouseMoveEvent {
            position,
            modifiers,
            pressed_button,
        };
        send(cx, PlatformInput::MouseMove(event));
        draw(cx, "");
    };
    let to = |cx: &mut AsyncApp, position, modifiers| {
        hover(cx, position, modifiers, Some(MouseButton::Left));
    };
    // A place in a tab. Zero is its left edge, and one the right edge.
    let spot = |cx: &mut AsyncApp, group: usize, name: &str, part: f32| {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let ix = named(app, group, name);
            let slot = app.groups.indices(group).iter().position(|tab| *tab == ix);
            let scroll = app.groups.scroll(group);
            let tab = scroll.bounds_for_item(slot.unwrap()).unwrap();
            let x = tab.left() + scroll.offset().x + tab.size.width * part;
            point(x, tab.center().y)
        })
    };
    let left = MouseButton::Left;
    let plain = Modifiers::default();
    let shift = Modifiers::shift();
    let more = cx.update(|cx| Modifiers::secondary_key(cx));
    // The key for copies.
    let copies = match cfg!(target_os = "macos") {
        true => Modifiers::alt(),
        false => Modifiers::control(),
    };
    let click = |cx: &mut AsyncApp, group: usize, name: &str, held: Modifiers| {
        let at = spot(cx, group, name, 0.4);
        press(cx, left, at, held, 1);
        release(cx, left, at, held, 1);
    };
    let choose = |cx: &mut AsyncApp, group: usize, names: &str| {
        for (ix, name) in names.split(' ').enumerate() {
            click(cx, group, name, if ix == 0 { plain } else { more });
        }
    };
    let drag = |cx: &mut AsyncApp, from: Point<Pixels>, end: Point<Pixels>, held| {
        press(cx, left, from, plain, 1);
        to(cx, from + point(px(8.), px(0.)), plain);
        to(cx, end, held);
        to(cx, end, held);
        release(cx, left, end, held, 1);
        draw(cx, "");
    };
    // What the menu of a tab says, and what one of its entries does.
    let facts = |cx: &mut AsyncApp, name: &str| {
        view.read_with(cx, |app, cx| {
            let facts = app.editor_facts(named(app, 0, name), cx);
            let on = |wanted: &str| {
                let mut facts = facts.iter();
                let fact: Option<&Fact> = facts.find(|(name, _)| *name == wanted);
                fact.unwrap().1 == "true"
            };
            [
                on("multipleEditorsSelectedInGroup"),
                on("twoEditorsSelectedInGroup"),
                on("SelectedEditorsInGroupFileOrUntitledResourceContextKey"),
            ]
        })
    };
    let act =
        |cx: &mut AsyncApp, group: usize, name: &str, action: &dyn Fn(String) -> TabAction| {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    let id = app.tabs[named(app, group, name)].tab_id();
                    app.tab_action(&action(id), w, cx);
                })
                .unwrap();
            draw(cx, "");
        };
    let copied = |cx: &mut AsyncApp| {
        let item = cx.update(|cx| clipboard::get(cx));
        item.and_then(|item| item.text()).unwrap_or_default()
    };

    // The press opens a tab already, and the other keys choose several.
    fresh(cx, "a b c d e f");
    expect!("a b c d e f*");
    let at = spot(cx, 0, "b", 0.4);
    press(cx, left, at, plain, 1);
    expect!("a b* c d e f");
    release(cx, left, at, plain, 1);
    click(cx, 0, "d", more);
    click(cx, 0, "e", more);
    expect!("a b+ c d+ e* f");
    draw(cx, "chosen-tabs");
    click(cx, 0, "e", more);
    expect!("a b+ c d* e f");
    click(cx, 0, "f", shift);
    expect!("a b+ c d+ e+ f*");
    click(cx, 0, "c", shift);
    expect!("a b+ c* d+ e f");
    // The others leave when the button comes up, as a drag could begin.
    let at = spot(cx, 0, "d", 0.4);
    press(cx, left, at, plain, 1);
    expect!("a b+ c+ d* e f");
    release(cx, left, at, plain, 1);
    expect!("a b c d* e f");
    choose(cx, 0, "a c");
    open(cx, "c");
    expect!("a b c* d e f");
    choose(cx, 0, "a c");
    run(cx, editor_walk::NEXT);
    expect!("a b c d* e f");

    // The looks of the other themes and of tabs beside cards.
    set(cx, HIGHLIGHT, json!(true));
    choose(cx, 0, "b d e");
    set(cx, cards::MODERN, json!(true));
    draw(cx, "chosen-tabs-connected");
    set(cx, cards::TABS, json!("pill"));
    draw(cx, "chosen-tabs-pill");
    set(cx, cards::MODERN, json!(false));
    let theme = view.read_with(cx, |app, _| {
        app.settings.get("workbench.colorTheme", "").clone()
    });
    // The active tab of the last one has the line of chosen tabs.
    for (name, label) in [
        ("chosen-tabs-contrast", "Default High Contrast"),
        ("chosen-tabs-light", "Light 2026"),
        ("chosen-tabs-line", "Dark+"),
    ] {
        set(cx, "workbench.colorTheme", json!(label));
        cx.background_executor()
            .timer(Duration::from_millis(600))
            .await;
        draw(cx, name);
    }
    set(cx, "workbench.colorTheme", theme);
    // Names that need a second row.
    set(cx, "workbench.editor.wrapTabs", json!(true));
    set(
        cx,
        LABELS,
        json!({ "**/*.txt": "${filename}.txt in a folder with a long name" }),
    );
    click(cx, 0, "f", more);
    expect!("a b+ c d+ e+ f*");
    draw(cx, "chosen-tabs-wrapped");
    click(cx, 0, "f", more);
    set(cx, LABELS, json!({}));
    set(cx, "workbench.editor.wrapTabs", json!(false));
    expect!("a b+ c d+ e* f");

    // The menu knows how many there are. A tab beside them counts alone.
    assert_eq!(facts(cx, "b"), [true, false, true]);
    assert_eq!(facts(cx, "a"), [false, false, true]);
    choose(cx, 0, "d b");
    assert_eq!(facts(cx, "d"), [true, true, true]);
    act(cx, 0, "d", &|id| {
        TabAction::File(id, file_commands::COPY_RELATIVE)
    });
    let end = if cfg!(windows) { "\r\n" } else { "\n" };
    assert_eq!(copied(cx), format!("d.txt{end}b.txt"));
    act(cx, 0, "a", &|id| {
        TabAction::File(id, file_commands::COPY_RELATIVE)
    });
    assert_eq!(copied(cx), "a.txt");
    act(cx, 0, "d", &|id| {
        TabAction::File(id, file_commands::COMPARE_BOTH)
    });
    wait_for!(|app: &Workbench, _: &App| {
        app.front_tab().is_some_and(|tab| {
            matches!(tab, Tab::Diff(diff, _)
            if diff.original.ends_with("d.txt") && diff.modified.ends_with("b.txt"))
        })
    });
    draw(cx, "chosen-tabs-compared");
    run(cx, "close");

    // Keep, pin, unpin and save.
    fresh(cx, "a c d");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.preview_file(&root.join("b.txt"), None, w, cx);
            assert!(app.groups.is_preview(named(app, 0, "b")));
        })
        .unwrap();
    choose(cx, 0, "b d");
    act(cx, 0, "d", &TabAction::Keep);
    view.read_with(cx, |app, _| {
        assert!(!app.groups.is_preview(named(app, 0, "b")));
        assert_eq!(strips(app), "a c d* b+");
    });
    fresh(cx, "a b c d");
    choose(cx, 0, "d b");
    act(cx, 0, "d", &|id| TabAction::Pin(id, true));
    expect!("[d]+ [b]* a c");
    draw(cx, "chosen-tabs-pinned");
    // A range from the row of pinned tabs to the other one.
    set(cx, PINNED_ROW, json!(true));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.press_tab(named(app, 0, "a"), shift, w, cx)
        })
        .unwrap();
    expect!("[d] [b]+ a* c");
    draw(cx, "chosen-tabs-rows");
    set(cx, PINNED_ROW, json!(false));
    choose(cx, 0, "d b");
    expect!("[d]+ [b]* a c");
    act(cx, 0, "a", &|id| TabAction::Pin(id, true));
    expect!("[d]+ [b]* [a] c");
    // The key closes only what isn't pinned, and leaves the pinned front.
    key(cx, "cmd-w");
    expect!("[d] [b] [a] c*");
    choose(cx, 0, "b d");
    run(cx, "group.unpin");
    expect!("[a] b+ d* c");
    for name in ["b", "d"] {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[named(app, 0, name)].editor().unwrap().clone();
                editor.update(cx, |state, cx| state.replace_all("changed", w, cx));
            })
            .unwrap();
    }
    wait_for!(|app: &Workbench, _: &App| {
        ["b", "d"]
            .iter()
            .all(|name| app.has_changes(named(app, 0, name)))
    });
    draw(cx, "chosen-tabs-changed");
    act(cx, 0, "b", &|id| TabAction::Run(id, "save"));
    wait_for!(|app: &Workbench, _: &App| !app.tabs.iter().any(Tab::dirty));
    for name in ["b.txt", "d.txt"] {
        assert_eq!(fs::read_to_string(root.join(name)).unwrap(), "changed");
    }
    set(cx, HIGHLIGHT, json!(false));

    // What closes: all chosen ones, or only the others.
    fresh(cx, "a b c d e f");
    choose(cx, 0, "a c d");
    act(cx, 0, "c", &|id| TabAction::CloseMany(id, closing::OTHERS));
    expect!("a+ c+ d*");
    act(cx, 0, "c", &TabAction::Close);
    expect!("");
    open(cx, "a b c d e f");
    choose(cx, 0, "a c");
    let middle = MouseButton::Middle;
    let at = spot(cx, 0, "e", 0.4);
    press(cx, middle, at, plain, 1);
    release(cx, middle, at, plain, 1);
    expect!("a+ b c* d f");
    let at = spot(cx, 0, "a", 0.4);
    press(cx, middle, at, plain, 1);
    release(cx, middle, at, plain, 1);
    expect!("b d f*");
    open(cx, "a c");
    choose(cx, 0, "a c");
    // The button in the tab neither opens it nor changes what is chosen.
    let button = |cx: &mut AsyncApp, name: &str, held| {
        let at = spot(cx, 0, name, 1.) - point(px(15.), px(0.));
        // Other tabs show it below the pointer.
        hover(cx, at, held, None);
        draw(cx, "");
        press(cx, left, at, held, 1);
        release(cx, left, at, held, 1);
    };
    button(cx, "f", plain);
    expect!("b d a+ c*");
    button(cx, "a", plain);
    expect!("b d*");
    open(cx, "a c");
    choose(cx, 0, "a c");
    button(cx, "a", Modifiers::alt());
    expect!("a*");
    open(cx, "b c d");
    choose(cx, 0, "b d");
    key(cx, "cmd-w");
    expect!("a c*");
    // Where only one tab shows, nobody sees what else would close.
    choose(cx, 0, "a c");
    set(cx, "workbench.editor.showTabs", json!("single"));
    key(cx, "cmd-w");
    expect!("a*");
    set(cx, "workbench.editor.showTabs", json!("multiple"));

    // Commands move and split them, and they stay chosen inside of a group.
    fresh(cx, "a b c d e f");
    choose(cx, 0, "b e d");
    run(cx, "workbench.action.moveEditorLeftInGroup");
    expect!("b+ a d* e+ c f");
    run(cx, "workbench.action.moveEditorToEnd");
    expect!("a c f b+ d* e+");
    run(cx, "workbench.action.moveEditorToRightGroup");
    expect!("a c f* | b d* e");
    choose(cx, 1, "e b");
    run(cx, "workbench.action.splitEditorToLeftGroup");
    expect!("a c f b* e | b* d e");
    // What another group had chosen ends there.
    choose(cx, 0, "a c");
    expect!("a+ c* f b e | b* d e");
    click(cx, 1, "d", plain);
    expect!("a c* f b e | b d* e");
    choose(cx, 0, "f a");
    act(cx, 0, "f", &|id| TabAction::Split(id, "split"));
    expect!("a c f* b e | a f* | b d* e");
    run(cx, closing::OTHER_GROUPS);
    expect!("a f*");

    // Drag them to another place, the edge, another group and as copies.
    fresh(cx, "a b c d e f");
    choose(cx, 0, "b e");
    let from = spot(cx, 0, "b", 0.4);
    let end = spot(cx, 0, "d", 0.2);
    press(cx, left, from, plain, 1);
    to(cx, from + point(px(8.), px(0.)), plain);
    to(cx, end, plain);
    draw(cx, "chosen-tabs-dragged");
    release(cx, left, end, plain, 1);
    expect!("a c b* e+ d f");
    let (edge, [width, height]) = view
        .downgrade()
        .update_in(cx, |app, w, _| app.editor_area(w))
        .unwrap();
    let from = spot(cx, 0, "e", 0.4);
    let side = point(px(edge + width - 20.), px(height / 2.));
    drag(cx, from, side, plain);
    expect!("a c d f* | b e*");
    choose(cx, 0, "d c");
    let from = spot(cx, 0, "d", 0.4);
    let end = spot(cx, 1, "e", 0.2);
    drag(cx, from, end, copies);
    expect!("a c d* f | b c d* e");
    // All tabs of a group have nowhere to go at its own edge.
    choose(cx, 1, "b c d e");
    let from = spot(cx, 1, "e", 0.4);
    drag(cx, from, side, plain);
    expect!("a c d* f | b+ c+ d+ e*");
    // The rows of Open Editors have a choice of their own.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.show_side(Sidebar::Explorer, w, cx);
            app.open_section(explorer::sections::Section::OpenEditors, w, cx);
            let id = |name| Key::Editor(app.tabs[named(app, 0, name)].tab_id());
            let (a, f) = (id("a"), id("f"));
            app.open_from_list(&a, true, false, w, cx);
            app.choose_editor_row(&f, false, w, cx);
            let row = named(app, 0, "f");
            let names = |tabs: Vec<usize>| {
                let names = tabs.iter().map(|ix| app.tab_name(*ix));
                names.collect::<Vec<_>>()
            };
            assert_eq!(names(app.rows_with(row)), ["a.txt", "f.txt"]);
            assert_eq!(names(app.clicked_with(row, w)), ["f.txt"]);
        })
        .unwrap();

    // They go to another window and back.
    fresh(cx, "a b c d");
    choose(cx, 0, "d b");
    let from = spot(cx, 0, "b", 0.4);
    drag(cx, from, point(px(edge + 80.), px(-60.)), plain);
    wait_for!(|app: &Workbench, _: &App| {
        let windows = app.auxiliary_windows();
        windows.len() == 1 && windows[0].groups == [["b.txt", "d.txt"]]
    });
    expect!("a c* | b* d");
    choose(cx, 0, "c a");
    act(cx, 0, "c", &|id| TabAction::Window(id, auxiliary::COPY));
    wait_for!(|app: &Workbench, _: &App| app.auxiliary_windows().len() == 2);
    expect!("a* c+ | b* d | a c*");
    view.update(cx, |app, _| {
        let tabs = app.groups.indices(1).to_vec();
        app.groups.choose_all(&tabs);
    });
    act(cx, 1, "d", &|id| TabAction::Window(id, auxiliary::RETURN));
    wait_for!(|app: &Workbench, _: &App| app.auxiliary_windows().len() == 1);
    expect!("a b d* c | a c*");
    draw(cx, "chosen-tabs-end");
    println!(
        "Verified several chosen tabs: clicks with keys, their look in all kinds of tabs, menus, copied paths, a comparison, pins, saving, closing, commands that move and split them, drags to groups, edges and windows, and copies."
    );
}
