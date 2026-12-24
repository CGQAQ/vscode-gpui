//! Lists, text fields, dialogs and messages of extensions: what they show,
//! and what the extension hears in which order.
use super::*;
use gpui::AsyncApp;

/// What the extension reported, oldest first.
fn reports(app: &Workbench) -> Vec<&str> {
    let known = ["[", "\"", "null"];
    let texts = app.notices.list.items().iter();
    let mut texts: Vec<_> = texts
        .map(|item| item.text.shown.as_str())
        .filter(|text| known.iter().any(|start| text.starts_with(start)))
        .collect();
    texts.reverse();
    texts
}

fn titles(app: &Workbench) -> Vec<&str> {
    let titles = app.choices.iter().map(|choice| choice.title.as_str());
    titles.collect()
}

fn message(app: &Workbench) -> Option<&str> {
    let input = app.picker.as_ref()?.input()?;
    Some(&input.validation.as_ref()?.message)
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
    let close = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("notifications.clearAll"), w, cx)
            })
            .unwrap();
    };
    let open = |cx: &mut AsyncApp, id: &str| {
        close(cx);
        view.read_with(cx, |app, _| app.execute(&format!("quick.{id}")));
    };
    let write = |cx: &mut AsyncApp, text: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.query.update(cx, |query, cx| {
                    query.set_value("", w, cx);
                    query.replace(text.to_owned(), w, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    wait_for!(|app: &Workbench, _: &App| app.is_loaded("gpui.quick-input-test"));

    // Icons of every kind, buttons in three places and a prompt with a link.
    open(cx, "testLooks");
    wait_for!(|app: &Workbench, _: &App| app.choices.len() == 5);
    draw(cx, "extension-list");
    key(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none());

    // What is typed and what the extension sets are told once, in this order.
    open(cx, "testValue");
    wait_for!(|app: &Workbench, _: &App| reports(app).len() == 4);
    view.read_with(cx, |app, _| {
        let wanted = [
            r#"["value","a"]"#,
            r#"["active","A"]"#,
            r#"["active"]"#,
            r#"["value","b"]"#,
        ];
        assert_eq!(reports(app), wanted);
        assert!(app.choices.is_empty());
    });
    key(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_none());

    // A list that waits for its rows moves a line after a moment.
    open(cx, "testLate");
    wait_for!(|app: &Workbench, _: &App| {
        let input = app.picker.as_ref().and_then(Picker::input);
        input.is_some_and(|input| input.is_slow())
    });
    draw(cx, "extension-list-busy");
    view.read_with(cx, |app, _| app.execute("quick.late"));
    wait_for!(|app: &Workbench, _: &App| titles(app) == ["A", "B"]);
    view.read_with(cx, |app, _| {
        // In lists with boxes, the first key goes to the first row.
        assert_eq!(app.selected, 2);
        let input = app.picker.as_ref().and_then(Picker::input).unwrap();
        assert!(!input.is_slow());
    });
    key(cx, "down");
    key(cx, "up");
    view.read_with(cx, |app, _| assert_eq!(app.selected, 0));
    key(cx, "down");
    key(cx, "down");
    view.read_with(cx, |app, _| assert_eq!(app.selected, 1));
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| reports(app) == [r#"["B"]"#]);

    // A mistake keeps the field open, a warning doesn't.
    open(cx, "testInput");
    wait_for!(|app: &Workbench, _: &App| app.picker.is_some());
    draw(cx, "extension-field");
    // The first text is checked, but nobody has to know before Enter.
    view.read_with(cx, |app, _| assert_eq!(message(app), None));
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| message(app) == Some("Name already taken"));
    draw(cx, "extension-field-error");
    write(cx, "warn");
    wait_for!(|app: &Workbench, _: &App| message(app) == Some("Check spelling"));
    draw(cx, "extension-field-warning");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| reports(app).len() == 1);
    view.read_with(cx, |app, _| {
        assert!(app.picker.is_none());
        assert!(reports(app)[0].starts_with(r#"["warn","#));
    });

    // Dialogs of the system know only files. This is a list in its place.
    open(cx, "testOpen");
    wait_for!(|app: &Workbench, _: &App| titles(app) == ["..", "inner", "b.txt"]);
    draw(cx, "extension-dialog");
    // Enter takes what is written until somebody goes to a row.
    wait_for!(|app: &Workbench, _: &App| app.selected == 3);
    let typed = |app: &Workbench, cx: &App| app.query.read(cx).value().to_string();
    write(cx, "/top/in");
    wait_for!(|app: &Workbench, _: &App| app.selected == 1);
    key(cx, "enter");
    wait_for!(|app: &Workbench, cx: &App| typed(app, cx) == "/top/inner/"
        && titles(app) == ["..", "note.txt"]);
    write(cx, "/top/b.txt");
    wait_for!(
        |app: &Workbench, _: &App| titles(app) == ["..", "inner", "b.txt"] && app.selected == 2
    );
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| reports(app) == [r#"["quickfs:/top/b.txt"]"#]);
    view.read_with(cx, |app, _| assert!(app.picker.is_none()));

    // The extension waits until somebody closes its message.
    open(cx, "testMessage");
    let shown = |app: &Workbench| {
        let mut items = app.notices.list.items().iter();
        items.any(|item| item.text.shown == "Read this")
    };
    wait_for!(|app: &Workbench, _: &App| shown(app));
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    view.read_with(cx, |app, _| assert_eq!(reports(app), Vec::<&str>::new()));
    close(cx);
    wait_for!(|app: &Workbench, _: &App| reports(app) == [r#""closed""#]);
    println!(
        "Verified lists of extensions: icons, buttons, late rows, the order of events, messages below a field, folders of another file system, and a message that somebody closes."
    );
}
