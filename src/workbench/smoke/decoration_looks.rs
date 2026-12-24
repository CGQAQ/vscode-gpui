//! Everything that extensions can draw in an editor with a decoration: letters,
//! boxes, texts and pictures between them, and pictures beside the lines.
use super::*;
use gpui::AsyncApp;

/// The words stand for the kinds of the extension in `host/test`.
const SOURCE: &str = "letters struck
box and frame
spread
whole line
note
pill
swatch
picture
gutter
dot
themed
own and other
open closed
";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("decoration-looks");
    fs::create_dir(&base).unwrap();
    fs::write(base.join("words.txt"), SOURCE).unwrap();
    let extension = "host/test/decoration-looks-fixture";
    Launch {
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: false,
        files: vec![base.join("words.txt").into()],
        extensions: vec![Path::new(env!("CARGO_MANIFEST_DIR")).join(extension)],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    let send = |cx: &mut AsyncApp, id: &str, names: &[&str]| {
        view.read_with(cx, |app, _| {
            app.send(json!({"type":"command","id":id,"args":names}));
        });
    };
    let show = |cx: &mut AsyncApp, names: &[&str]| send(cx, "looks.show", names);
    macro_rules! wait_for {
        ($condition:expr) => {
            wait_until!(view, cx, $condition)
        };
    }
    wait_for!(|app: &Workbench, _: &App| !app.tabs.is_empty()
        && app.is_loaded("gpui.decoration-looks-test"));
    let editor = view.read_with(cx, |app, _| app.tabs[app.active].editor().unwrap().clone());
    draw(cx, "");
    let at = |name: &str| SOURCE.find(name).unwrap();
    // How far right the cursor stands in front of a letter.
    let x = |cx: &mut AsyncApp, at: usize| {
        editor.read_with(cx, |state, _| {
            f32::from(state.range_to_bounds(&(at..at)).unwrap().left())
        })
    };
    let notes = |app: &Workbench, cx: &App| {
        let mut notes = app.decorations.notes(&editor, cx);
        notes.sort();
        let texts = notes.into_iter().map(|(_, text)| text.trim().to_owned());
        texts.filter(|text| !text.is_empty()).collect::<Vec<_>>()
    };
    let drawn = |app: &Workbench, cx: &App| {
        let drawn = app.decorations.drawn(editor.entity_id(), cx);
        drawn.map_or(0, |drawn| drawn.rooms.borrow().count())
    };
    let left = x(cx, 0);
    let letter = x(cx, 1) - left;
    let spread = x(cx, at("spread") + 6);

    // All of them at once, in a dark theme.
    show(cx, &[]);
    wait_for!(|app: &Workbench, _: &App| app.decorations.active_layers() == 16);
    draw(cx, "");
    wait_for!(|app: &Workbench, cx: &App| drawn(app, cx) == 7);
    view.read_with(cx, |app, cx| {
        assert_eq!(
            notes(app, cx),
            ["who changed it", "NEW", "dark", "first", "second"]
        );
    });
    // The picture first has to be loaded.
    let name = at("picture");
    wait_for!(|app: &Workbench, cx: &App| {
        app.decorations.is_ready(editor.entity_id())
            && (editor.read(cx).range_to_bounds(&(name..name)))
                .is_some_and(|place| f32::from(place.left()) > left + 15.)
    });
    draw(cx, "decoration-looks");
    // They take the room that the options ask for, and the cursor stands
    // between them and the word.
    // In fonts without narrow spaces they get up to one letter more.
    let is_near = |value: f32, wanted: f32| value > wanted - 1. && value < wanted + letter + 1.;
    let room = x(cx, at("swatch")) - left;
    assert!(is_near(room, 40.), "{room}");
    let room = x(cx, name) - left;
    assert!(is_near(room, 22.), "{room}");
    let room = x(cx, at("spread") + 6) - spread;
    assert!(is_near(room, 30.), "{room}");
    assert_eq!(x(cx, at("pill") + 4), left + letter * 4.);

    // A breakpoint in a line with a picture needs a column of its own.
    let place = |cx: &mut AsyncApp, at: usize| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.focus(&editor.focus_handle(cx), cx);
                editor.update(cx, |state, cx| {
                    state.set_selections(vec![(at..at, false)], cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    view.update(cx, |app, cx| {
        let key = "debug.allowBreakpointsEverywhere";
        app.write_preference(false, key, json!(true), cx).unwrap();
    });
    draw(cx, "");
    place(cx, at("dot"));
    command(cx, "debug.toggle");
    wait_for!(|app: &Workbench, _: &App| app.debug.points.len() == 1);
    draw(cx, "");
    let moved = x(cx, at("letters")) - left;
    assert!(moved > 10., "{moved}");
    draw(cx, "decoration-looks-breakpoint");
    command(cx, "debug.toggle");
    wait_for!(|app: &Workbench, _: &App| app.debug.points.is_empty());
    draw(cx, "");
    assert_eq!(x(cx, at("letters")), left);

    // They stay with their words while someone types, also when an edit is
    // undone, and text at an edge belongs to a range only if it should.
    let ranges = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let state = editor.read(cx);
            let lines = app.decorations.all_ranges(&editor);
            let texts = lines
                .into_iter()
                .map(|range| state.text().slice(range).to_string());
            let mut texts: Vec<_> = texts.collect();
            texts.sort();
            texts
        })
    };
    let before = ranges(cx);
    place(cx, at("and"));
    key(cx, "enter");
    place(cx, 1 + at("closed") + 6);
    key(cx, "x");
    place(cx, 1 + at("open") + 4);
    key(cx, "x");
    let typed = ranges(cx);
    let mut wanted = before.clone();
    for name in &mut wanted {
        if name == "open" {
            name.push('x');
        }
    }
    wanted.sort();
    assert_eq!(typed, wanted);
    draw(cx, "");
    wait_for!(|app: &Workbench, cx: &App| drawn(app, cx) == 7);
    for _ in 0..3 {
        key(cx, "cmd-z");
    }
    draw(cx, "");
    editor.read_with(cx, |state, _| assert_eq!(&*state.value(), SOURCE));
    assert_eq!(ranges(cx), before);

    // Other letters and another kind of theme.
    command(cx, "editor.action.fontZoomIn");
    draw(cx, "");
    wait_for!(|app: &Workbench, cx: &App| drawn(app, cx) == 7);
    cx.background_executor()
        .timer(std::time::Duration::from_millis(400))
        .await;
    draw(cx, "decoration-looks-large");
    command(cx, "editor.action.fontZoomOut");
    view.update(cx, |app, cx| {
        let key = "workbench.colorTheme";
        app.write_preference(false, key, json!("Default Light+"), cx)
            .unwrap();
    });
    wait_for!(|_: &Workbench, cx: &App| cx.global::<theme::Active>().is_light());
    draw(cx, "");
    wait_for!(|app: &Workbench, cx: &App| notes(app, cx).contains(&"light".to_owned()));
    cx.background_executor()
        .timer(std::time::Duration::from_millis(400))
        .await;
    draw(cx, "decoration-looks-light");

    // Nothing stays when a kind goes.
    let kinds = [
        "note", "pill", "swatch", "picture", "themed", "own", "spread", "gutter", "dot",
    ];
    send(cx, "looks.hide", &kinds);
    wait_for!(|app: &Workbench, _: &App| app.decorations.active_layers() == 7);
    draw(cx, "");
    wait_for!(|app: &Workbench, cx: &App| drawn(app, cx) == 0);
    draw(cx, "");
    let name = at("swatch");
    wait_for!(|_: &Workbench, cx: &App| {
        let place = editor.read(cx).range_to_bounds(&(name..name));
        place.is_some_and(|place| f32::from(place.left()) == left)
    });
    println!(
        "Verified decorations of extensions: letters, boxes, texts, pictures and room between the letters, pictures beside the lines, typing, undo, zoom, themes and removal."
    );
}
