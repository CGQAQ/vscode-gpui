//! Text from input methods at every cursor, in selections and snippets, with
//! synthetic events.
use super::{pairs_probe::*, *};
use gpui::{AsyncApp, InputHandler};
use gpui_kit::component::input::EditorState;

/// Let an input method show some texts and end with another one.
pub(super) fn compose(
    window: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    editor: &Entity<EditorState>,
    shown: &[&'static str],
    end: Option<&'static str>,
) {
    let steps = shown.iter().map(|text| (true, Some(*text)));
    for (is_preview, text) in steps.chain([(false, end)]) {
        window
            .update(cx, |_, w, cx| {
                let mut input = typing::interceptor(editor, view.downgrade(), Default::default());
                match (is_preview, text) {
                    (true, Some(text)) => {
                        input.replace_and_mark_text_in_range(None, text, None, w, cx)
                    }
                    (_, Some(text)) => input.replace_text_in_range(None, text, w, cx),
                    _ => input.unmark_text(w, cx),
                }
            })
            .unwrap();
        window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    }
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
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
    let write = |cx: &mut AsyncApp, target: &Entity<EditorState>, marked: &str| {
        let (text, ranges) = parse(marked);
        handle
            .update(cx, |_, w, cx| {
                target.update(cx, |state, cx| {
                    state.replace_all(text, w, cx);
                    state.set_selections(ranges, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let look = |cx: &mut AsyncApp, target: &Entity<EditorState>| {
        target.read_with(cx, |state, _| shown(state))
    };
    let focus = |cx: &mut AsyncApp, target: &Entity<EditorState>| {
        handle
            .update(cx, |_, w, cx| w.focus(&target.focus_handle(cx), cx))
            .unwrap();
        draw(cx, "");
    };
    wait_for!(|app: &Workbench, _: &App| app.active_path().is_some());
    let file = view.read_with(cx, |app, _| editor(app).clone());
    focus(cx, &file);

    // While a word is not finished, it stands at one cursor.
    write(cx, &file, "a|\nb|");
    handle
        .update(cx, |_, w, cx| {
            let mut input = typing::interceptor(&file, view.downgrade(), Default::default());
            input.replace_and_mark_text_in_range(None, "に", None, w, cx);
        })
        .unwrap();
    draw(cx, "composing-preview");
    assert!(file.read_with(cx, |state, _| state.is_composing()));
    assert_eq!(look(cx, &file), "aに|\nb");
    compose(handle, view, cx, &file, &["にほ"], Some("日本"));
    draw(cx, "composing-done");

    let (one, all) = ("日", "日本");
    for (before, shown, end, after) in [
        // Every cursor and selection gets the text.
        ("a|\nb|", &["n", "に"][..], Some(all), "a日本|\nb日本|"),
        ("‹ab›c\n‹ab›d", &["n"], Some(one), "日|c\n日|d"),
        ("‹a\nb›c", &["n", "に"], Some(one), "日|c"),
        // The method can also end without saying with what.
        ("a|\nb|", &["´"], None, "a´|\nb´|"),
        // Nothing comes of it.
        ("a|\nb|", &["n", ""], None, "a|\nb|"),
        ("‹ab›c\nd|", &["n", ""], None, "‹ab›c\nd|"),
        // Half of a pair gets the other half.
        ("x |\ny |", &["´"], Some("'"), "x '|'\ny '|'"),
    ] {
        write(cx, &file, before);
        compose(handle, view, cx, &file, shown, end);
        assert_eq!(look(cx, &file), after, "{before:?}");
        if after != before {
            key(cx, "cmd-z");
            assert_eq!(look(cx, &file), before, "{before:?} undone");
        }
    }
    // One word after the other, as one line of a language without spaces.
    write(cx, &file, "|\n|");
    for _ in 0..2 {
        compose(handle, view, cx, &file, &["ni"], Some(one));
    }
    assert_eq!(look(cx, &file), "日日|\n日日|");

    // The fields of a snippet change together.
    write(cx, &file, "|");
    handle
        .update(cx, |_, w, cx| {
            view.update(cx, |app, cx| {
                let stops = json!([
                    {"index": 1, "start": 1, "end": 1},
                    {"index": 1, "start": 4, "end": 4},
                    {"index": 0, "start": 5, "end": 5},
                ]);
                let stops = serde_json::from_value(stops).unwrap();
                assert!(app.insert_suggestion("<></>".into(), None, stops, w, cx));
            });
        })
        .unwrap();
    draw(cx, "");
    assert_eq!(look(cx, &file), "<|></|>");
    compose(handle, view, cx, &file, &["n", "に"], Some(all));
    assert_eq!(look(cx, &file), "<日本|></日本|>");
    compose(handle, view, cx, &file, &["e"], Some("é"));
    key(cx, "tab");
    assert_eq!(look(cx, &file), "<日本é></日本é>|");

    // Overtype mode replaces as many letters.
    let overtype = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(typing::OVERTYPE), w, cx))
            .unwrap();
    };
    overtype(cx);
    write(cx, &file, "|abc\n|def");
    compose(handle, view, cx, &file, &["n"], Some(all));
    assert_eq!(look(cx, &file), "日本|c\n日本|f");
    overtype(cx);

    // A separate window and a cell of a notebook.
    write(cx, &file, "a|\nb|");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(auxiliary::MOVE), w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    input.update(cx, |state, cx| {
        state.set_selections(vec![(1..1, false), (3..3, false)], cx)
    });
    compose(window, view, cx, &input, &["n", "に"], Some(one));
    assert_eq!(look(cx, &input), "a日|\nb日|");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(auxiliary::RESTORE), w, cx)
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.text_window().is_none());
    draw(cx, "");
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
    focus(cx, &cell);
    write(cx, &cell, "a|\n‹b›");
    compose(handle, view, cx, &cell, &["n", "に"], Some(one));
    assert_eq!(look(cx, &cell), "a日|\n日|");
    println!(
        "Verified text from input methods at every cursor, in selections, pairs, snippets, overtype mode, separate windows and notebook cells."
    );
}
