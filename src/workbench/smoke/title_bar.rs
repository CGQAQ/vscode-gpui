//! The title bar of the app below that of the system, and menus and questions
//! that the app draws.
use super::*;
use crate::workbench::{frame::bar, view::popup_menu};
use gpui::{
    AnyWindowHandle, AsyncApp, InputEvent, Modifiers, MouseButton, OwnedMenu, OwnedMenuItem,
    PlatformInput, Point, point, px,
};

fn item(name: String) -> OwnedMenuItem {
    OwnedMenuItem::Action {
        name,
        action: Box::new(Cmd("nothing")),
        os_action: None,
        checked: false,
        disabled: false,
    }
}

/// A press and a release, as a mouse sends them.
fn clicks(button: MouseButton, position: Point<gpui::Pixels>) -> [PlatformInput; 3] {
    let moved = gpui::MouseMoveEvent {
        position,
        ..Default::default()
    };
    let down = gpui::MouseDownEvent {
        button,
        position,
        click_count: 1,
        ..Default::default()
    };
    let up = gpui::MouseUpEvent {
        button,
        position,
        click_count: 1,
        ..Default::default()
    };
    [
        moved.to_platform_input(),
        down.to_platform_input(),
        up.to_platform_input(),
    ]
}

pub(super) fn launch(root: &Path) -> Launch {
    let folder = root.with_file_name("title-bar");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("a.txt"), "one\ntwo\n").unwrap();
    Launch {
        project: workspace::Project::single(workspace::canonicalize(folder).unwrap()),
        files: vec![],
        extensions: vec![],
        disable_extensions: true,
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let file = workspace::canonicalize(root.with_file_name("title-bar").join("a.txt")).unwrap();
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    macro_rules! with {
        ($cx:expr, |$app:ident, $w:ident, $c:ident| $what:expr) => {{
            let result = view
                .downgrade()
                .update_in($cx, |$app: &mut Workbench, $w, $c| $what)
                .unwrap();
            draw($cx, "");
            result
        }};
    }
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition);
            draw(cx, "");
        };
    }
    let run =
        |cx: &mut AsyncApp, id: &'static str| with!(cx, |app, w, c| app.command(&Cmd(id), w, c));
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let top = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.frame.top);
    let offers = |cx: &mut AsyncApp, id: &str| {
        view.read_with(cx, |app, cx| app.palette_title(id, "Title", cx).is_some())
    };
    let shown = |cx: &mut AsyncApp| with!(cx, |_app, w, c| popup_menu::shown(w, c));
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        with!(cx, |_app, w, c| w.defer(c, move |w, c| {
            w.dispatch_event(event, c);
        }));
    };
    let mouse = |cx: &mut AsyncApp, button: MouseButton, x: f32, y: f32| {
        for event in clicks(button, point(px(x), px(y))) {
            send(cx, event);
        }
    };
    let selected = |cx: &mut AsyncApp| {
        with!(cx, |_app, w, c| popup_menu::selected(w, c)).map(|(name, _)| name)
    };
    let text = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = app.tabs[app.active].editor().unwrap();
            state.read(cx).text().to_string()
        })
    };

    with!(cx, |app, w, c| {
        assert!(app.open_file(&file, Some(Pos::default()), w, c));
        app.keep_preview(app.active, c);
        app.focus_editor(w, c);
    });
    assert_eq!(top(cx), bar::HEIGHT);
    assert!(!offers(cx, bar::SHOW) && offers(cx, bar::HIDE) && !offers(cx, bar::HIDE_FULL));

    // Without a title bar of the system, hiding the one of the app would leave
    // the window without any.
    run(cx, bar::HIDE);
    assert_eq!(top(cx), bar::HEIGHT);
    run(cx, bar::SHOW);

    // The buttons of the window can go.
    draw(cx, "title-bar-custom");
    set(cx, bar::CONTROLS, json!("hidden"));
    draw(cx, "title-bar-no-controls");
    set(cx, bar::CONTROLS, json!("custom"));
    draw(cx, "title-bar-own-controls");

    // On macOS the title has a menu with the folders of its file. Each opens in
    // Finder with the next part of the path selected.
    let tries = &frame::title_path::TRIES;
    let (x, y) = (
        f32::from(with!(cx, |_app, w, _c| w.viewport_size().width)) * 0.6,
        16.,
    );
    let revealed =
        |cx: &mut AsyncApp| view.update(cx, |app, _| std::mem::take(&mut app.explorer.shown));
    mouse(cx, MouseButton::Right, x, y);
    assert_eq!(shown(cx).unwrap()[0], "Command Center");
    press(cx, "escape");
    tries.store(true, std::sync::atomic::Ordering::Relaxed);
    draw(cx, "");
    mouse(cx, MouseButton::Right, x, y);
    let names = shown(cx).expect("the folders of the file");
    assert_eq!(names[..2], ["a.txt", "title-bar"]);
    assert_eq!(names.last().unwrap(), "/");
    assert_eq!(names.len(), file.ancestors().count());
    draw(cx, "title-bar-path");
    for name in ["down", "down", "enter"] {
        press(cx, name);
    }
    assert_eq!(revealed(cx), std::slice::from_ref(&file));
    let down = gpui::MouseDownEvent {
        button: MouseButton::Left,
        position: point(px(x), px(y)),
        click_count: 1,
        modifiers: Modifiers {
            platform: true,
            ..Default::default()
        },
        ..Default::default()
    };
    send(cx, down.to_platform_input());
    assert!(!view.read_with(cx, |app, _| app.picker.is_some()));
    assert_eq!(shown(cx).as_ref(), Some(&names));
    for name in ["down", "down", "down", "enter"] {
        press(cx, name);
    }
    assert_eq!(revealed(cx), [file.parent().unwrap()]);
    // Other places keep the menu for the parts of the bar.
    mouse(cx, MouseButton::Right, x - 420., y);
    assert_eq!(shown(cx).unwrap()[0], "Command Center");
    press(cx, "escape");
    tries.store(false, std::sync::atomic::Ordering::Relaxed);

    // A setting for the next start says so, until it is what it was.
    let later = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let said = app.notices.list.items().iter();
            let text = "start it again to change the title bar";
            said.filter(|notice| notice.text.shown.contains(text))
                .count()
        })
    };
    set(cx, bar::STYLE, json!("native"));
    assert_eq!(later(cx), 1);
    set(cx, bar::STYLE, json!("custom"));
    assert_eq!(later(cx), 0);

    // The rest looks as it does after a start with the title bar of the system.
    view.update(cx, |app, _| app.frame.native = true);
    draw(cx, "title-bar-native");
    assert_eq!(top(cx), bar::HEIGHT);
    run(cx, bar::HIDE);
    assert_eq!(top(cx), 0.);
    assert!(offers(cx, bar::SHOW) && !offers(cx, bar::HIDE));
    draw(cx, "title-bar-hidden");
    if !cfg!(target_os = "macos") {
        // The menus have a button of their own then.
        press(cx, "alt-g");
        let path = view.read_with(cx, |app, _| app.menu_bar.path());
        assert!(path.contains("Go > "), "{path}");
        draw(cx, "title-bar-hidden-menus");
        for _ in 0..3 {
            press(cx, "escape");
        }
        assert_eq!(top(cx), 0.);
    }
    run(cx, bar::TOGGLE);
    assert_eq!(top(cx), bar::HEIGHT);

    // It leaves by itself when nothing is in it.
    set(cx, "window.menuBarVisibility", json!("compact"));
    set(cx, "window.commandCenter", json!(false));
    assert_eq!(top(cx), bar::HEIGHT);
    set(cx, "workbench.layoutControl.enabled", json!(false));
    assert_eq!(top(cx), 0.);
    set(cx, "workbench.activityBar.location", json!("top"));
    assert_eq!(top(cx), bar::HEIGHT);
    for (name, value) in [
        ("workbench.activityBar.location", json!("default")),
        ("workbench.layoutControl.enabled", json!(true)),
        ("window.commandCenter", json!(true)),
        ("window.menuBarVisibility", json!("classic")),
    ] {
        set(cx, name, value);
    }

    // Menus follow the title bar, or a setting.
    let draws = |cx: &mut AsyncApp| with!(cx, |_app, w, c| popup_menu::draws(w, c));
    set(cx, bar::MENUS, json!("inherit"));
    assert!(!draws(cx));
    set(cx, bar::MENUS, json!("custom"));
    assert!(draws(cx));

    // The title bar has a menu for its parts.
    with!(cx, |app, w, c| app.title_bar_menu(w, c));
    let parts = [
        "Command Center",
        "Navigation Controls",
        "Layout Controls",
        "Integrated Browser",
        "-",
        "Hide Custom Title Bar",
    ];
    assert_eq!(shown(cx).as_deref(), Some(&parts.map(String::from)[..]));
    draw(cx, "title-bar-menu");
    // A letter that only one item has runs it, also with Alt.
    press(cx, "alt-n");
    wait_for!(|app: &Workbench, _: &App| !app.frame.navigation);
    assert_eq!(shown(cx), None);
    run(cx, "toggle.workbench.navigationControl.enabled");
    wait_for!(|app: &Workbench, _: &App| app.frame.navigation);

    // A right click in a text. The menu keeps the keys to itself, and a click
    // beside it only closes it.
    with!(cx, |app, w, c| app.focus_editor(w, c));
    mouse(cx, MouseButton::Right, 700., 300.);
    let items = shown(cx).expect("a menu in the editor");
    assert!(items.iter().any(|item| item == "Copy"), "{items:?}");
    draw(cx, "title-bar-editor-menu");
    press(cx, "down");
    press(cx, "z");
    press(cx, "backspace");
    assert_eq!(text(cx), "one\ntwo\n");
    mouse(cx, MouseButton::Left, 200., 500.);
    assert_eq!(shown(cx), None);
    // The editor has the keyboard again.
    press(cx, "x");
    assert!(text(cx).contains('x'));

    // The keys that open a menu also close it. Alt goes on to the menu bar and
    // leaves the editor in the end.
    press(cx, "shift-f10");
    assert!(shown(cx).is_some());
    press(cx, "menu");
    assert_eq!(shown(cx), None);
    if !cfg!(target_os = "macos") {
        // A notification waits until the menus are left.
        let toasts = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.notices.list.has_toasts());
        view.update(cx, |app, cx| app.message("info", "Something to read.", cx));
        press(cx, "menu");
        assert!(shown(cx).is_some());
        for alt in [true, false] {
            let modifiers = Modifiers {
                alt,
                ..Default::default()
            };
            let event = gpui::ModifiersChangedEvent {
                modifiers,
                capslock: Default::default(),
            };
            send(cx, event.to_platform_input());
            wait_for!(|app: &Workbench, _: &App| !app.menu_bar.alt_is_short());
        }
        assert_eq!(shown(cx), None);
        assert!(view.read_with(cx, |app, _| app.menu_bar.active()));
        press(cx, "escape");
        assert!(!view.read_with(cx, |app, _| app.menu_bar.active()) && toasts(cx));
        press(cx, "z");
        assert!(text(cx).contains('z'));
        press(cx, "escape");
        assert!(!toasts(cx));
    }

    // A long menu in the corner of the window: it stays in there and scrolls,
    // and the next one goes to the other side.
    let size = with!(cx, |_app, w, _c| w.viewport_size());
    let mut items = vec![OwnedMenuItem::Submenu(OwnedMenu {
        name: "More".into(),
        items: (0..3).map(|n| item(format!("Inner {n}"))).collect(),
        disabled: false,
    })];
    items.extend((0..60).map(|n| item(format!("Item {n}"))));
    let corner = point(size.width - px(20.), size.height - px(20.));
    with!(cx, |_app, w, c| popup_menu::open(items, corner, w, c));
    press(cx, "end");
    assert_eq!(selected(cx).as_deref(), Some("Item 59"));
    draw(cx, "title-bar-long-menu");
    press(cx, "down");
    assert_eq!(selected(cx).as_deref(), Some("More"));
    press(cx, "right");
    draw(cx, "title-bar-inner-menu");
    assert_eq!(selected(cx).as_deref(), Some("Inner 0"));
    let places = with!(cx, |_app, w, c| popup_menu::selected(w, c))
        .unwrap()
        .1;
    let [outer, inner] = places[..] else {
        panic!("{places:?}")
    };
    for place in [outer, inner] {
        assert!(place.left() >= px(0.) && place.right() <= size.width);
        assert!(place.top() >= px(0.) && place.bottom() <= size.height);
    }
    assert!(outer.right() <= corner.x + px(1.), "{outer:?}");
    assert!(
        inner.right() <= outer.left() + px(2.),
        "{inner:?} {outer:?}"
    );
    press(cx, "escape");
    assert_eq!(selected(cx).as_deref(), Some("More"));
    press(cx, "escape");
    assert_eq!(selected(cx), None);

    // Fields have the same menu. Escape only closes that.
    run(cx, "quick");
    let field = view.read_with(cx, |app, cx| app.query.read(cx).input_bounds().center());
    mouse(cx, MouseButton::Right, field.x.into(), field.y.into());
    let fields = ["Cut", "Copy", "Paste", "-", "Select All"];
    assert_eq!(shown(cx).as_deref(), Some(&fields.map(String::from)[..]));
    draw(cx, "title-bar-field-menu");
    press(cx, "escape");
    let open = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.picker.is_some());
    assert!(shown(cx).is_none() && open(cx));
    press(cx, "escape");
    assert!(!open(cx));

    // A separate window draws its menus as well.
    run(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    draw(cx, "");
    let there = |cx: &mut AsyncApp, picture: &str| {
        let shown = window.update(cx, |_, w, c| {
            w.draw(c).clear(c);
            if !picture.is_empty() {
                let picture = format!("target/smoke/{picture}.png");
                w.render_to_image().unwrap().save(picture).unwrap();
            }
            popup_menu::shown(w, c)
        });
        shown.unwrap()
    };
    there(cx, "");
    let act = |cx: &mut AsyncApp, window: AnyWindowHandle, event: PlatformInput| {
        window
            .update(cx, |_, w, c| {
                w.dispatch_event(event, c);
            })
            .unwrap();
        there(cx, "");
    };
    let word = input.read_with(cx, |state, _| state.range_to_bounds(&(1..1)));
    for event in clicks(MouseButton::Right, word.unwrap().center()) {
        act(cx, window, event);
    }
    let items = there(cx, "title-bar-window-menu").expect("a menu in the separate window");
    assert_eq!(items[0], "Change All Occurrences");
    assert!(items[2..].starts_with(&["Cut", "Copy", "Paste"].map(String::from)));
    for name in ["down", "enter"] {
        let key = Keystroke::parse(name).unwrap();
        window
            .update(cx, |_, w, c| w.dispatch_keystroke(key, c))
            .unwrap();
        there(cx, "");
    }
    assert_eq!(there(cx, ""), None);
    let marked = input.read_with(cx, |state, _| state.selected_range());
    assert_eq!(marked, 0..3);
    run(cx, auxiliary::RESTORE);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_none());
    with!(cx, |app, w, c| app.focus_editor(w, c));

    // A question that the app draws. Closing it means Cancel.
    set(cx, view::dialog::SETTING, json!("custom"));
    let dirty = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.tabs.iter().any(Tab::dirty));
    run(cx, "close");
    draw(cx, "title-bar-dialog");
    press(cx, "escape");
    let keystroke = Keystroke::parse("escape").unwrap();
    send(cx, gpui::KeyUpEvent { keystroke }.to_platform_input());
    assert!(dirty(cx));
    press(cx, "y");
    assert!(text(cx).contains('y'));
    run(cx, "close");
    // Enter would save. The next one doesn't.
    press(cx, "tab");
    draw(cx, "title-bar-dialog-keys");
    press(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| !app.tabs.iter().any(Tab::dirty));
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\ntwo\n");

    // The names that extensions add to the title.
    set(
        cx,
        "window.title",
        json!("${branch}${separator}${rootName}"),
    );
    let title = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.frame.title().to_owned());
    // The box has the title, too, once somebody has chosen what it says.
    assert_eq!(with!(cx, |app, w, c| app.center_label(w, c)), title(cx));
    assert_eq!(title(cx), "title-bar");
    view.update(cx, |app, cx| {
        let values = BTreeMap::from([("branch".into(), "topic".into())]);
        app.frame.variables = values;
        cx.notify();
    });
    draw(cx, "");
    assert!(title(cx).starts_with("topic"), "{}", title(cx));

    // A screen reader hears the item that the keys have reached. The keyboard
    // comes back to the text.
    with!(cx, |app, w, c| {
        assert!(app.open_file(&file, Some(Pos::default()), w, c));
        app.focus_editor(w, c);
    });
    screen_reader_probe::read(view, cx, &draw).await;
    assert!(!view.read_with(cx, |app, _| app.menu_bar.active()));
    if cfg!(windows) {
        press(cx, "shift-f10");
        press(cx, "end");
        let tree = screen_reader_probe::read(view, cx, &draw).await;
        assert_eq!(tree.row().1, selected(cx).unwrap());
        tree.find("Menu", "Context Menu");
        tree.find("MenuItem", "Copy");
        press(cx, "escape");
        press(cx, "w");
        assert!(text(cx).contains('w'));
    }
    println!(
        "Verified the title bar of the app with one of the system, its commands and its menu, the folders of a file, menus of a right click and questions that the app draws, and the title's names from extensions."
    );
}
