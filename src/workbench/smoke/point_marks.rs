//! Tips and a faint icon for breakpoints beside the numbers, in each editor
//! of a file, and clicks there that make another editor the active one.
use super::*;
use gpui::{
    AnyWindowHandle, AsyncApp, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    PlatformInput, Point, point,
};
use gpui_kit::component::input::{GutterColumn, InputHitArea};

/// The place beside a row, in the column for icons or over the numbers.
pub(super) fn beside(editor: &EditorState, row: usize, wanted: GutterColumn) -> Point<Pixels> {
    let row = editor.row_bounds(row).unwrap();
    let left = editor.input_bounds().left();
    let mut places = (0..200).map(|x| point(left + px(x as f32), row.center().y));
    let place = places.find(|place| {
        matches!(
            editor.hit_test(*place).map(|hit| hit.area),
            Some(InputHitArea::Gutter { column: Some(column), .. }) if column == wanted
        )
    });
    place.unwrap() + point(px(3.), px(0.))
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
    let base = root.with_file_name("counting");
    let command = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let send = |cx: &mut AsyncApp, input: Vec<PlatformInput>| {
        let sent = handle.update(cx, |_, w, cx| {
            for input in input {
                w.dispatch_event(input, cx);
            }
        });
        sent.unwrap();
        draw(cx, "");
    };
    // What the mouse is over appears first, and tips belong to it.
    let move_to = |cx: &mut AsyncApp, position: Point<Pixels>| {
        for position in [position - point(px(1.), px(0.)), position] {
            send(
                cx,
                vec![PlatformInput::MouseMove(MouseMoveEvent {
                    position,
                    ..Default::default()
                })],
            );
            draw(cx, "");
        }
    };
    let click = |cx: &mut AsyncApp, position| {
        let button = MouseButton::Left;
        send(
            cx,
            vec![
                PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
                PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position,
                    click_count: 1,
                    ..Default::default()
                }),
            ],
        );
        draw(cx, "");
    };
    let rest = async |cx: &mut AsyncApp, position, name: &str| {
        move_to(cx, position);
        let step = view::tip_delay::delay() / 5;
        let mut calm = 0;
        for _ in 0..60 {
            cx.background_executor().timer(step).await;
            draw(cx, "");
            // A new size of the window asks the system where its mouse is.
            let now = handle.update(cx, |_, w, _| w.mouse_position()).unwrap();
            calm += 1;
            if now != position {
                move_to(cx, position);
                calm = 0;
            }
            if calm > 8 {
                break;
            }
        }
        draw(cx, name);
    };
    let place = |cx: &mut AsyncApp, editor: &Entity<EditorState>, row, column| {
        editor.read_with(cx, |editor, _| beside(editor, row, column))
    };
    let (icons, numbers) = (GutterColumn::Icons, GutterColumn::LineNumbers);
    let lines = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let points = app.debug.points.iter();
            points.map(|point| point.line).collect::<Vec<_>>()
        })
    };
    // The editor of each group, the active one first.
    let editors = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let mut groups: Vec<_> = (0..app.groups.len()).collect();
            groups.sort_by_key(|group| *group != app.groups.focused());
            let shown = groups.into_iter().filter_map(|group| {
                let ix = app.groups.showing(group)?;
                app.tabs[ix].editor().cloned()
            });
            shown.collect::<Vec<_>>()
        })
    };
    let tips = |cx: &mut AsyncApp, editor: &Entity<EditorState>| {
        view.read_with(cx, |app, _| {
            app.points_beside(editor.entity_id()).unwrap().points
        })
    };

    wait_for!(
        |app: &Workbench, _: &App| app.debug.languages.as_deref() == Some(&["counter".to_owned()])
    );
    // A file without a debugger has neither tips nor the icon.
    let own = editors(cx).remove(0);
    let at = place(cx, &own, 0, icons);
    move_to(cx, at);
    view.read_with(cx, |app, _| {
        assert_eq!(app.debug.hint, None);
        assert!(!app.points_beside(own.entity_id()).unwrap().adds);
    });
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            app.open_file(&base.join("demo.counter"), Some(Pos::default()), w, cx);
        })
        .unwrap();
    wait_for!(|app: &Workbench, _: &App| {
        app.tabs[app.active].doc().unwrap().language() == "counter"
    });
    draw(cx, "");

    // Over the numbers the icon comes without a tip, and beside them with one.
    let own = editors(cx).remove(0);
    let at = place(cx, &own, 2, numbers);
    move_to(cx, at);
    let hint = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.debug.hint);
    assert_eq!(hint(cx), Some((own.entity_id(), 2)));
    draw(cx, "point-marks-hint");
    let at = place(cx, &own, 3, icons);
    move_to(cx, at);
    assert_eq!(hint(cx), Some((own.entity_id(), 3)));
    rest(cx, at, "point-marks-tip").await;
    click(cx, at);
    assert_eq!(lines(cx), [4]);
    assert_eq!(hint(cx), None);
    // The next breakpoint has a condition, which its tip says.
    command(cx, "debug.condition");
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let input = app.debug.widget.as_ref().unwrap().input.clone();
            input.update(cx, |input, cx| input.set_value("count == 7", w, cx));
        })
        .unwrap();
    key(cx, "enter");
    draw(cx, "");
    let mut found = tips(cx, &own);
    found.sort();
    assert_eq!(found[0], (0, "Condition: count == 7".to_owned()));
    // One without a condition says where it is.
    assert!(found[1].0 == 3 && found[1].1.ends_with("demo.counter"));
    let at = place(cx, &own, 0, icons);
    rest(cx, at, "point-marks-condition").await;

    // A second editor of the file has the same icons, also in the text and
    // beside the scroll bar, and a click there is enough.
    view.update(cx, |app, cx| {
        app.write_preference(
            false,
            "debug.showBreakpointsInOverviewRuler",
            json!(true),
            cx,
        )
        .unwrap();
        app.apply_settings(cx);
    });
    command(cx, "workbench.action.splitEditorRight");
    let [active, other] = editors(cx).try_into().unwrap();
    assert_ne!(active, other);
    assert_eq!(tips(cx, &active), tips(cx, &other));
    let group = view.read_with(cx, |app, _| app.groups.focused());
    view.read_with(cx, |app, _| {
        for editor in [&active, &other] {
            assert!(app.debug.places.has_ruler(editor.entity_id()));
        }
    });
    let at = place(cx, &other, 1, icons);
    move_to(cx, at);
    assert_eq!(hint(cx), Some((other.entity_id(), 1)));
    draw(cx, "point-marks-split");
    click(cx, at);
    assert_eq!(lines(cx), [1, 2, 4]);
    view.read_with(cx, |app, _| {
        assert_ne!(app.groups.focused(), group);
        assert!(matches!(app.tabs[app.active], Tab::Doc(_)));
    });
    // Another click takes it away, from the same place.
    click(cx, at);
    assert_eq!(lines(cx), [1, 4]);
    view.downgrade()
        .update_in(cx, |app, w, cx| {
            let at = Pos {
                line: 1,
                character: 4,
            };
            app.open_file(&base.join("demo.counter"), Some(at), w, cx);
        })
        .unwrap();
    key(cx, "shift-f9");
    draw(cx, "");
    let shown = editors(cx);
    view.read_with(cx, |app, cx| {
        for editor in &shown {
            assert_eq!(app.point_spaces(editor.entity_id(), cx).len(), 1);
        }
    });
    // The text makes room for the icon a moment later.
    for editor in &shown {
        wait_for!(|_: &Workbench, cx: &App| {
            let editor = editor.read(cx);
            let start = |offset| editor.range_to_bounds(&(offset..offset)).unwrap().left();
            start(10) - start(9) > (start(9) - start(8)) * 1.5
        });
    }
    draw(cx, "point-marks-inside");

    // The other half of a split tab works the same way.
    command(cx, "workbench.action.closeEditorsInOtherGroups");
    command(cx, "workbench.action.toggleSplitEditorInGroup");
    draw(cx, "");
    let half = view.read_with(cx, |app, _| {
        let (editor, ..) = app.other_half(app.active).unwrap();
        editor.clone()
    });
    let side = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.half_of(&half).unwrap().1);
    let was = side(cx);
    let at = place(cx, &half, 4, icons);
    move_to(cx, at);
    assert_eq!(hint(cx), Some((half.entity_id(), 4)));
    click(cx, at);
    assert!(lines(cx).contains(&5));
    assert_ne!(side(cx), was);
    draw(cx, "point-marks-halves");
    println!(
        "Verified tips and the faint icon for breakpoints beside lines, and clicks in each editor of a file."
    );
}
