//! Boxes around characters that look like others or have no shape, their
//! settings, what a hover says, the list of choices and the bar.
use super::{pairs_probe::*, *};
use gpui::AsyncApp;
use lookalikes::Marks;
use std::ops::Range;

const SOURCE: &str = "const \u{430}dmin = \"\u{430}\"; // \u{430} b
let zero\u{200b}width = `${\u{43e}}`;
let space =\u{a0}1;
const \u{43a}\u{440}\u{430}\u{439} = \"\u{442}\u{430}\u{439}\u{43d}\u{430}\";
";

pub(super) fn launch(root: &Path) -> Launch {
    let launch = pairs_probe::launch(root);
    fs::write(root.with_file_name("pairs").join("main.js"), SOURCE).unwrap();
    launch
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    let base = root.with_file_name("pairs");
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        let name = format!("editor.{name}");
        view.update(cx, |app, cx| {
            app.write_preference(false, &name, value, cx).unwrap();
        });
        draw(cx, "");
    };
    let marks = |app: &Workbench, target: &Entity<EditorState>| -> Option<Entity<Marks>> {
        app.lookalikes.of(target.entity_id()).cloned()
    };
    let boxes = |app: &Workbench, target: &Entity<EditorState>, cx: &App| -> Vec<Range<usize>> {
        marks(app, target).map_or(vec![], |marks| marks.read(cx).boxes(cx))
    };
    // Wait for these characters to be the ones with a box.
    macro_rules! expect {
        ($target:expr, $letters:expr) => {{
            let (target, letters): (&Entity<EditorState>, &str) = ($target, $letters);
            draw(cx, "");
            wait_for!(|app: &Workbench, cx: &App| {
                let text = target.read(cx).text().to_string();
                let boxes = boxes(app, target, cx);
                let found: String = boxes
                    .into_iter()
                    .map(|range| text[range].to_owned())
                    .collect();
                found == letters
            });
        }};
    }
    let picked = |app: &Workbench| -> Vec<String> {
        app.choices
            .iter()
            .map(|choice| choice.title.clone())
            .collect()
    };
    let replace = |cx: &mut AsyncApp, target: &Entity<EditorState>, text: String| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                target.update(cx, |state, cx| state.replace_all(text, w, cx));
            })
            .unwrap();
        draw(cx, "");
    };

    wait_for!(|app: &Workbench, _: &App| !app.tabs.is_empty() && app.is_loaded("fixture.pairs"));
    // The machine that runs this could be a Russian one.
    view.update(cx, |app, cx| {
        assert!(!app.lookalikes.locale.is_empty());
        app.lookalikes.locale = "en".into();
        cx.notify();
    });
    let target = view.read_with(cx, |app, _| editor(app).clone());
    let usual = "\u{430}\u{430}\u{200b}\u{43e}\u{a0}";
    expect!(&target, usual);
    draw(cx, "lookalikes");

    // What a hover says.
    let notes = |cx: &mut AsyncApp, at: usize| {
        view.read_with(cx, |app, cx| {
            let notes = app.letter_notes(target.entity_id(), &(at..at), cx);
            notes.into_iter().map(|note| note.text).collect::<Vec<_>>()
        })
    };
    let odd = notes(cx, 6);
    assert_eq!(odd.len(), 1);
    assert!(odd[0].contains("`U+0430`") && odd[0].contains("ASCII character `U+0061`"));
    let hidden = SOURCE.find('\u{200b}').unwrap();
    assert_eq!(notes(cx, hidden), ["The character `U+200b` is invisible."]);
    assert!(notes(cx, 1).is_empty());

    // Boxes stay with their characters while typing, new ones come later.
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            w.focus(&target.focus_handle(cx), cx);
            target.update(cx, |state, cx| {
                state.set_selections(vec![(0..0, false)], cx);
            });
        })
        .unwrap();
    key(cx, "x");
    let moved = view.read_with(cx, |app, cx| boxes(app, &target, cx));
    assert_eq!(moved[0], 7..9);
    key(cx, "cmd-z");
    expect!(&target, usual);

    // The list that the link of a hover opens. An extension can open it, too.
    let choose = |cx: &mut AsyncApp, args: Value| {
        view.read_with(cx, |app, _| {
            let id = "editor.action.unicodeHighlight.showExcludeOptions";
            app.send(json!({"type":"command","id":id,"args":[args]}));
        });
    };
    choose(cx, json!({"codePoint":0x430,"inString":true}));
    wait_for!(|app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Lookalikes(_))));
    draw(cx, "lookalikes-choices");
    let titles = view.read_with(cx, |app, _| picked(app));
    assert_eq!(titles.len(), 4, "{titles:?}");
    assert!(titles[0].contains("\"ru\"") && titles[1].contains("Exclude U+0430"));
    assert!(titles[2].ends_with("in strings") && titles[3].ends_with("ambiguous characters"));
    let take = |cx: &mut AsyncApp, index| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.choose(index, w, cx))
            .unwrap();
        draw(cx, "");
    };
    take(cx, 0);
    expect!(&target, "\u{200b}\u{a0}");
    let user = view.read_with(cx, |app, _| app.settings.user.clone());
    assert_eq!(
        user["editor.unicodeHighlight.allowedLocales"],
        json!({"ru": true})
    );
    set(cx, "unicodeHighlight.allowedLocales", json!({}));
    expect!(&target, usual);
    // Without a character it is the one at the cursor.
    target.update(cx, |state, cx| {
        state.set_selections(vec![(hidden..hidden, false)], cx);
    });
    choose(cx, Value::Null);
    wait_for!(|app: &Workbench, _: &App| matches!(app.picker, Some(Picker::Lookalikes(_))));
    let titles = view.read_with(cx, |app, _| picked(app));
    assert!(
        titles[0].contains("U+200b (invisible character)"),
        "{titles:?}"
    );
    take(cx, 0);
    expect!(&target, "\u{430}\u{430}\u{43e}\u{a0}");

    // Settings, also for one language.
    set(cx, "unicodeHighlight.includeComments", json!(true));
    expect!(&target, "\u{430}\u{430}\u{430}\u{43e}\u{a0}");
    set(cx, "unicodeHighlight.includeStrings", json!(false));
    expect!(&target, "\u{430}\u{430}\u{43e}\u{a0}");
    view.update(cx, |app, cx| {
        let own = json!({"editor.unicodeHighlight.ambiguousCharacters": false});
        app.write_preference(false, "[javascript]", own, cx)
            .unwrap();
    });
    expect!(&target, "\u{a0}");
    set(cx, "unicodeHighlight.nonBasicASCII", json!(true));
    expect!(
        &target,
        "\u{430}\u{430}\u{43e}\u{a0}\u{43a}\u{440}\u{430}\u{439}"
    );
    view.update(cx, |app, cx| {
        app.write_preference(false, "[javascript]", json!({}), cx)
            .unwrap();
    });
    for (name, value) in [
        ("nonBasicASCII", json!("inUntrustedWorkspace")),
        ("includeComments", json!("inUntrustedWorkspace")),
        ("includeStrings", json!(true)),
        ("allowedCharacters", json!({})),
    ] {
        set(cx, &format!("unicodeHighlight.{name}"), value);
    }
    expect!(&target, usual);
    let trust = |cx: &mut AsyncApp, trusted| {
        view.update(cx, |app, cx| {
            app.trust.trusted = trusted;
            cx.notify();
        });
    };
    trust(cx, false);
    let all: String = SOURCE.chars().filter(|c| !c.is_ascii()).collect();
    expect!(&target, &all);
    trust(cx, true);
    expect!(&target, usual);
    for (id, key, left) in [
        (
            "OfInvisibleCharacters",
            "invisibleCharacters",
            // The last one also looks like a space.
            "\u{430}\u{430}\u{43e}\u{a0}",
        ),
        ("InStrings", "includeStrings", "\u{430}\u{43e}\u{a0}"),
    ] {
        let id = format!("editor.action.unicodeHighlight.disableHighlighting{id}");
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":id,"args":[]}));
        });
        let key = format!("editor.unicodeHighlight.{key}");
        wait_for!(|app: &Workbench, _: &App| app.settings.user[&key] == false);
        expect!(&target, left);
    }
    set(cx, "unicodeHighlight.invisibleCharacters", json!(true));
    set(cx, "unicodeHighlight.includeStrings", json!(true));
    expect!(&target, usual);

    // Too many of them get a bar, which goes away for good or for a while.
    set(cx, "minimap.enabled", json!(false));
    let crowded = "let \u{430}b;\n".repeat(1001);
    replace(cx, &target, crowded);
    let crowd = |app: &Workbench, cx: &App| marks(app, &target).unwrap().read(cx).crowd();
    let top =
        |cx: &mut AsyncApp| target.read_with(cx, |state, _| f32::from(state.input_bounds().top()));
    let plain = top(cx);
    wait_for!(|app: &Workbench, cx: &App| crowd(app, cx).is_some());
    draw(cx, "lookalikes-bar");
    expect!(&target, "");
    assert!((top(cx) - plain - 26.).abs() < 1.);
    let bounds = target.read_with(cx, |state, _| state.input_bounds());
    let bar = plain + 13.;
    click(cx, f32::from(bounds.right()) - 18., bar);
    assert!(view.read_with(cx, |app, cx| crowd(app, cx).is_none()));
    draw(cx, "");
    assert!((top(cx) - plain).abs() < 1.);
    // It comes back with the document.
    let open = |cx: &mut AsyncApp, name: &str| {
        let path = base.join(name);
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
        draw(cx, "");
    };
    open(cx, "main.rs");
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("main.rs")));
    draw(cx, "");
    assert!(view.read_with(cx, |app, cx| crowd(app, cx).is_some()));
    open(cx, "main.js");
    draw(cx, "");
    click(cx, f32::from(bounds.left()) + 400., bar);
    wait_for!(|app: &Workbench, cx: &App| crowd(app, cx).is_none());
    let user = view.read_with(cx, |app, _| app.settings.user.clone());
    assert_eq!(user["editor.unicodeHighlight.ambiguousCharacters"], false);
    set(cx, "unicodeHighlight.ambiguousCharacters", json!(true));

    // A separate window and a cell have the same boxes.
    replace(cx, &target, SOURCE.into());
    expect!(&target, usual);
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(auxiliary::MOVE), w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    let show = |cx: &mut AsyncApp| {
        window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    };
    show(cx);
    expect!(&input, usual);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(auxiliary::RESTORE), w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_none());
    let cell = |app: &Workbench| match app.tabs.get(app.active) {
        Some(Tab::Notebook(book)) => book.code().next().map(|(editor, _)| editor.clone()),
        _ => None,
    };
    let path = base.join("book.cells");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| cell(app).is_some());
    draw(cx, "");
    let cell = view.read_with(cx, |app, _| cell(app).unwrap());
    replace(cx, &cell, "let \u{430}b; // \u{430}".into());
    expect!(&cell, "\u{430}");
    println!(
        "Verified boxes around lookalike and invisible characters in every kind of editor, their settings, hover texts, the list of choices, the commands and the bar for many of them."
    );
}
