//! Boxes before the colors of a text, and the picker for another color in a
//! hover and at the cursor.
use super::*;
use completions::layout::Frame;
use gpui::{
    AsyncApp, Bounds, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, point,
};

const TEXT: &str = "warm #ff6633 and rgba(51, 187, 255, 0.5)
	green #00aa00;
é🐈 #222 plain

";

const NAMES: &str = "// 0 changes\nlet a = orange;\nlet b = blue;\n";

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("paints");
    fs::create_dir_all(&base).unwrap();
    fs::write(base.join("a.paint"), TEXT.to_owned() + &"\n".repeat(60)).unwrap();
    fs::write(base.join("b.names"), NAMES).unwrap();
    let extension = root.with_file_name("painting-extension");
    fs::create_dir(&extension).unwrap();
    fs::write(
        extension.join("package.json"),
        r#"{
        "name":"paints","publisher":"fixture","version":"1.0.0","engines":{"vscode":"*"},
        "main":"./extension.cjs","activationEvents":["*"],
        "contributes":{"languages":[
            {"id":"paint","extensions":[".paint"]},{"id":"names","extensions":[".names"]}]}
    }"#,
    )
    .unwrap();
    fs::write(
        extension.join("extension.cjs"),
        r##"
const { languages, Color, ColorInformation, ColorPresentation, Range, TextEdit } = require('vscode');
const known = { orange: [1, 0.5, 0], blue: [0, 0, 1], dark: [0, 0, 0] };
exports.activate = context => context.subscriptions.push(languages.registerColorProvider('names', {
  provideDocumentColors: doc => [...doc.getText().matchAll(/\b(orange|blue|dark)\b/g)].map(found => {
    const range = new Range(doc.positionAt(found.index), doc.positionAt(found.index + found[0].length));
    return new ColorInformation(range, new Color(...known[found[0]], 1));
  }),
  async provideColorPresentations(color, { document, range }) {
    await new Promise(done => setTimeout(done, 100));
    const name = color.blue > 0.6 ? 'blue' : color.red > 0.6 ? 'orange' : 'dark';
    const named = new ColorPresentation(name);
    named.textEdit = TextEdit.replace(range, name);
    const count = Number(document.lineAt(0).text.match(/\d+/)[0]);
    named.additionalTextEdits = [TextEdit.replace(new Range(0, 3, 0, 3 + String(count).length), String(count + 1))];
    return [named, new ColorPresentation(`mix(${[color.red, color.green, color.blue].map(c => c.toFixed(1))})`)];
  },
}));
"##,
    )
    .unwrap();
    let file = base.join("a.paint");
    Launch {
        project: workspace::Project::open(vec![base]).unwrap(),
        disable_extensions: false,
        files: vec![file.into()],
        extensions: vec![extension],
    }
}

fn text(app: &Workbench) -> &str {
    &app.tabs[app.active].doc().unwrap().text
}

fn editor(app: &Workbench) -> Entity<EditorState> {
    app.tabs[app.active].editor().unwrap().clone()
}

/// The texts of the colors with a box.
fn boxed(app: &Workbench) -> Vec<&str> {
    let shown = app.colors.of(editor(app).entity_id());
    let swatches = shown.into_iter().flat_map(|shown| shown.swatches.iter());
    swatches.map(|s| &text(app)[s.range.clone()]).collect()
}

fn boxes(app: &Workbench) -> Vec<(Bounds<Pixels>, usize)> {
    let shown = app.colors.of(editor(app).entity_id());
    shown.map_or(vec![], |shown| shown.places.borrow().clone())
}

fn hovering(app: &Workbench) -> Option<&Entity<colors::Picker>> {
    app.hovers.card.as_ref()?.color()
}

fn standing(app: &Workbench) -> Option<&Entity<colors::Picker>> {
    app.colors.standalone.as_ref()?.picker.as_ref()
}

pub(super) async fn exercise(
    handle: gpui::AnyWindowHandle,
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
) {
    macro_rules! wait_for {
        ($condition:expr) => {{
            for _ in 0..120 {
                draw(cx, "");
                if view.read_with(cx, $condition) {
                    break;
                }
                rest(cx, 40).await;
            }
            let output = view.read_with(cx, |app, _| {
                (
                    boxed(app).join(", "),
                    text(app).trim_end().to_owned(),
                    app.output.clone(),
                )
            });
            assert!(
                view.read_with(cx, $condition),
                "{}: {output:?}",
                stringify!($condition)
            );
        }};
    }
    async fn rest(cx: &mut AsyncApp, time: u64) {
        let time = Duration::from_millis(time);
        cx.background_executor().timer(time).await;
    }
    let set = |cx: &mut AsyncApp, name: &str, value: Value| {
        view.update(cx, |app, cx| {
            app.write_preference(false, name, value, cx).unwrap();
            app.apply_settings(cx);
        });
        draw(cx, "");
    };
    let command = |cx: &mut AsyncApp, id: &str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.native_command(id, &Value::Null, w, cx))
            .unwrap();
        draw(cx, "");
    };
    let mouse = |cx: &mut AsyncApp, input: PlatformInput| {
        handle
            .update(cx, |_, w, cx| {
                w.draw(cx).clear(cx);
                w.dispatch_event(input, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    let at = |(x, y): (f32, f32)| point(px(x), px(y));
    let go = |cx: &mut AsyncApp, place: (f32, f32), is_down: bool| {
        let event = MouseMoveEvent {
            position: at(place),
            pressed_button: is_down.then_some(MouseButton::Left),
            modifiers: Modifiers::default(),
        };
        mouse(cx, PlatformInput::MouseMove(event));
    };
    let down = |cx: &mut AsyncApp, place: (f32, f32)| {
        let event = MouseDownEvent {
            position: at(place),
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        };
        mouse(cx, PlatformInput::MouseDown(event));
    };
    let up = |cx: &mut AsyncApp, place: (f32, f32)| {
        let event = MouseUpEvent {
            position: at(place),
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        };
        mouse(cx, PlatformInput::MouseUp(event));
    };
    let click = |cx: &mut AsyncApp, place: (f32, f32)| {
        go(cx, place, false);
        down(cx, place);
        up(cx, place);
    };
    let cursor = |cx: &mut AsyncApp, ranges: &[(usize, usize)]| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                app.focus_editor(w, cx);
                let ranges = ranges
                    .iter()
                    .map(|&(start, end)| (start..end, false))
                    .collect();
                editor(app).update(cx, |state, cx| state.set_selections(ranges, cx));
            })
            .unwrap();
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, name: &str| {
        let name = name.to_owned();
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let folder = app.active_path().unwrap().parent().unwrap().to_owned();
                app.open_file(&folder.join(name), None, w, cx);
            })
            .unwrap();
        draw(cx, "");
    };
    // The middle of the box before a color.
    let swatch = |cx: &mut AsyncApp, index: usize| -> (f32, f32) {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            let center = boxes(app)[index].0.center();
            (center.x.into(), center.y.into())
        })
    };
    let in_hover = |cx: &mut AsyncApp| -> Frame {
        draw(cx, "");
        view.read_with(cx, |app, _| {
            app.hovers.card.as_ref().unwrap().frame.get().unwrap()
        })
    };
    let focused = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, cx| {
                let shown = app.colors.standalone.as_ref();
                shown.is_some_and(|shown| shown.focus.contains_focused(w, cx))
            })
            .unwrap()
    };
    let label = |cx: &mut AsyncApp| -> String {
        view.read_with(cx, |app, cx| {
            let picker = standing(app).or(hovering(app)).unwrap();
            picker.read(cx).model.label().to_owned()
        })
    };
    let away = (900., 700.);

    // Every color has a box in front of it, which moves with the text.
    wait_for!(
        |app: &Workbench, _: &App| app.is_loaded("fixture.paints") && app.active_path().is_some()
    );
    let all = ["#ff6633", "rgba(51, 187, 255, 0.5)", "#00aa00", "#222"];
    wait_for!(|app: &Workbench, _: &App| boxed(app).len() == 4 && boxes(app).len() == 4);
    draw(cx, "colors-boxes");
    view.read_with(cx, |app, cx| {
        assert_eq!(boxed(app), all);
        let editor = editor(app);
        let state = editor.read(cx);
        for (bounds, start) in boxes(app) {
            let letter = |at: usize| state.range_to_bounds(&(at..at + 1)).unwrap();
            // The space before a color has the room for the box behind it.
            let (space, color) = (letter(start - 1), letter(start));
            let space_end = space.left() + color.size.width;
            assert!(bounds.left() > space_end, "{bounds:?} {space:?}");
            assert!(bounds.right() < color.left(), "{bounds:?} {color:?}");
            assert!(bounds.top() > color.top() && bounds.size.width > px(8.));
        }
    });
    cursor(cx, &[(0, 0)]);
    key(cx, "x");
    let before = swatch(cx, 0);
    wait_for!(|app: &Workbench, _: &App| boxed(app) == all && text(app).starts_with("xwarm"));
    assert_eq!(swatch(cx, 0), before);
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| boxed(app) == all && text(app).starts_with("warm"));

    // The mouse rests on a box, and the picker shows its color.
    let first = swatch(cx, 0);
    go(cx, first, false);
    wait_for!(|app: &Workbench, _: &App| hovering(app).is_some());
    draw(cx, "colors-hover");
    let card = in_hover(cx);
    assert!(card.w >= 302. && card.h > 190., "{card:?}");
    assert_eq!(label(cx), "#ff6633");
    // The box with the shades, the strips and the header.
    let shade = |x: f32, y: f32| (card.x + 9. + x, card.y + 33. + y);
    let strips = card.x + card.w - 9. - 25.;
    let (opacity, hue) = (strips - 33. + 12., strips + 12.);
    let header = card.y + 13.;
    down(cx, shade(20., 20.));
    go(cx, shade(80., 60.), true);
    go(cx, shade(110., 75.), true);
    rest(cx, 200).await;
    draw(cx, "colors-drag");
    view.read_with(cx, |app, _| assert!(text(app).starts_with(TEXT)));
    up(cx, shade(110., 75.));
    wait_for!(|app: &Workbench, _: &App| !text(app).starts_with(TEXT));
    let written = label(cx);
    view.read_with(cx, |app, cx| {
        let now = &text(app)[5..12];
        assert_eq!((now, text(app).len()), (written.as_str(), TEXT.len() + 60));
        let color = hovering(app).unwrap().read(cx).model.color;
        assert!(
            (color.value - 0.5).abs() < 0.02 && color.hue == 15.,
            "{color:?}"
        );
    });
    wait_for!(|app: &Workbench, _: &App| boxed(app).len() == 4 && boxed(app)[0] != "#ff6633");
    draw(cx, "colors-picked");
    // Another format, and part of the color is transparent.
    click(cx, (card.x + 60., header));
    wait_for!(|app: &Workbench, _: &App| text(app).starts_with("warm rgb("));
    click(cx, (opacity, card.y + 33. + 73.));
    wait_for!(|app: &Workbench, _: &App| text(app).starts_with("warm rgba("));
    click(cx, (hue, card.y + 33. + 73.));
    wait_for!(|app: &Workbench, cx: &App| {
        let color = hovering(app).unwrap().read(cx).model.color;
        boxed(app)[0] == hovering(app).unwrap().read(cx).model.label()
            && (color.hue - 180.).abs() < 3.
            && (color.alpha - 0.5).abs() < 0.02
    });
    draw(cx, "colors-transparent");
    // The old color comes back in the format that is chosen now.
    click(cx, (card.x + card.w - 30., header));
    wait_for!(|app: &Workbench, _: &App| text(app).starts_with("warm rgb(255, 102, 51) and"));
    // A click gave the hover the keyboard, so it stays. Each step is one Undo.
    go(cx, away, false);
    rest(cx, 500).await;
    draw(cx, "");
    view.read_with(cx, |app, _| assert!(hovering(app).is_some()));
    key(cx, "escape");
    wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_none());
    cursor(cx, &[(0, 0)]);
    for _ in 0..5 {
        key(cx, "cmd-z");
    }
    wait_for!(|app: &Workbench, _: &App| boxed(app) == all && text(app).starts_with(TEXT));

    // The text of a color and the keyboard work, too.
    cursor(cx, &[(24, 24)]);
    command(cx, "editor.action.showHover");
    wait_for!(|app: &Workbench, _: &App| hovering(app).is_some());
    assert_eq!(label(cx), "rgba(51, 187, 255, 0.5)");
    draw(cx, "colors-keyboard");
    command(cx, "editor.action.hideHover");

    // Only a click or only the mouse over it.
    set(cx, "editor.colorDecoratorsActivatedOn", json!("click"));
    go(cx, away, false);
    let third = swatch(cx, 2);
    go(cx, third, false);
    rest(cx, 700).await;
    view.read_with(cx, |app, _| assert!(hovering(app).is_none()));
    down(cx, third);
    up(cx, third);
    wait_for!(|app: &Workbench, _: &App| hovering(app).is_some());
    draw(cx, "colors-click");
    assert_eq!(label(cx), "#00aa00");
    go(cx, away, false);
    wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_none());
    set(cx, "editor.colorDecoratorsActivatedOn", json!("hover"));
    set(cx, "editor.hover.delay", json!(1500));
    click(cx, third);
    rest(cx, 500).await;
    view.read_with(cx, |app, _| assert!(hovering(app).is_none()));
    set(cx, "editor.hover.delay", json!(100));
    go(cx, away, false);
    go(cx, third, false);
    wait_for!(|app: &Workbench, _: &App| hovering(app).is_some());
    go(cx, away, false);
    set(cx, "editor.colorDecoratorsLimit", json!(2));
    wait_for!(|app: &Workbench, _: &App| boxed(app) == ["#ff6633", "rgba(51, 187, 255, 0.5)"]);
    set(cx, "editor.colorDecoratorsLimit", json!(500));
    set(cx, "editor.defaultColorDecorators", json!("never"));
    wait_for!(|app: &Workbench, _: &App| boxed(app).is_empty() && boxes(app).is_empty());
    set(cx, "editor.defaultColorDecorators", json!("auto"));
    wait_for!(|app: &Workbench, _: &App| boxed(app) == all);
    set(cx, "editor.colorDecorators", json!(false));
    wait_for!(|app: &Workbench, _: &App| boxed(app).is_empty());
    draw(cx, "colors-off");
    set(cx, "editor.colorDecorators", json!(true));
    wait_for!(|app: &Workbench, _: &App| boxed(app) == all);

    // The picker at the cursor takes the place of a color there.
    let show = "editor.action.showOrFocusStandaloneColorPicker";
    cursor(cx, &[(8, 8)]);
    command(cx, show);
    wait_for!(|app: &Workbench, _: &App| standing(app).is_some());
    assert!(!focused(cx));
    draw(cx, "colors-replace");
    view.read_with(cx, |app, cx| {
        assert!(app.colors.standalone.as_ref().unwrap().replaces);
        assert_eq!(editor(app).read(cx).selected_range(), 5..12);
    });
    command(cx, show);
    assert!(focused(cx));
    let card = view.read_with(cx, |app, _| {
        let shown = app.colors.standalone.as_ref().unwrap();
        shown.frame.get().unwrap()
    });
    assert_eq!(card.w, 304.);
    click(cx, (card.x + 60., card.y + 13.));
    assert_eq!(label(cx), "rgb(255, 102, 51)");
    click(cx, (card.x + 9. + 110., card.y + 33. + 75.));
    // The text waits for the button.
    rest(cx, 300).await;
    draw(cx, "colors-standalone");
    view.read_with(cx, |app, _| assert!(text(app).starts_with(TEXT)));
    let picked = label(cx);
    click(cx, (card.x + card.w - 30., card.y + card.h - 18.));
    wait_for!(
        |app: &Workbench, _: &App| app.colors.standalone.is_none() && !text(app).starts_with(TEXT)
    );
    view.read_with(cx, |app, _| {
        assert_eq!(
            text(app),
            TEXT.replacen("#ff6633", &picked, 1) + &"\n".repeat(60)
        );
    });
    assert!(!focused(cx));
    key(cx, "cmd-z");
    // Without a color it begins black and writes at every cursor.
    let end = TEXT.len();
    cursor(cx, &[(0, 4), (end - 1, end - 1), (end, end)]);
    command(cx, show);
    wait_for!(|app: &Workbench, _: &App| standing(app).is_some());
    command(cx, show);
    assert_eq!(label(cx), "rgb(0, 0, 0)");
    draw(cx, "colors-insert");
    key(cx, "enter");
    wait_for!(|app: &Workbench, _: &App| text(app).matches("rgb(0, 0, 0)").count() == 3);
    view.read_with(cx, |app, _| {
        assert!(text(app).starts_with("rgb(0, 0, 0) #ff6633"));
        assert!(app.colors.standalone.is_none());
    });
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| text(app).starts_with(TEXT));
    // It leaves with Escape, another cursor, other text or the mouse on a box.
    for way in 0..5 {
        cursor(cx, &[(end - 1, end - 1)]);
        command(cx, show);
        wait_for!(|app: &Workbench, _: &App| standing(app).is_some());
        match way {
            0 => key(cx, "escape"),
            1 => key(cx, "right"),
            2 => key(cx, "y"),
            3 => {
                let first = swatch(cx, 0);
                go(cx, first, false);
            }
            _ => {
                command(cx, show);
                assert!(focused(cx));
                key(cx, "escape");
            }
        }
        draw(cx, "");
        view.read_with(cx, |app, _| {
            assert!(app.colors.standalone.is_none(), "{way}")
        });
        assert!(!focused(cx));
        go(cx, away, false);
    }
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| text(app).starts_with(TEXT));

    // An extension knows other colors and changes more than the color.
    open(cx, "b.names");
    wait_for!(|app: &Workbench, _: &App| app
        .active_path()
        .is_some_and(|path| path.ends_with("b.names"))
        && boxed(app) == ["orange", "blue"]
        && boxes(app).len() == 2);
    let orange = swatch(cx, 0);
    go(cx, orange, false);
    wait_for!(|app: &Workbench, _: &App| hovering(app).is_some());
    draw(cx, "colors-extension");
    let card = in_hover(cx);
    assert_eq!(label(cx), "orange");
    let strips = card.x + card.w - 9. - 25.;
    click(cx, (strips + 12., card.y + 33. + 100.));
    wait_for!(
        |app: &Workbench, _: &App| text(app) == "// 1 changes\nlet a = blue;\nlet b = blue;\n"
    );
    click(cx, (card.x + 9. + 5., card.y + 33. + 140.));
    wait_for!(
        |app: &Workbench, _: &App| text(app) == "// 2 changes\nlet a = dark;\nlet b = blue;\n"
    );
    key(cx, "escape");
    go(cx, away, false);
    wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_none());
    cursor(cx, &[(0, 0)]);
    key(cx, "cmd-z");
    key(cx, "cmd-z");
    wait_for!(|app: &Workbench, _: &App| text(app) == NAMES && boxed(app) == ["orange", "blue"]);

    // A text without a name has the same.
    command(cx, "workbench.action.files.newUntitledFile");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            editor(app).update(cx, |state, cx| state.insert("a #0f0 b", w, cx));
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| boxed(app) == ["#0f0"] && boxes(app).len() == 1);
    let green = swatch(cx, 0);
    go(cx, green, false);
    wait_for!(|app: &Workbench, _: &App| hovering(app).is_some());
    draw(cx, "colors-untitled-box");
    key(cx, "escape");
    go(cx, away, false);
    wait_for!(|app: &Workbench, _: &App| app.hovers.card.is_none());
    cursor(cx, &[(4, 4)]);
    command(cx, show);
    wait_for!(|app: &Workbench, _: &App| standing(app).is_some());
    command(cx, show);
    // A short color has no format of its own.
    assert_eq!(label(cx), "rgb(0, 255, 0)");
    draw(cx, "colors-untitled");
    let old = view.read_with(cx, |app, cx| editor(app).read(cx).value().to_string());
    assert_eq!(old, "a #0f0 b");
    key(cx, "enter");
    let mut new = old.clone();
    for _ in 0..50 {
        rest(cx, 40).await;
        draw(cx, "");
        new = view.read_with(cx, |app, cx| editor(app).read(cx).value().to_string());
        if new != old {
            break;
        }
    }
    assert_eq!(new, "a rgb(0, 255, 0) b");

    // The commands of the picker are in the list only while it is there.
    view.read_with(cx, |app, _| {
        assert!(app.color_command_listed(colors::SHOW));
        assert!(!app.color_command_listed(colors::HIDE));
    });
    println!(
        "Verified boxes before colors, the picker in a hover and at the cursor, formats, edits of extensions and the settings for colors."
    );
}
