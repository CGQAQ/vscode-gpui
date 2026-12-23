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

fn follow(store: &Store, from: &Path, to: &Path) -> Result<usize> {
    let plan = store.plan_moves(&[(from, to)], |_| true)?.unwrap();
    fs::rename(from, to)?;
    store.finish_moves(plan, |_, _| true)
}

#[test]
fn rename_and_folder_move_keep_private_blobs_original_names_and_exact_restore() -> Result<()> {
    let (_temp, store, source) = fixture()?;
    let original = "\u{feff}one\r\nλ\n";
    fs::write(&source, "two")?;
    store.record(
        &source,
        &[(Event::BeforeSave, original), (Event::Saved, "two")],
    )?;
    let old = store.list()?;
    let (stale, _, _) = store.review(old[1].clone())?;
    let folder = source.with_file_name("before");
    fs::create_dir(&folder)?;
    let renamed = folder.join("second.txt");
    assert_eq!(follow(&store, &source, &renamed)?, 0);
    assert!(!store.contains(&stale));
    assert!(store.restore(&stale).is_err());
    assert!(!source.exists());
    let moved = folder.with_file_name("after");
    assert_eq!(follow(&store, &folder, &moved)?, 0);
    let target = moved.join("second.txt");
    let entries = store.list()?;
    assert_eq!(entries.len(), 2);
    for (entry, prior) in entries.iter().zip(old.iter()) {
        assert_eq!(entry.path, target);
        assert_eq!(entry.time, prior.time);
        assert_eq!(entry.event, prior.event);
        assert_eq!(entry.blob(), prior.blob());
        assert_eq!(
            entry.locations().collect::<Vec<_>>(),
            [&target, &source, &renamed]
        );
    }
    let (review, before, saved) = store.review(entries[1].clone())?;
    assert_eq!(before, "two");
    assert_eq!(saved, original);
    assert!(review.format.contains("untracked notes.txt"));
    assert!(review.format.contains("second.txt"));
    assert!(
        !review
            .format
            .contains(&store.project.folders[0].path.display().to_string())
    );
    store.restore(&review)?;
    assert_eq!(fs::read_to_string(&target)?, original);
    assert_eq!(store.list()?.len(), 2);
    assert_eq!(fs::read_dir(&store.dir)?.count(), 3);
    assert!(!folder.exists() && !source.exists());
    store.clear(&store, &entries)?;
    assert_eq!(fs::read_dir(&store.dir)?.count(), 0);
    Ok(())
}

#[test]
fn multi_root_history_respects_collisions_copies_and_cancellation() -> Result<()> {
    use workspace::transfer::{Action, Selection};
    let (_temp, mut store, source) = fixture()?;
    let first = source.parent().unwrap();
    let second = first.with_file_name("second");
    fs::create_dir(&second)?;
    store.project = Project::open(vec![first.to_owned(), second.clone()])?;
    fs::write(&source, "source")?;
    store.record(&source, &[(Event::Saved, "source")])?;
    let paths = std::slice::from_ref(&source);
    let copy = Selection::capture(&store.project, Action::Copy, paths)?.plan(
        &store.project,
        &second,
        Default::default(),
    )?;
    let copied = copy.entries[0].to.clone();
    let prior = store.list()?;
    let canceled = store.plan_moves(&[(&source, &copied)], |_| true)?;
    drop(canceled);
    assert_eq!(store.list()?, prior);
    let staged = copy.stage(&std::sync::atomic::AtomicBool::new(false))?;
    copy.commit(&store.project, Some(staged))?;
    assert_eq!(store.list()?, prior);
    assert!(store.plan_moves(&[(&source, &copied)], |_| true)?.is_none());
    let plan = Selection::capture(&store.project, Action::Move, paths)?.plan(
        &store.project,
        &second,
        Default::default(),
    )?;
    let target = &plan.entries[0].to;
    assert!(plan.entries[0].conflict);
    assert_ne!(target, &copied);
    store.record(target, &[(Event::Deleted, "previous occupant")])?;
    let history = store.plan_moves(&[(&source, target)], |_| true)?.unwrap();
    plan.commit(&store.project, None)?;
    assert_eq!(store.finish_moves(history, |_, _| true)?, 0);
    let entries = store.list()?;
    assert_eq!(entries.len(), 2);
    assert!(entries.iter().all(|e| &e.path == target));
    assert_eq!(store.selected(&entries[0])?, "previous occupant");
    assert_eq!(store.selected(&entries[1])?, "source");
    assert!(
        entries[1]
            .former_label(&store.project)
            .contains("workspace")
    );
    assert_eq!(fs::read_to_string(&copied)?, "source");
    assert_eq!(fs::read_to_string(target)?, "source");
    Ok(())
}

#[test]
fn stale_plans_unrelated_bytes_and_changed_exclusions_leave_original_entries() -> Result<()> {
    let (_temp, store, source) = fixture()?;
    let dest = source.with_file_name("new.txt");
    fs::write(&source, "same")?;
    store.record(&source, &[(Event::Saved, "same")])?;
    let prepare =
        || -> Result<Moves> { Ok(store.plan_moves(&[(&source, &dest)], |_| true)?.unwrap()) };
    assert!(
        store
            .plan_moves(&[(&source, &dest)], |p| p != dest)?
            .is_none()
    );
    assert!(
        store
            .plan_moves(&[(&source, &source.with_file_name(".env"))], |_| true)?
            .is_none()
    );
    let plan = prepare()?;
    store.record(&source.with_file_name("other"), &[(Event::Saved, "other")])?;
    let entries = store.list()?;
    fs::rename(&source, &dest)?;
    assert!(store.finish_moves(plan, |_, _| true).is_err());
    fs::rename(&dest, &source)?;
    let plan = prepare()?;
    fs::rename(&source, &dest)?;
    assert_eq!(store.finish_moves(plan, |p, _| p != source)?, 1);
    fs::rename(&dest, &source)?;
    let plan = prepare()?;
    fs::copy(&source, &dest)?;
    assert_eq!(store.finish_moves(plan, |_, _| true)?, 1);
    fs::remove_file(&dest)?;
    fs::write(&source, "external")?;
    assert_eq!(follow(&store, &source, &dest)?, 1);
    assert_eq!(fs::read_to_string(&dest)?, "external");
    assert_eq!(store.list()?, entries);
    Ok(())
}

#[test]
fn missing_versions_stay_put_and_retargeted_backups_must_be_valid() -> Result<()> {
    let (_temp, store, source) = fixture()?;
    let dest = source.with_file_name("new.txt");
    fs::write(&source, "live")?;
    store.record(
        &source,
        &[
            (Event::Saved, "lost"),
            (Event::Saved, "old"),
            (Event::Saved, "live"),
        ],
    )?;
    let before = store.list()?;
    fs::remove_file(store.dir.join(before[2].blob()))?;
    assert_eq!(follow(&store, &source, &dest)?, 1);
    let rows = store.list()?;
    assert_eq!(rows[2], before[2]);
    let (review, _, _) = store.review(rows[1].clone())?;
    let backup = store.dir.join(rows[0].blob());
    fs::write(&backup, "corrupted")?;
    assert!(store.restore(&review).is_err());
    assert_eq!(fs::read_to_string(&dest)?, "live");
    fs::remove_file(&backup)?;
    store.restore(&review)?;
    assert_eq!(fs::read_to_string(&dest)?, "old");
    assert_eq!(store.selected(&rows[0])?, "live");
    Ok(())
}

#[test]
fn origin_metadata_and_restore_target_are_independently_validated() -> Result<()> {
    let (_temp, store, source) = fixture()?;
    let dest = source.with_file_name("new.txt");
    fs::write(&source, "old")?;
    store.record(&source, &[(Event::Saved, "old")])?;
    assert_eq!(follow(&store, &source, &dest)?, 0);
    let mut raw = serde_json::to_value(store.list()?)?;
    let index = store.dir.join("entries.json");
    raw[0]["path"] = serde_json::json!(source.with_file_name("other.txt"));
    fs::write(&index, serde_json::to_vec(&raw)?)?;
    assert!(store.review(store.list()?.remove(0)).is_err());
    raw[0]["path"] = serde_json::json!(dest);
    raw[0]["moved"]["paths"] = serde_json::json!([]);
    fs::write(&index, serde_json::to_vec(&raw)?)?;
    assert!(store.list().is_err());
    raw[0]["moved"]["paths"] = serde_json::json!([source.with_file_name(".env")]);
    fs::write(&index, serde_json::to_vec(&raw)?)?;
    assert!(store.list().is_err());
    raw[0]["moved"]["paths"] = serde_json::json!([source]);
    raw[0]["moved"]["blob"] = serde_json::json!("../escape");
    fs::write(&index, serde_json::to_vec(&raw)?)?;
    assert!(store.list().is_err());
    assert_eq!(fs::read_to_string(&dest)?, "old");
    Ok(())
}

#[test]
fn pruning_a_reused_old_name_keeps_snapshots_shared_by_moved_versions() -> Result<()> {
    let (_temp, store, source) = fixture()?;
    let dest = source.with_file_name("moved.txt");
    fs::write(&source, "same")?;
    store.record(&source, &[(Event::Saved, "same")])?;
    assert_eq!(follow(&store, &source, &dest)?, 0);
    let moved = store.list()?.remove(0);
    fs::write(&source, "same")?;
    store.record(&source, &[(Event::Saved, "same")])?;
    assert_eq!(store.list()?[0].blob(), moved.blob());
    for n in 0..PER_FILE {
        store.record(&source, &[(Event::Saved, &n.to_string())])?;
    }
    assert_eq!(store.selected(&moved)?, "same");
    assert_eq!(store.list()?.len(), PER_FILE + 1);
    store.clear(&store, &store.list()?)?;
    assert_eq!(fs::read_dir(store.dir)?.count(), 0);
    Ok(())
}

#[test]
fn full_destination_does_not_evict_either_files_prior_versions() -> Result<()> {
    let (_temp, store, source) = fixture()?;
    let dest = source.with_file_name("moved.txt");
    fs::write(&source, "live")?;
    for n in 0..PER_FILE {
        store.record(&dest, &[(Event::Saved, &n.to_string())])?;
    }
    store.record(&source, &[(Event::Saved, "live")])?;
    let old = store.list()?;
    assert_eq!(follow(&store, &source, &dest)?, 1);
    assert_eq!(store.list()?, old);
    assert_eq!(fs::read_to_string(dest)?, "live");
    Ok(())
}

#[cfg(unix)]
#[test]
fn linked_source_or_replacement_destination_cannot_redirect_history() -> Result<()> {
    use std::os::unix::fs::symlink;
    let (_temp, store, source) = fixture()?;
    let dest = source.with_file_name("dest");
    let other = source.with_file_name("other");
    fs::write(&source, "data")?;
    store.record(&source, &[(Event::Saved, "data")])?;
    let entries = store.list()?;
    fs::hard_link(&source, &other)?;
    assert!(store.plan_moves(&[(&source, &dest)], |_| true)?.is_none());
    fs::remove_file(&other)?;
    let plan = store.plan_moves(&[(&source, &dest)], |_| true)?.unwrap();
    fs::rename(&source, &other)?;
    symlink(&other, &dest)?;
    assert_eq!(store.finish_moves(plan, |_, _| true)?, 1);
    assert_eq!(store.list()?, entries);
    assert_eq!(fs::read_to_string(other)?, "data");
    Ok(())
}

#[test]
fn workspace_edit_swaps_keep_each_files_versions_and_inverse_names() -> Result<()> {
    use workspace::resource::{Operation, Plan, snapshot};
    let (_temp, store, a) = fixture()?;
    let b = a.with_file_name("other.txt");
    let tmp = a.with_file_name("staging.txt");
    for (path, text) in [(&a, "first"), (&b, "second")] {
        fs::write(path, text)?;
        for n in 0..PER_FILE - 2 {
            store.record(path, &[(Event::BeforeSave, &format!("prior {n}"))])?;
        }
        store.record(
            path,
            &[(Event::BeforeSave, "previous"), (Event::Saved, text)],
        )?;
    }
    let before = store.list()?;
    assert_eq!(before.len(), 2 * PER_FILE);
    let expected = before
        .iter()
        .map(|row| store.selected(row))
        .collect::<Result<Vec<_>>>()?;
    for inverse in [false, true] {
        let operations = [(&a, &tmp), (&b, &a), (&tmp, &b)].map(|(from, to)| Operation::Rename {
            path: from.clone(),
            new_path: to.clone(),
        });
        let plan = Plan::prepare(
            &store.project,
            &[snapshot(&a), snapshot(&b), snapshot(&tmp)],
            &operations,
        )?;
        let moves = store.plan_resource_moves(&plan, |_| true)?.unwrap();
        plan.commit()?;
        assert_eq!(store.finish_moves(moves, |_, _| true)?, 0);
        let rows = store.list()?;
        assert_eq!(rows.len(), before.len());
        for (i, (old, new)) in before.iter().zip(&rows).enumerate() {
            let dest = if inverse {
                &old.path
            } else if old.path == a {
                &b
            } else {
                &a
            };
            assert_eq!(&new.path, dest);
            assert_eq!(new.blob(), old.blob());
            assert!(!new.locations().any(|p| p == tmp));
            assert_eq!(store.selected(new)?, expected[i]);
            if new.event == Event::Saved {
                assert_eq!(expected[i], fs::read_to_string(dest)?);
            }
        }
    }
    Ok(())
}

#[test]
fn workspace_edit_folder_history_checks_eligibility_and_drops_failed_moves() -> Result<()> {
    use workspace::resource::{Operation, Plan, snapshot};
    let (_temp, store, outside) = fixture()?;
    let [src, dest, other] = ["src", "dest", "other"].map(|p| outside.with_file_name(p));
    fs::create_dir_all(src.join("nested"))?;
    let tracked = src.join("nested/text.txt");
    let excluded = src.join("excluded.txt");
    for path in [&tracked, &excluded, &outside] {
        fs::write(path, "before")?;
        store.record(path, &[(Event::Saved, "before")])?;
    }
    let before = store.list()?;
    let snapshots = [
        snapshot(&src),
        snapshot(&dest),
        snapshot(&outside),
        snapshot(&other),
    ];
    let ops = [(&src, &dest), (&outside, &other)].map(|(from, to)| Operation::Rename {
        path: from.clone(),
        new_path: to.clone(),
    });
    let plan = Plan::prepare(&store.project, &snapshots, &ops)?;
    let pending = store.plan_resource_moves(&plan, |_| true)?;
    fs::write(&other, "collision")?;
    assert!(plan.commit().is_err());
    drop(pending);
    assert_eq!(store.list()?, before);
    assert_eq!(fs::read_to_string(&tracked)?, "before");
    let plan = Plan::prepare(&store.project, &snapshots[..2], &ops[..1])?;
    let pending = store
        .plan_resource_moves(&plan, |p| p != dest.join("excluded.txt"))?
        .unwrap();
    plan.commit()?;
    assert_eq!(store.finish_moves(pending, |_, _| true)?, 0);
    let after = store.list()?;
    assert_eq!(after[..2], before[..2]);
    assert_eq!(after[2].path, dest.join("nested/text.txt"));
    assert_eq!(store.selected(&after[2])?, "before");
    assert_eq!(after[2].blob(), before[2].blob());
    Ok(())
}

#[test]
fn workspace_edit_keeps_the_replaced_files_prior_contents_and_follows_only_surviving_sources()
-> Result<()> {
    use workspace::resource::{Operation, Plan, snapshot};
    let (_temp, store, src) = fixture()?;
    let dest = src.with_file_name("dest.txt");
    fs::write(&src, "live")?;
    fs::write(&dest, "replaced")?;
    store.record(&src, &[(Event::Saved, "live")])?;
    let plan = Plan::prepare(
        &store.project,
        &[snapshot(&src), snapshot(&dest)],
        &[
            Operation::Delete {
                path: dest.clone(),
                replaced: true,
            },
            Operation::Rename {
                path: src.clone(),
                new_path: dest.clone(),
            },
        ],
    )?;
    assert_eq!(plan.deleted, std::slice::from_ref(&dest));
    let text = store
        .before_delete(&dest, plan.original_stamp(&dest).unwrap())
        .unwrap();
    let pending = store.plan_resource_moves(&plan, |_| true)?.unwrap();
    let backups = plan.commit()?;
    assert_eq!(store.finish_moves(pending, |_, _| true)?, 0);
    store.record(&dest, &[(Event::Deleted, &text)])?;
    let after = store.list()?;
    assert_eq!(after.len(), 2);
    assert!(after.iter().all(|r| r.path == dest));
    assert_eq!(store.selected(&after[0])?, "replaced");
    assert_eq!(store.selected(&after[1])?, "live");
    assert_eq!(fs::read_to_string(&backups[0].path)?, "replaced");
    Ok(())
}
