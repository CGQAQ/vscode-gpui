//! Find and replace inside an editor, with its options, settings and keys.
use super::{pairs_probe::shown, *};
use crate::workbench::{
    finder::{self, Finder},
    view::find_widget,
};
use gpui::{AsyncApp, Bounds, Modifiers, Pixels};

const SOURCE: &str = "foo bar foobar
let Foo = \"foo\";
x1 = 10
x2 = 20
FOO foo_bar
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("find");
    fs::create_dir_all(&base).unwrap();
    let rows = (1..=200).map(|row| format!("row {row}\n"));
    let text = format!("{SOURCE}{}", rows.collect::<String>());
    fs::write(base.join("main.txt"), text).unwrap();
    fs::write(base.join("other.txt"), "one foo\ntwo foo\n").unwrap();
    let extension = root.with_file_name("find-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{"name":"find","publisher":"fixture","version":"1.0.0",
        "engines":{"vscode":"*"},"main":"./extension.cjs","activationEvents":["*"]}"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r"
const { commands } = require('vscode');
exports.activate = context => context.subscriptions.push(
  commands.registerCommand('find.rows', () => commands.executeCommand('editor.actions.findWithArgs', {
    searchString: '^row 1\\d$', replaceString: 'line', isRegex: true, matchWholeWord: false, isCaseSensitive: true,
  })));
",
    )
    .unwrap();
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("main.txt").into()],
        extensions: vec![extension],
    }
}

fn editor(app: &Workbench) -> &Entity<EditorState> {
    app.tabs[app.active].editor().unwrap()
}

fn widget<'a>(app: &Workbench, cx: &'a App) -> Option<&'a Finder> {
    app.active_finder(cx)
}

fn label(app: &Workbench, cx: &App) -> String {
    widget(app, cx).map_or("closed".into(), |finder| finder.label().0)
}

/// The first lines, with cursors as `|` and selections as `‹…›`.
fn top(app: &Workbench, cx: &App) -> String {
    let text = shown(editor(app).read(cx));
    text.split("row 1\n").next().unwrap().to_owned()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32, usize, Modifiers),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("find");
    let is_mac = cfg!(target_os = "macos");
    let option = |mac: &'static str, other: &'static str| if is_mac { mac } else { other };
    let (case, word) = (option("cmd-alt-c", "alt-c"), option("cmd-alt-w", "alt-w"));
    let (regex, scope) = (option("cmd-alt-r", "alt-r"), option("cmd-alt-l", "alt-l"));
    let keep = option("cmd-alt-p", "alt-p");
    let replace = option("cmd-alt-f", "ctrl-h");
    let replace_all = option("cmd-alt-enter", "ctrl-alt-enter");

    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
        draw(cx, "");
    };
    let press = |cx: &mut AsyncApp, name: &'static str| {
        key(cx, name);
        draw(cx, "");
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    // Letters come from the keyboard. Other signs depend on its layout.
    let write = |cx: &mut AsyncApp, text: &str| {
        let is_plain = text.chars().all(|c| c.is_ascii_lowercase());
        if is_plain {
            for c in text.chars() {
                key(cx, c.to_string().leak());
            }
        } else {
            view.downgrade()
                .update_in(cx, |app, w, cx| {
                    let finder = finder::of(editor(app).entity_id(), cx).unwrap();
                    let field = finder.read(cx).focused(w, cx).unwrap();
                    let state = finder.read(cx).field(field).clone();
                    state.update(cx, |state, cx| state.replace(text.to_owned(), w, cx));
                })
                .unwrap();
        }
        draw(cx, "");
        draw(cx, "");
    };
    let place = |cx: &mut AsyncApp, text: &str, nth: usize, from: usize, to: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let editor = editor(app).clone();
                editor.update(cx, |state, cx| {
                    let all = state.text().to_string();
                    let (at, _) = all.match_indices(text).nth(nth).unwrap();
                    state.set_selections(vec![(at + from..at + to, false)], cx);
                });
                w.focus(&editor.focus_handle(cx), cx);
            })
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let in_editor = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| editor(app).focus_handle(cx).is_focused(w))
            .unwrap()
    };
    let says = |cx: &mut AsyncApp| view.read_with(cx, label);
    let lines = |cx: &mut AsyncApp| view.read_with(cx, top);
    let typed = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let finder = widget(app, cx).unwrap();
            finder.query.read(cx).value().to_string()
        })
    };
    let area = |cx: &mut AsyncApp| -> Bounds<Pixels> {
        view.read_with(cx, |app, cx| editor(app).read(cx).input_bounds())
    };
    let scroll =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| -editor(app).read(cx).scroll_y_f64());

    wait_for!(|app: &Workbench, cx: &App| app.is_loaded("fixture.find")
        && app
            .active_path()
            .is_some_and(|path| path.ends_with("main.txt"))
        && editor(app).read(cx).text().len() > SOURCE.len());
    draw(cx, "find");
    let before = view.read_with(cx, |app, cx| editor(app).read(cx).text().to_string());

    // The word at the cursor is the first text to look for.
    place(cx, "bar", 0, 1, 1);
    press(cx, "cmd-f");
    assert_eq!(typed(cx), "bar");
    assert_eq!(says(cx), "1 of 3");
    assert!(!in_editor(cx));
    // The search follows the keys, from where the cursor was.
    write(cx, "foo");
    draw(cx, "find-typed");
    assert_eq!(says(cx), "2 of 6");
    assert!(lines(cx).starts_with("foo bar ‹foo›bar\n"));
    press(cx, "enter");
    assert_eq!(says(cx), "3 of 6");
    assert!(lines(cx).contains("let ‹Foo› ="));
    press(cx, "shift-enter");
    press(cx, "shift-enter");
    assert_eq!(says(cx), "1 of 6");
    // It goes on at the other end, unless the setting forbids that.
    press(cx, "shift-f3");
    assert_eq!(says(cx), "6 of 6");
    set(cx, "editor.find.loop", json!(false));
    press(cx, "f3");
    assert_eq!(says(cx), "6 of 6");
    set(cx, "editor.find.loop", json!(true));
    set(cx, "[plaintext]", json!({"editor.find.loop": false}));
    press(cx, "f3");
    assert_eq!(says(cx), "6 of 6");
    set(cx, "[plaintext]", json!({}));
    press(cx, "f3");
    assert_eq!(says(cx), "1 of 6");

    // Options by key.
    press(cx, case);
    assert_eq!(says(cx), "1 of 4");
    press(cx, word);
    assert_eq!(says(cx), "1 of 2");
    draw(cx, "find-options");
    press(cx, word);
    press(cx, case);
    assert_eq!(says(cx), "1 of 6");
    // And with the mouse, next to the text and to the right of it.
    let corner = area(cx).top_right();
    let right = f32::from(corner.x - px(find_widget::RIGHT));
    let row = f32::from(corner.y) + 16.;
    let at = |cx: &mut AsyncApp, left: f32| {
        click(cx, right - left, row, 1, Modifiers::default());
        draw(cx, "");
        draw(cx, "");
    };
    at(cx, 68.);
    assert_eq!(says(cx), "2 of 6");
    at(cx, 93.);
    assert_eq!(says(cx), "1 of 6");
    assert!(!in_editor(cx));

    // Only in some lines.
    place(cx, "let Foo", 0, 0, 17);
    press(cx, scope);
    draw(cx, "find-selection");
    assert_eq!(says(cx), "1 of 2");
    press(cx, "f3");
    press(cx, "f3");
    assert_eq!(says(cx), "1 of 2");
    press(cx, scope);
    assert_eq!(says(cx), "5 of 6");
    // Escape closes it, and the cursor is where the match was.
    press(cx, "cmd-f");
    press(cx, "escape");
    assert_eq!(says(cx), "closed");
    assert!(in_editor(cx));
    assert!(lines(cx).contains("‹FOO› foo_bar"));

    // The word at the cursor can be found without the box having the keyboard.
    place(cx, "bar", 0, 1, 1);
    press(cx, "cmd-f3");
    assert!(lines(cx).starts_with("foo bar foo‹bar›\n"));
    assert_eq!(says(cx), "2 of 3");
    press(cx, "cmd-shift-f3");
    assert!(lines(cx).starts_with("foo ‹bar› foobar\n"));
    assert!(in_editor(cx));
    // A text of two lines.
    press(cx, "cmd-f");
    write(cx, "foo_bar");
    press(cx, "cmd-enter");
    write(cx, "row");
    draw(cx, "find-lines");
    assert_eq!(typed(cx), "foo_bar\nrow");
    assert_eq!(says(cx), "1 of 1");
    press(cx, "escape");

    // Regular expressions, and groups in the replacement.
    place(cx, "row 1\n", 0, 0, 0);
    press(cx, replace);
    press(cx, regex);
    write(cx, r"x(\d) = (\d+)$");
    assert_eq!(says(cx), "1 of 2");
    press(cx, "tab");
    write(cx, "y$1: $2");
    draw(cx, "find-replace");
    press(cx, "enter");
    assert!(lines(cx).contains("\ny1: 10\n‹x2 = 20›\n"), "{}", lines(cx));
    assert_eq!(says(cx), "1 of 1");
    press(cx, replace_all);
    assert!(lines(cx).contains("\ny1: 10\n‹y2: 20›\n"), "{}", lines(cx));
    assert_eq!(says(cx), "No results");
    // A part of an expression is no expression.
    press(cx, "shift-tab");
    write(cx, "(");
    draw(cx, "find-invalid");
    assert!(view.read_with(cx, |app, cx| widget(app, cx).unwrap().invalid));
    press(cx, regex);
    press(cx, "escape");
    press(cx, "cmd-z");
    press(cx, "cmd-z");
    let text =
        |cx: &mut AsyncApp| view.read_with(cx, |app, cx| editor(app).read(cx).text().to_string());
    assert_eq!(text(cx), before);

    // The same letter case as the text had, everywhere at once.
    place(cx, "foo", 0, 0, 3);
    press(cx, replace);
    press(cx, keep);
    // The selected text was already there, so the keyboard is in the second row.
    press(cx, "cmd-a");
    write(cx, "dog");
    press(cx, replace_all);
    let expected = "dog bar dogbar\nlet Dog = \"dog\";\nx1 = 10\nx2 = 20\nDOG dog_bar\n";
    assert_eq!(lines(cx).replace(['|', '‹', '›'], ""), expected);
    press(cx, keep);
    press(cx, "escape");
    press(cx, "cmd-z");
    assert_eq!(text(cx), before);

    // Cursors at all matches.
    place(cx, "foo", 0, 0, 3);
    press(cx, "cmd-f");
    press(cx, "alt-enter");
    assert!(in_editor(cx));
    assert_eq!(lines(cx).matches('‹').count(), 6);
    // Escape first closes the find box, then it leaves one cursor.
    press(cx, "escape");
    assert_eq!(says(cx), "closed");
    assert_eq!(lines(cx).matches('‹').count(), 6);
    press(cx, "escape");
    assert_eq!(lines(cx).matches('‹').count(), 1);

    // Earlier texts are one key away.
    cx.background_executor()
        .timer(Duration::from_millis(700))
        .await;
    press(cx, "cmd-f");
    write(cx, "row");
    cx.background_executor()
        .timer(Duration::from_millis(700))
        .await;
    press(cx, "up");
    assert_eq!(typed(cx), "foo");
    press(cx, "down");
    assert_eq!(typed(cx), "row");
    // The session keeps them, unless the settings forbid it.
    let kept = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let memory = serde_json::to_value(app.saved_find()).unwrap();
            let length = |field: &str| memory["history"][field].as_array().map_or(0, Vec::len);
            (length("query") > 1, length("replacement") > 0)
        })
    };
    assert_eq!(kept(cx), (true, true));
    set(cx, "editor.find.replaceHistory", json!("never"));
    assert_eq!(kept(cx), (true, false));
    set(cx, "editor.find.history", json!("never"));
    assert_eq!(kept(cx), (false, false));
    set(cx, "editor.find.replaceHistory", json!("workspace"));
    set(cx, "editor.find.history", json!("workspace"));

    // A match by its number, counted from the end.
    run(cx, finder::GO_TO);
    assert!(view.read_with(cx, |app, _| matches!(app.picker, Some(Picker::Match(_)))));
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.query
                .update(cx, |state, cx| state.set_value("-1", w, cx));
            app.filter(cx);
        })
        .unwrap();
    draw(cx, "find-number");
    press(cx, "enter");
    assert_eq!(says(cx), "200 of 200");
    assert!(scroll(cx) > 1000.);

    // Room for the find box above the first line. The text does not move.
    press(cx, "cmd-f");
    press(cx, "escape");
    let reach_top = |cx: &mut AsyncApp| {
        view.update(cx, |app, cx| {
            let editor = editor(app).clone();
            editor.update(cx, |state, cx| state.set_scroll_y_f64(0., cx));
        });
        draw(cx, "");
        draw(cx, "");
    };
    place(cx, "row 9\n", 0, 0, 0);
    reach_top(cx);
    let first = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = editor(app).read(cx);
            f32::from(state.range_to_bounds(&(0..1)).unwrap().top())
        })
    };
    let still = first(cx);
    press(cx, "cmd-f");
    assert!((first(cx) - still).abs() < 1.);
    assert!(scroll(cx) > 10.);
    reach_top(cx);
    draw(cx, "find-room");
    assert!(first(cx) - still > 30.);
    press(cx, "escape");
    assert!((first(cx) - still).abs() < 1.);
    set(cx, "editor.find.addExtraSpaceOnTop", json!(false));
    press(cx, "cmd-f");
    reach_top(cx);
    assert!((first(cx) - still).abs() < 1.);
    press(cx, "escape");
    set(cx, "editor.find.addExtraSpaceOnTop", json!(true));

    // What the box starts with.
    for (value, word, selected) in [
        ("never", "row", "row"),
        ("selection", "row", "bar"),
        ("always", "foobar", "bar"),
    ] {
        place(cx, "row 9\n", 0, 0, 3);
        press(cx, "cmd-f");
        write(cx, "row");
        press(cx, "escape");
        set(
            cx,
            "editor.find.seedSearchStringFromSelection",
            json!(value),
        );
        place(cx, "foobar", 0, 1, 1);
        press(cx, "cmd-f");
        assert_eq!(typed(cx), word, "{value}");
        write(cx, "row");
        press(cx, "escape");
        place(cx, "bar", 0, 0, 3);
        press(cx, "cmd-f");
        assert_eq!(typed(cx), selected, "{value}");
        press(cx, "escape");
    }

    // Typing marks the matches without a move, or waits for Enter.
    set(cx, "editor.find.cursorMoveOnType", json!(false));
    place(cx, "let", 0, 0, 0);
    press(cx, "cmd-f");
    write(cx, "foo");
    assert_eq!(says(cx), "2 of 6");
    assert!(lines(cx).contains("\n|let Foo"));
    press(cx, "enter");
    assert!(lines(cx).contains("\nlet ‹Foo›"));
    set(cx, "editor.find.cursorMoveOnType", json!(true));
    set(cx, "editor.find.findOnType", json!(false));
    press(cx, "cmd-a");
    write(cx, "row");
    assert_eq!(says(cx), "3 of 6");
    press(cx, "enter");
    assert_eq!(says(cx), "2 of 200");
    set(cx, "editor.find.findOnType", json!(true));
    // Enter can close the box.
    set(cx, "editor.find.closeOnResult", json!(true));
    press(cx, "enter");
    assert_eq!(says(cx), "closed");
    assert!(in_editor(cx));
    set(cx, "editor.find.closeOnResult", json!(false));

    // Several selected lines can limit the search.
    set(cx, "editor.find.autoFindInSelection", json!("multiline"));
    place(cx, "let Foo", 0, 0, 30);
    press(cx, "cmd-f");
    write(cx, "foo");
    assert_eq!(says(cx), "1 of 2");
    press(cx, "escape");
    place(cx, "foo", 0, 0, 3);
    press(cx, "cmd-f");
    assert_eq!(says(cx), "1 of 6");
    set(cx, "editor.find.autoFindInSelection", json!("never"));

    // Marks follow an edit. The box stays open for the next file.
    place(cx, "row 3\n", 0, 0, 0);
    write(cx, "foo");
    wait_for!(|app: &Workbench, cx: &App| label(app, cx) == "7 of 7");
    while text(cx) != before {
        press(cx, "cmd-z");
    }
    wait_for!(|app: &Workbench, cx: &App| label(app, cx) == "6 of 6");
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| assert!(app.open_file(&path, None, w, cx)))
            .unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    open(cx, "other.txt");
    draw(cx, "find-other");
    assert_eq!(says(cx), "? of 2");
    press(cx, "f3");
    assert_eq!(says(cx), "1 of 2");
    // An editor without a file has the same box.
    run(cx, "new");
    wait_for!(|app: &Workbench, _: &App| app.active_path().is_none());
    write_in(view, cx, "foo Foo");
    wait_for!(|app: &Workbench, cx: &App| label(app, cx) == "2 of 2");
    // An expression that never ends must not replace only a part.
    let many = "a".repeat(60);
    write_in(view, cx, &many);
    press(cx, "cmd-f");
    press(cx, regex);
    write(cx, "(?=a)(a+)+b");
    press(cx, replace_all);
    view.read_with(cx, |app, _| {
        assert!(
            app.toast
                .as_ref()
                .is_some_and(|(_, text)| text == finder::SLOW)
        );
    });
    assert_eq!(text(cx), many);
    press(cx, regex);
    press(cx, "cmd-a");
    write(cx, "foo");
    write_in(view, cx, "");
    run(cx, "close");
    open(cx, "main.txt");
    assert_eq!(says(cx), "6 of 6");
    press(cx, "escape");

    // Extensions can say what to look for and how.
    view.read_with(cx, |app, _| app.execute("find.rows"));
    wait_for!(|app: &Workbench, cx: &App| label(app, cx).ends_with(" of 10"));
    draw(cx, "find-extension");
    let (options, second) = view.read_with(cx, |app, cx| {
        let finder = widget(app, cx).unwrap();
        (finder.options, finder.replacing)
    });
    assert!(options.regex && options.case && !options.word && second);
    press(cx, case);
    press(cx, regex);
    press(cx, "escape");

    // The keys of the options also work without the box, which then shows them.
    press(cx, word);
    draw(cx, "find-flash");
    let flash = |app: &Workbench, cx: &App| {
        let finder = finder::of(editor(app).entity_id(), cx).unwrap();
        finder.read(cx).flash.is_some()
    };
    assert!(view.read_with(cx, flash));
    press(cx, word);

    // Each group has its own box. A narrow one leaves parts of it out.
    let light = theme::builtins().into_iter().find(|t| t.kind == "light");
    set(cx, "workbench.colorTheme", json!(light.unwrap().id));
    run(cx, "split");
    wait_for!(|app: &Workbench, _: &App| app.groups.len() == 2);
    place(cx, "foo", 0, 0, 3);
    press(cx, replace);
    draw(cx, "find-narrow");
    assert_eq!(says(cx), "1 of 6");
    press(cx, "shift-tab");
    press(cx, "enter");
    assert_eq!(says(cx), "2 of 6");
    assert!(view.read_with(cx, |app, cx| {
        let shown = (0..2).filter_map(|group| app.tabs[app.groups.selected(group)?].editor());
        let mut finders = shown.filter_map(|editor| finder::of(editor.entity_id(), cx));
        finders.any(|finder| !finder.read(cx).visible)
    }));
    press(cx, "escape");
    run(cx, "close");
    wait_for!(|app: &Workbench, _: &App| app.groups.len() == 1);
    let dark = theme::builtins().into_iter().find(|t| t.kind == "dark");
    set(cx, "workbench.colorTheme", json!(dark.unwrap().id));

    // A separate window has its own box.
    place(cx, "foo", 0, 0, 3);
    run(cx, auxiliary::MOVE);
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    let there = |cx: &mut AsyncApp, name: &'static str| {
        window
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_keystroke(keystroke(name, cx), cx);
            })
            .unwrap();
        window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    };
    window
        .update(cx, |_, w, cx| {
            input.update(cx, |state, cx| {
                state.set_selections(vec![(0..3, false)], cx);
            });
            w.focus(&input.focus_handle(cx), cx);
        })
        .unwrap();
    let own = |cx: &mut AsyncApp| {
        input.read_with(cx, |state, cx| {
            let id = input.entity_id();
            let finder = finder::of(id, cx).unwrap();
            let label = finder.read(cx).label().0;
            (label, shown(state).lines().next().unwrap().to_owned())
        })
    };
    there(cx, "cmd-f");
    assert_eq!(own(cx), ("1 of 6".into(), "‹foo› bar foobar".into()));
    there(cx, "enter");
    window
        .update(cx, |_, w, cx| {
            w.draw(cx).clear(cx);
            let image = w.render_to_image().unwrap();
            image.save("target/smoke/find-window.png").unwrap();
        })
        .unwrap();
    assert_eq!(own(cx), ("2 of 6".into(), "foo bar ‹foo›bar".into()));
    there(cx, replace);
    for name in ["d", "o", "g", "enter"] {
        there(cx, name);
    }
    assert_eq!(own(cx).1, "foo bar dogbar");
    there(cx, "escape");
    there(cx, "cmd-z");
    assert_eq!(own(cx).1.replace(['|', '‹', '›'], ""), "foo bar foobar");

    // The count tells that not every match has a mark.
    window
        .update(cx, |_, w, cx| {
            input.update(cx, |state, cx| {
                state.set_selections(vec![(0..state.text().len(), false)], cx);
                state.replace("foo\n".repeat(20_000), w, cx);
                state.set_selections(vec![(0..3, false)], cx);
            });
        })
        .unwrap();
    there(cx, "cmd-f");
    let limit = |cx: &mut AsyncApp| {
        input.read_with(cx, |_, cx| {
            finder::of(input.entity_id(), cx).unwrap().read(cx).limit()
        })
    };
    assert_eq!(own(cx).0, "1 of 19999+");
    assert!(
        limit(cx)
            .unwrap()
            .starts_with("Only the first 19999 results")
    );

    println!(
        "Verified the find box of an editor: options, regular expressions, replacing, find in selection, history, settings, extensions, other files and a separate window."
    );
}

/// Replace the whole text of the editor.
fn write_in(view: &Entity<Workbench>, cx: &mut AsyncApp, text: &str) {
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            editor(app).clone().update(cx, |state, cx| {
                state.set_selections(vec![(0..state.text().len(), false)], cx);
                state.replace(text.to_owned(), w, cx);
            });
        })
        .unwrap();
}
