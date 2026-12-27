//! An extension that reads keys like Vim emulation, input methods, the shapes
//! of the cursor and overtype mode.
use super::*;
use document::CursorStyle;
use gpui::{AsyncApp, InputHandler};

pub(super) fn prepare(root: &Path, launch: &mut Launch) {
    launch.extensions =
        vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("host/test/typing-fixture")];
    fs::write(root.join("a.txt"), "one two\nthree\n").unwrap();
    fs::create_dir_all(root.join(".vscode")).unwrap();
    fs::write(
        root.join(".vscode/settings.json"),
        r#"{"editor.cursorBlinking": "solid"}"#,
    )
    .unwrap();
}

pub(super) async fn run(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let path = root.join("a.txt");
    let editor = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.open_file(&path, Some(Pos::default()), w, cx));
            let editor = app.tabs[app.active].doc().unwrap().editor.clone();
            w.focus(&editor.focus_handle(cx), cx);
            editor
        })
        .unwrap();
    // Every caret is written as "|", or a selection as "<" and ">".
    let shown = |editor: &Entity<EditorState>, cx: &App| {
        let state = editor.read(cx);
        let mut text = state.value().to_string();
        let mut selections = state.selections();
        selections.sort_by_key(|(range, _)| range.start);
        for (range, _) in selections.into_iter().rev() {
            if range.is_empty() {
                text.insert(range.start, '|');
            } else {
                text.insert(range.end, '>');
                text.insert(range.start, '<');
            }
        }
        text
    };
    macro_rules! expect {
        ($editor:expr, $text:expr) => {{
            let text: &str = $text;
            for _ in 0..100 {
                if view.read_with(cx, |_, cx| shown(&$editor, cx) == text) {
                    break;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(40))
                    .await;
            }
            assert_eq!(view.read_with(cx, |_, cx| shown(&$editor, cx)), text);
        }};
    }
    let keys = |cx: &mut AsyncApp, keys: &[&'static str]| {
        for name in keys {
            key(cx, name);
        }
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
    };
    let send = |cx: &mut AsyncApp, id: &str| {
        view.update(cx, |app, _| {
            app.output.clear();
            app.send(json!({"type":"command","id":id,"args":[]}));
        });
    };
    let place = |cx: &mut AsyncApp, ranges: &[(usize, usize)]| {
        let ranges = ranges
            .iter()
            .map(|&(start, end)| (start..end, false))
            .collect();
        editor.update(cx, |state, cx| state.set_selections(ranges, cx));
    };
    macro_rules! log {
        () => {{
            send(cx, "typing.log");
            wait_until!(view, cx, |app: &Workbench, _: &App| app
                .output
                .iter()
                .any(|line| line.contains("[[")));
            let line = view.read_with(cx, |app, _| {
                app.output
                    .iter()
                    .find(|line| line.contains("[["))
                    .unwrap()
                    .to_string()
            });
            serde_json::from_str::<Value>(
                &line[line.find("[[").unwrap()..=line.rfind(']').unwrap()],
            )
            .unwrap()
        }};
    }
    // What a platform's input method sends while composing and at the end.
    let compose =
        |cx: &mut AsyncApp, editor: &Entity<EditorState>, steps: &[&str], end: Option<&str>| {
            for step in steps {
                draw(cx, "");
                view.downgrade()
                    .update_in(cx, |_, w, cx| {
                        let mut input =
                            typing::interceptor(editor, cx.weak_entity(), Default::default());
                        let (step, editor) = (step.to_string(), editor.clone());
                        w.defer(cx, move |w, cx| {
                            input.replace_and_mark_text_in_range(None, &step, None, w, cx);
                            assert!(editor.read(cx).is_composing());
                        });
                    })
                    .unwrap();
            }
            draw(cx, "");
            view.downgrade()
                .update_in(cx, |_, w, cx| {
                    let mut input =
                        typing::interceptor(editor, cx.weak_entity(), Default::default());
                    let end = end.map(str::to_owned);
                    w.defer(cx, move |w, cx| match end {
                        Some(text) => input.replace_text_in_range(None, &text, w, cx),
                        None => input.unmark_text(w, cx),
                    });
                })
                .unwrap();
        };
    // The size of the painted cursor and how many of its pixels are filled.
    let painted = |cx: &mut AsyncApp| {
        draw(cx, "");
        view.downgrade()
            .update_in(cx, |_, w, _| {
                let image = w.render_to_image().unwrap();
                let cursor = image
                    .enumerate_pixels()
                    .filter(|(_, _, pixel)| pixel.0 == [0xae, 0xaf, 0xad, 0xff])
                    .map(|(x, y, _)| (x, y))
                    .collect::<Vec<_>>();
                let span = |axis: fn(&(u32, u32)) -> u32| {
                    let values = cursor.iter().map(axis);
                    match (values.clone().min(), values.max()) {
                        (Some(low), Some(high)) => (high - low + 1) as f32 / w.scale_factor(),
                        _ => 0.,
                    }
                };
                let (width, height) = (span(|at| at.0), span(|at| at.1));
                let area = width * height * w.scale_factor().powi(2);
                (width, height, cursor.len() as f32 / area.max(1.))
            })
            .unwrap()
    };
    let shape = |view: &Entity<Workbench>, cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.tabs[app.active].doc().unwrap().cursor_style
        })
    };

    // Nothing else may have the color that `painted` looks for.
    view.update(cx, |app, cx| {
        let name = "editor.hideCursorInOverviewRuler";
        app.write_preference(false, name, json!(true), cx).unwrap();
        let name = "workbench.colorCustomizations";
        let colors = json!({"editorCursor.foreground": "#aeafad"});
        app.write_preference(false, name, colors, cx).unwrap();
        app.apply_settings(cx);
    });

    // The first key starts the extension and is the first one it reads.
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .typing
        .is_overridden("type"));
    key(cx, "l");
    expect!(editor, "o|ne two\nthree\n");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs[app.active]
        .doc()
        .unwrap()
        .cursor_style
        == CursorStyle::Block);
    keys(cx, &["l", "x"]);
    expect!(editor, "on| two\nthree\n");
    keys(cx, &["l"]);
    expect!(editor, "on |two\nthree\n");
    draw(cx, "typing-block");
    // One character wide and one line high, with the letter left out.
    let (cell, line, filled) = painted(cx);
    assert!(
        (5. ..12.).contains(&cell) && (15. ..30.).contains(&line) && (0.6..0.99).contains(&filled),
        "block {cell} x {line}, {filled}"
    );
    key(cx, "enter");
    expect!(editor, "on two\n|three\n");
    // Nothing but the extension decides what this mode does with a key.
    keys(cx, &["q", "(", "7"]);
    compose(cx, &editor, &["n", "に"], Some("日本"));
    keys(cx, &["k"]);
    expect!(editor, "|on two\nthree\n");
    let log = log!();
    let typed = log
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            entry[1]["text"]
                .as_str()
                .unwrap_or(entry[0].as_str().unwrap())
        })
        .collect::<Vec<_>>();
    assert_eq!(
        typed,
        [
            "l",
            "l",
            "x",
            "l",
            "\n",
            "q",
            "(",
            "7",
            "compositionStart",
            "日本",
            "compositionEnd",
            "k"
        ]
    );

    // Its insert mode calls the default commands.
    key(cx, "i");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs[app.active]
        .doc()
        .unwrap()
        .cursor_style
        == CursorStyle::Line);
    keys(cx, &["a", "b", "(", "c", ")", "enter"]);
    expect!(editor, "ab(c)\n|on two\nthree\n");
    compose(cx, &editor, &["ｎ", "に"], Some("日"));
    compose(cx, &editor, &["´"], None);
    expect!(editor, "ab(c)\n日´|on two\nthree\n");
    view.update(cx, |_, cx| {
        clipboard::put(gpui::ClipboardItem::new_string("P Q".into()), cx);
    });
    key(cx, "cmd-v");
    expect!(editor, "ab(c)\n日´P Q|on two\nthree\n");
    key(cx, "escape");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs[app.active]
        .doc()
        .unwrap()
        .cursor_style
        == CursorStyle::Block);
    let log = log!();
    let ids = log
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry[0].as_str().unwrap())
        .filter(|id| *id != "type")
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        [
            "compositionStart",
            "compositionEnd",
            "compositionStart",
            "compositionEnd",
            "paste"
        ]
    );

    // An untitled editor has the same cursor and gives up its keys as well.
    send(cx, "typing.draft");
    wait_until!(view, cx, |app: &Workbench, _: &App| matches!(
        &app.tabs[app.active],
        Tab::Virtual(doc) if doc.cursor_style == CursorStyle::Block
    ));
    let draft = view
        .downgrade()
        .update_in(cx, |app, w, cx| {
            let editor = app.tabs[app.active].editor().unwrap().clone();
            w.focus(&editor.focus_handle(cx), cx);
            editor
        })
        .unwrap();
    keys(cx, &["x", "z"]);
    expect!(draft, "|raft");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
        .unwrap();

    // A window beside the main one gives its keys to the extension as well.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(auxiliary::MOVE), w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .auxiliary_windows()
        .first()
        .is_some_and(|window| window.window.is_some()));
    let beside = view.read_with(cx, |app, _| app.auxiliary_windows()[0].window.unwrap());
    editor_windows_probe::picture(cx, beside, "");
    assert_eq!(
        view.read_with(cx, |app, _| app.tabs[app.active].editor().cloned()),
        Some(editor.clone())
    );
    let whole = editor.read_with(cx, |state, _| state.value().to_string());
    place(cx, &[(0, 0)]);
    let strike = editor_windows_probe::strike;
    strike(cx, beside, "l");
    expect!(editor, &format!("{}|{}", &whole[..1], &whole[1..]));
    strike(cx, beside, "x");
    expect!(editor, &format!("{}|{}", &whole[..1], &whole[2..]));
    strike(cx, beside, "i");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs[app.active]
        .doc()
        .unwrap()
        .cursor_style
        == CursorStyle::Line);
    strike(cx, beside, "n");
    strike(cx, beside, "m");
    expect!(editor, &format!("{}nm|{}", &whole[..1], &whole[2..]));
    strike(cx, beside, "escape");
    wait_until!(view, cx, |app: &Workbench, _: &App| app.tabs[app.active]
        .doc()
        .unwrap()
        .cursor_style
        == CursorStyle::Block);
    strike(cx, beside, "h");
    expect!(editor, &format!("{}n|m{}", &whole[..1], &whole[2..]));
    editor_windows_probe::picture(cx, beside, "typing-window");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.turn_home(w, cx);
            app.command(&Cmd(auxiliary::RESTORE), w, cx);
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .auxiliary_windows()
        .is_empty());

    // Keys go straight to the editor once the extension stops reading them.
    send(cx, "typing.stop");
    wait_until!(view, cx, |app: &Workbench, _: &App| !app
        .typing
        .is_overridden("type"));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            editor.update(cx, |state, cx| {
                state.replace_all("one two\nthree\n", w, cx);
            });
            app.changed(app.active, w, cx);
            w.focus(&editor.focus_handle(cx), cx);
        })
        .unwrap();
    assert_eq!(shape(view, cx), CursorStyle::Block);

    // Overtype mode replaces text up to the end of the line.
    place(cx, &[(4, 4)]);
    key(
        cx,
        if cfg!(target_os = "macos") {
            "cmd-alt-o"
        } else {
            "insert"
        },
    );
    assert!(view.read_with(cx, |app, _| app.typing.overtype));
    keys(cx, &["a", "b"]);
    expect!(editor, "one ab|o\nthree\n");
    draw(cx, "typing-overtype");
    keys(cx, &["c", "d"]);
    expect!(editor, "one abcd|\nthree\n");
    key(cx, "cmd-z");
    expect!(editor, "one abc|\nthree\n");
    place(cx, &[(0, 1), (8, 9)]);
    key(cx, "x");
    expect!(editor, "x|ne abc\nx|hree\n");
    place(cx, &[(0, 3)]);
    key(cx, "y");
    expect!(editor, "y| abc\nxhree\n");
    compose(cx, &editor, &["ｎ"], Some("日"));
    expect!(editor, "y日|abc\nxhree\n");
    view.update(cx, |_, cx| {
        clipboard::put(gpui::ClipboardItem::new_string("é1".into()), cx);
    });
    key(cx, "cmd-v");
    expect!(editor, "y日é1|c\nxhree\n");
    // Enter and pairs still make room for themselves. Later text covers them.
    keys(cx, &["enter", "x", "("]);
    expect!(editor, "y日é1\nx(|)\nxhree\n");
    key(cx, "h");
    expect!(editor, "y日é1\nx(h|\nxhree\n");

    // Settings choose the shapes, apart from what an extension asked for.
    let settings = root.join(".vscode/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(
        &settings,
        r#"{"editor.overtypeCursorStyle": "underline", "editor.overtypeOnPaste": false,
        "editor.cursorStyle": "block-outline", "editor.cursorBlinking": "solid"}"#,
    )
    .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .settings
        .get("editor.cursorStyle", "")
        == "block-outline");
    draw(cx, "typing-underline");
    let (width, height, _) = painted(cx);
    assert!(
        (width - cell).abs() < 1. && (1. ..3.).contains(&height),
        "underline {width} x {height}"
    );
    place(cx, &[(9, 9)]);
    // The editor's own paste would read what the user copied.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            assert!(app.editor_command("paste", &json!({"text":"é1"}), false, w, cx));
        })
        .unwrap();
    expect!(editor, "y日é1\nxé1|(h\nxhree\n");
    command(cx, typing::OVERTYPE);
    assert!(!view.read_with(cx, |app, _| app.typing.overtype));
    assert_eq!(shape(view, cx), CursorStyle::BlockOutline);
    draw(cx, "typing-outline");
    let (width, height, filled) = painted(cx);
    assert!(
        (width - cell).abs() < 1. && (height - line).abs() < 1. && filled < 0.5,
        "outline {width} x {height}, {filled}"
    );
    for (settings, name) in [
        (
            r#"{"editor.cursorWidth": 4, "editor.cursorBlinking": "solid"}"#,
            "typing-wide",
        ),
        (
            r#"{"editor.cursorStyle": "underline-thin", "editor.cursorBlinking": "solid"}"#,
            "typing-thin",
        ),
    ] {
        fs::write(root.join(".vscode/settings.json"), settings).unwrap();
        let wide = name == "typing-wide";
        wait_until!(view, cx, |app: &Workbench, _: &App| app
            .settings
            .get("editor.cursorWidth", "")
            .is_number()
            == wide);
        draw(cx, name);
        let (width, height, _) = painted(cx);
        let expected = if wide { (4., line) } else { (cell, 1.) };
        assert!(
            (width - expected.0).abs() < 1. && (height - expected.1).abs() < 1.,
            "{name} {width} x {height}"
        );
    }
    assert_eq!(shape(view, cx), CursorStyle::UnderlineThin);
    // Without the setting it blinks, starting again at every key.
    fs::write(&settings, r#"{"editor.cursorStyle": "block"}"#).unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .settings
        .get("editor.cursorStyle", "")
        == "block");
    key(cx, "left");
    let mut phases = vec![painted(cx).0 > 0.];
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_millis(1600) {
        cx.background_executor()
            .timer(Duration::from_millis(30))
            .await;
        let visible = painted(cx).0 > 0.;
        if phases.last() != Some(&visible) {
            phases.push(visible);
        }
    }
    assert!(
        phases.starts_with(&[true, false, true]) && phases.len() <= 5,
        "{phases:?}"
    );
    place(cx, &[(9, 9)]);
    key(cx, "z");
    expect!(editor, "y日é1\nxz|é1(h\nxhree\n");

    println!(
        "Verified keys, composed text and pasting read by a running extension, also in another window, its block cursor in file and untitled editors, overtype mode and the cursor settings."
    );
}
