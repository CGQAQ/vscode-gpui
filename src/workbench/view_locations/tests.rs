use super::*;

fn contribution(owner: &str, id: &str, tree: bool) -> host::ViewContribution {
    host::ViewContribution {
        view_id: id.to_owned(),
        extension_id: owner.to_owned(),
        tree,
        title: format!("Title of {id}"),
        actions: vec![],
    }
}

#[test]
fn moves_follow_stable_ids_across_reordering_and_reset_to_manifest_defaults() {
    let page = contribution("Fixture.Ext", "page", false);
    let files = contribution("Fixture.Ext", "files", true);
    let left = Key::new(&files);
    let right = Key::new(&page);
    let mut layout = Locations::default();
    layout.replace(vec![files.clone()], vec![page.clone()]);
    assert!(layout.in_primary("files"));
    assert!(layout.secondary("page"));
    layout.assign(left.clone(), Side::Secondary);
    layout.assign(right.clone(), Side::Primary);
    assert!(!layout.matching(&left, Side::Primary));
    assert!(!layout.matching(&right, Side::Secondary));
    layout.replace(
        vec![contribution("Fixture.Ext", "other", false), files],
        vec![page],
    );
    assert!(layout.matching(&left, Side::Secondary));
    assert!(layout.matching(&right, Side::Primary));
    assert_eq!(layout.promoted().next().unwrap().view_id, "page");
    assert!(layout.in_primary("other"));
    layout.assign(left, Side::Primary);
    assert_eq!(layout.moved.len(), 1);
    assert!(layout.in_primary("files"));
    layout.moved.clear();
    assert!(!layout.in_primary("page"));
    assert!(layout.secondary("page"));
    assert_eq!(layout.promoted().count(), 0);
}

#[test]
fn hidden_views_and_replacement_extensions_cannot_inherit_a_saved_selection() {
    let view = contribution("Original.Owner", "view", false);
    let key = Key::new(&view);
    let mut layout = Locations::default();
    layout.replace(vec![], vec![view]);
    layout.assign(key.clone(), Side::Primary);
    layout.replace(vec![], vec![]);
    assert!(!layout.in_primary("view"));
    assert!(!layout.matching(&key, Side::Primary));
    assert!(layout.in_primary("legacy-unlisted-provider"));
    layout.declared.insert("initially-hidden".into());
    assert!(!layout.in_primary("initially-hidden"));
    for (owner, tree) in [("other.owner", false), ("original.owner", true)] {
        layout.replace(vec![], vec![contribution(owner, "view", tree)]);
        assert!(layout.secondary("view"));
        assert!(!layout.matching(&key, Side::Primary));
    }
    layout.replace(vec![], vec![contribution("original.owner", "view", false)]);
    assert!(layout.matching(&key, Side::Primary));
}

#[test]
fn snapshots_recover_selection_and_last_focus_without_titles_or_provider_handles() {
    let page = contribution("Fixture.Ext", "page", false);
    let files = contribution("Fixture.Ext", "files", true);
    let key = Key::new(&files);
    let mut layout = Locations::default();
    layout.replace(vec![page, files], vec![]);
    layout.assign(key.clone(), Side::Secondary);
    let saved = Snapshot {
        primary: layout.selected(Some("page")),
        secondary: layout.selected(Some("files")),
        last: Some(key),
        secondary_open: true,
        moved: layout.moved,
    };
    let json = serde_json::to_string(&saved).unwrap();
    assert!(!json.contains("Title"));
    assert!(!json.contains("handle"));
    let restored: Snapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(saved, restored);
    assert_eq!(restored.last, restored.secondary);
}
