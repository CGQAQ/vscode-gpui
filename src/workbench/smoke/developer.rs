//! The tools for extension authors: tokens, context keys, shortcuts, screencast
//! mode, stored data and the startup report.
use super::{pairs_probe::*, *};
use crate::workbench::developer;
use gpui::{
    AsyncApp, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput,
    Point, point, px,
};

pub(super) fn launch(root: &Path) -> Launch {
    let mut launch = pairs_probe::launch(root);
    let base = root.with_file_name("pairs");
    fs::write(base.join("main.js"), "const total = \"a b\";\n").unwrap();
    fs::write(base.join("note.quartz"), "let <42>\nplain\n").unwrap();
    let extension = root.with_file_name("developer-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"tools","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"],
        "contributes":{
            "languages":[{"id":"quartz","extensions":[".quartz"]}],
            "grammars":[{"language":"quartz","scopeName":"source.quartz","path":"./quartz.json"}],
            "commands":[{"command":"tools.run","title":"Run a Tool","category":"Tools"}],
            "keybindings":[{"key":"ctrl+alt+t","command":"tools.run","when":"tools.ready"}]
        }}"#,
    )
    .unwrap();
    fs::write(
        extension.join("quartz.json"),
        r#"{"scopeName":"source.quartz","patterns":[
            {"name":"keyword.control.quartz","match":"\\blet\\b"},
            {"name":"constant.numeric.quartz","match":"\\d+"}]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands, languages, SemanticTokens, SemanticTokensLegend } = require('vscode');
exports.activate = async context => {
  const legend = new SemanticTokensLegend(['variable'], ['readonly']);
  context.subscriptions.push(commands.registerCommand('tools.run', () => {}),
    languages.registerDocumentSemanticTokensProvider('javascript', {
      provideDocumentSemanticTokens: () => new SemanticTokens(new Uint32Array([0, 6, 5, 0, 1])),
    }, legend));
  await context.globalState.update('secretName', 'private words');
  await commands.executeCommand('setContext', 'tools.ready', true);
};
",
    )
    .unwrap();
    launch.extensions.push(extension);
    launch
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("pairs");
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let send = |cx: &mut AsyncApp, event: PlatformInput| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, |w, cx| {
                    w.dispatch_event(event, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let hover = |cx: &mut AsyncApp, position, pressed_button| {
        send(
            cx,
            PlatformInput::MouseMove(MouseMoveEvent {
                position,
                pressed_button,
                modifiers: Modifiers::default(),
            }),
        );
    };
    let down = |cx: &mut AsyncApp, position| {
        send(
            cx,
            PlatformInput::MouseDown(MouseDownEvent {
                position,
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
        );
    };
    let up = |cx: &mut AsyncApp, position| {
        send(
            cx,
            PlatformInput::MouseUp(MouseUpEvent {
                position,
                button: MouseButton::Left,
                click_count: 1,
                ..Default::default()
            }),
        );
    };
    let caret = |cx: &mut AsyncApp, at: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = editor(app).clone();
                w.focus(&editor.focus_handle(cx), cx);
                editor.update(cx, |state, cx| {
                    state.set_selections(vec![(at..at, false)], cx);
                });
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let card = |app: &Workbench, cx: &App| app.token_text(cx).unwrap_or_default();
    let logged = |app: &Workbench, text: &str| app.output.iter().any(|line| line.contains(text));

    wait_for!(|app: &Workbench, _: &App| {
        app.is_loaded("fixture.tools")
            && (document::languages::list().iter()).any(|mode| mode.id == "quartz")
    });
    draw(cx, "");

    // The parser, the grammar and an extension explain one word.
    caret(cx, 8);
    run(cx, developer::TOKENS);
    wait_for!(|app: &Workbench, cx: &App| {
        let text = card(app, cx);
        text.contains("semantic token type: variable") && text.contains("tree-sitter tree: ")
    });
    draw(cx, "developer-tokens");
    let text = view.read_with(cx, |app, cx| card(app, cx));
    for part in [
        "total 5 chars",
        "language: javascript",
        "standard token type: Other",
        "modifiers: readonly",
        "source.js",
        "contrast ratio: ",
    ] {
        assert!(text.contains(part), "{part}: {text}");
    }
    // It follows the cursor, and Escape closes it.
    press(cx, "end");
    press(cx, "left");
    press(cx, "left");
    wait_for!(|app: &Workbench, cx: &App| {
        let text = card(app, cx);
        text.contains("standard token type: String") && text.contains("string.quoted.double.js")
    });
    press(cx, "escape");
    assert!(view.read_with(cx, |app, cx| app.token_text(cx).is_none()));
    let open = |cx: &mut AsyncApp, name: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.open_file(&base.join(name), None, w, cx)
            })
            .unwrap();
        draw(cx, "");
    };
    open(cx, "note.quartz");
    // The card closes when the language changes, and that of an extension
    // comes a moment after the file.
    wait_for!(|app: &Workbench, _: &App| {
        (app.tabs[app.active].doc()).is_some_and(|doc| doc.language() == "quartz")
    });
    caret(cx, 6);
    run(cx, developer::TOKENS);
    wait_for!(|app: &Workbench, cx: &App| {
        card(app, cx).contains("textmate scopes: constant.numeric.quartz|source.quartz")
    });
    draw(cx, "developer-scopes");
    assert!(view.read_with(cx, |app, cx| card(app, cx).contains("No theme selector")));
    run(cx, developer::TOKENS);
    assert!(view.read_with(cx, |app, cx| app.token_text(cx).is_none()));

    // A click chooses where conditions are evaluated. The focus stays.
    run(cx, developer::KEYS);
    let side = point(px(150.), px(400.));
    hover(cx, side, None);
    draw(cx, "developer-context-keys");
    down(cx, side);
    up(cx, side);
    wait_for!(|app: &Workbench, _: &App| logged(app, "[Context keys: Primary]"));
    wait_for!(|app: &Workbench, _: &App| logged(app, "tools.ready: true"));
    view.read_with(cx, |app, _| {
        for line in [
            "sideBarFocus: true",
            "editorTextFocus: false",
            "resourceExtname: '.quartz'",
        ] {
            assert!(logged(app, line), "{line}");
        }
    });
    let in_editor = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| editor(app).focus_handle(cx).is_focused(w))
            .unwrap()
    };
    assert!(in_editor(cx));
    run(cx, developer::KEYS);
    press(cx, "escape");
    hover(cx, side, None);
    down(cx, side);
    up(cx, side);
    caret(cx, 0);

    // The log explains each key.
    run(cx, developer::KEY_LOG);
    key(cx, "ctrl-alt-t");
    draw(cx, "developer-key-log");
    view.read_with(cx, |app, _| {
        for line in [
            "/ Received  keydown event - modifiers: [ctrl,alt], key: t",
            "matched tools.run, when: tools.ready, source: extension fixture.tools.",
            "+ Invoking command tools.run.",
        ] {
            assert!(logged(app, line), "{line}");
        }
    });
    let chord: [&str; 2] = match cfg!(target_os = "macos") {
        true => ["cmd-k", "cmd-t"],
        false => ["ctrl-k", "ctrl-t"],
    };
    press(cx, chord[0]);
    press(cx, chord[1]);
    view.read_with(cx, |app, _| {
        assert!(logged(app, "+ Entering multi-chord mode..."));
        assert!(logged(app, "matched workbench.action.selectTheme"));
    });
    press(cx, "down");
    assert!(view.read_with(cx, |app, _| logged(
        app,
        "matched quickInput.next, when: inQuickOpen, source: built-in."
    )));
    press(cx, "escape");
    run(cx, developer::KEY_LOG);
    let count = view.read_with(cx, |app, _| app.output.len());
    press(cx, "right");
    assert_eq!(view.read_with(cx, |app, _| app.output.len()), count);

    // Screencast mode shows keys, commands and the pressed mouse.
    set(cx, "screencastMode.keyboardOverlayTimeout", json!(5000));
    run(cx, developer::SCREENCAST);
    let chips = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.cast_text());
    caret(cx, 0);
    press(cx, "right");
    assert_eq!(chips(cx), "[→]");
    press(cx, "ctrl-alt-t");
    assert_eq!(chips(cx), "Run a Tool [Ctrl+Alt+T]");
    press(cx, "escape");
    press(cx, chord[0]);
    press(cx, chord[1]);
    draw(cx, "developer-screencast");
    if cfg!(not(target_os = "macos")) {
        assert_eq!(chips(cx), "Color Theme [Ctrl+K Ctrl+T]");
    }
    press(cx, "escape");
    let at = point(px(620.), px(300.));
    hover(cx, at, None);
    down(cx, at);
    draw(cx, "developer-mouse");
    let mouse = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.cast_mouse());
    assert_eq!(mouse(cx), Some(([620., 300.], false)));
    let next: Point<_> = point(px(640.), px(310.));
    hover(cx, next, Some(MouseButton::Left));
    assert_eq!(mouse(cx), Some(([640., 310.], true)));
    up(cx, next);
    assert_eq!(mouse(cx), None);
    set(
        cx,
        "screencastMode.keyboardOptions",
        json!({"showCommandGroups": true, "showSingleEditorCursorMoves": false}),
    );
    set(cx, "screencastMode.fontSize", json!(30));
    set(cx, "screencastMode.verticalOffset", json!(60));
    set(cx, "screencastMode.mouseIndicatorColor", json!("#00ff00"));
    set(cx, "screencastMode.mouseIndicatorSize", json!(80));
    caret(cx, 0);
    press(cx, "ctrl-alt-t");
    press(cx, "right");
    down(cx, at);
    draw(cx, "developer-screencast-options");
    up(cx, at);
    assert!(chips(cx).ends_with("Run a Tool [Ctrl+Alt+T]"));
    set(cx, "screencastMode.keyboardOverlayTimeout", json!(500));
    press(cx, "ctrl-alt-t");
    wait_for!(|app: &Workbench, _: &App| app.cast_text().is_empty());
    run(cx, developer::SCREENCAST);
    press(cx, "ctrl-alt-t");
    assert_eq!(chips(cx), "");

    // Names of stored values and of changed files, never their contents.
    run(cx, developer::STORAGE);
    wait_for!(|app: &Workbench, _: &App| logged(app, "secretName: 15 characters"));
    assert!(!view.read_with(cx, |app, _| logged(app, "private words")));
    caret(cx, 0);
    press(cx, "enter");
    run(cx, developer::COPIES);
    view.read_with(cx, |app, _| {
        assert!(logged(app, "[Working Copies]"));
        let line = app
            .output
            .iter()
            .find(|line| line.contains("note.quartz (typeId"));
        assert!(line.unwrap().contains("● "), "{line:?}");
        assert!(logged(app, "[Backups]"));
    });
    draw(cx, "developer-copies");

    // The report is a document that nobody can change.
    run(cx, developer::STARTUP);
    wait_for!(|app: &Workbench, cx: &App| {
        matches!(app.tabs.get(app.active), Some(Tab::Virtual(doc))
            if !doc.writable && doc.text.contains("## Extension Activation Stats")
                && doc.text.contains("fixture.tools")
                && doc.text.contains("window/firstDraw")
                && doc.editor.read(cx).text().to_string().contains("code/extHost/ready"))
    });
    run(cx, "workbench.action.closePanel");
    draw(cx, "developer-startup");
    println!(
        "Verified the inspectors for tokens and context keys, the log of shortcuts, screencast mode with its settings, stored data, working copies and the startup report."
    );
}
