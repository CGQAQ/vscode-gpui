//! What extensions add to rows that aren't files: of Git, of a source control
//! of their own, of tests with their results, and of the debugger.
use super::*;
use crate::workbench::debug::values::Pane;
use gpui::{
    AnyWindowHandle, AsyncApp, KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PlatformInput, point,
};
use source_control::git_fixture::run;

fn folder(root: &Path) -> PathBuf {
    root.with_file_name("places")
}

pub(super) fn launch(root: &Path) -> Launch {
    let base = folder(root);
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let counter = here.join("examples/counter-debug");
    fs::create_dir_all(base.join(".vscode")).unwrap();
    fs::create_dir_all(base.join("src")).unwrap();
    for name in ["demo.counter", ".vscode/launch.json"] {
        fs::copy(counter.join(name), base.join(name)).unwrap();
    }
    fs::write(base.join("src/a.js"), "one\n").unwrap();
    fs::write(base.join("test.js"), "test\n").unwrap();
    run(&base, &["init", "--template=", "-b", "main"]);
    for (name, value) in [
        ("core.autocrlf", "false"),
        ("commit.gpgsign", "false"),
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
    ] {
        run(&base, &["config", name, value]);
    }
    run(&base, &["add", "--all"]);
    run(&base, &["commit", "-m", "base"]);
    fs::write(base.join("src/a.js"), "two\n").unwrap();
    fs::write(base.join("test.js"), "test\ntwo\n").unwrap();
    run(&base, &["add", "src/a.js"]);
    let files = vec![base.join("test.js").into()];
    Launch {
        project: workspace::Project::single(base),
        disable_extensions: false,
        files,
        extensions: vec![counter, here.join("host/test/row-menus-fixture")],
    }
}

/// What the command of the extension got, the last one first.
fn told(app: &Workbench) -> Vec<Value> {
    let lines = app.output.iter().rev();
    let found = lines.filter_map(|line| line.get(line.find('[')?..));
    found
        .filter_map(|text| serde_json::from_str(text.trim_end()).ok())
        .collect()
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            // Some lists only follow while they are drawn.
            for _ in 0..250 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
            }
            wait_until!(view, cx, $condition);
        }};
    }
    // Buttons in a row are only there while the pointer is on it.
    let press = |cx: &mut AsyncApp, at: (f32, f32), button: MouseButton| {
        let position = point(px(at.0), px(at.1));
        let send = |cx: &mut AsyncApp, input| {
            handle
                .update(cx, |_, w, cx| {
                    w.dispatch_event(input, cx);
                })
                .unwrap();
            draw(cx, "");
        };
        send(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                ..Default::default()
            }),
        );
        send(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                position,
                button,
                click_count: 1,
                ..Default::default()
            }),
        );
        send(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                position,
                button,
                click_count: 1,
                ..Default::default()
            }),
        );
    };
    // What follows from a click can need the extension host.
    macro_rules! settle {
        () => {
            for _ in 0..10 {
                draw(cx, "");
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
            }
        };
    }
    // What the extension hears after something.
    macro_rules! hears {
        ($act:expr) => {{
            let before = view.read_with(cx, |app, _| told(app).len());
            $act;
            wait_for!(move |app: &Workbench, _: &App| told(app).len() > before);
            view.read_with(cx, |app, _| told(app).remove(0))
        }};
    }
    macro_rules! button {
        ($x:expr, $y:expr) => {{
            settle!();
            hears!(press(cx, ($x, $y), MouseButton::Left))
        }};
    }
    // The menu of a right click, with what it is about.
    macro_rules! menu {
        ($about:expr, $x:expr, $y:expr) => {{
            settle!();
            menu_key_probe::opened();
            press(cx, ($x, $y), MouseButton::Right);
            let mut found = vec![];
            for _ in 0..100 {
                draw(cx, "");
                found = menu_key_probe::opened();
                if !found.is_empty() {
                    break;
                }
                let wait = cx.background_executor().timer(Duration::from_millis(40));
                wait.await;
            }
            assert_eq!(found.len(), 1, "{} {found:?}", $about);
            assert!(found[0].0.starts_with($about), "{found:?}");
            menu_key_probe::items()
        }};
    }
    macro_rules! chosen {
        ($about:expr, $x:expr, $y:expr) => {{
            let items = menu!($about, $x, $y);
            let names: Vec<_> = items.iter().map(|item| item.0.clone()).collect();
            let item = items.into_iter().find(|item| item.0 == "Tell");
            let (_, action) = item.unwrap_or_else(|| panic!("{} {names:?}", $about));
            hears!({
                handle
                    .update(cx, |_, w, cx| w.dispatch_action(action, cx))
                    .unwrap()
            })
        }};
    }
    let base = workspace::canonicalize(folder(root)).unwrap();

    // Git has no provider in the host, but its rows have menus as well.
    view.update(cx, |app, cx| {
        app.write_preference(false, "scm.defaultViewMode", json!("tree"), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    key(cx, "ctrl-shift-g");
    wait_for!(|app: &Workbench, _: &App| {
        app.changes.rows.len() >= 6 && app.all_repositories().len() == 2
    });
    draw(cx, "menu-places-git");
    assert_eq!(button!(281., 102.), json!([{"provider":"rows"}]));
    assert_eq!(chosen!("places", 150., 102.), json!([{"provider":"rows"}]));
    assert_eq!(button!(260., 267.), json!([{"resource":"file:a.js"}]));
    assert_eq!(
        chosen!("File", 130., 333.),
        json!([{"resource":"file:test.js"}])
    );
    // The keyboard gets to the buttons of the chosen row as well.
    menu!("Folder", 130., 267.);
    view.downgrade()
        .update_in(cx, |app, w, cx| w.focus(&app.changes.focus, cx))
        .unwrap();
    // The field for a message comes before the row.
    for _ in 0..6 {
        settle!();
        key(cx, "tab");
        draw(cx, "");
        let there = view.downgrade().update_in(cx, |app, w, _| {
            let links = &app.parts.links;
            let ids = links.bars.ids("change");
            links
                .focused(w)
                .is_some_and(|id| ids.contains(&id.to_string()))
        });
        if there.unwrap() {
            break;
        }
    }
    key(cx, "end");
    draw(cx, "menu-places-keys");
    let said = hears!({
        key(cx, "enter");
        // A button is pressed when the key comes up.
        let keystroke = view.read_with(cx, |_, cx| keystroke("enter", cx));
        let up = PlatformInput::KeyUp(KeyUpEvent { keystroke });
        handle
            .update(cx, |_, w, cx| {
                w.dispatch_event(up, cx);
            })
            .unwrap();
    });
    assert_eq!(said, json!([{"resource":"file:a.js"}]));
    let items = menu!("File", 130., 289.);
    assert!(items.iter().all(|item| item.0 != "Tell"));

    // Tests and what they say.
    press(cx, (22., 298.), MouseButton::Left);
    wait_for!(|app: &Workbench, _: &App| !app.testing.items.is_empty());
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("testing.runAll"), w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        let mut runs = app.results.runs.iter();
        runs.any(|run| !run.running && run.failed())
    });
    settle!();
    press(cx, (67., 118.), MouseButton::Left);
    let adds = json!({"test":"adds", "parent":"maths"});
    assert_eq!(button!(260., 142.), json!([adds]));
    draw(cx, "menu-places-tests");
    assert_eq!(chosen!("test", 130., 142.), json!([adds]));
    settle!();
    press(cx, (830., 583.), MouseButton::Left);
    let said = button!(689., 707.);
    assert_eq!(said[0]["message"]["message"], "Does not match");
    draw(cx, "menu-places-message");
    let said = chosen!("result", 830., 583.);
    assert_eq!(said[0]["test"], adds);

    // The debugger.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let file = base.join("demo.counter");
            app.open_file(&file, Some(Pos::default()), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs[app.active]
            .doc()
            .is_some_and(|doc| doc.language() == "counter")
    });
    key(cx, "f5");
    wait_for!(|app: &Workbench, _: &App| {
        let mut choices = app.choices.iter();
        choices.any(|item| item.title == "Debug Counter")
    });
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| app.debug.value_rows(Pane::Variables).len() > 1);
    press(cx, (22., 203.), MouseButton::Left);
    assert_eq!(button!(597., 52.), json!([]));
    draw(cx, "menu-places-debug");
    let said = chosen!("value", 100., 161.);
    assert_eq!(said[0]["variable"]["name"], "count");
    // As in VS Code, a frame has no buttons, and an inline entry isn't in its menu.
    let items = menu!("frame", 100., 274.);
    assert!(items.iter().any(|item| item.0 == "Copy Call Stack"));
    assert!(items.iter().all(|item| item.0 != "Tell"));
    key(cx, "shift-f5");
    wait_for!(|app: &Workbench, _: &App| app.debug.status == host::debug::Status::Idle);

    // Terminals and their tabs, which only the window knows.
    view.update(cx, |app, cx| {
        let name = "terminal.integrated.rightClickBehavior";
        app.write_preference(false, name, json!("default"), cx)
            .unwrap();
        app.apply_settings(cx);
    });
    for count in 1..=2 {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd("terminalNew"), w, cx))
            .unwrap();
        wait_for!(move |app: &Workbench, _: &App| app.terminal_names().len() == count);
        if count == 1 {
            let items = menu!("terminal", 500., 650.);
            assert!(items.iter().all(|item| item.0 != "Tell"));
        }
    }
    let said = chosen!("terminal", 500., 650.);
    assert!(said[0]["terminal"].is_string(), "{said}");
    let said = chosen!("terminal-tab", 1100., 540.);
    assert_eq!(said[1], json!([said[0]]));
    draw(cx, "menu-places-terminals");

    // The menu of an extension.
    press(cx, (22., 250.), MouseButton::Left);
    wait_for!(|app: &Workbench, _: &App| !app.extensions.is_empty());
    draw(cx, "menu-places-extensions");
    let said = chosen!("test.row-menus", 150., 415.);
    assert_eq!(said[0], "test.row-menus");
    println!(
        "Verified what extensions add to rows of Git, of a source control, of tests with results and messages, of the debugger with its toolbar, of terminals and of extensions."
    );
}
