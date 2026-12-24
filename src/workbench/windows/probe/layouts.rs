//! Named layouts: a window makes them, and another one uses and changes them.
//! Then the pages of the Help menu that open in the window.
use super::*;
use crate::workbench::arrangement::named;
use crate::workbench::view_locations::{Builtin, Shown, Side};
use crate::workbench::{groups::Layout as Grid, help, panel_position, zen};

const NAMES: &str = "workbench.namedLayouts.enabled";

/// Type into the list or the box, and press Enter.
fn answer(cx: &mut AsyncApp, item: &Item, text: &str) {
    with(cx, item, |app, w, cx| {
        assert!(matches!(app.picker, Some(Picker::Layouts(_))));
        app.query
            .update(cx, |query, cx| query.set_value(text.to_owned(), w, cx));
        app.query_changed(w, cx);
    });
    draw(cx, item, "");
    let enter = gpui::Keystroke::parse("enter").unwrap();
    item.0
        .update(cx, |_, w, cx| w.dispatch_keystroke(enter, cx))
        .unwrap();
    draw(cx, item, "");
}

fn rows(cx: &mut AsyncApp, item: &Item) -> Vec<(String, String)> {
    item.1.read_with(cx, |app, _| {
        let rows = app.choices.iter();
        rows.map(|row| (row.title.to_string(), row.detail.to_string()))
            .collect()
    })
}

fn active(cx: &mut AsyncApp, item: &Item) -> bool {
    item.1
        .read_with(cx, |app, _| app.active_named_layout() != "default")
}

/// What the window looks like, in short.
#[derive(Debug, PartialEq)]
struct Look {
    open: [bool; 3],
    side: f32,
    shown: Option<Shown>,
    panel: Option<Shown>,
    position: panel_position::Position,
    groups: usize,
}

fn look(cx: &mut AsyncApp, item: &Item) -> Look {
    item.1.read_with(cx, |app, _| Look {
        open: Side::ALL.map(|side| app.side_open(side)),
        side: app.sidebar_width,
        shown: app.shown_in(Side::Primary),
        panel: app.shown_in(Side::Panel),
        position: app.panel_position(),
        groups: app.groups.len(),
    })
}

fn offered(cx: &mut AsyncApp, item: &Item) -> Vec<&'static str> {
    item.1.read_with(cx, |app, cx| {
        let all = COMMANDS.iter().filter(|(id, ..)| named::handles(id));
        all.filter(|(id, title, _)| app.palette_title(id, title, cx).is_some())
            .map(|(id, ..)| *id)
            .collect()
    })
}

pub(super) async fn exercise(tmp: &Path, cx: &mut AsyncApp) {
    let base = workspace::canonicalize(tmp).unwrap();
    let folders = ["one", "two"].map(|name| base.join(name));
    for folder in &folders {
        fs::create_dir(folder).unwrap();
        fs::write(folder.join("a.txt"), "text\n").unwrap();
    }
    let launch = Launch {
        project: workspace::Project::open(vec![folders[0].clone()]).unwrap(),
        ..plain()
    };
    cx.update(|cx| start(launch, Default::default(), false, None, cx));
    let first = count(cx, 1, "the first window").await.remove(0);
    settled(cx, "the session", |cx| first.1.read(cx).session.is_some()).await;
    with(cx, &first, |app, w, cx| {
        assert!(app.open_file(&folders[0].join("a.txt"), None, w, cx));
        app.show_side(Sidebar::Explorer, w, cx);
        app.bottom_visible = false;
        app.sidebar_width = 250.;
    });
    draw(cx, &first, "");

    // Nothing is there until the setting is on.
    assert!(offered(cx, &first).is_empty());
    command(cx, &first, named::NEW);
    first
        .1
        .read_with(cx, |app, _| assert!(app.picker.is_none()));
    configure(
        cx,
        json!({NAMES: true, "editor.accessibilitySupport": "on"}),
    );
    with(cx, &first, |app, _, cx| app.apply_settings(cx));
    settled(cx, "the setting", |cx| {
        first.1.read(cx).settings.get(NAMES, "") == true
    })
    .await;
    assert_eq!(offered(cx, &first), [named::SWITCH, named::NEW]);
    let usual = look(cx, &first);

    // The name has to be one, and there is only one of each.
    command(cx, &first, named::NEW);
    answer(cx, &first, " ");
    first
        .1
        .read_with(cx, |app, _| assert!(app.picker.is_some()));
    draw(cx, &first, "layouts-new");
    answer(cx, &first, "default");
    first
        .1
        .read_with(cx, |app, _| assert!(app.picker.is_some()));
    draw(cx, &first, "layouts-taken");
    answer(cx, &first, "Reviews ");
    assert!(active(cx, &first));
    assert_eq!(look(cx, &first), usual);
    assert_eq!(offered(cx, &first).len(), 6);

    // What changes now belongs to the new layout.
    with(cx, &first, |app, w, cx| {
        app.show_side(Sidebar::Git, w, cx);
        app.show_bottom(Bottom::Problems, w, cx);
        app.position_panel(panel_position::RIGHT, cx);
        app.sidebar_width = 330.;
        app.secondary.visible = true;
        let grid = json!({"orientation": 0, "groups": [{"size": 2}, {"size": 1}]});
        app.editor_layout_command("vscode.setEditorLayout", &grid, w, cx)
            .unwrap();
    });
    draw(cx, &first, "layouts-reviews");
    let reviews = look(cx, &first);
    assert_eq!(reviews.shown, Some(Shown::Own(Builtin::Git)));
    assert_eq!(reviews.open, [true; 3]);
    command(cx, &first, named::RESET);
    draw(cx, &first, "layouts-default");
    assert!(!active(cx, &first));
    assert_eq!(look(cx, &first), usual);

    // Back again, with the list. A state that passes is left first.
    command(cx, &first, zen::TOGGLE);
    command(cx, &first, named::SWITCH);
    let list = [("Default", "Active"), ("Reviews", "")];
    assert_eq!(
        rows(cx, &first),
        list.map(|(a, b)| (a.to_owned(), b.to_owned()))
    );
    draw(cx, &first, "layouts-switch");
    answer(cx, &first, "Rev");
    draw(cx, &first, "");
    first.1.read_with(cx, |app, _| assert!(!app.zen_active()));
    assert_eq!(look(cx, &first), reviews);
    first.1.read_with(cx, |app, _| {
        let Grid::Split { fraction, .. } = app.groups.layout else {
            panic!("One group");
        };
        assert!((fraction - 2. / 3.).abs() < 0.01, "{fraction}");
    });

    // Another window takes it, and saves one change into it.
    let project = workspace::Project::open(vec![folders[1].clone()]);
    with(cx, &first, |app, w, cx| {
        app.open_project(project, Place::New, w, cx)
    });
    count(cx, 2, "the second window").await;
    let second = {
        let mut list = cx.update(|cx| items(cx));
        list.retain(|item| item.0 != first.0);
        list.pop().unwrap()
    };
    settled(cx, "its session", |cx| second.1.read(cx).session.is_some()).await;
    command(cx, &second, named::SWITCH);
    answer(cx, &second, "Reviews");
    draw(cx, &second, "layouts-second");
    assert_eq!(look(cx, &second), reviews);
    second.1.update(cx, |app, _| app.sidebar_width = 290.);
    command(cx, &second, named::SAVE);
    // The first window changes something else, and keeps what is stored.
    with(cx, &first, |app, w, cx| {
        app.show_bottom(Bottom::Output, w, cx)
    });
    command(cx, &first, named::RESET);
    command(cx, &first, named::SWITCH);
    answer(cx, &first, "Reviews");
    let both = look(cx, &first);
    assert_eq!(both.side, 290.);
    assert_eq!(both.panel, Some(Shown::Tab(Bottom::Output)));

    // Another name, which the other window hears about.
    command(cx, &first, named::RENAME);
    assert_eq!(rows(cx, &first).len(), 1);
    answer(cx, &first, "Reviews");
    draw(cx, &first, "layouts-rename");
    answer(cx, &first, "Merging");
    command(cx, &second, named::SWITCH);
    let list = rows(cx, &second);
    assert_eq!(list[1], ("Merging".to_owned(), "Active".to_owned()));
    with(cx, &second, |app, w, cx| app.dismiss(w, cx));

    // The window comes back with its layout, also with what changed since.
    command(cx, &second, CLOSE);
    drop(second);
    count(cx, 1, "the first window").await;
    first.1.update(cx, |app, _| app.sidebar_width = 310.);
    command(cx, &first, named::SAVE);
    let project = workspace::Project::open(vec![folders[1].clone()]);
    with(cx, &first, |app, w, cx| {
        app.open_project(project, Place::New, w, cx)
    });
    count(cx, 2, "the second window again").await;
    let second = {
        let mut list = cx.update(|cx| items(cx));
        list.retain(|item| item.0 != first.0);
        list.pop().unwrap()
    };
    settled(cx, "its layout", |cx| {
        second.1.read(cx).active_named_layout() != "default"
    })
    .await;
    draw(cx, &second, "");
    assert_eq!(look(cx, &second), look(cx, &first));

    // Without the layout, the windows go on in their own ways.
    let question = "Do you want to delete the layout Merging?";
    expect(cx, &[(question, "Cancel"), (question, "Delete")]);
    for _ in 0..2 {
        command(cx, &first, named::DELETE);
        answer(cx, &first, "Merging");
        settled(cx, "the question", |cx| first.1.read(cx).picker.is_none()).await;
        draw(cx, &first, "");
    }
    settled(cx, "the default layout", |cx| {
        first.1.read(cx).active_named_layout() == "default"
    })
    .await;
    draw(cx, &first, "layouts-deleted");
    assert_eq!(look(cx, &first), usual);
    let before = look(cx, &second);
    command(cx, &second, named::SAVE);
    assert!(!active(cx, &second));
    assert_eq!(look(cx, &second), before);
    assert_eq!(offered(cx, &second), [named::SWITCH, named::NEW]);
    expect(cx, &[]);
    command(cx, &second, CLOSE);
    drop(second);
    count(cx, 1, "the end of the second window").await;
    pages(cx, &first);
    command(cx, &first, QUIT);
    drop(first);
    settled(cx, "the end", |cx| cx.global::<Windows>().open.is_empty()).await;
    println!(
        "Verified named layouts in two windows: names, switching, changes of both windows, a restart and deletion. Pages of the Help menu open."
    );
}

fn pages(cx: &mut AsyncApp, item: &Item) {
    // Outside of a file these keys belong to the list.
    with(cx, item, |app, w, cx| {
        app.show_side(Sidebar::Explorer, w, cx)
    });
    draw(cx, item, "");
    for key in ["secondary-k", "secondary-r"] {
        let os = cx.update(|cx| cx.platform_info().os);
        let key = gpui::Keystroke::parse_with_os(key, os).unwrap();
        item.0
            .update(cx, |_, w, cx| w.dispatch_keystroke(key, cx))
            .unwrap();
    }
    draw(cx, item, "help-shortcuts");
    item.1.read_with(cx, |app, cx| {
        let Tab::Shortcuts(page) = &app.tabs[app.active] else {
            panic!("No list of shortcuts");
        };
        assert_eq!(page.query.read(cx).value(), "@source:default");
        assert!(
            app.palette_title(help::GUIDE, "Help: Documentation", cx)
                .is_some()
        );
    });
    command(cx, item, help::LICENSE);
    draw(cx, item, "help-license");
    item.1.read_with(cx, |app, _| {
        assert!(app.active_path().unwrap().ends_with("CODE-OSS-LICENSE.txt"));
        assert!(app.active_readonly().is_some());
    });
}
