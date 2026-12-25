use super::*;

fn fit(position: Position, visible: bool, extent: [f32; 2]) -> Layout {
    Layout::fit(
        position,
        visible,
        [300., 35.],
        extent,
        [190., 110.],
        [350., 245.],
    )
}

#[test]
fn four_positions_reserve_one_axis_and_only_offset_the_leading_edges() {
    for (position, origin, editor, panel) in [
        (Position::Left, [650., 35.], [530., 700.], [350., 700.]),
        (Position::Right, [300., 35.], [530., 700.], [350., 700.]),
        (Position::Top, [300., 280.], [880., 455.], [880., 245.]),
        (Position::Bottom, [300., 35.], [880., 455.], [880., 245.]),
    ] {
        let layout = fit(position, true, [880., 700.]);
        assert_eq!(layout.origin, origin);
        assert_eq!(layout.editor, editor);
        assert_eq!(layout.panel, panel);
        let hidden = fit(position, false, [880., 700.]);
        assert_eq!(hidden.origin, [300., 35.]);
        assert_eq!(hidden.editor, [880., 700.]);
    }
}

#[test]
fn side_bars_beside_the_editors_leave_the_panel_its_width() {
    let layout = fit(Position::Bottom, true, [880., 700.]).between([100., 200.]);
    assert_eq!(layout.origin, [400., 35.]);
    assert_eq!(layout.editor, [580., 455.]);
    assert_eq!(layout.panel, [880., 245.]);
}

#[test]
fn a_maximized_panel_takes_the_room_and_remembers_the_editors() {
    for (_, _, position) in Position::MENU {
        let usual = fit(position, true, [880., 700.]);
        let layout = usual.filled();
        assert!(layout.maximized && !usual.maximized);
        assert_eq!(layout.panel, [880., 700.]);
        assert_eq!((layout.origin, layout.editor), (usual.origin, usual.editor));
    }
    let older: Placement = serde_json::from_str(r#"{"position":"top","width":300.0}"#).unwrap();
    assert!(!older.maximized);
}

#[test]
fn drag_stays_attached_to_the_pointer_from_every_edge() {
    for (position, size) in [
        (Position::Left, 395.),
        (Position::Right, 305.),
        (Position::Top, 215.),
        (Position::Bottom, 275.),
    ] {
        let layout = fit(position, true, [880., 700.]);
        let start = [111., 208.];
        let drag = layout.drag(start, [350., 245.]);
        assert_eq!(drag.extent(start), layout.panel[position.axis()]);
        assert_eq!(drag.extent([156., 178.]), size);
    }
}

#[test]
fn a_temporarily_small_window_never_yields_negative_or_overlapping_extents() {
    for (_, _, position) in Position::MENU {
        let axis = position.axis();
        for edge in [0., 1., 100., 320., 460., 1120.] {
            let layout = fit(position, true, [edge, edge]);
            assert!(layout.editor[axis] >= 0.);
            assert!(layout.panel[axis] >= 0.);
            assert!((layout.editor[axis] + layout.panel[axis] - edge).abs() < 0.01);
            assert!(layout.panel[axis] <= layout.maximum);
            assert!(layout.panel[axis] >= layout.minimum);
        }
        let expanded = fit(position, true, [1120., 1120.]);
        assert_eq!(expanded.panel[axis], [350., 245.][axis]);
    }
}

#[test]
fn explicit_placement_wins_over_configuration_until_reset() {
    let placement = Placement::default();
    assert_eq!(placement.resolve(None), Position::Bottom);
    assert_eq!(placement.resolve(Some("invalid")), Position::Bottom);
    assert_eq!(placement.resolve(Some("left")), Position::Left);
    let moved = Placement {
        position: Some(Position::Top),
        width: 412.,
        maximized: true,
    };
    assert_eq!(moved.resolve(Some("right")), Position::Top);
    assert_eq!(Placement::default().resolve(Some("right")), Position::Right);
    let small = Placement {
        width: -5.,
        ..moved
    }
    .validated();
    assert_eq!(small.width, MIN_WIDTH);
}
