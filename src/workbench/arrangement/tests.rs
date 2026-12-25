use super::*;

#[test]
fn bars_follow_the_side_and_the_panel_takes_room_from_them() {
    let bars = [252., 390.];
    let columns = |right, panel| Columns::new(right, 48., bars, panel);
    let left = columns(false, None);
    assert_eq!((left.outer(), left.inner()), ([300., 390.], [0., 0.]));
    let right = columns(true, None);
    assert_eq!((right.outer(), right.inner()), ([390., 300.], [0., 0.]));
    // The activity bar always goes from the top to the bottom.
    for (alignment, outer, inner) in [
        (Alignment::Center, [300., 390.], [0., 0.]),
        (Alignment::Justify, [48., 0.], [252., 390.]),
        (Alignment::Left, [48., 390.], [252., 0.]),
        (Alignment::Right, [300., 0.], [0., 390.]),
    ] {
        let at = columns(false, Some(alignment));
        assert_eq!((at.outer(), at.inner()), (outer, inner), "{alignment:?}");
    }
    let at = columns(true, Some(Alignment::Left));
    assert_eq!((at.outer(), at.inner()), ([0., 300.], [390., 0.]));
    let at = columns(true, Some(Alignment::Right));
    assert_eq!((at.outer(), at.inner()), ([390., 48.], [0., 252.]));
}

#[test]
fn every_command_is_listed_and_knows_what_it_does() {
    let listed = COMMANDS.iter().filter(|entry| handles(entry.0));
    assert_eq!(listed.count(), 18);
    // Only menus have these.
    assert_eq!(action(ICONS_COMPACT), Some(Action::Icons { compact: true }));
    assert_eq!(
        action(cards::COMPACT),
        Some(Action::Density { compact: true })
    );
    let place = |name: &str| action(&format!("workbench.action.activityBarLocation.{name}"));
    assert_eq!(place("hide"), Some(Action::Activity(ActivityBar::Hidden)));
    assert_eq!(place("default"), Some(Action::Activity(ActivityBar::Side)));
    assert_eq!(place("left"), None);
    assert_eq!(action(TOGGLE_EDITOR), Some(Action::Maximize));
    let align = |name: &str| action(&format!("workbench.action.alignPanel{name}"));
    assert_eq!(align("Justify"), Some(Action::Align(Alignment::Justify)));
    for (_, _, place) in ActivityBar::MENU {
        assert_eq!(ActivityBar::read(Some(place.key())), place);
    }
    assert_eq!(ActivityBar::read(Some("left")), ActivityBar::Side);
    assert_eq!(ActivityBar::read(None), ActivityBar::Side);
}
