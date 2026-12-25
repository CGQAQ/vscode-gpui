//! The texts that a merge starts from are editors for extensions: marks,
//! hovers, colors and hints, commands with their cursors, and the base when it
//! shows.
use super::*;
use gpui::{AsyncApp, MouseMoveEvent, Pixels, PlatformInput, Point, point};
use hovers_probe::says;
use source_control::merge;

const WORD: &str = "alpha";
/// The current text, the one from the other branch, and the base.
const OURS: &str = "git:notes.txt@:2";
const THEIRS: &str = "git:notes.txt@:3";
const BASE: &str = "git:notes.txt@:1";

pub(super) fn launch(root: &Path, file: &Path) -> Launch {
    let text = |line: &str| format!("start\n{line}\nmiddle\nend\n");
    let texts = ["alpha base", "alpha #3366cc theirs", "alpha ours alpha"].map(text);
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        disable_extensions: false,
        extensions: vec![here.join("host/test/seen-editors-fixture")],
        ..super::merge_editor_probe::launch_with(root, file, &texts)
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    file: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..200 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                let pause = Duration::from_millis(40);
                cx.background_executor().timer(pause).await;
            }
            wait_until!(view, cx, $condition)
        }};
    }
    macro_rules! with {
        (|$app:ident, $w:ident, $c:ident| $what:expr) => {{
            let result = view
                .downgrade()
                .update_in(cx, |$app: &mut Workbench, $w, $c| $what)
                .unwrap();
            draw(cx, "");
            result
        }};
    }
    // What the extension does, and what it says about that.
    macro_rules! ask {
        ($what:expr) => {{
            let what: Value = $what;
            with!(|app, w, c| {
                app.command(&Cmd("notifications.clearAll"), w, c);
                app.send(json!({"type":"command", "id":"seen.run", "args":what}));
            });
            wait_for!(|app: &Workbench, _: &App| !app.notices.list.items().is_empty());
            view.read_with(cx, |app, _| {
                let notice = app.notices.list.items().first();
                notice.unwrap().text.shown.to_string()
            })
        }};
    }
    let picture = async |cx: &mut AsyncApp, name: &str| {
        // Texts between the letters come a bit later.
        for _ in 0..12 {
            let pause = Duration::from_millis(40);
            cx.background_executor().timer(pause).await;
            draw(cx, "");
        }
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.command(&Cmd("notifications.clearAll"), w, cx);
                app.toast = None;
            })
            .unwrap();
        draw(cx, "");
        draw(cx, &format!("merge-marks-{name}"));
    };
    let mouse = |cx: &mut AsyncApp, position: Point<Pixels>| {
        view.downgrade()
            .update_in(cx, |_, w, cx| {
                w.defer(cx, move |w, cx| {
                    let event = MouseMoveEvent {
                        position,
                        ..Default::default()
                    };
                    w.dispatch_event(PlatformInput::MouseMove(event), cx);
                });
            })
            .unwrap();
        draw(cx, "");
    };
    // How many words are marked in the editor with such a name.
    let marks = |app: &Workbench, name: &str, cx: &App| {
        let mut editors = app.more_marks(cx).into_iter();
        let words = editors.find(|(id, _)| id.starts_with(&format!("more:merge {name} ")));
        words.map(|(_, words)| words.iter().filter(|word| *word == WORD).count())
    };
    let input = |app: &Workbench, name: &str| {
        let name = format!("more:merge {name} ");
        app.more_editor(&name).cloned().unwrap()
    };

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("test.seen"));
    view.update(cx, |app, cx| app.refresh_git(cx));
    let conflict = |app: &Workbench| {
        let mut changes = app.git.changes.iter();
        changes.find(|c| c.conflict && c.path == file).cloned()
    };
    wait_for!(|app: &Workbench, _: &App| conflict(app).is_some());
    ask!(json!(["mark", WORD, "seen"]));
    ask!(json!(["hovers"]));
    ask!(json!(["hints"]));
    with!(|app, w, c| {
        let change = conflict(app).unwrap();
        app.compare_change(change, false, w, c);
    });
    wait_for!(|app: &Workbench, _: &App| app.active_merge().is_some());

    // Both sides have their marks, and the boxes for colors.
    let is_ours = |app: &Workbench, name: &str, cx: &App| {
        let text = input(app, name).read(cx).value();
        text.contains("ours")
    };
    wait_for!(|app: &Workbench, cx: &App| {
        marks(app, "left", cx).is_some() && marks(app, "right", cx).is_some()
    });
    let (ours, theirs) = match view.read_with(cx, |app, cx| is_ours(app, "left", cx)) {
        true => ("left", "right"),
        false => ("right", "left"),
    };
    wait_for!(|app: &Workbench, cx: &App| {
        marks(app, ours, cx) == Some(2) && marks(app, theirs, cx) == Some(1)
    });
    let boxes = |app: &Workbench, name: &str| {
        let shown = app.colors.of(input(app, name).entity_id());
        shown.map_or(0, |shown| shown.swatches.len())
    };
    wait_for!(|app: &Workbench, _: &App| boxes(app, theirs) == 1);
    assert_eq!(view.read_with(cx, |app, _| boxes(app, ours)), 0);
    let hints = |app: &Workbench, name: &str| {
        let id = input(app, name).entity_id();
        app.decorations.hint_places(id).len()
    };
    wait_for!(|app: &Workbench, _: &App| hints(app, ours) == 1 && hints(app, theirs) == 1);
    let list = ask!(json!(["list"]));
    for (name, is_there) in [(OURS, true), (THEIRS, true), (BASE, false)] {
        assert_eq!(list.contains(&format!("\"{name}\"")), is_there, "{list}");
    }
    picture(cx, "sides").await;

    // A hover over a mark says what its extension and a language say.
    let editor = view.read_with(cx, |app, _| input(app, theirs));
    let place = editor.read_with(cx, |state, _| {
        let start = state.text().to_string().find(WORD).unwrap() + 1;
        let bounds = state.range_to_bounds(&(start..start)).unwrap();
        bounds.origin + point(px(2.), state.line_height().unwrap() / 2.)
    });
    mouse(cx, place);
    let said = ["**plaintext**", "git:notes.txt@:3 alpha", "seen 2"];
    wait_for!(|app: &Workbench, _: &App| says(app) == said);
    picture(cx, "hover").await;
    mouse(cx, point(px(2.), px(2.)));
    wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_none());

    // The editor with the keyboard is the active one for extensions.
    with!(|_app, w, c| editor.focus_handle(c).focus(w, c));
    wait_for!(|app: &Workbench, cx: &App| {
        app.front_elsewhere(cx)
            .is_some_and(|(front, _)| front == editor)
    });
    assert_eq!(ask!(json!(["active"])), format!("\"{THEIRS}\""));
    ask!(json!(["select", THEIRS, [1, 0, 1, 5]]));
    wait_for!(|_: &Workbench, cx: &App| editor.read(cx).selected_range() == (6..11));
    assert_eq!(ask!(json!(["selections", THEIRS])), "[[1,0,1,5]]");
    // Nobody can write there.
    assert_eq!(ask!(json!(["insert", THEIRS, "x"])), "false");

    // The base is an editor for as long as it shows.
    let base = Cmd(merge::BASE);
    with!(|app, w, c| app.command(&base, w, c));
    wait_for!(|app: &Workbench, cx: &App| marks(app, "base", cx) == Some(1));
    assert_eq!(
        ask!(json!(["text", BASE])),
        json!("start\nalpha base\nmiddle\nend\n").to_string()
    );
    picture(cx, "base").await;
    with!(|app, w, c| app.command(&base, w, c));
    wait_for!(|app: &Workbench, cx: &App| marks(app, "base", cx).is_none());

    // Behind another tab there are none of them.
    with!(|app, w, c| {
        assert!(app.open_file(&file.with_file_name("more.txt"), None, w, c));
    });
    wait_for!(|app: &Workbench, cx: &App| marks(app, "left", cx).is_none());
    with!(|app, w, c| app.command(&Cmd("close"), w, c));
    wait_for!(|app: &Workbench, cx: &App| {
        app.active_merge().is_some() && marks(app, ours, cx) == Some(2)
    });
    wait_for!(|app: &Workbench, _: &App| boxes(app, theirs) == 1);
    println!(
        "Verified the texts of a merge as editors for extensions: marks, hovers, boxes for colors, hints, the active editor, selections, the base, and a merge behind another tab."
    );
}
