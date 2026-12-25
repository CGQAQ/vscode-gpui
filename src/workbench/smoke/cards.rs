//! The side bars, the panel and the editors as cards, in both densities, with
//! both styles of tabs, own sizes and the bars at the other side.
use super::*;
use crate::workbench::{
    arrangement::{self, Alignment},
    cards,
};
use gpui::AsyncApp;

pub(super) fn launch(root: &Path) -> Launch {
    let base = root.with_file_name("cards");
    fs::create_dir(&base).unwrap();
    for n in 0..14 {
        fs::write(base.join(format!("a-longer-name-{n:02}.txt")), "one\ntwo\n").unwrap();
    }
    let file = |n: usize| base.join(format!("a-longer-name-{n:02}.txt")).into();
    Launch {
        files: (0..3).map(file).collect(),
        project: workspace::Project::open(vec![base.clone()]).unwrap(),
        disable_extensions: true,
        extensions: vec![],
    }
}

pub(super) async fn exercise(
    view: &Entity<Workbench>,
    cx: &mut AsyncApp,
    draw: impl Fn(&mut AsyncApp, &str),
    key: impl Fn(&mut AsyncApp, &'static str),
    drag: impl Fn(&mut AsyncApp, f32, f32, f32, f32),
) {
    let run = |cx: &mut AsyncApp, id: &'static str| {
        view.downgrade()
            .update_in(cx, |app, w, cx| app.command(&Cmd(id), w, cx))
            .unwrap();
        draw(cx, "");
    };
    let set = |cx: &mut AsyncApp, name: &'static str, value: Value| {
        view.update(cx, |app, cx| {
            app.set_preference(false, name, value, cx);
        });
        draw(cx, "");
    };
    let open = |cx: &mut AsyncApp, n: usize| {
        let name = format!("a-longer-name-{n:02}.txt");
        let path = view.read_with(cx, |app, _| app.workspace.root.join(name));
        view.downgrade()
            .update_in(cx, |app, w, cx| app.open_file(&path, None, w, cx))
            .unwrap();
        draw(cx, "");
    };
    // Left, top, right and bottom of the text.
    let text = |cx: &mut AsyncApp| {
        draw(cx, "");
        draw(cx, "");
        let bounds = view.read_with(cx, |app, cx| {
            let editor = app.tabs[app.active].editor().unwrap();
            editor.read(cx).input_bounds()
        });
        [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()].map(f32::from)
    };
    let moved = |found: [f32; 4], from: [f32; 4], by: [f32; 4]| {
        let wanted = [0, 1, 2, 3].map(|at| from[at] + by[at]);
        let off = (found.iter().zip(wanted)).any(|(a, b)| (a - b).abs() > 0.6);
        assert!(!off, "Expected {wanted:?}, got {found:?}");
    };
    view.downgrade()
        .update_in(cx, |app, w, cx| app.show_side(Sidebar::Explorer, w, cx))
        .unwrap();
    run(cx, "problems");
    open(cx, 1);
    let usual = text(cx);
    assert_eq!(cards::heading("Explorer"), "EXPLORER");
    draw(cx, "cards-off");

    // The gap at the edges of the window is 4 pixels wide, as the one between
    // two cards, and each card has a line around it.
    set(cx, cards::MODERN, json!(true));
    moved(text(cx), usual, [12. + 4. + 1., 1., -4. - 1., -1.]);
    assert_eq!(cards::heading("Explorer"), "Explorer");
    draw(cx, "cards-default");
    let side = view.read_with(cx, |app, _| app.sidebar_width);
    // In the middle of the gap.
    let edge = 60. + side + 2.;
    drag(cx, edge, 300., edge + 30., 300.);
    let wider = view.read_with(cx, |app, _| app.sidebar_width);
    assert!((wider - side - 30.).abs() < 3.5, "{side} {wider}");
    view.update(cx, |app, _| app.sidebar_width = side);
    let panel = |cx: &mut AsyncApp| {
        view.downgrade()
            .update_in(cx, |app, w, _| {
                let layout = app.panel_layout(w);
                (layout.origin[1] + layout.editor[1], layout.panel[1])
            })
            .unwrap()
    };
    let (top, height) = panel(cx);
    drag(cx, 700., top + 2., 700., top - 38.);
    let higher = panel(cx);
    assert!((higher.1 - height - 40.).abs() < 0.6, "{height} {higher:?}");
    drag(cx, 700., top - 38., 700., top + 2.);
    assert!((panel(cx).1 - height).abs() < 0.6);

    run(cx, cards::COMPACT);
    let density = view.read_with(cx, |app, _| app.settings.get(cards::DENSITY, "").clone());
    assert_eq!(density, "compact");
    moved(text(cx), usual, [4., 1., -1., -1.]);
    draw(cx, "cards-compact");
    run(cx, "workbench.action.customizeLayout");
    key(cx, "up");
    draw(cx, "cards-customize");
    key(cx, "escape");
    run(cx, cards::DEFAULT);

    // The bars at the other side, and a panel below them.
    set(cx, cards::TABS, json!("pill"));
    set(cx, cards::CAPITALS, json!(true));
    set(
        cx,
        cards::SIZES,
        json!({"panels.cornerRadius": 3, "panels.spacing": 12}),
    );
    draw(cx, "");
    assert_eq!(cards::heading("Explorer"), "EXPLORER");
    run(cx, "secondary");
    run(cx, arrangement::TOGGLE_SIDE);
    run(cx, "workbench.action.alignPanelJustify");
    view.read_with(cx, |app, _| {
        assert!(app.secondary.visible && app.alignment() == Alignment::Justify);
    });
    draw(cx, "cards-right");
    let (side, edge) = view
        .downgrade()
        .update_in(cx, |app, w, _| {
            let edge = f32::from(w.viewport_size().width) - app.activity_width();
            (app.sidebar_width, edge - app.sidebar_width + 6.)
        })
        .unwrap();
    drag(cx, edge, 300., edge - 20., 300.);
    let wider = view.read_with(cx, |app, _| app.sidebar_width);
    assert!((wider - side - 14.).abs() < 1.5, "{side} {wider}");
    view.update(cx, |app, _| app.sidebar_width = side);
    run(cx, "secondary");
    for n in 3..14 {
        open(cx, n);
    }
    set(cx, "workbench.editor.wrapTabs", json!(true));
    open(cx, 4);
    draw(cx, "cards-pill-rows");
    set(cx, cards::TABS, json!("connected"));
    draw(cx, "cards-rows");
    set(cx, "workbench.editor.wrapTabs", json!(false));

    // Without the look all is as before.
    run(cx, "workbench.action.alignPanelCenter");
    run(cx, arrangement::TOGGLE_SIDE);
    set(cx, cards::MODERN, json!(false));
    open(cx, 1);
    moved(text(cx), usual, [0.; 4]);
    assert_eq!(cards::heading("Explorer"), "EXPLORER");
    draw(cx, "cards-off-again");
    println!(
        "Verified the bars, the panel and the editors as cards in both densities, with both styles of tabs, own sizes and the bars at the right."
    );
}
