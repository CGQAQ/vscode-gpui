use super::*;

fn contribution(owner: &str, id: &str, tree: bool) -> host::ViewContribution {
    let title = format!("Title of {id}");
    let view = json!({"viewId":id, "extensionId":owner, "tree":tree, "title":title});
    serde_json::from_value(view).unwrap()
}

/// Give a view a place of its own.
fn move_view(layout: &mut Locations, view: &str, side: Side) {
    let to = layout.places.make(side);
    layout.places.move_view(view, &to, view);
}

fn move_builtin(layout: &mut Locations, kind: Builtin, side: Side) {
    (layout.places).move_container(kind.container(), side, Side::Primary);
}

#[test]
fn moves_follow_stable_ids_across_reordering_and_reset_to_manifest_defaults() {
    let page = contribution("Fixture.Ext", "page", false);
    let files = contribution("Fixture.Ext", "files", true);
    let left = Key::new(&files);
    let right = Key::new(&page);
    let mut layout = Locations::default();
    layout.replace([vec![files.clone()], vec![page.clone()], vec![]]);
    assert!(layout.in_primary("files"));
    assert_eq!(layout.side("page"), Side::Secondary);
    move_view(&mut layout, "files", Side::Secondary);
    move_view(&mut layout, "page", Side::Primary);
    assert!(!layout.matching(&left, Side::Primary));
    assert!(!layout.matching(&right, Side::Secondary));
    layout.replace([
        vec![contribution("Fixture.Ext", "other", false), files],
        vec![page],
        vec![],
    ]);
    assert!(layout.matching(&left, Side::Secondary));
    assert!(layout.matching(&right, Side::Primary));
    assert_eq!(layout.promoted().next().unwrap().view_id, "page");
    assert!(layout.in_primary("other"));
    layout.places.move_view("files", "files", "files");
    assert!(layout.in_primary("files") && !layout.moved_away("files"));
    layout.places.clear();
    assert!(!layout.in_primary("page"));
    assert_eq!(layout.side("page"), Side::Secondary);
    assert_eq!(layout.promoted().count(), 0);
}

#[test]
fn hidden_views_and_replacement_extensions_cannot_inherit_a_saved_selection() {
    let view = contribution("Original.Owner", "view", false);
    let key = Key::new(&view);
    let mut layout = Locations::default();
    layout.replace([vec![], vec![view], vec![]]);
    move_view(&mut layout, "view", Side::Primary);
    layout.replace([vec![], vec![], vec![]]);
    assert!(!layout.in_primary("view"));
    assert!(!layout.matching(&key, Side::Primary));
    assert!(layout.in_primary("legacy-unlisted-provider"));
    layout.declared.insert("initially-hidden".into());
    assert!(!layout.in_primary("initially-hidden"));
    for (owner, tree) in [("other.owner", false), ("original.owner", true)] {
        layout.replace([vec![], vec![contribution(owner, "view", tree)], vec![]]);
        assert!(!layout.matching(&key, Side::Primary));
    }
    let view = contribution("original.owner", "view", false);
    layout.replace([vec![], vec![view], vec![]]);
    assert!(layout.matching(&key, Side::Primary));
}

#[test]
fn snapshots_recover_selection_and_last_focus_without_titles_or_provider_handles() {
    let page = contribution("Fixture.Ext", "page", false);
    let files = contribution("Fixture.Ext", "files", true);
    let key = Key::new(&files);
    let mut layout = Locations::default();
    layout.replace([vec![page, files], vec![], vec![]]);
    move_view(&mut layout, "files", Side::Secondary);
    layout.collapse("page", true);
    let saved = Snapshot {
        native: Default::default(),
        primary: layout.selected(Some("page")),
        secondary: layout.selected(Some("files")),
        last: Some(key),
        secondary_open: true,
        moved: vec![],
        shapes: layout.shapes,
        ..Default::default()
    };
    let json = serde_json::to_string(&saved).unwrap();
    assert!(!json.contains("Title"));
    assert!(!json.contains("handle"));
    let restored: Snapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(saved, restored);
    assert_eq!(restored.last, restored.secondary);
}

#[test]
fn a_native_view_has_one_home_and_never_falls_back_to_itself_when_moved() {
    let mut layout = Locations::default();
    for view in Builtin::ALL {
        assert_eq!(view.sidebar().builtin(), Some(view));
        assert_eq!(layout.builtin_side(view), Side::Primary);
        let before = layout.primary_or_fallback(Sidebar::Explorer);
        assert_eq!(before, view.sidebar());
        move_builtin(&mut layout, view, Side::Secondary);
        assert_eq!(layout.builtin_side(view), Side::Secondary);
        assert_ne!(layout.primary_or_fallback(before), before);
    }
    assert_eq!(
        layout.primary_or_fallback(Sidebar::Explorer),
        Sidebar::Empty
    );
    assert_eq!(layout.builtins_at(Side::Secondary).count(), 6);
    for other in [Sidebar::Hierarchy, Sidebar::Views] {
        assert_eq!(other.builtin(), None);
        assert_eq!(layout.primary_or_fallback(other), other);
    }
    move_builtin(&mut layout, Builtin::Git, Side::Primary);
    assert_eq!(layout.primary_or_fallback(Sidebar::Empty), Sidebar::Git);
    move_builtin(&mut layout, Builtin::Search, Side::Panel);
    let panel: Vec<_> = layout.builtins_at(Side::Panel).collect();
    assert_eq!(panel, [Builtin::Search]);
}

#[test]
fn native_selections_round_trip_and_normalize_old_or_inconsistent_layouts() {
    let old: Snapshot = serde_json::from_str(r#"{"moved":[],"secondary_open":false}"#).unwrap();
    assert_eq!(old.native, Builtins::default());
    // Another folder may have moved them since.
    let mut layout = Locations::default();
    move_builtin(&mut layout, Builtin::Search, Side::Panel);
    move_builtin(&mut layout, Builtin::Git, Side::Secondary);
    let mut native = Builtins {
        primary: Some(Builtin::Search),
        secondary: Some(Builtin::Explorer),
        panel: Some(Builtin::Git),
        last: Some(Builtin::Git),
        ..Default::default()
    };
    layout.settle_builtins(&mut native);
    assert_eq!(native.primary, None);
    assert_eq!(native.secondary, None);
    assert_eq!(native.panel, None);
    native.primary = Some(Builtin::Explorer);
    native.secondary = Some(Builtin::Git);
    let saved = Snapshot {
        native,
        secondary_open: true,
        ..old
    };
    let json = serde_json::to_string(&saved).unwrap();
    let mut restored: Snapshot = serde_json::from_str(&json).unwrap();
    layout.settle_builtins(&mut restored.native);
    assert_eq!(restored, saved);
}

#[test]
fn places_of_earlier_versions_can_still_be_read() {
    let old = json!({"native":{"moved":["Git"],"primary":null,"secondary":"Git","last":null},
        "moved":[{"key":{"owner":"a.b","id":"view","tree":true},"side":"Primary"}],
        "primary":null,"secondary":null,"secondary_open":true,"last":null});
    let saved: Snapshot = serde_json::from_value(old).unwrap();
    assert_eq!(saved.native.moved, [Builtin::Git].into());
    assert_eq!(saved.moved[0].side, Side::Primary);
    let new = serde_json::to_string(&Snapshot::default()).unwrap();
    assert!(!new.contains("moved"));
}

#[test]
fn choosing_native_before_provider_discovery_cancels_pending_selection_without_losing_placement() {
    let tree = contribution("Owner", "Explorer", true);
    let key = Key::new(&tree);
    let mut layout = Locations::default();
    move_builtin(&mut layout, Builtin::Explorer, Side::Secondary);
    layout.waiting = Some(Snapshot {
        primary: Some(key.clone()),
        secondary: Some(Key::new(&contribution("Owner", "page", false))),
        ..Default::default()
    });
    layout.select_primary();
    layout.select_secondary(Some(Builtin::Explorer));
    layout.replace([vec![tree], vec![], vec![]]);
    assert_eq!(layout.native.secondary, Some(Builtin::Explorer));
    assert!(layout.matching(&key, Side::Primary));
    let pending = layout.waiting.unwrap();
    assert!(pending.primary.is_none() && pending.secondary.is_none());
}
