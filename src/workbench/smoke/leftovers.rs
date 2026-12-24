//! Small commands and settings with no place of their own: the fields of a
//! snippet, channels by shortcut, commands that many people use, explanations
//! of rows, keys as the console of Windows knows them, discussions in windows
//! and the log of a grammar.
use super::{terminals::profiles, *};
use gpui::{AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent};
use gpui::{Pixels, PlatformInput, Point, point};

const CODE: &str = "first\nlet \"a\"\nnext\nlast\noutside\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("leftovers");
    fs::create_dir_all(&base).unwrap();
    let file = base.join("words.quartz");
    fs::write(&file, CODE).unwrap();
    fs::write(base.join("notes.md"), "\n").unwrap();
    let profile = root.with_file_name("leftovers-profile");
    fs::create_dir_all(&profile).unwrap();
    // It says which keys come, and with what.
    let script = "'ready'; 1..4 | % { $k = [Console]::ReadKey($true); \
        'got ' + $k.Modifiers + '+' + $k.Key }; [Console]::ReadKey($true)";
    let shell = json!({
        "path": PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default())
            .join("System32/WindowsPowerShell/v1.0/powershell.exe"),
        "args": ["-NoLogo", "-NoProfile", "-Command", script],
    });
    let settings = json!({
        (profiles::key("defaultProfile")): "Keys",
        (profiles::key("profiles")): { "Keys": shell },
        "terminal.integrated.enableWin32InputMode": true,
        "comments.openView": "never",
    });
    fs::write(profile.join("settings.json"), settings.to_string()).unwrap();
    profiles::probe::PROFILE.set(profile).unwrap();
    let tests = Path::new(env!("CARGO_MANIFEST_DIR")).join("host/test");
    let channel = root.with_file_name("leftovers-extension");
    fs::create_dir_all(&channel).unwrap();
    let manifest = json!({ "name": "builds", "publisher": "fixture", "version": "1.0.0",
        "engines": { "vscode": "*" }, "main": "./index.js", "activationEvents": ["*"] });
    fs::write(channel.join("package.json"), manifest.to_string()).unwrap();
    let code = "exports.activate = () =>
  require('vscode').window.createOutputChannel('Builds').appendLine('done');";
    fs::write(channel.join("index.js"), code).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        files: vec![file.into()],
        extensions: vec![
            channel,
            tests.join("grammar-fixture"),
            tests.join("quick-input-fixture"),
            tests.join("review-comments-fixture"),
        ],
        disable_extensions: false,
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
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
    wait_for!(|app: &Workbench, _: &App| {
        ["test.review-comments-fixture", "gpui.quick-input-test"]
            .iter()
            .all(|name| app.is_loaded(name))
    });

    // A document for the button of new tabs already has its language.
    run(
        cx,
        "workbench.action.files.newMarkdownDocumentFromNewTabButton",
    );
    view.read_with(cx, |app, _| {
        let doc = app.tabs[app.active].doc().unwrap();
        assert_eq!(doc.language(), "markdown");
        assert!(doc.path.is_none());
    });
    snippet_fields(view, cx, &draw, &press).await;
    channels(view, cx, &draw, &press).await;
    lists(view, cx, &draw, &press).await;
    #[cfg(windows)]
    console_keys(view, cx, &draw, &press).await;
    windows_of_comments(view, cx, &draw).await;
    grammar_log(view, cx, &draw).await;
    println!(
        "Verified the fields of a snippet by command, channels by shortcut, commands that many people use, explanations of rows, keys of the console, discussions in windows and the log of a grammar."
    );
}

async fn snippet_fields(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp, &str),
    press: &impl Fn(&mut AsyncApp, &'static str),
) {
    let text = |app: &Workbench| app.tabs[app.active].doc().unwrap().text.to_string();
    let selected = |cx: &mut AsyncApp| {
        draw(cx, "");
        view.read_with(cx, |app, cx| {
            let editor = app.tabs[app.active].editor().unwrap().read(cx);
            editor.text().slice(editor.selected_range()).to_string()
        })
    };
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let notes = app.workspace.project.folders[0].path.join("notes.md");
            app.open_file(&notes, None, w, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| text(app) == "\n");
    draw(cx, "");
    view.read_with(cx, |app, _| {
        let snippet = "${1:one} ${2:two} ${3:three}$0.";
        app.send(
            json!({ "type": "command", "id": "editor.action.insertSnippet",
            "args": [{ "snippet": snippet }] }),
        );
    });
    wait_until!(view, cx, |app: &Workbench, _: &App| text(app)
        == "one two three.\n");
    assert_eq!(selected(cx), "one");
    press(cx, "tab");
    assert_eq!(selected(cx), "two");
    press(cx, "shift-tab");
    assert_eq!(selected(cx), "one");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("acceptSnippet"), w, cx))
        .unwrap();
    draw(cx, "");
    view.read_with(cx, |app, cx| {
        let doc = app.tabs[app.active].doc().unwrap();
        assert!(doc.snippet.is_none());
        assert_eq!(doc.editor.read(cx).cursor(), "one two three".len());
    });
}

/// A shortcut with the name of a channel shows it, and the keyboard stays.
async fn channels(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp, &str),
    press: &impl Fn(&mut AsyncApp, &'static str),
) {
    let shown = |app: &Workbench| app.channels.selected.clone();
    let builds = |app: &Workbench| {
        let mut items = app.channels.items.iter();
        let found = items.find(|(_, channel)| channel.label == "Builds");
        found.map(|(id, _)| id.clone())
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| builds(app).is_some());
    let id = view.read_with(cx, |app, _| builds(app)).unwrap();
    let switch = |cx: &mut AsyncApp, id: &str| {
        let id = json!(id);
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let switch = "workbench.output.action.switchBetweenOutputs";
                app.invoke_binding(switch, Some(id), None, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let focused = |app: &Workbench, w: &Window, cx: &App| {
        let editor = app.tabs[app.active].editor().unwrap();
        editor.focus_handle(cx).is_focused(w)
    };
    switch(cx, &id);
    view.read_with(cx, |app, _| {
        assert_eq!(shown(app).as_ref(), Some(&id));
        assert!(app.bottom_visible && app.bottom == Bottom::Output);
    });
    let typing = view
        .downgrade()
        .update_in(cx, |app, w, cx| focused(app, w, cx));
    assert!(typing.unwrap());
    let text = view.read_with(cx, |app, cx| {
        let editor = app.channels.editor.as_ref().unwrap().read(cx);
        editor.text().to_string()
    });
    assert_eq!(text, "done\n");
    switch(cx, "window");
    view.read_with(cx, |app, _| assert_eq!(shown(app), None));
    press(cx, "escape");
}

async fn lists(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp, &str),
    press: &impl Fn(&mut AsyncApp, &'static str),
) {
    let groups = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let groups = app.choices.iter().filter_map(|choice| choice.group.clone());
            groups.map(|group| group.to_string()).collect::<Vec<_>>()
        })
    };
    let set = |cx: &mut AsyncApp, value: bool| {
        let name = "workbench.commandPalette.experimental.suggestCommands";
        view.update(cx, |app, cx| {
            app.write_preference(false, name, json!(value), cx).unwrap();
            app.apply_settings(cx);
        });
        press(cx, "f1");
        let found = groups(cx);
        draw(cx, if value { "leftovers-common" } else { "" });
        press(cx, "escape");
        found
    };
    let common = |found: &[String]| found.iter().any(|group| group == "commonly used");
    assert!(!common(&set(cx, false)));
    let found = set(cx, true);
    assert!(common(&found), "{found:?}");

    // Ctrl+Space explains the chosen row of a list.
    view.read_with(cx, |app, _| app.execute("quick.testLivePick"));
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .choices
        .iter()
        .any(|choice| choice.title == "Alpha"));
    draw(cx, "");
    let alpha = view.read_with(cx, |app, _| {
        app.choices
            .iter()
            .position(|choice| choice.title == "Alpha")
    });
    view.update(cx, |app, cx| {
        app.selected = alpha.unwrap();
        cx.notify();
    });
    draw(cx, "");
    press(cx, "ctrl-space");
    draw(cx, "leftovers-card");
    assert!(view.read_with(cx, |app, _| app.quick.card));
    press(cx, "ctrl-space");
    assert!(!view.read_with(cx, |app, _| app.quick.card));
    press(cx, "escape");
}

/// PowerShell can tell Shift+Enter from Enter.
#[cfg(windows)]
async fn console_keys(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp, &str),
    press: &impl Fn(&mut AsyncApp, &'static str),
) {
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd("terminalNew"), w, cx))
        .unwrap();
    let says = |app: &Workbench, cx: &App, text: &str| {
        let term = app.active_terminal();
        term.is_some_and(|term| term.read(cx).contents().contains(text))
    };
    wait_until!(view, cx, |app: &Workbench, cx: &App| says(app, cx, "ready"));
    let term = view.read_with(cx, |app, _| app.active_terminal().unwrap().clone());
    view.downgrade()
        .update_in(cx, |_, w, cx| w.focus(&term.focus_handle(cx), cx))
        .unwrap();
    draw(cx, "");
    for (name, wanted) in [
        ("shift-enter", "got Shift+Enter"),
        ("ctrl-enter", "got Control+Enter"),
        ("alt-shift-x", "got Alt, Shift+X"),
        ("q", "got 0+Q"),
    ] {
        press(cx, name);
        wait_until!(view, cx, |app: &Workbench, cx: &App| says(app, cx, wanted));
    }
    draw(cx, "leftovers-keys");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("workbench.action.terminal.kill"), w, cx);
        })
        .unwrap();
}

async fn windows_of_comments(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp, &str),
) {
    let editor = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            let name = "comments.thread.experimental.style";
            app.write_preference(false, name, json!("floating"), cx)
                .unwrap();
            app.apply_settings(cx);
            app.bottom_visible = false;
            let code = |tab: &Tab| tab.title().ends_with(".quartz");
            let ix = app.tabs.iter().position(code).unwrap();
            app.activate(ix, w, cx);
            app.tabs[ix].editor().unwrap().clone()
        })
        .unwrap();
    draw(cx, "");
    view.read_with(cx, |app, _| app.execute("review.seed"));
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let threads = &app.comments.data.threads;
        threads.first().is_some_and(|thread| {
            thread.expanded && thread.label.as_deref() == Some("Check this line")
        })
    });
    draw(cx, "");
    draw(cx, "leftovers-comments");
    let thread = view.read_with(cx, |app, _| app.comments.data.threads[0].key());
    let place = |cx: &mut AsyncApp| {
        draw(cx, "");
        view.read_with(cx, |app, cx| {
            assert!(app.comment_blocks(&editor, cx).is_empty());
            app.comments.floating.drawn.borrow()[&thread]
        })
    };
    let start = place(cx);
    let title: Point<Pixels> = editor.read_with(cx, |state, _| {
        let left = state.input_bounds().left() + state.line_number_width();
        let top = state.row_bounds(1).unwrap().top();
        point(left + px(start.left + 60.), top + px(start.top + 15.))
    });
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
    let drag = |cx: &mut AsyncApp, from: Point<Pixels>, by: (f32, f32)| {
        let to = from + point(px(by.0), px(by.1));
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        let down = MouseDownEvent {
            position: from,
            button,
            modifiers,
            click_count: 1,
            first_mouse: false,
        };
        send(cx, PlatformInput::MouseDown(down));
        let moved = MouseMoveEvent {
            position: to,
            pressed_button: Some(button),
            modifiers,
        };
        send(cx, PlatformInput::MouseMove(moved));
        let up = MouseUpEvent {
            position: to,
            button,
            modifiers,
            click_count: 1,
        };
        send(cx, PlatformInput::MouseUp(up));
    };
    drag(cx, title, (-150., 70.));
    let moved = place(cx);
    assert_eq!(
        (moved.left, moved.top),
        (start.left - 150., start.top + 70.)
    );
    // The left edge.
    let edge = title + point(px(-150. - 58.), px(70. + 30.));
    drag(cx, edge, (-40., 0.));
    let wide = place(cx);
    assert_eq!(
        (wide.left, wide.width),
        (moved.left - 40., moved.width + 40.)
    );
    draw(cx, "leftovers-comments-moved");
    view.read_with(cx, |app, _| app.execute("review.dispose"));
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .comments
        .data
        .threads
        .is_empty());
    draw(cx, "");
}

async fn grammar_log(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: &impl Fn(&mut AsyncApp, &str),
) {
    let code = view.read_with(cx, |app, _| app.tabs[app.active].path().unwrap().to_owned());
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd("editor.action.startDebugTextMate"), w, cx);
        })
        .unwrap();
    let is_log = |tab: &Tab| tab.title().starts_with("vcode-tm-log-");
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .tabs
        .iter()
        .any(is_log));
    let log = view.read_with(cx, |app, _| {
        let tab = app.tabs.iter().find(|tab| is_log(tab)).unwrap();
        tab.path().unwrap().to_owned()
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&code, None, w, cx);
            let editor = app.tabs[app.active].editor().unwrap().clone();
            editor.update(cx, |state, cx| {
                state.replace_all(format!("{CODE}let\n"), w, cx)
            });
        })
        .unwrap();
    draw(cx, "");
    let written = || fs::read_to_string(&log).unwrap_or_default();
    wait_until!(view, cx, |_: &Workbench, _: &App| {
        written().contains("- searchOnigRegExp: \\blet\\b")
    });
    // The editor beside follows the file.
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        let doc = (app.tabs.iter().find(|tab| is_log(tab))).and_then(Tab::doc);
        doc.is_some_and(|doc| doc.text.contains("searchOnigRegExp"))
    });
    draw(cx, "leftovers-grammar");
    let stop = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.answer_tool_card("grammar-log-stop", w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    stop(cx);
    fs::remove_file(&log).unwrap();
}
