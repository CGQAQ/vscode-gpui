use super::*;
use Command::*;

fn project() -> workspace::Project {
    workspace::Project::single(PathBuf::from("example"))
}

#[test]
fn numeric_enum_selection_accepts_equivalent_json_spellings() -> Result<()> {
    for kind in ["integer", "number"] {
        let item: Preference = serde_json::from_value(json!({
            "key":"demo.numbers","kind":"array","default":[2.0,2e0],
            "collection":{"entry":{"kind":kind,"choices":[1,2]}}
        }))?;
        let mut list = start(&item, &Settings::default())?;
        for i in 0..2 {
            list.act(&item, Edit(i), "")?;
            assert_eq!(list.field.as_ref().unwrap().choice, 1);
            list.act(&item, Back, "")?;
        }
    }
    Ok(())
}

#[test]
fn search_inherits_file_globs_and_restores_the_source_after_local_removal() -> Result<()> {
    let item = view::preferences::native()
        .find(|p| p.key == "search.exclude")
        .unwrap();
    let settings = Settings {
        workspace: json!({"files.exclude":{"**/headers/**":true}}),
        ..Default::default()
    };
    let mut map = start(&item, &settings)?;
    let index = map
        .rows(&item)
        .0
        .iter()
        .position(|r| r.name == "**/headers/**")
        .unwrap();
    map.act(&item, Edit(index), "")?;
    map.act(&item, Choice(1), "")?;
    map.act(&item, Apply, "")?;
    assert_eq!(
        finish(&map, &item, &settings)?,
        Some(json!({"**/headers/**":false}))
    );
    map.act(&item, Remove(index), "")?;
    let row = &map.rows(&item).0[index];
    assert_eq!(row.source, "Workspace · files.exclude");
    assert_eq!(row.value, Some(json!(true)));
    map.act(&item, Add, "")?;
    map.act(&item, Apply, "**/secrets/**")?;
    map.act(&item, Apply, "")?;
    assert_eq!(
        finish(&map, &item, &settings)?,
        Some(json!({"**/secrets/**":true}))
    );
    Ok(())
}

#[test]
fn numeric_uniqueness_matches_configuration_numbers() -> Result<()> {
    let item: Preference = serde_json::from_value(json!({
        "key":"demo.numbers","kind":"array","default":[1],
        "collection":{"entry":{"kind":"number"},"unique":true}
    }))?;
    let mut list = start(&item, &Settings::default())?;
    list.act(&item, Add, "")?;
    assert!(list.act(&item, Apply, "1.0").is_err());
    list.act(&item, Apply, "1.5")?;
    Ok(())
}

#[test]
fn save_reviews_current_layers_and_blocks_dirty_or_changed_settings() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = workspace::canonicalize(tmp.path())?;
    let profile = root.join("profile");
    fs::create_dir_all(&profile)?;
    let user = profile.join("settings.json");
    fs::write(&user, r#"{"demo.colors":["a"]}"#)?;
    let project = workspace::Project::single(root.clone());
    let item: Preference = serde_json::from_value(json!({
        "key":"demo.colors", "kind":"array","collection":{"entry":{"kind":"string"}}
    }))?;
    let scope = Scope::Workspace;
    let files = profiles::Files {
        own: user.clone(),
        ..Default::default()
    };
    let read = || scope.current(&project, &files, |_| false);
    let mut list = start(&item, &read()?)?;
    list.act(&item, Add, "")?;
    list.act(&item, Apply, "b")?;
    assert!(scope.current(&project, &files, |p| p == user).is_err());
    fs::write(&user, r#"{"demo.colors":["other"]}"#)?;
    assert!(finish(&list, &item, &read()?).is_err());
    fs::write(&user, r#"{"demo.colors":["a"]}"#)?;
    let value = finish(&list, &item, &read()?)?;
    let path = root.join(".vscode/settings.json");
    fs::create_dir_all(path.parent().unwrap())?;
    fs::write(&path, r#"{"demo.colors":["raced"]}"#)?;
    assert!(
        scope
            .save(&path, false, "", &item.key, None, value.as_ref())
            .is_err()
    );
    assert_eq!(read()?.workspace["demo.colors"], json!(["raced"]));
    Ok(())
}

fn start(item: &Preference, settings: &Settings) -> Result<Collection> {
    Collection::new(item, settings, &Scope::Workspace, "", &project())
}

fn finish(list: &Collection, item: &Preference, settings: &Settings) -> Result<Option<Value>> {
    list.finish(item, settings, &Scope::Workspace, "", &project())
}

#[test]
fn inherited_list_replaces_as_a_unit_and_enforces_count_length_and_uniqueness() -> Result<()> {
    let item: Preference = serde_json::from_value(json!({
        "key":"demo.colors", "kind":"array", "default":["x"],
        "collection":{"entry":{"kind":"string","minLength":1,"maxLength":2},
                      "minCount":1,"maxCount":2,"unique":true}
    }))?;
    let mut settings = Settings {
        user: json!({"demo.colors":["a"]}),
        ..Default::default()
    };
    let mut list = start(&item, &settings)?;
    assert_eq!(list.list_source(), Some("User"));
    list.act(&item, Add, "")?;
    for value in ["a", "", "🦀a", "a\n"] {
        assert!(list.act(&item, Apply, value).is_err());
    }
    assert!(list.act(&item, Remove(0), "").is_err());
    list.act(&item, Apply, "🦀")?;
    assert_eq!(finish(&list, &item, &settings)?, Some(json!(["a", "🦀"])));
    list.act(&item, Add, "")?;
    assert!(list.act(&item, Apply, "b").is_err());
    list.act(&item, Back, "")?;
    list.act(&item, Edit(0), "")?;
    list.act(&item, Apply, "b")?;
    settings.user["demo.colors"] = json!(["other"]);
    assert!(finish(&list, &item, &settings).is_err());
    settings.user["demo.colors"] = json!(["a"]);
    list.act(&item, Remove(0), "")?;
    list.act(&item, Remove(0), "")?;
    assert!(finish(&list, &item, &settings).is_err());
    assert_eq!(settings.user, json!({"demo.colors":["a"]}));
    for invalid in [
        json!({"unknown":5}),
        json!([{"secret":1}]),
        json!([1]),
        json!(vec!["x"; 129]),
    ] {
        settings.workspace = json!({"demo.colors":invalid});
        assert!(start(&item, &settings).is_err());
    }
    Ok(())
}

#[test]
fn entries_of_a_list_change_places() -> Result<()> {
    let item: Preference = serde_json::from_value(json!({
        "key":"demo.names","kind":"array","default":["a","b","c"],
        "collection":{"entry":{"kind":"string"}}
    }))?;
    let settings = Settings::default();
    let mut list = start(&item, &settings)?;
    list.act(&item, Move(0, 2), "")?;
    assert_eq!(list.selected, 2);
    assert_eq!(
        finish(&list, &item, &settings)?,
        Some(json!(["b", "c", "a"]))
    );
    list.act(&item, Move(2, 1), "")?;
    assert_eq!(
        finish(&list, &item, &settings)?,
        Some(json!(["b", "a", "c"]))
    );
    assert!(list.act(&item, Move(3, 0), "").is_err());
    list.act(&item, Edit(0), "")?;
    assert!(list.act(&item, Move(0, 1), "").is_err());
    Ok(())
}

#[test]
fn enum_list_buttons_ignore_free_text_and_allow_explicit_empty_lists() -> Result<()> {
    let item: Preference = serde_json::from_value(json!({
        "key":"demo.mode", "kind":"array", "default":["auto"],
        "collection":{"entry":{"kind":"string", "choices":["auto","always"]}}
    }))?;
    let settings = Settings::default();
    let mut list = start(&item, &settings)?;
    list.act(&item, Edit(0), "")?;
    assert!(!list.typing());
    assert!(list.act(&item, Choice(2), "").is_err());
    list.act(&item, Choice(1), "")?;
    list.act(&item, Apply, "bogus")?;
    assert_eq!(finish(&list, &item, &settings)?, Some(json!(["always"])));
    list.act(&item, Remove(0), "")?;
    assert_eq!(finish(&list, &item, &settings)?, Some(json!([])));
    Ok(())
}

#[test]
fn fixed_properties_follow_language_precedence_without_copying_opaque_or_inherited_keys()
-> Result<()> {
    let item: Preference = serde_json::from_value(json!({
        "key":"demo.layout", "kind":"object", "scope":"language-overridable",
        "default":{"mode":"px","width":1},
        "collection":{"fields":[
            {"key":"mode","kind":"string","choices":["px","em"]},
            {"key":"width","kind":"integer","minimum":1,"maximum":9},
            {"key":"visible","kind":"boolean","choices":[true,false]}
        ],"required":["mode","visible"]}
    }))?;
    let folder = PathBuf::from("folder");
    let scope = Scope::Folder(folder.clone());
    let mut settings = Settings {
        user: json!({"[rust]":{"demo.layout":{"width":4,"opaque":"private"}}}),
        workspace: json!({"[go][rust]":{"demo.layout":{"mode":"em","width":6}}}),
        folders: vec![(
            folder,
            json!({"demo.layout":{"width":8},"[rust]":{"demo.layout":{"width":9,"old":"private"}}}),
        )],
        ..Default::default()
    };
    let finish = |map: &Collection, settings: &Settings| {
        map.finish(&item, settings, &scope, "rust", &project())
    };
    let mut map = Collection::new(&item, &settings, &scope, "rust", &project())?;
    let (rows, hidden) = map.rows(&item);
    assert_eq!(hidden, 2);
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].source, "Workspace [go][rust]");
    assert_eq!(rows[0].value, Some(json!("em")));
    assert!(map.act(&item, Remove(0), "").is_err());
    map.act(&item, Remove(1), "")?;
    assert_eq!(map.rows(&item).0[1].value, Some(json!(4)));
    assert!(finish(&map, &settings).is_err()); // required visibility
    map.act(&item, Edit(2), "")?;
    map.act(&item, Choice(1), "")?;
    map.act(&item, Apply, "")?;
    assert_eq!(
        finish(&map, &settings)?,
        Some(json!({"old":"private","visible":false}))
    );
    map.act(&item, Edit(1), "")?;
    for invalid in ["0", "10", "8.5", "false"] {
        assert!(map.act(&item, Apply, invalid).is_err());
    }
    map.act(&item, Apply, "3")?;
    assert_eq!(
        finish(&map, &settings)?,
        Some(json!({"old":"private","visible":false,"width":3}))
    );
    settings.user["[rust]"]["demo.layout"]["width"] = json!(7);
    assert!(finish(&map, &settings).is_err());
    Ok(())
}

#[test]
fn dynamic_maps_reject_private_and_duplicate_keys_and_keep_unsupported_values_opaque() -> Result<()>
{
    let item: Preference = serde_json::from_value(json!({
        "key":"demo.map","kind":"object","collection":{"entry":{"kind":"string","maxLength":4}}
    }))?;
    let settings = Settings {
        user: json!({"demo.map":{"a":"user"}}),
        workspace: json!({"demo.map":{"api_key":"x","other":1,"b":"ok"}}),
        ..Default::default()
    };
    let mut map = start(&item, &settings)?;
    let (rows, hidden) = map.rows(&item);
    assert_eq!(hidden, 2);
    assert_eq!(
        rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
        ["a", "b"]
    );
    map.act(&item, Add, "")?;
    for bad in [
        "",
        " a",
        "a",
        "b",
        "other",
        "api_key",
        "Auth.token",
        "__proto__.x",
        "constructor",
        "X-Private-Key",
    ] {
        assert!(map.act(&item, Apply, bad).is_err());
    }
    map.act(&item, Apply, "alias")?;
    assert!(map.act(&item, Apply, "abcde").is_err());
    map.act(&item, Apply, "new")?;
    assert_eq!(
        finish(&map, &item, &settings)?,
        Some(json!({"api_key":"x","other":1,"b":"ok","alias":"new"}))
    );
    Ok(())
}

#[test]
fn exclude_maps_validate_patterns_and_reset_the_last_override_at_its_scope() -> Result<()> {
    let item = view::preferences::native()
        .find(|p| p.key == "files.exclude")
        .unwrap();
    let settings = Settings {
        workspace: json!({"files.exclude":{"**/.git":false}}),
        ..Default::default()
    };
    let mut map = start(&item, &settings)?;
    let i = map
        .rows(&item)
        .0
        .iter()
        .position(|r| r.name == "**/.git")
        .unwrap();
    map.act(&item, Remove(i), "")?;
    assert_eq!(finish(&map, &item, &settings)?, None);
    assert_eq!(map.rows(&item).0[i].value, Some(json!(true)));
    map.act(&item, Add, "")?;
    for invalid in ["!", "[", "/tmp/foo", "../tmp"] {
        assert!(map.act(&item, Apply, invalid).is_err());
    }
    map.act(&item, Apply, "!build/docs/*.md")?;
    map.act(&item, Apply, "")?;
    assert_eq!(
        finish(&map, &item, &settings)?,
        Some(json!({"!build/docs/*.md":true}))
    );
    Ok(())
}
