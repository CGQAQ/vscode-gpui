//! Places where edges meet: one drag moves all of them.
use super::*;
use gpui::{AsyncApp, MouseMoveEvent, PlatformInput, point};

pub(super) fn launch(root: &Path) -> Launch {
    for name in ["one.txt", "two.txt"] {
        fs::write(root.join(name), "some words\n".repeat(60)).unwrap();
    }
    Launch::from_args([root.as_os_str().to_owned()]).unwrap()
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    root: &Path,
    draw: impl Fn(&mut AsyncApp, &str),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
    click: impl Fn(&mut AsyncApp, f32, f32, usize),
) {
    let root = &workspace::canonicalize(root).unwrap();
    let with = |cx: &mut AsyncApp, run: &dyn Fn(&mut Workbench, &mut Window, &mut Context<_>)| {
        view.downgrade().update_in(cx, run).unwrap();
        draw(cx, "");
        draw(cx, "");
    };
    let run = |cx: &mut AsyncApp, id: &'static str| {
        with(cx, &|app, w, cx| app.command(&Cmd(id), w, cx));
    };
    with(cx, &|app, w, cx| {
        assert!(app.open_file(&root.join("one.txt"), None, w, cx));
    });
    run(cx, "workbench.action.splitEditorRight");
    run(cx, "workbench.action.splitEditorDown");
    with(cx, &|app, w, cx| app.focus_group_at(0, w, cx));
    run(cx, "workbench.action.splitEditorDown");

    // Where the borders of the left rows, the columns and the right rows are.
    let parts = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let groups::Layout::Split {
                stacked: false,
                fraction,
                children,
            } = &app.groups.layout
            else {
                panic!("two columns");
            };
            [children[0].root().1, *fraction, children[1].root().1]
        })
    };
    let corners = |cx: &mut AsyncApp| {
        draw(cx, "");
        let mut all = view.read_with(cx, |app, _| app.sashes.corners());
        // The panel can be pulled out of the lower border.
        all.retain(|at| at.y < 700.);
        all.sort_by(|a, b| a.x.total_cmp(&b.x));
        all
    };
    let bar = |cx: &mut AsyncApp| view.read_with(cx, |app, _| app.sidebar_width);
    assert_eq!(parts(cx), [0.5, 0.5, 0.5]);
    let all = corners(cx);
    assert_eq!(all.len(), 2, "{all:?}");
    let (side, middle) = (all[0], all[1]);

    // The middle moves the columns and both rows.
    drag(
        cx,
        middle.x + 3.,
        middle.y + 3.,
        middle.x + 90.,
        middle.y + 60.,
    );
    let [left, columns, right] = parts(cx);
    assert!(columns > 0.55 && left > 0.55, "{left} {columns}");
    assert_eq!(left, right);
    // A row alone also moves the other one.
    let [side_at, middle_at] = corners(cx)[..] else {
        panic!("two corners");
    };
    assert!(middle_at.x > middle.x + 80. && middle_at.y > middle.y + 50.);
    let x = (side_at.x + middle_at.x) / 2.;
    drag(cx, x, middle_at.y, x, middle.y - 40.);
    let [above, still, beside] = parts(cx);
    assert!(above < 0.5 && above == beside, "{above} {beside}");
    assert_eq!(still, columns);

    // The end at the side bar moves that as well.
    let (width, at) = (bar(cx), corners(cx)[0]);
    assert!((at.x - side.x).abs() < 1.);
    drag(cx, at.x + 1., at.y, at.x + 50., at.y + 30.);
    assert!(bar(cx) > width + 40., "{width} {}", bar(cx));
    let [lower, _, both] = parts(cx);
    assert!(lower > above && lower == both, "{lower} {above}");

    // All edges of a corner light up.
    with(cx, &|app, _, cx| {
        for (name, value) in [("hoverDelay", json!(0)), ("size", json!(8))] {
            let name = format!("workbench.sash.{name}");
            app.write_preference(false, &name, value, cx).unwrap();
        }
        app.apply_settings(cx);
    });
    let hover = |cx: &mut AsyncApp, x: f32, y: f32| {
        with(cx, &|_, w, cx| {
            let event = PlatformInput::MouseMove(MouseMoveEvent {
                position: point(px(x), px(y)),
                ..Default::default()
            });
            w.defer(cx, |w, cx| {
                w.dispatch_event(event, cx);
            });
        });
    };
    let lit = |cx: &mut AsyncApp| {
        view.read_with(cx, |app, _| {
            let bars = [app.sash_is_lit(&"sidebar-edge".into())];
            let groups =
                [1_usize, 2, 3].map(|gap| app.sash_is_lit(&("editor-divider", gap).into()));
            (bars[0], groups)
        })
    };
    let center = corners(cx)[1];
    hover(cx, center.x, center.y);
    assert_eq!(lit(cx), (false, [true, true, true]));
    draw(cx, "edge-corners-lit");
    hover(cx, center.x + 90., center.y);
    assert_eq!(lit(cx), (false, [true, false, true]));
    let edge = corners(cx)[0];
    hover(cx, edge.x, edge.y);
    assert_eq!(lit(cx), (true, [true, false, false]));
    hover(cx, center.x + 90., center.y + 60.);
    assert_eq!(lit(cx), (false, [false, false, false]));

    // Two clicks give all of them their usual size.
    let center = corners(cx)[1];
    click(cx, center.x, center.y, 1);
    click(cx, center.x, center.y, 2);
    draw(cx, "");
    assert_eq!(parts(cx), [0.5, 0.5, 0.5]);

    // Rows at different places move alone.
    with(cx, &|app, _, _| app.groups.resize_at(3, 0.7));
    let all = corners(cx);
    assert_eq!(all.len(), 3, "{all:?}");
    let low = all[1..].iter().find(|at| at.y > all[0].y + 20.).unwrap();
    drag(cx, low.x, low.y, low.x - 40., low.y + 20.);
    let [left, columns, right] = parts(cx);
    assert_eq!(left, 0.5);
    assert!(columns < 0.5 && right > 0.7, "{columns} {right}");
    drag(cx, all[0].x + 60., all[0].y, all[0].x + 60., all[0].y - 30.);
    assert!(parts(cx)[0] < 0.5);
    assert_eq!(parts(cx)[2], right);

    // The panel meets the side bar.
    run(cx, "panel");
    let sizes = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, _| {
                (app.sidebar_width, app.panel_layout(w).panel[1])
            })
            .unwrap()
    };
    let (width, height) = sizes(cx);
    let all = corners(cx);
    let lowest = all.iter().filter(|at| (at.x - all[0].x).abs() < 1.);
    let at = *lowest.max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
    drag(cx, at.x, at.y, at.x + 30., at.y - 40.);
    draw(cx, "edge-corners-panel");
    let after = sizes(cx);
    assert!(after.0 > width + 20. && after.1 > height + 30., "{after:?}");
    println!(
        "Verified corners of editor groups, side bar and panel that move several edges, rows of a square that move together, their light and two clicks."
    );
}
