//! Go Back and Go Forward between places in files, to closed files, to edits
//! and to jumps, and the setting that keeps a history per group or editor.
use super::*;
use gpui::AsyncApp;
use navigation::{LAST_EDIT, PREVIOUS};

fn configure(root: &Path, scope: &str, mouse: bool) {
    fs::write(
        root.join(".vscode/settings.json"),
        json!({
            "workbench.editor.navigationScope": scope,
            "workbench.editor.mouseBackForwardToNavigate": mouse,
        })
        .to_string(),
    )
    .unwrap();
}

pub(super) fn prepare(root: &Path) {
    fs::create_dir_all(root.join(".vscode")).unwrap();
    configure(root, "default", true);
    for name in ["a", "b", "c"] {
        let text: String = (1..=80).map(|line| format!("{name} {line}\n")).collect();
        fs::write(root.join(name).with_extension("txt"), text).unwrap();
    }
}

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let file = |name: &str| root.join(name).with_extension("txt");
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = file(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                assert!(app.open_file(&path, Some(Pos::default()), w, cx));
                app.keep_preview(app.active, cx);
                app.focus_editor(w, cx);
            })
            .unwrap()
    };
    // Lines count from one here, as they do in the text.
    let go = |cx: &mut AsyncApp, line: usize| {
        view.update(cx, |app, cx| {
            let pos = Pos {
                line: line - 1,
                character: 0,
            };
            app.set_selection(app.active, pos, pos, cx);
        })
    };
    let place = |app: &Workbench, cx: &App| {
        let Some(tab) = app.tabs.get(app.active) else {
            return "none".to_owned();
        };
        let line = tab
            .editor()
            .map_or(0, |state| document::selections(state.read(cx)).0.1.line + 1);
        format!(
            "{}{line}",
            app.tab_name(app.active).trim_end_matches(".txt")
        )
    };
    macro_rules! at {
        ($text:expr) => {
            wait_until!(view, cx, |app: &Workbench, cx: &App| place(app, cx)
                == $text)
        };
    }
    macro_rules! steps {
        ($id:expr, $($text:expr),+) => {
            $(command(cx, $id); at!($text);)+
        };
    }
    let set = |cx: &mut AsyncApp, scope: &str, mouse: bool| {
        configure(root, scope, mouse);
        view.update(cx, |app, cx| {
            app.settings = settings::Settings::load(&app.workspace.project, true).unwrap();
            app.apply_settings(cx);
        });
    };
    let can =
        |cx: &mut AsyncApp, id: &'static str| view.read_with(cx, |app, _| app.can_navigate(id));
    command(cx, closing::ALL);
    at!("none");
    // Start from an empty history.
    set(cx, "editor", true);
    set(cx, "default", true);
    assert!(!can(cx, "back") && !can(cx, "forward"));

    // Moving a few lines updates a place. Moving further adds one.
    open(cx, "a");
    at!("a1");
    for (line, text) in [(5, "a5"), (40, "a40"), (42, "a42"), (70, "a70")] {
        go(cx, line);
        at!(text);
    }
    open(cx, "b");
    at!("b1");
    steps!("back", "a70", "a42", "a5");
    assert!(!can(cx, "back") && can(cx, "forward"));
    steps!("forward", "a42", "a70", "b1");
    assert!(can(cx, "back") && !can(cx, "forward"));
    steps!(PREVIOUS, "a70", "b1");

    // The physical keys and the mouse buttons do the same.
    key(
        cx,
        if cfg!(target_os = "macos") {
            "ctrl--"
        } else if cfg!(windows) {
            "alt-left"
        } else {
            "ctrl-alt--"
        },
    );
    at!("a70");
    let button = |cx: &mut AsyncApp, direction| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                let position = gpui::point(px(600.), px(300.));
                w.defer(cx, move |w, cx| {
                    w.dispatch_event(
                        gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                            button: gpui::MouseButton::Navigate(direction),
                            position,
                            modifiers: Default::default(),
                            click_count: 1,
                            first_mouse: false,
                        }),
                        cx,
                    );
                });
            })
            .unwrap()
    };
    draw(cx, "places-back");
    button(cx, gpui::NavigationDirection::Forward);
    at!("b1");
    button(cx, gpui::NavigationDirection::Back);
    at!("a70");
    set(cx, "default", false);
    button(cx, gpui::NavigationDirection::Forward);
    draw(cx, "places-mouse-off");
    at!("a70");
    // A swipe over the trackpad of a Mac is such a button, or changes the editor.
    let swipe = |cx: &mut AsyncApp, back| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.navigate_by_mouse(back, true, w, cx))
            .unwrap();
        draw(cx, "");
    };
    swipe(cx, false);
    at!("a70");
    view.update(cx, |app, _| {
        app.settings.user["workbench.editor.swipeToNavigate"] = json!(true)
    });
    swipe(cx, true);
    at!("b1");
    swipe(cx, false);
    at!("a70");

    // Going somewhere new forgets the places ahead.
    open(cx, "c");
    at!("c1");
    assert!(!can(cx, "forward"));

    // A closed file opens again at its place, and a deleted one is skipped.
    go(cx, 60);
    at!("c60");
    open(cx, "a");
    at!("a1");
    command(cx, closing::ALL);
    at!("none");
    steps!("back", "c60", "c1", "a70");
    open(cx, "b");
    go(cx, 30);
    at!("b30");
    open(cx, "a");
    at!("a1");
    let at_b = view.read_with(cx, |app, _| {
        app.tabs
            .iter()
            .position(|tab| tab.path() == Some(file("b").as_path()))
            .unwrap()
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| app.close(at_b, w, cx))
        .unwrap();
    fs::remove_file(file("b")).unwrap();
    steps!("back", "a70");

    // Go to Last Edit Location, and the lists of edits and of jumps.
    let edit = |cx: &mut AsyncApp, line: usize| {
        go(cx, line);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = app.tabs[app.active].editor().unwrap().clone();
                editor.update(cx, |state, cx| state.insert("x", w, cx));
            })
            .unwrap();
    };
    open(cx, "a");
    edit(cx, 20);
    at!("a20");
    draw(cx, "places-edit");
    open(cx, "c");
    edit(cx, 50);
    at!("c50");
    draw(cx, "places-edits");
    go(cx, 5);
    at!("c5");
    steps!(LAST_EDIT, "c50");
    steps!("workbench.action.navigateBackInEditLocations", "a20");
    steps!("workbench.action.navigateForwardInEditLocations", "c50");
    view.update(cx, |app, cx| {
        let pos = Pos {
            line: 52,
            character: 0,
        };
        app.jump(pos, pos, cx);
    });
    at!("c53");
    steps!("workbench.action.navigateBackInNavigationLocations", "c50");
    steps!("workbench.action.navigateToLastNavigationLocation", "c53");

    // A history for each group, and then one for each editor.
    set(cx, "editorGroup", true);
    assert!(!can(cx, "back"));
    go(cx, 10);
    at!("c10");
    go(cx, 40);
    at!("c40");
    command(cx, "split");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.groups.len() == 2);
    at!("c40");
    assert!(!can(cx, "back"));
    open(cx, "a");
    at!("a1");
    steps!("back", "c40");
    command(cx, "group.first");
    steps!("back", "c10");
    view.read_with(cx, |app, _| assert_eq!(app.groups.focused(), 0));
    set(cx, "editor", true);
    open(cx, "a");
    at!("a1");
    go(cx, 30);
    at!("a30");
    open(cx, "c");
    at!("c1");
    assert!(!can(cx, "back"));
    open(cx, "a");
    at!("a1");
    steps!("back", "a30");

    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.close_editors(closing::ALL, None, w, cx)
        })
        .unwrap();
    println!(
        "Verified going back and forward between places, by key and mouse, to closed files, past deleted ones, to edits and jumps, and a history for each group and editor."
    );
}
