use super::*;
use std::fs;
const MAC: OperatingSystem = OperatingSystem::Mac;

fn row(id: &str, keys: &str) -> Row {
    Row {
        title: "Example".into(),
        id: id.into(),
        source: "Default".into(),
        strokes: parse_strokes(keys, MAC).unwrap_or_default(),
        ..Default::default()
    }
}

#[test]
fn recorder_round_trips_modifiers_chords_and_punctuation() {
    for (os, stroke, text) in [
        (MAC, "cmd-k", "cmd+k"),
        (MAC, "alt-z", "alt+z"),
        (MAC, "cmd--", "cmd+-"),
        (MAC, "ctrl-+", "ctrl++"),
        (MAC, "cmd-shift-[", "cmd+shift+["),
        (OperatingSystem::Windows, "ctrl-k", "ctrl+k"),
        (OperatingSystem::Linux, "ctrl-alt-r", "ctrl+alt+r"),
        (MAC, "f12", "f12"),
    ] {
        let parsed = Keystroke::parse_with_os(stroke, os).unwrap();
        let result = recorded(&parsed, true, os).unwrap();
        assert_eq!(key_text(&[result], os), text);
    }
    let plain = Keystroke::parse("z").unwrap();
    assert!(recorded(&plain, false, MAC).is_ok());
    for invalid in [
        "z",
        "shift-v",
        "space",
        "shift-space",
        "shift",
        "fn-y",
        "cmd-invalid key",
    ] {
        assert!(
            recorded(&Keystroke::parse_with_os(invalid, MAC).unwrap(), true, MAC).is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn detects_both_prefix_directions_and_excludes_unrelated_or_disabled_keys() {
    let mut single = row("x", "cmd-k");
    let mut chord = row("y", "cmd-k cmd-s");
    chord.when = "editorTextFocus".into();
    assert_eq!(single.conflict(&chord.strokes), Some("Chord prefix"));
    assert_eq!(
        chord.conflict(&single.strokes),
        Some("Starts with these keys")
    );
    assert_eq!(chord.conflict(&chord.strokes), Some("Same shortcut"));
    assert!(chord.conflict(&row("z", "cmd-k cmd-t").strokes).is_none());
    single.removed = true;
    assert!(single.conflict(&chord.strokes).is_none());
    assert!(row("unbound", "").conflict(&chord.strokes).is_none());
}

#[test]
fn rebinding_moves_only_selected_user_rule_to_last_preserving_bytes() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("keybindings.json");
    let text = "\u{feff}[\r\n// lead,\r\n {\"command\":\"demo\",\"key\":\"cmd+d\",/* nested */\"args\":{\"q\":\"🦀\",},\"when\":\"editorFocus\"},\r\n {\"command\":\"x\", \"key\":\"cmd+k x\"}, /* comma, */\r\n]\r\n";
    fs::write(&path, text)?;
    let file = Profile::read(path.clone())?;
    let mut target = row("demo", "cmd-d");
    target.slot = Some(0);
    let map = file.save(
        &target,
        &Edit::Assign("cmd+k x".into()),
        &Keys::default(),
        MAC,
    )?;
    let output = fs::read_to_string(&path)?;
    assert!(output.starts_with("\u{feff}[\r\n// lead,"));
    assert!(output.contains("/* nested */") && output.contains("/* comma, */"));
    assert!(output.contains("{\"command\":\"x\", \"key\":\"cmd+k x\"}"));
    assert!(!output.replace("\r\n", "").contains('\n'));
    let winner = map.matched(&Keys::default(), |_| true).unwrap();
    assert_eq!(winner.binding.id, "demo");
    assert_eq!(winner.binding.args, Some(json!({"q":"🦀"})));
    assert_eq!(winner.strokes, parse_strokes("cmd-k x", MAC).unwrap());
    Ok(())
}

#[test]
fn native_edit_creates_scoped_removal_then_reset_restores_defaults() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("profile/keybindings.json");
    let target = row("wrap", "alt-z");
    let map = Profile::read(path.clone())?.save(
        &target,
        &Edit::Assign("cmd+k cmd+t".into()),
        &Keys::default(),
        MAC,
    )?;
    assert_eq!(
        map.blocked(&Keys::default(), |k| k == target.strokes),
        Some(1)
    );
    assert_eq!(
        map.matched(&Keys::default(), |k| k.len() == 2)
            .unwrap()
            .binding
            .id,
        "wrap"
    );
    let file = Profile::read(path.clone())?;
    assert_eq!(file.for_command("wrap"), vec![0, 1]);
    assert!(
        file.save(&target, &Edit::Reset, &Keys::default(), MAC)?
            .is_empty()
    );
    assert!(Profile::read(path)?.entries.is_empty());
    Ok(())
}

#[test]
fn scoped_extension_arguments_survive_and_unknown_conditions_are_refused() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("keybindings.json");
    let mut ext = row("demo.command", "cmd-k x");
    ext.args = Some(json!({"mode":"chord"}));
    ext.when = "editorTextFocus && !demo.disabled".into();
    let file = Profile::read(path.clone())?;
    assert!(
        file.save(&ext, &Edit::Assign("cmd+j".into()), &Keys::default(), MAC)
            .is_err()
    );
    assert!(!path.exists());
    ext.when = "editorTextFocus && !editorReadonly".into();
    let map = file.save(&ext, &Edit::Assign("cmd+j".into()), &Keys::default(), MAC)?;
    assert!(
        map.matched(
            &Keys {
                focus: 1,
                ..Default::default()
            },
            |_| true
        )
        .is_none()
    );
    assert_eq!(
        map.matched(&Keys::default(), |_| true)
            .unwrap()
            .binding
            .args,
        ext.args
    );
    let file = Profile::read(path)?;
    assert_eq!(file.entries[0]["command"], "-demo.command");
    assert_eq!(file.entries[0]["when"], ext.when);
    Ok(())
}

#[test]
fn another_key_and_another_condition_keep_the_rest_of_a_rule() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("keybindings.json");
    let names = Keys::default();
    let edit = |row: &Row, edit: Edit| -> Result<Value> {
        Profile::read(path.clone())?.save(row, &edit, &names, MAC)?;
        crate::jsonc::jsonc(&fs::read_to_string(&path)?)
    };
    let mut ext = row("demo.command", "cmd-k x");
    ext.args = Some(json!({"mode":"chord"}));
    ext.when = "editorTextFocus".into();
    let mut rule = json!({
        "command":"demo.command", "key":"cmd+j", "when":"editorTextFocus", "args":{"mode":"chord"}
    });
    assert_eq!(edit(&ext, Edit::Add("cmd+j".into()))?, json!([rule]));

    // The rule changes in place, with its comments.
    let text = r#"[{"command":"demo.command", /* mine */ "key":"cmd+j",
        "when":"editorTextFocus", "args":{"mode":"chord"}}, {"command":"save","key":"cmd+j"}]"#;
    fs::write(&path, text)?;
    ext.slot = Some(0);
    let found = edit(&ext, Edit::When("isMac && !editorReadonly".into()))?;
    rule["when"] = json!("isMac && !editorReadonly");
    let other = json!({"command":"save","key":"cmd+j"});
    assert_eq!(found, json!([rule, other]));
    let changed = fs::read_to_string(&path)?;
    assert_eq!(
        changed,
        text.replace("editorTextFocus", "isMac && !editorReadonly")
    );
    rule.as_object_mut().unwrap().remove("when");
    assert_eq!(edit(&ext, Edit::When(String::new()))?, json!([rule, other]));
    assert!(fs::read_to_string(&path)?.contains("/* mine */"));
    for wrong in ["isMac &&", "demo.unknown"] {
        assert!(edit(&ext, Edit::When(wrong.into())).is_err(), "{wrong}");
    }

    // A default shortcut gets a rule, and one that takes the old one away.
    fs::write(&path, "[]")?;
    let found = edit(&row("wrap", "alt-z"), Edit::When("isMac".into()))?;
    let removal = json!({"command":"-wrap","key":"alt+z"});
    assert_eq!(
        found,
        json!([removal, {"command":"wrap","key":"alt+z","when":"isMac"}])
    );
    Ok(())
}

#[test]
fn reset_resolves_aliases_and_preserves_unrelated_or_unrecognized_entries() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("keybindings.json");
    let text = r#"[
        {"command":"-workbench.action.files.save","key":"cmd+s"},
        /* leave */ {"unsupported":"x]y"}, // keep me
        {"command":"save","key":"cmd+j"}
    ]"#;
    fs::write(&path, text)?;
    let file = Profile::read(path.clone())?;
    file.save(&row("save", "cmd-s"), &Edit::Reset, &Keys::default(), MAC)?;
    let text = fs::read_to_string(path)?;
    assert!(text.contains("/* leave */") && text.contains("// keep me"));
    assert_eq!(crate::jsonc::jsonc(&text)?, json!([{"unsupported":"x]y"}]));
    Ok(())
}

#[test]
fn no_overwrite_on_stale_new_malformed_or_linked_profiles() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("keybindings.json");
    let first = Profile::read(path.clone())?;
    fs::write(&path, "[]")?;
    let save = |profile: &Profile| {
        profile.save(&row("save", "cmd-s"), &Edit::Remove, &Keys::default(), MAC)
    };
    assert!(save(&first).is_err());
    let second = Profile::read(path.clone())?;
    fs::write(&path, "[bad")?;
    assert!(save(&second).is_err());
    assert!(Profile::read(path.clone()).is_err());
    assert_eq!(fs::read_to_string(&path)?, "[bad");
    #[cfg(unix)]
    {
        let link = dir.path().join("link");
        let file = Profile::read(link.clone())?;
        std::os::unix::fs::symlink(&path, &link)?;
        assert!(save(&file).is_err());
        assert!(Profile::read(link).is_err());
    }
    Ok(())
}

#[test]
fn hidden_rules_are_never_silently_deleted_by_reset() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("keybindings.json");
    let text = r#"[{"command":"save","key":"[KeyA]"}, 23]"#;
    fs::write(&path, text)?;
    let file = Profile::read(path.clone())?;
    let target = row("save", "cmd-s");
    assert!(
        file.save(&target, &Edit::Reset, &Keys::default(), MAC)
            .is_err()
    );
    assert_eq!(fs::read_to_string(&path)?, text);
    file.save(&target, &Edit::Remove, &Keys::default(), MAC)?;
    let updated = Profile::read(path)?;
    assert_eq!(updated.entries[..2], file.entries);
    Ok(())
}

#[test]
fn transferred_shortcuts_report_overlaps_and_reject_rules_that_cannot_run() {
    let mut theme = row("theme", "cmd-k cmd-t");
    theme.title = "Color Theme".into();
    let mut prefix = row("demo.prefix", "cmd-k");
    prefix.title = "Prefix".into();
    let mut disabled = row("demo.disabled", "cmd-k cmd-t");
    disabled.removed = true;
    let rows = [prefix, theme, disabled];
    let check = |value: Value| transfer::inspect(&value, &rows, MAC);
    assert_eq!(
        check(json!({"key":"cmd+k cmd+t","command":"demo.run"})).as_deref(),
        Some("Overlaps Color Theme (cmd+k cmd+t), Prefix (cmd+k)")
    );
    // An alias of the same command and a removal claim nothing new.
    assert_eq!(
        check(json!({"key":"cmd+k cmd+t","command":"workbench.action.selectTheme"})).as_deref(),
        Some("Overlaps Prefix (cmd+k)")
    );
    for clear in [
        json!({"key":"cmd+k cmd+t","command":"-workbench.action.selectTheme"}),
        json!({"key":"alt+j","command":"cursorMove","args":{"to":"down"},"when":"editorTextFocus"}),
    ] {
        assert_eq!(check(clear).as_deref(), Some(""));
    }
    for unusable in [
        json!({"key":"cmd+j","command":"demo.run","when":"vim.active"}),
        json!({"key":"cmd+j","command":"demo.run","when":"!vim.active && editorTextFocus"}),
        json!({"key":"cmd+j","command":"demo.run","when":"resourcePath =~ /x/"}),
        json!({"key":"cmd+[KeyJ]","command":"demo.run"}),
        json!({"key":"cmd+j"}),
    ] {
        assert_eq!(check(unusable.clone()), None, "{unusable}");
    }
    let crowded = ["a", "b", "c", "d", "e"].map(|id| row(id, "cmd-j"));
    assert_eq!(
        transfer::inspect(&json!({"key":"cmd+j","command":"demo.run"}), &crowded, MAC).as_deref(),
        Some("Overlaps Example (cmd+j), Example (cmd+j), Example (cmd+j) and 2 more")
    );
}
