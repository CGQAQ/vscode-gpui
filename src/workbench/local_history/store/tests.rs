use super::*;

fn fixture() -> Result<(tempfile::TempDir, Store, PathBuf)> {
    let temp = tempfile::tempdir()?;
    let root = workspace::canonicalize(temp.path())?;
    let folder = root.join("workspace");
    fs::create_dir(&folder)?;
    let path = folder.join("untracked notes.txt");
    Ok((
        temp,
        Store {
            project: Project::single(folder),
            dir: root.join("data/history"),
        },
        path,
    ))
}

#[test]
fn user_globs_and_sensitive_workspace_roots_exclude_capture() -> Result<()> {
    let (_temp, mut store, path) = fixture()?;
    let root = path.parent().unwrap();
    let rules = serde_json::json!({"**/notes.txt":true, "excluded/**":true, "*.md":false});
    assert!(excluded(root, &root.join("src/notes.txt"), &rules));
    assert!(excluded(root, &root.join("excluded/a/b.md"), &rules));
    assert!(!excluded(root, &root.join("src/notes.md"), &rules));
    for folder in [".config/gh", "secrets", ".hidden"] {
        let dir = root.join(folder);
        fs::create_dir_all(&dir)?;
        store.project = Project::single(dir.clone());
        store.record(&dir.join("data.txt"), &[(Event::Saved, "private")])?;
        assert!(store.list()?.is_empty());
    }
    Ok(())
}

#[test]
fn failed_publication_does_not_leave_unindexed_text() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    store.record(&path, &[(Event::Saved, "bad")])?;
    let entries = store.list()?;
    fs::write(store.dir.join(&entries[0].digest), "tampered")?;
    assert!(
        store
            .record(&path, &[(Event::BeforeSave, "new"), (Event::Saved, "bad")])
            .is_err()
    );
    assert!(!store.dir.join(digest(&path, "new")).exists());
    assert_eq!(store.list()?, entries);
    Ok(())
}

#[test]
fn clearing_only_removes_confirmed_snapshots_from_the_reviewed_workspace() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    let (_other, different, other) = fixture()?;
    fs::write(&path, "live")?;
    store.record(&path, &[(Event::Saved, "old")])?;
    different.record(&other, &[(Event::Saved, "other")])?;
    let versions = store.list()?;
    let unrelated = store.dir.join("unrelated.txt");
    fs::write(&unrelated, "untouched")?;
    store.record(&path, &[(Event::Saved, "new"), (Event::Saved, "old")])?;
    assert!(store.clear(&store, &versions).is_err());
    let all = store.list()?;
    assert_eq!(all.len(), 3);
    assert!(store.clear(&different, &all).is_err());
    let (preview, _, _) = store.review(all[0].clone())?;
    assert!(store.contains(&preview));
    store.clear(&store, &all)?;
    assert!(!store.contains(&preview));
    assert!(store.list()?.is_empty());
    assert!(all.iter().all(|v| !store.dir.join(&v.digest).exists()));
    assert_eq!(fs::read_to_string(&path)?, "live");
    assert_eq!(fs::read_to_string(unrelated)?, "untouched");
    assert_eq!(different.list()?.len(), 1);
    Ok(())
}

#[test]
fn restore_requires_a_working_backup_even_when_the_latest_digest_matches() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    fs::write(&path, "working copy")?;
    store.record(
        &path,
        &[(Event::BeforeSave, "prior"), (Event::Saved, "working copy")],
    )?;
    let entries = store.list()?;
    let blob = store.dir.join(&entries[0].digest);
    let (preview, _, _) = store.review(entries[1].clone())?;
    fs::write(&blob, "corrupted")?;
    assert!(store.restore(&preview).is_err());
    assert_eq!(fs::read_to_string(&path)?, "working copy");
    fs::remove_file(&blob)?;
    store.restore(&preview)?;
    assert_eq!(fs::read_to_string(&path)?, "prior");
    assert_eq!(store.selected(&entries[0])?, "working copy");
    Ok(())
}

#[test]
fn before_and_after_images_survive_reopen_and_restore_exact_bytes() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    let original = "\u{feff}before λ\r\n😀\n";
    fs::write(&path, "second")?;
    store.record(
        &path,
        &[(Event::BeforeSave, original), (Event::Saved, "second")],
    )?;
    let store = Store {
        project: store.project.clone(),
        dir: store.dir.clone(),
    };
    let mut entries = store.list()?;
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].event, Event::Saved);
    fs::write(&path, "external")?;
    let (review, before, after) = store.review(entries.pop().unwrap())?;
    assert_eq!(before, "external");
    assert_eq!(after, original);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o750))?;
    }
    let saved = store.restore(&review)?;
    assert_eq!(saved.text.as_ref(), "before λ\n😀\n");
    assert_eq!(fs::read_to_string(&path)?, original);
    assert!(saved.bom && saved.stamp == Stamp::read(&path));
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(path.metadata()?.mode() & 0o777, 0o750);
        assert_eq!(store.dir.metadata()?.mode() & 0o077, 0);
        for file in fs::read_dir(&store.dir)? {
            assert_eq!(file?.metadata()?.mode() & 0o077, 0);
        }
    }
    assert_eq!(store.selected(&store.list()?[0])?, "external");
    assert!(store.restore(&review).is_err());
    Ok(())
}

#[test]
fn deleted_file_recreation_is_exclusive_and_stale_previews_are_rejected() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    fs::write(&path, "never tracked")?;
    let raw = store
        .before_delete(&path, Stamp::read(&path).unwrap())
        .unwrap();
    fs::remove_file(&path)?;
    store.record(&path, &[(Event::Deleted, &raw)])?;
    let entry = store.list()?.remove(0);
    let (review, _, _) = store.review(entry.clone())?;
    assert!(!review.exists());
    fs::write(&path, "new")?;
    assert!(store.restore(&review).is_err());
    let (changed, _, _) = store.review(entry.clone())?;
    fs::write(&path, "alt")?;
    assert!(store.restore(&changed).is_err());
    assert_eq!(fs::read_to_string(&path)?, "alt");
    fs::remove_file(&path)?;
    assert!(store.restore(&changed).is_err());
    store.restore(&store.review(entry)?.0)?;
    assert_eq!(fs::read_to_string(path)?, raw);
    Ok(())
}

#[test]
fn credentials_hidden_binary_large_and_outside_files_do_not_enter_history() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    let folder = path.parent().unwrap();
    for bad in [
        ".env",
        "key.pem",
        ".git/config",
        "config.secret.json",
        "id_rsa",
        "credentials.json",
        "tokens.json",
        "saved.code-search",
        "a:b",
        "../escape",
    ] {
        store.record(&folder.join(bad), &[(Event::Saved, "hidden")])?;
    }
    for data in [
        "\0",
        "-----BEGIN PRIVATE KEY-----",
        &"x".repeat(MAX_BYTES + 1),
    ] {
        store.record(&path, &[(Event::Saved, data)])?;
    }
    assert!(!store.dir.exists());
    Ok(())
}

#[test]
fn index_traversal_and_blob_tampering_cannot_modify_the_destination() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    store.record(&path, &[(Event::Saved, "value")])?;
    let entry = store.list()?.remove(0);
    let (review, _, _) = store.review(entry.clone())?;
    fs::write(store.dir.join(&entry.digest), "changed")?;
    assert!(store.restore(&review).is_err());
    assert!(!path.exists());
    let mut invalid = entry;
    invalid.path = path.parent().unwrap().join("../outside");
    let index = store.dir.join("entries.json");
    fs::write(&index, serde_json::to_vec(&[&invalid])?)?;
    assert!(store.list().is_err());
    invalid.path = path;
    invalid.digest = "../outside".into();
    fs::write(index, serde_json::to_vec(&[&invalid])?)?;
    assert!(store.list().is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn symlink_replacement_of_parent_target_and_storage_is_blocked() -> Result<()> {
    use std::os::unix::fs::symlink;
    let (_temp, store, path) = fixture()?;
    let nested = path.with_file_name("nested");
    fs::create_dir(&nested)?;
    let file = nested.join("file");
    store.record(&file, &[(Event::Saved, "text")])?;
    let (review, _, _) = store.review(store.list()?.remove(0))?;
    fs::write(&path, "other")?;
    symlink(&path, &file)?;
    assert!(store.restore(&review).is_err());
    fs::remove_file(&file)?;
    fs::remove_dir(&nested)?;
    let outside = store.dir.parent().unwrap();
    symlink(outside, &nested)?;
    assert!(store.restore(&review).is_err());
    assert!(!outside.join("file").exists());
    assert_eq!(fs::read_to_string(&path)?, "other");
    let alias = store.dir.with_file_name("link");
    symlink(&store.dir, &alias)?;
    let other = Store {
        project: store.project.clone(),
        dir: alias,
    };
    assert!(other.list().is_err());
    Ok(())
}

#[test]
fn consecutive_equal_versions_are_collapsed_and_old_blobs_are_pruned() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    for n in 0..PER_FILE + 3 {
        let data = n.to_string();
        store.record(&path, &[(Event::Saved, &data), (Event::Saved, &data)])?;
    }
    assert_eq!(store.list()?.len(), PER_FILE);
    assert_eq!(fs::read_dir(&store.dir)?.count(), PER_FILE + 1);
    for n in 0..MAX_ENTRIES {
        store.record(
            &path.with_file_name(n.to_string()),
            &[(Event::Saved, "data")],
        )?;
    }
    assert_eq!(store.list()?.len(), MAX_ENTRIES);
    assert_eq!(fs::read_dir(store.dir)?.count(), MAX_ENTRIES + 1);
    Ok(())
}

#[test]
fn deletion_recovery_rechecks_parent_identity_even_when_still_missing() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    let parent = path.with_file_name("sub");
    fs::create_dir(&parent)?;
    let dest = parent.join("missing.txt");
    store.record(&dest, &[(Event::Deleted, "restore me")])?;
    let (review, _, _) = store.review(store.list()?.remove(0))?;
    fs::rename(&parent, path.with_file_name("moved"))?;
    fs::create_dir(&parent)?;
    assert!(store.restore(&review).is_err());
    assert!(!dest.exists());
    Ok(())
}
