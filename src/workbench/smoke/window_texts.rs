//! Language features in a separate window: what the text shows by itself, and
//! the hovers, links and places that a user asks for there.
use super::*;
use gpui::{
    AnyWindowHandle, AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PlatformInput,
};
use source_control::git_fixture::run as git;

const PLAN: &str = "let two\nuse two\nbad word\nsee memo:/two.notes\nuse one #3366cc\n";
const OLD: &str = "let two\nuse two\nsee memo:/two.notes\nuse one #3366cc\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("windowed");
    fs::create_dir_all(&base).unwrap();
    git(&base, &["init", "--template=", "-b", "main"]);
    git(&base, &["config", "core.autocrlf", "false"]);
    fs::write(base.join("plan.notes"), OLD).unwrap();
    git(&base, &["add", "--all"]);
    git(&base, &["commit", "-m", "base"]);
    fs::write(base.join("plan.notes"), PLAN).unwrap();
    fs::write(base.join("other.notes"), "let one\nuse one\n").unwrap();
    let code = "const total: string = 5;\nconsole.log(total);\nexport {};\n";
    fs::write(base.join("total.ts"), code).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("host/test/texts-fixture")],
    }
}

/// The last window and its editor.
fn there(app: &Workbench) -> (AnyWindowHandle, Entity<EditorState>) {
    app.detached.window().unwrap()
}

fn says(app: &Workbench, cx: &App) -> String {
    let (_, input) = there(app);
    let hover = input.read(cx).hover_popover().map(|open| &open.hover);
    match hover.map(|hover| &hover.contents) {
        Some(lsp_types::HoverContents::Markup(text)) => text.value.clone(),
        _ => String::new(),
    }
}

fn hints(app: &Workbench) -> usize {
    let (_, input) = there(app);
    let hints = app.layers.shown_inlays.get(&input.entity_id());
    hints.map_or(0, Vec::len)
}

/// The line and column of the cursor in the window.
fn cursor(app: &Workbench, cx: &App) -> (usize, usize) {
    let state = there(app).1;
    let state = state.read(cx);
    let at = Pos::at(state.text(), state.cursor());
    (at.line, at.character)
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let base = workspace::canonicalize(root.with_file_name("windowed")).unwrap();
    let picture = |cx: &mut AsyncApp, name: &str| {
        let window = view.read_with(cx, |app, _| app.detached.window());
        let Some((window, _)) = window else { return };
        window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                if !name.is_empty() {
                    let image = w.render_to_image().unwrap();
                    image.save(format!("target/smoke/{name}.png")).unwrap();
                }
            })
            .unwrap();
    };
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..200 {
                draw(cx, "");
                picture(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    // The editor drops a hover when its window is no longer in front, and any
    // other program can do that. Then it has to be asked again.
    macro_rules! wait_hover {
        ($ask:expr, $condition:expr) => {{
            for _ in 0..8 {
                $ask;
                for _ in 0..50 {
                    draw(cx, "");
                    picture(cx, "");
                    if view.read_with(cx, $condition) {
                        break;
                    }
                    let pause = Duration::from_millis(40);
                    cx.background_executor().timer(pause).await;
                }
                if view.read_with(cx, $condition) {
                    break;
                }
            }
            wait_until!(view, cx, $condition)
        }};
    }
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&path, None, w, cx);
                app.keep_preview(app.active, cx);
            })
            .unwrap();
        path
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    // The same in the other window.
    let act = |cx: &mut AsyncApp, id: &'static str| {
        picture(cx, "");
        let (window, _) = view.read_with(cx, |app, _| there(app));
        window
            .update(cx, |_, w, cx| w.dispatch_action(Box::new(Cmd(id)), cx))
            .unwrap();
        picture(cx, "");
    };
    let strike = |cx: &mut AsyncApp, key: &'static str| {
        picture(cx, "");
        let (window, _) = view.read_with(cx, |app, _| there(app));
        window
            .update(cx, |_, w, cx| {
                w.dispatch_keystroke(keystroke(key, cx), cx);
            })
            .unwrap();
        picture(cx, "");
    };
    // The mouse goes to the end of this text, and clicks with these keys.
    let mouse = |cx: &mut AsyncApp, after: &str, press: Option<Modifiers>| {
        picture(cx, "");
        let (window, input) = view.read_with(cx, |app, _| there(app));
        let (after, held) = (after.to_owned(), press.unwrap_or_default());
        window
            .update(cx, |_, w, cx| {
                let state = input.read(cx);
                let end = state.value().find(&after).unwrap() + after.len();
                let letter = state.range_to_bounds(&(end - 1..end)).unwrap();
                let position = letter.center();
                let moved = MouseMoveEvent {
                    position,
                    ..Default::default()
                };
                w.dispatch_event(PlatformInput::MouseMove(moved), cx);
                if press.is_none() {
                    return;
                }
                w.draw(cx).clear(cx);
                let (button, click_count) = (MouseButton::Left, 1);
                let down = MouseDownEvent {
                    button,
                    position,
                    modifiers: held,
                    click_count,
                    first_mouse: false,
                };
                w.dispatch_event(PlatformInput::MouseDown(down), cx);
                let up = MouseUpEvent {
                    button,
                    position,
                    modifiers: held,
                    click_count,
                };
                w.dispatch_event(PlatformInput::MouseUp(up), cx);
            })
            .unwrap();
        picture(cx, "");
    };
    let secondary = cx.update(|cx| Modifiers::secondary_key(cx));
    let at = |app: &Workbench, cx: &App, path: &Path, line: usize, character: usize| {
        let doc = app.tabs[app.active].text();
        let place = Pos { line, character };
        app.active_key() == Some(path)
            && doc.is_some_and(|doc| doc.current_selection(cx).1 == place)
    };

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.texts"));
    let plan = open(cx, "plan.notes");
    run(cx, detached::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.detached.window().is_some());
    // The file in the main window is another one.
    let other = open(cx, "other.notes");
    fn served(app: &Workbench) -> bool {
        let (_, input) = there(app);
        let doc = app.text_behind(input.entity_id()).unwrap();
        hints(app) == 1 && app.links_of(doc).len() == 1 && app.gutters.beside(&input).is_some()
    }
    wait_for!(|app: &Workbench, _: &App| served(app) && !app.problems.is_empty());
    // Colors come without a trace that a workflow could see.
    for _ in 0..10 {
        let pause = Duration::from_millis(50);
        cx.background_executor().timer(pause).await;
        picture(cx, "");
    }
    picture(cx, "window-texts");

    let on_two = |app: &Workbench, cx: &App| says(app, cx) == "The word **two** in file";
    wait_hover!(mouse(cx, "use two", None), on_two);
    picture(cx, "window-texts-hover");
    wait_hover!(mouse(cx, "\nbad", None), |app: &Workbench, cx: &App| {
        let text = says(app, cx);
        text.contains("This word is bad") && text.contains("**bad** in file")
    });
    picture(cx, "window-texts-problem");
    view.read_with(cx, |app, cx| {
        assert!(there(app).1.read(cx).diagnostic_popover().is_none());
    });

    // A name of the same file stays in the window.
    mouse(cx, "use two", Some(Modifiers::default()));
    view.read_with(cx, |app, cx| assert_eq!(cursor(app, cx).0, 1));
    strike(cx, "f12");
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx) == (0, 4));
    // The keyboard gets a hover, too.
    wait_hover!(act(cx, "editor.action.showHover"), on_two);
    strike(cx, "escape");
    mouse(cx, "use two", Some(secondary));
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx) == (0, 4));
    // A name of another file and a link open in the main window.
    mouse(cx, "use one", Some(secondary));
    wait_for!(|app: &Workbench, cx: &App| at(app, cx, &other, 0, 4));
    mouse(cx, "memo:/two", Some(secondary));
    wait_for!(|app: &Workbench, _: &App| {
        app.active_key() == Some(Path::new("memo:/two.notes"))
    });
    // So does the list of several places. One of this file goes back.
    mouse(cx, "use two", Some(Modifiers::default()));
    strike(cx, "shift-f12");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "window-texts-references");
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| {
        app.active_key() == Some(plan.as_path()) && cursor(app, cx) == (0, 4)
    });

    // Typing asks again, and a second window does not disturb the first one.
    strike(cx, "home");
    strike(cx, "x");
    wait_for!(|app: &Workbench, _: &App| hints(app) == 0);
    strike(cx, "backspace");
    wait_for!(|app: &Workbench, _: &App| served(app));
    // The setting for hovers counts here as well.
    let hovering = |cx: &mut AsyncApp, value: &str| {
        view.update(cx, |app, cx| {
            app.write_preference(false, "editor.hover.enabled", json!(value), cx)
                .unwrap();
            app.apply_settings(cx);
        });
    };
    hovering(cx, "off");
    mouse(cx, "use two", None);
    for _ in 0..15 {
        let pause = Duration::from_millis(50);
        cx.background_executor().timer(pause).await;
        picture(cx, "");
    }
    view.read_with(cx, |app, cx| assert_eq!(says(app, cx), ""));
    hovering(cx, "on");
    wait_hover!(mouse(cx, "use on", None), |app: &Workbench, cx: &App| {
        says(app, cx) == "The word **one** in file"
    });
    strike(cx, "escape");
    run(cx, detached::COPY);
    let two = |app: &Workbench, _: &App| app.detached.list(app).len() == 2;
    wait_for!(two);
    wait_for!(|app: &Workbench, _: &App| {
        app.detached.inputs().all(|input| {
            let hints = app.layers.shown_inlays.get(&input.entity_id());
            hints.is_some_and(|hints| hints.len() == 1)
        })
    });
    run(cx, detached::RESTORE);
    wait_for!(|app: &Workbench, _: &App| !app.detached.busy());

    // A language of the editor itself.
    open(cx, "total.ts");
    run(cx, detached::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.detached.window().is_some());
    open(cx, "other.notes");
    wait_for!(|app: &Workbench, _: &App| {
        let is_wrong = |problem: &host::Problem| problem.message.contains("not assignable");
        app.problems.iter().any(is_wrong)
    });
    wait_hover!(mouse(cx, "const tot", None), |app: &Workbench, cx: &App| {
        let text = says(app, cx);
        text.contains("not assignable") && text.contains("total: string")
    });
    picture(cx, "window-texts-typescript");
    // The hover lies over the next line.
    strike(cx, "escape");
    mouse(cx, "log(tot", Some(secondary));
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx) == (0, 6));
    println!(
        "Verified language features in separate windows: hints, links, changed lines, hovers with problems, and places in the same and in other files."
    );
}
