//! Boxes before the colors in cells, the picker for another color in a hover
//! and at the cursor, and the same in a second editor of a notebook or a file.
use super::*;
use gpui::{
    AnyWindowHandle, AsyncApp, Bounds, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, PlatformInput, Point, point,
};

const STYLE: &str = "a { color: #ff6633; }\nb { color: rgba(51, 187, 255, 0.5); }";
const OTHER: &str = "c { color: #00aa00; }";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("notebook-colors");
    fs::create_dir_all(&base).unwrap();
    let cell = |language: &str, text: &str| json!({ "language": language, "text": text });
    let cells = [cell("css", STYLE), cell("css", OTHER)];
    let book = json!({ "cells": cells });
    fs::write(base.join("paints.gpnb"), book.to_string()).unwrap();
    fs::write(base.join("paints.css"), STYLE).unwrap();
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![],
        extensions: vec![here.join("examples/notebook-extension")],
    }
}

fn book(app: &Workbench, group: usize) -> &notebook::Notebook {
    let ix = app.groups.selected(group).unwrap();
    app.tabs[ix].book().unwrap()
}

fn editor(app: &Workbench, group: usize, index: usize) -> Entity<EditorState> {
    book(app, group).code().nth(index).unwrap().0.clone()
}

fn text(app: &Workbench, group: usize, index: usize, cx: &App) -> String {
    editor(app, group, index).read(cx).value().to_string()
}

/// The texts of the colors with a box in a cell.
fn boxed(app: &Workbench, group: usize, index: usize, cx: &App) -> Vec<String> {
    let text = text(app, group, index, cx);
    let shown = app.colors.of(editor(app, group, index).entity_id());
    let swatches = shown.into_iter().flat_map(|shown| shown.swatches.iter());
    let texts = swatches.filter_map(|s| text.get(s.range.clone()));
    texts.map(str::to_owned).collect()
}

fn boxes(app: &Workbench, group: usize, index: usize) -> Vec<Bounds<Pixels>> {
    let shown = app.colors.of(editor(app, group, index).entity_id());
    let places = shown.map_or(vec![], |shown| shown.places.borrow().clone());
    places.into_iter().map(|(bounds, _)| bounds).collect()
}

fn hovering(app: &Workbench) -> Option<&Entity<colors::Picker>> {
    app.hovers.card.as_ref()?.color()
}

fn standing(app: &Workbench) -> Option<&colors::Standalone> {
    let shown = app.colors.standalone.as_ref()?;
    shown.picker.as_ref().map(|_| shown)
}

pub(super) async fn exercise(
    handle: AnyWindowHandle,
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
    let base = workspace::canonicalize(root.with_file_name("notebook-colors")).unwrap();
    let path = base.join("paints.gpnb");
    let settle = |cx: &mut AsyncApp| (0..3).for_each(|_| draw(cx, ""));
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.native_command(id, &Value::Null, w, cx))
            .unwrap();
        settle(cx);
    };
    let mouse = |cx: &mut AsyncApp, input: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(input, cx);
            })
            .unwrap();
        settle(cx);
    };
    let go = |cx: &mut AsyncApp, position: Point<Pixels>| {
        let event = MouseMoveEvent {
            position,
            ..Default::default()
        };
        mouse(cx, PlatformInput::MouseMove(event));
    };
    let click = |cx: &mut AsyncApp, position: Point<Pixels>| {
        go(cx, position);
        let (button, click_count) = (MouseButton::Left, 1);
        let down = MouseDownEvent {
            button,
            position,
            click_count,
            ..Default::default()
        };
        let up = MouseUpEvent {
            button,
            position,
            click_count,
            ..Default::default()
        };
        mouse(cx, PlatformInput::MouseDown(down));
        mouse(cx, PlatformInput::MouseUp(up));
    };
    // Puts the cursor somewhere in a cell of a group.
    let cursor = |cx: &mut AsyncApp, group: usize, index: usize, at: usize| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let state = editor(app, group, index);
                let state = app.go_into_cell(&state, w, cx).unwrap();
                state.update(cx, |state, cx| {
                    state.set_selections(vec![(at..at, false)], cx);
                });
            })
            .unwrap();
        settle(cx);
    };
    let swatch = |cx: &mut AsyncApp, group: usize, index: usize, at: usize| {
        settle(cx);
        view.read_with(cx, |app, _| boxes(app, group, index)[at].center())
    };
    let label = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, cx| {
            let standing = app.colors.standalone.as_ref();
            let picker = standing.and_then(|shown| shown.picker.as_ref());
            let picker = picker.or(hovering(app)).unwrap();
            picker.read(cx).model.label().to_owned()
        })
    };
    // The shade in the middle of the picker's box.
    let shade = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let card = match standing(app) {
                Some(shown) => shown.frame.get(),
                None => app.hovers.card.as_ref().unwrap().frame.get(),
            };
            let card = card.unwrap();
            point(px(card.x + 9. + 110.), px(card.y + 33. + 75.))
        })
    };
    let away = point(px(1100.), px(100.));
    macro_rules! leave {
        () => {
            key(cx, "escape");
            go(cx, away);
            wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_none());
        };
    }

    wait_for!(|app: &Workbench, _: &App| app.is_loaded("code-gpui.text-notebook"));
    view.downgrade()
        .update_in(cx, |app, w, cx| app.open_notebook(&path, w, cx))
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| app.notebook_index(&path) == Some(app.active));
    settle(cx);

    // Every color on the page has a box, which moves with the text.
    let first = ["#ff6633", "rgba(51, 187, 255, 0.5)"];
    wait_for!(|app: &Workbench, cx: &App| {
        boxed(app, 0, 0, cx) == first
            && boxed(app, 0, 1, cx) == ["#00aa00"]
            && [0, 1].map(|index| boxes(app, 0, index).len()) == [2, 1]
    });
    draw(cx, "notebook-colors");
    cursor(cx, 0, 0, 0);
    key(cx, "x");
    wait_for!(|app: &Workbench, cx: &App| {
        text(app, 0, 0, cx).starts_with("xa {") && boxed(app, 0, 0, cx) == first
    });
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| {
        text(app, 0, 0, cx) == STYLE && boxed(app, 0, 0, cx) == first
    });

    // The mouse rests on a box in another cell than the one with the cursor.
    let green = swatch(cx, 0, 1, 0);
    go(cx, green);
    wait_for!(|app: &Workbench, _: &App| hovering(app).is_some());
    draw(cx, "notebook-colors-hover");
    assert_eq!(label(cx), "#00aa00");
    let at = shade(cx);
    click(cx, at);
    wait_for!(|app: &Workbench, cx: &App| text(app, 0, 1, cx) != OTHER);
    let picked = label(cx);
    let expected = OTHER.replace("#00aa00", &picked);
    wait_for!(|app: &Workbench, cx: &App| {
        text(app, 0, 1, cx) == expected
            && text(app, 0, 0, cx) == STYLE
            && boxed(app, 0, 1, cx) == [picked.as_str()]
    });
    draw(cx, "notebook-colors-picked");
    leave!();
    cursor(cx, 0, 1, 0);
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| {
        text(app, 0, 1, cx) == OTHER && boxed(app, 0, 1, cx) == ["#00aa00"]
    });

    // The picker at the cursor replaces a color, or inserts one.
    let show = "editor.action.showOrFocusStandaloneColorPicker";
    macro_rules! show_at {
        ($at:expr) => {
            cursor(cx, 0, 1, $at);
            run(cx, show);
            wait_for!(|app: &Workbench, _: &App| standing(app).is_some());
            run(cx, show);
        };
    }
    show_at!(13);
    draw(cx, "notebook-colors-cursor");
    view.read_with(cx, |app, _| assert!(standing(app).unwrap().replaces));
    let at = shade(cx);
    click(cx, at);
    wait_for!(|app: &Workbench, cx: &App| {
        let picker = standing(app).unwrap().picker.as_ref().unwrap();
        picker.read(cx).model.label() != "#00aa00"
    });
    let picked = label(cx);
    key(cx, "enter");
    let expected = OTHER.replace("#00aa00", &picked);
    wait_for!(|app: &Workbench, cx: &App| {
        text(app, 0, 1, cx) == expected && app.colors.standalone.is_none()
    });
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| text(app, 0, 1, cx) == OTHER);
    show_at!(0);
    view.read_with(cx, |app, _| assert!(!standing(app).unwrap().replaces));
    key(cx, "escape");
    settle(cx);
    view.read_with(cx, |app, _| assert!(app.colors.standalone.is_none()));

    // A second editor has its own boxes and changes the same text, with and
    // without the keyboard.
    run(cx, "workbench.action.splitEditor");
    wait_for!(|app: &Workbench, cx: &App| {
        [0, 1].iter().all(|&group| {
            boxed(app, group, 1, cx) == ["#00aa00"] && boxes(app, group, 1).len() == 1
        })
    });
    let other = swatch(cx, 0, 1, 0);
    go(cx, other);
    wait_for!(|app: &Workbench, _: &App| hovering(app).is_some());
    draw(cx, "notebook-colors-twice");
    let at = shade(cx);
    click(cx, at);
    let changed = |app: &Workbench, cx: &App| {
        let texts = [0, 1].map(|group| text(app, group, 1, cx));
        let boxes = [0, 1].map(|group| boxed(app, group, 1, cx));
        texts[0] != OTHER
            && texts[0] == texts[1]
            && boxes[0] == boxes[1]
            && boxes[0].len() == 1
            && boxes[0] != ["#00aa00"]
    };
    wait_for!(changed);
    assert_eq!(view.read_with(cx, |app, _| app.groups.focused()), 1);
    leave!();
    cursor(cx, 1, 1, 0);
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, cx: &App| {
        [0, 1].map(|group| text(app, group, 1, cx)) == [OTHER, OTHER]
            && [0, 1].map(|group| boxed(app, group, 1, cx)) == [["#00aa00"], ["#00aa00"]]
    });
    let other = swatch(cx, 0, 1, 0);
    click(cx, other);
    wait_for!(|app: &Workbench, _: &App| hovering(app).is_some());
    assert_eq!(view.read_with(cx, |app, _| app.groups.focused()), 0);
    draw(cx, "notebook-colors-click");
    let at = shade(cx);
    click(cx, at);
    wait_for!(changed);
    leave!();

    // A click on a box in the other editor of a file keeps the picker there.
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&base.join("paints.css"), None, w, cx);
        })
        .unwrap();
    run(cx, "workbench.action.splitEditor");
    let file = |app: &Workbench, group: usize| {
        let tab = &app.tabs[app.groups.selected(group).unwrap()];
        tab.editor().cloned()
    };
    let places = |app: &Workbench, group: usize| {
        let editor = file(app, group);
        let shown = editor.and_then(|editor| app.colors.of(editor.entity_id()).cloned());
        shown.map_or(vec![], |shown| shown.places.borrow().clone())
    };
    let last = view.read_with(cx, |app, _| app.groups.focused());
    let other = last - 1;
    run(cx, "workbench.action.focusPreviousGroup");
    run(cx, "workbench.action.focusNextGroup");
    let texts = move |app: &Workbench, cx: &App| {
        [other, last].map(|group| file(app, group).map(|state| state.read(cx).value().to_string()))
    };
    let style = Some(STYLE.to_owned());
    wait_for!(|app: &Workbench, cx: &App| {
        texts(app, cx) == [style.clone(), style.clone()]
            && [other, last].map(|group| places(app, group).len()) == [2, 2]
    });
    let first = view.read_with(cx, |app, _| places(app, other)[0].0.center());
    click(cx, first);
    wait_for!(|app: &Workbench, _: &App| hovering(app).is_some());
    draw(cx, "file-colors-click");
    view.read_with(cx, |app, _| {
        assert_eq!(app.groups.focused(), other);
        let frame = app.hovers.card.as_ref().unwrap().frame.get().unwrap();
        assert!(
            (px(frame.x) - first.x).abs() < px(40.),
            "{frame:?} {first:?}"
        );
    });
    let at = shade(cx);
    click(cx, at);
    wait_for!(|app: &Workbench, cx: &App| {
        let [one, two] = texts(app, cx);
        one != style && one == two
    });
    println!(
        "Verified colors in cells: boxes, a hover, the picker at the cursor, and a second editor of a notebook and of a file."
    );
}
