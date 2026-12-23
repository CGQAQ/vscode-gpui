//! Conflicts in an ordinary file: the actions above them, their colors and
//! notes, going from one to the next, comparing both sides, and turning the
//! built-in extension behind all this off and on.
use super::*;
use gpui::AsyncApp;
use gpui_kit::component::input::RopeExt;

const ID: &str = "vscode.merge-conflict";
const TEXT: &str = "first\n<<<<<<< HEAD\nmine\n=======\ntheirs\n>>>>>>> topic\nmiddle\n<<<<<<< HEAD\nmine too\n||||||| base\nold\n=======\ntheirs too\n>>>>>>> topic\nlast\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("conflicts");
    fs::create_dir_all(&base).unwrap();
    let file = base.join("notes.txt");
    fs::write(&file, TEXT).unwrap();
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    root: &Path,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    click: impl Fn(&mut AsyncApp, f32, f32),
) {
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    macro_rules! settle {
        () => {
            for _ in 0..15 {
                draw(cx, "");
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
        };
    }
    let root = root.with_file_name("conflicts");
    let text = |app: &Workbench| app.tabs[app.active].doc().map(|doc| doc.text.to_string());
    let line = |app: &Workbench| app.tabs[app.active].doc().map(|doc| doc.selection.1.line);
    let put = |cx: &mut AsyncApp, line: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                let editor = app.tabs[app.active].doc().unwrap().editor.clone();
                editor.update(cx, |state, cx| {
                    let at = state.text().line_start_offset(line);
                    state.set_selected_range(at..at, cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };

    // The window is there first. The extension comes a little later.
    assert!(view.read_with(cx, |app, _| app.host.is_none()));
    wait_for!(|app: &Workbench, _: &App| app.is_builtin(ID));
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| {
        app.lenses.has_title("Accept Current Change") && app.decorations.active_layers() == 7
    });
    let notes = |app: &Workbench, cx: &App| {
        let editor = &app.tabs[app.active].doc().unwrap().editor;
        let mut notes = app.decorations.notes(editor.entity_id(), cx);
        notes.sort();
        notes.into_iter().map(|(_, text)| text).collect::<Vec<_>>()
    };
    let sides = ["(Current Change)", "(Incoming Change)"];
    view.read_with(cx, |app, cx| {
        let notes = notes(app, cx);
        let shown: Vec<_> = notes.iter().map(|text| text.trim()).collect();
        assert_eq!(shown, [sides, sides].concat());
    });
    settle!();
    draw(cx, "conflict-actions");

    // Next and previous go around, and work from the palette.
    put(cx, 0);
    view.read_with(cx, |app, _| {
        assert!(
            app.builtin_commands
                .iter()
                .any(|c| c.id == "merge-conflict.next")
        );
        app.execute("merge-conflict.next");
    });
    wait_for!(|app: &Workbench, _: &App| line(app) == Some(1));
    view.read_with(cx, |app, _| app.execute("merge-conflict.next"));
    wait_for!(|app: &Workbench, _: &App| line(app) == Some(7));
    view.read_with(cx, |app, _| app.execute("merge-conflict.previous"));
    wait_for!(|app: &Workbench, _: &App| line(app) == Some(1));

    // Both sides beside each other.
    view.read_with(cx, |app, _| app.execute("merge-conflict.compare"));
    wait_for!(|app: &Workbench, _: &App| app.tabs.len() == 2 && app.active == 1);
    draw(cx, "conflict-compare");
    key(cx, "cmd-w");
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| app.tabs.len() == 1);

    // Below the file instead, as the setting asks.
    let settings = root.join(".vscode/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(
        &settings,
        r#"{ "merge-conflict.diffViewPosition": "Below" }"#,
    )
    .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        app.settings.get("merge-conflict.diffViewPosition", "") == "Below"
    });
    // The extension hears of it a moment later.
    settle!();
    put(cx, 1);
    view.read_with(cx, |app, _| app.execute("merge-conflict.compare"));
    wait_for!(|app: &Workbench, _: &App| app.tabs.len() == 2 && app.groups.len() == 2);
    draw(cx, "conflict-compare-below");
    key(cx, "cmd-w");
    draw(cx, "");
    wait_for!(|app: &Workbench, _: &App| app.tabs.len() == 1);

    // A click on the first action above the first conflict.
    put(cx, 0);
    wait_for!(|app: &Workbench, _: &App| app.lenses.has_title("Accept Current Change"));
    draw(cx, "");
    let (x, y) = view.read_with(cx, |app, cx| {
        let editor = app.tabs[app.active].doc().unwrap().editor.read(cx);
        let at = editor.text().line_start_offset(1);
        let place = editor.range_to_bounds(&(at..at)).unwrap();
        let height = editor.line_height().unwrap();
        (
            f32::from(place.left()),
            f32::from(place.top() - height / 2.),
        )
    });
    click(cx, x + 20., y);
    let rest = TEXT.split_once("middle").unwrap().1;
    let first = format!("first\nmine\nmiddle{rest}");
    wait_for!(|app: &Workbench, _: &App| text(app).as_deref() == Some(&first));

    // All others at once. Undo brings them back.
    view.read_with(cx, |app, _| app.execute("merge-conflict.accept.all-both"));
    let all = "first\nmine\nmiddle\nmine too\ntheirs too\nlast\n";
    wait_for!(|app: &Workbench, _: &App| text(app).as_deref() == Some(all));
    draw(cx, "");
    wait_for!(
        |app: &Workbench, _: &App| app.decorations.active_layers() == 0
            && !app.lenses.has_title("Accept Current Change")
    );
    key(cx, "cmd-z");
    wait_for!(
        |app: &Workbench, _: &App| text(app).as_deref() == Some(&first)
            && app.decorations.active_layers() == 7
    );

    // The extension can be turned off, and is still listed.
    let answer = |cx: &mut AsyncApp, button: &str| {
        let question = format!("{button} {ID} for this workspace?");
        cx.update(|cx| answers::expect(cx, &question, button));
        view.downgrade()
            .update_in(cx, |app, w, cx| app.request_enablement(ID, w, cx))
            .unwrap();
        draw(cx, "");
    };
    answer(cx, "Disable");
    wait_for!(|app: &Workbench, _: &App| app.explicitly_disabled(ID)
        && app.is_builtin(ID)
        && app.decorations.active_layers() == 0);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.search_for_extensions("@builtin", w, cx);
        })
        .unwrap();
    draw(cx, "conflict-extension-off");
    view.read_with(cx, |app, _| {
        let mut commands = app.builtin_commands.iter();
        assert!(!commands.any(|c| c.id.starts_with("merge-conflict.")));
        for text in ["@builtin", "@disabled"] {
            let query = gallery::query::Query::parse(text);
            assert_eq!(app.filtered_extensions(&query), [ID], "{text}");
        }
        let query = gallery::query::Query::parse("@builtin @enabled");
        assert!(app.filtered_extensions(&query).is_empty());
    });
    answer(cx, "Enable");
    wait_for!(|app: &Workbench, _: &App| {
        !app.explicitly_disabled(ID) && app.decorations.active_layers() == 7
    });
    println!(
        "Verified actions, colors and notes of conflicts in a file, going between them, comparing both sides, and turning the built-in extension off and on."
    );
}
