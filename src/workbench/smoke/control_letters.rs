//! Labels for characters without a shape in files, a separate window and
//! cells, while typing, and with the setting and its command.
use super::{pairs_probe::*, *};
use gpui::AsyncApp;

const SOURCE: &str = "let red = \"\u{1b}[31mred\u{1b}[0m\";
let level = \"user\u{202e} \u{2066}// admin\u{2069} \u{2066}\";
let a = \"\u{8}\u{7f}\tb\";
let plain = 1;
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
) {
    let base = root.with_file_name("pairs");
    // Wait for these labels and the boxes that color them.
    macro_rules! expect {
        ($target:expr, $labels:expr) => {{
            let (target, labels): (&Entity<EditorState>, &[&str]) = ($target, $labels);
            draw(cx, "");
            let id = target.entity_id();
            wait_until!(view, cx, |app: &Workbench, _: &App| {
                app.control_letters.labels(id) == labels
                    && app.control_letters.is_shown(id) != labels.is_empty()
            });
            // The editor makes room for them.
            wait_until!(view, cx, |_: &Workbench, cx: &App| {
                target.read(cx).lsp().inlay_hint_provider.is_some()
            });
            draw(cx, "");
        }};
    }
    let write = |cx: &mut AsyncApp, key: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, key, value, cx).unwrap();
        });
        draw(cx, "");
    };
    let width = |cx: &mut AsyncApp, target: &Entity<EditorState>, at: usize| {
        target.read_with(cx, |state, _| {
            let letter = state.range_to_bounds(&(at..at + 1)).unwrap();
            f32::from(letter.size.width)
        })
    };
    wait_until!(view, cx, |app: &Workbench, _: &App| {
        !app.tabs.is_empty() && app.is_loaded("fixture.pairs")
    });
    let target = view.read_with(cx, |app, _| editor(app).clone());
    let all = [
        "␛", "␛", "[U+202E]", "[U+2066]", "[U+2069]", "[U+2066]", "␈", "␡",
    ];
    expect!(&target, &all);
    let plain = width(cx, &target, 0);
    let mark = SOURCE.find('\u{1b}').unwrap();
    for _ in 0..40 {
        if width(cx, &target, mark) > plain * 0.9 {
            break;
        }
        cx.background_executor()
            .timer(std::time::Duration::from_millis(50))
            .await;
        draw(cx, "");
    }
    let room = width(cx, &target, mark);
    assert!(room > plain * 0.9, "{room} {plain}");
    // The cursor in front of a label stays visible.
    let place = |cx: &mut AsyncApp, at: usize| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.focus(&target.focus_handle(cx), cx);
                target.update(cx, |state, cx| {
                    state.set_selections(vec![(at..at, false)], cx);
                });
            })
            .unwrap();
    };
    write(cx, "editor.cursorBlinking", json!("solid"));
    write(cx, "editor.cursorWidth", json!(3));
    place(cx, mark);
    draw(cx, "control-letters");

    // They move with the text, and a new one has a label, too.
    place(cx, 0);
    key(cx, "x");
    expect!(&target, &all);
    assert!(width(cx, &target, mark + 1) > plain * 0.9);
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            target.update(cx, |state, cx| state.insert("\0", w, cx));
        })
        .unwrap();
    let mut more = vec!["␀"];
    more.extend(all);
    expect!(&target, &more);
    key(cx, "backspace");
    key(cx, "backspace");
    expect!(&target, &all);

    // The setting, its command, and a value for one language.
    let toggle = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":control_letters::TOGGLE,"args":[]}));
        });
    };
    toggle(cx);
    wait_until!(view, cx, |app: &Workbench, _: &App| app.settings.user
        [control_letters::KEY]
        == false);
    expect!(&target, &[]);
    draw(cx, "control-letters-off");
    toggle(cx);
    wait_until!(view, cx, |app: &Workbench, _: &App| app.settings.user
        [control_letters::KEY]
        == true);
    expect!(&target, &all);
    write(cx, "[javascript]", json!({control_letters::KEY: false}));
    expect!(&target, &[]);
    write(cx, "[javascript]", json!({}));
    expect!(&target, &all);

    // A separate window and a cell.
    view.downgrade()
        .update_in(cx, |app, w, cx| app.command(&Cmd(auxiliary::MOVE), w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .text_window()
        .is_some());
    let (window, input) = view.read_with(cx, |app, _| app.text_window().unwrap());
    window.update(cx, |_, w, cx| w.draw(cx).clear(cx)).unwrap();
    expect!(&input, &all);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.command(&Cmd(auxiliary::RESTORE), w, cx)
        })
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| app
        .text_window()
        .is_none());
    let cell = |app: &Workbench| match app.tabs.get(app.active) {
        Some(Tab::Notebook(book)) => book.code().next().map(|(editor, _)| editor.clone()),
        _ => None,
    };
    let path = base.join("book.cells");
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_until!(view, cx, |app: &Workbench, _: &App| cell(app).is_some());
    draw(cx, "");
    let cell = view.read_with(cx, |app, _| cell(app).unwrap());
    view.downgrade()
        .update_in(cx, |_, w, cx| {
            cell.update(cx, |state, cx| {
                state.replace_all("print('\u{7}')", w, cx);
            });
        })
        .unwrap();
    expect!(&cell, &["␇"]);
    draw(cx, "control-letters-cell");
    println!(
        "Verified labels of control characters in files, a separate window and cells, while typing, with the setting, its command and a value for one language."
    );
}
