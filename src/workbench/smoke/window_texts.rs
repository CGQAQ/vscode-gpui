//! Language features in a separate window: what the text shows by itself, and
//! the hovers, links and places that a user asks for there.
use super::*;
use crate::workbench::groups::MAIN;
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
    app.text_window().unwrap()
}

/// How much of the first lines of a text is as yellow as a warning.
fn yellow(image: &image::RgbaImage) -> usize {
    let (width, height) = image.dimensions();
    let (x, y) = (width / 10..width * 3 / 10, height / 7..height / 3);
    let pixels = image.enumerate_pixels();
    let inside = pixels.filter(|(left, top, _)| x.contains(left) && y.contains(top));
    let is_yellow = |p: &image::Rgba<u8>| p[0] > 140 && p[1] > 100 && p[2] < 70;
    inside.filter(|(_, _, pixel)| is_yellow(pixel)).count()
}

fn says(app: &Workbench) -> String {
    hovers_probe::says(app).join("\n")
}

/// The text in the window.
fn text(app: &Workbench, cx: &App) -> String {
    there(app).1.read(cx).value().to_string()
}

/// The hints of extensions. The room before colors is blank.
fn hints(app: &Workbench) -> usize {
    hints_in(app, &there(app).1)
}

fn hints_in(app: &Workbench, editor: &Entity<EditorState>) -> usize {
    use lsp_types::{InlayHint, InlayHintLabel::String};
    let hints = app.layers.shown_inlays.get(&editor.entity_id());
    let hints = hints.into_iter().flatten();
    let blank = |hint: &&InlayHint| matches!(&hint.label, String(text) if text.trim().is_empty());
    hints.filter(|hint| !blank(hint)).count()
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
) {
    let base = workspace::canonicalize(root.with_file_name("windowed")).unwrap();
    let shoot = |cx: &mut AsyncApp, window: gpui::AnyWindowHandle, name: &str| {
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
    let picture = |cx: &mut AsyncApp, name: &str| {
        let window = view.read_with(cx, |app, _| app.text_window());
        if let Some((window, _)) = window {
            shoot(cx, window, name);
        }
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
                app.turn_home(w, cx);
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
    let put = |cx: &mut AsyncApp, at: usize| {
        let (_, input) = view.read_with(cx, |app, _| there(app));
        input.update(cx, |state, cx| state.set_selected_range(at..at, cx));
    };
    let asks = |app: &Workbench, _: &App| app.picker.is_some() && app.auxiliary.asked != MAIN;
    let answer = |cx: &mut AsyncApp, text: &'static str| {
        let (window, _) = view.read_with(cx, |app, _| there(app));
        window
            .update(cx, |_, w, cx| {
                let query = view.read(cx).query.clone();
                assert!(query.focus_handle(cx).is_focused(w));
                query.update(cx, |field, cx| field.set_value(text, w, cx));
            })
            .unwrap();
    };
    // The names in the window that has the active editor.
    let names = |app: &Workbench| app.auxiliary_windows()[0].groups.concat();

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("fixture.texts"));
    let plan = open(cx, "plan.notes");
    run(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    // The file in the main window is another one.
    open(cx, "other.notes");
    fn served(app: &Workbench) -> bool {
        let (_, input) = there(app);
        let doc = app.text_in(input.entity_id()).unwrap();
        hints(app) == 1 && app.links_of(doc).len() == 1 && app.gutters.beside(&input).is_some()
    }
    let ready = |app: &Workbench, _: &App| served(app) && !app.problems.is_empty();
    for _ in 0..200 {
        draw(cx, "");
        picture(cx, "");
        if view.read_with(cx, ready) {
            break;
        }
        let pause = Duration::from_millis(40);
        cx.background_executor().timer(pause).await;
    }
    view.read_with(cx, |app, cx| {
        let (_, input) = there(app);
        let doc = app.text_in(input.entity_id()).unwrap();
        let marks = app.gutters.beside(&input).is_some();
        let links = app.links_of(doc).len();
        let state = (hints(app), links, marks, app.problems.len());
        assert!(ready(app, cx), "hints, links, marks, problems: {state:?}");
    });
    // Colors come without a trace that a workflow could see.
    for _ in 0..10 {
        let pause = Duration::from_millis(50);
        cx.background_executor().timer(pause).await;
        picture(cx, "");
    }
    picture(cx, "window-texts");

    let on_two = |app: &Workbench, _: &App| says(app) == "The word **two** in file";
    wait_hover!(mouse(cx, "use two", None), on_two);
    picture(cx, "window-texts-hover");
    wait_hover!(mouse(cx, "\nbad", None), |app: &Workbench, _: &App| {
        let text = says(app);
        text.contains("This word is bad") && text.contains("**bad** in file")
    });
    picture(cx, "window-texts-problem");

    // A hover lies over the lines above its word. While the main window has the
    // keyboard, Escape does not close it.
    let no_hover = |cx: &mut AsyncApp| {
        view.update(cx, |app, cx| app.hide_hover(cx));
        picture(cx, "");
        view.read_with(cx, |app, _| assert_eq!(says(app), ""));
    };
    no_hover(cx);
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
    // A name of another file and a link open in the same window.
    mouse(cx, "use one", Some(secondary));
    wait_for!(|app: &Workbench, cx: &App| {
        names(app) == ["plan.notes", "other.notes"] && cursor(app, cx) == (0, 4)
    });
    act(cx, "back");
    wait_for!(|app: &Workbench, _: &App| {
        app.active_key() == Some(plan.as_path()) && served(app)
    });
    mouse(cx, "memo:/two", Some(secondary));
    wait_for!(|app: &Workbench, _: &App| {
        app.active_key() == Some(Path::new("memo:/two.notes")) && names(app).len() > 1
    });
    act(cx, "back");
    wait_for!(|app: &Workbench, _: &App| app.active_key() == Some(plan.as_path()));
    act(cx, closing::OTHERS);
    wait_for!(|app: &Workbench, _: &App| names(app) == ["plan.notes"] && served(app));
    // The view of several places is there as well.
    no_hover(cx);
    mouse(cx, "use two", Some(Modifiers::default()));
    strike(cx, "shift-f12");
    wait_for!(|app: &Workbench, _: &App| {
        app.peek.as_ref().is_some_and(|peek| peek.preview.is_some())
    });
    picture(cx, "window-texts-references");
    strike(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.peek.is_none());

    // Typing asks again.
    put(cx, 0);
    strike(cx, "x");
    wait_for!(|app: &Workbench, _: &App| hints(app) == 0);
    strike(cx, "backspace");
    wait_for!(|app: &Workbench, _: &App| served(app));

    // Suggestions and what they insert, parameters, a new name and a fix.
    put(cx, PLAN.len());
    strike(cx, "a");
    wait_for!(|app: &Workbench, _: &App| app.completion.menu().is_some());
    picture(cx, "window-texts-suggestions");
    strike(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| text(app, cx).ends_with("\nalgebra(x) "));
    mouse(cx, "algebra(", Some(Modifiers::default()));
    act(cx, "signature");
    wait_for!(|app: &Workbench, _: &App| app.signatures.visible.is_some());
    picture(cx, "window-texts-parameters");
    strike(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.signatures.visible.is_none());
    no_hover(cx);
    mouse(cx, "use two", Some(Modifiers::default()));
    strike(cx, "f2");
    wait_for!(asks);
    answer(cx, "pair");
    picture(cx, "window-texts-name");
    strike(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| text(app, cx).starts_with("let pair\nuse pair\n"));
    mouse(cx, "\nbad", Some(Modifiers::default()));
    wait_for!(|app: &Workbench, _: &App| {
        let version = app.tabs[app.active].doc().unwrap().version;
        let mut problems = app.problems.iter();
        problems.any(|problem| problem.model_version_id == Some(version))
    });
    act(cx, code_actions::FIX);
    wait_for!(|app: &Workbench, _: &App| app.action_list.open.is_some());
    picture(cx, "window-texts-fix");
    strike(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| text(app, cx).contains("\ngood word\n"));
    // Undo takes all of it back.
    for _ in 0..12 {
        strike(cx, "cmd-z");
    }
    wait_for!(|app: &Workbench, cx: &App| text(app, cx) == PLAN && served(app));
    // Lists open there, and the main window keeps its editor.
    strike(cx, "cmd-shift-o");
    wait_for!(asks);
    picture(cx, "window-texts-symbols");
    strike(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none());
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
    view.read_with(cx, |app, _| assert_eq!(says(app), ""));
    hovering(cx, "on");
    wait_hover!(mouse(cx, "use on", None), |app: &Workbench, _: &App| {
        says(app) == "The word **one** in file"
    });
    strike(cx, "escape");
    act(cx, auxiliary::COPY);
    let two = |app: &Workbench, _: &App| app.auxiliary_windows().len() == 2;
    wait_for!(two);
    // Each copy has the hints, the colors and the problem of the language.
    let other = view.read_with(cx, |app, _| app.auxiliary_windows()[0].window.unwrap());
    let full = |app: &Workbench, cx: &App| {
        let texts = app.tabs.iter().filter(|tab| tab.title() == "plan.notes");
        let editors: Vec<_> = texts.filter_map(Tab::editor).collect();
        let boxes = |editor: &Entity<EditorState>| {
            let shown = app.colors.of(editor.entity_id());
            shown.map_or(0, |shown| shown.swatches.len())
        };
        let problems = |editor: &Entity<EditorState>| {
            let set = editor.read(cx).diagnostics();
            set.map_or(0, |set| set.iter().count())
        };
        let has = |editor| [hints_in(app, editor), boxes(editor), problems(editor)];
        editors.len() == 2 && editors.into_iter().all(|editor| has(editor) == [1; 3])
    };
    for _ in 0..100 {
        if view.read_with(cx, full) {
            break;
        }
        shoot(cx, other, "");
        let pause = Duration::from_millis(40);
        cx.background_executor().timer(pause).await;
    }
    wait_for!(full);
    shoot(cx, other, "window-texts-copy");
    // Both underline the problem, though only one of them has the keyboard.
    let front = view.read_with(cx, |app, _| there(app).0);
    for window in [other, front] {
        let marked = window.update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            yellow(&w.render_to_image().unwrap())
        });
        assert!(marked.unwrap() > 10);
    }
    // Text of an input method reaches the other copy when it is done.
    put(cx, 0);
    picture(cx, "");
    let (window, input) = view.read_with(cx, |app, _| there(app));
    composing_probe::compose(window, view, cx, &input, &["に", "にほ"], Some("日本"));
    fn same(app: &Workbench, cx: &App, start: &str) -> bool {
        let texts = app.tabs.iter().filter(|tab| tab.title() == "plan.notes");
        let mut editors = texts.filter_map(Tab::editor);
        let text = format!("{start}{PLAN}");
        editors.all(|editor| editor.read(cx).value().as_ref() == text)
    }
    wait_for!(|app: &Workbench, cx: &App| same(app, cx, "日本"));
    strike(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| same(app, cx, ""));
    run(cx, auxiliary::RESTORE);
    wait_for!(|app: &Workbench, _: &App| !app.auxiliary.busy());

    // A language of the editor itself.
    open(cx, "total.ts");
    run(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    open(cx, "other.notes");
    wait_for!(|app: &Workbench, _: &App| {
        let is_wrong = |problem: &host::Problem| problem.message.contains("not assignable");
        app.problems.iter().any(is_wrong)
    });
    wait_hover!(mouse(cx, "const tot", None), |app: &Workbench, _: &App| {
        let text = says(app);
        text.contains("not assignable") && text.contains("total: string")
    });
    picture(cx, "window-texts-typescript");
    // The hover lies over the next line.
    no_hover(cx);
    mouse(cx, "log(tot", Some(secondary));
    wait_for!(|app: &Workbench, cx: &App| cursor(app, cx) == (0, 6));
    println!(
        "Verified language features in separate windows: hints, links, changed lines, hovers with problems, suggestions, parameters, new names, quick fixes, references, and places in the same and in other files."
    );
}
