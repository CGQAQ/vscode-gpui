use super::*;

const PER_FILE: usize = 16;
const LIMITS: Limits = Limits {
    file: PER_FILE,
    merge: 0,
};

fn fixture() -> Result<(tempfile::TempDir, Store, PathBuf)> {
    // The usual name of such a folder is a hidden one.
    let temp = tempfile::Builder::new().prefix("history").tempdir()?;
    let root = workspace::canonicalize(temp.path())?;
    let folder = root.join("workspace");
    fs::create_dir(&folder)?;
    let path = folder.join("untracked notes.txt");
    Ok((
        temp,
        Store {
            project: Project::single(folder),
            dir: root.join("data/history"),
            limits: LIMITS,
        },
        path,
    ))
}

/// How many files the entries of all files need.
fn stored(store: &Store) -> Result<usize> {
    let mut count = 0;
    for dir in fs::read_dir(&store.dir)? {
        let dir = dir?.path();
        if dir.is_dir() {
            count += fs::read_dir(dir)?.count();
        }
    }
    Ok(count)
}

/// All entries, also in the same order if two of them have the same time.
fn sorted(store: &Store) -> Result<Vec<Entry>> {
    let mut rows = store.list()?;
    rows.sort_by_key(|row| (std::cmp::Reverse(row.time), row.blob().to_owned()));
    Ok(rows)
}

fn index(store: &Store, path: &Path) -> PathBuf {
    store.file_folder(path).join("entries.json")
}

#[test]
fn user_globs_and_sensitive_workspace_roots_exclude_capture() -> Result<()> {
    let (_temp, mut store, path) = fixture()?;
    let root = path.parent().unwrap();
    let rules = serde_json::json!({"**/notes.txt":true, "excluded/**":true, "*.md":false});
    assert!(excluded(root, &root.join("src/notes.txt"), &rules));
    assert!(excluded(root, &root.join("excluded/a/b.md"), &rules));
    assert!(!excluded(root, &root.join("src/notes.md"), &rules));
    // A pattern with a whole address, here in capital letters for its drive.
    let whole = |pattern: String| serde_json::json!({ pattern: true });
    let inside = root.join("inside").display().to_string();
    let upper = inside[..1].to_uppercase() + &inside[1..];
    for rules in [whole(inside), whole(upper + "/**/*.txt")] {
        assert!(excluded(root, &root.join("inside/notes.txt"), &rules));
        assert!(!excluded(root, &root.join("other/notes.txt"), &rules));
    }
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
    fs::write(store.file(&entries[0]), "tampered")?;
    assert!(
        store
            .record(&path, &[(Event::BeforeSave, "new"), (Event::Saved, "bad")])
            .is_err()
    );
    assert!(!(store.file_folder(&path).join(digest(&path, "new"))).exists());
    assert_eq!(store.list()?, entries);
    Ok(())
}

#[test]
fn clearing_removes_everything_that_was_confirmed() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    fs::write(&path, "live")?;
    store.record(&path, &[(Event::Saved, "old")])?;
    let versions = store.list()?;
    let unrelated = store.file_folder(&path).join("unrelated.txt");
    fs::write(&unrelated, "untouched")?;
    store.record(&path, &[(Event::Saved, "new"), (Event::Saved, "old")])?;
    assert!(store.clear(&versions).is_err());
    let all = store.list()?;
    assert_eq!(all.len(), 3);
    let (preview, _, _) = store.review(all[0].clone())?;
    assert!(store.contains(&preview));
    store.clear(&all)?;
    assert!(!store.contains(&preview));
    assert!(store.list()?.is_empty());
    assert!(all.iter().all(|entry| !store.file(entry).exists()));
    assert_eq!(fs::read_to_string(&path)?, "live");
    assert_eq!(fs::read_to_string(unrelated)?, "untouched");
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
    let blob = store.file(&entries[0]);
    let (preview, _, _) = store.review(entries[1].clone())?;
    fs::write(&blob, "corrupted")?;
    assert!(store.restore(&preview).is_err());
    assert_eq!(fs::read_to_string(&path)?, "working copy");
    fs::remove_file(&blob)?;
    store.restore(&preview)?;
    assert_eq!(fs::read_to_string(&path)?, "prior");
    assert_eq!(store.contents(&entries[0])?, "working copy");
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
        limits: LIMITS,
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
    assert_eq!(store.contents(&store.list()?[0])?, "external");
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
    fs::write(store.file(&entry), "changed")?;
    assert!(store.restore(&review).is_err());
    assert!(!path.exists());
    let mut invalid = entry;
    invalid.path = path.parent().unwrap().join("../outside");
    let index = index(&store, &path);
    let other = path.with_file_name("other.txt");
    fs::write(&index, serde_json::to_vec(&[&invalid])?)?;
    assert!(store.entries(&path).is_err());
    invalid.path.clone_from(&path);
    invalid.digest = "../outside".into();
    fs::write(index, serde_json::to_vec(&[&invalid])?)?;
    assert!(store.entries(&path).is_err());
    assert!(store.record(&path, &[(Event::Saved, "new")]).is_err());
    // It does not hide the entries of others.
    store.record(&other, &[(Event::Saved, "value")])?;
    assert_eq!(store.list()?.len(), 1);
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
        limits: LIMITS,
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
    assert_eq!(stored(&store)?, PER_FILE + 1);
    // Many other files have the same index.
    let entry = store.list()?.remove(0);
    let mut others = vec![entry; MAX_ENTRIES];
    for (n, entry) in others.iter_mut().enumerate() {
        entry.path = path.with_file_name(n.to_string());
    }
    fs::write(index(&store, &path), serde_json::to_vec(&others)?)?;
    store.record(&path, &[(Event::Saved, "data")])?;
    let rows = store.list()?;
    assert_eq!((rows.len(), &rows[0].path), (MAX_ENTRIES, &path));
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
    let format = store.format(&review.entry, &saved);
    assert_eq!(before, "two");
    assert_eq!(saved, original);
    assert!(format.contains("untracked notes.txt"));
    assert!(format.contains("second.txt"));
    assert!(!format.contains(&store.project.folders[0].path.display().to_string()));
    store.restore(&review)?;
    assert_eq!(fs::read_to_string(&target)?, original);
    assert_eq!(store.list()?.len(), 2);
    assert_eq!(stored(&store)?, 3);
    assert!(!folder.exists() && !source.exists());
    store.clear(&store.all()?)?;
    assert_eq!(stored(&store)?, 0);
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
    assert_eq!(store.contents(&entries[0])?, "previous occupant");
    assert_eq!(store.contents(&entries[1])?, "source");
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
    store.record(&dest, &[(Event::Deleted, "other")])?;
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
    fs::remove_file(store.file(&before[2]))?;
    assert_eq!(follow(&store, &source, &dest)?, 1);
    let rows = store.list()?;
    assert_eq!(rows[2], before[2]);
    let (review, _, _) = store.review(rows[1].clone())?;
    let backup = store.file(&rows[0]);
    fs::write(&backup, "corrupted")?;
    assert!(store.restore(&review).is_err());
    assert_eq!(fs::read_to_string(&dest)?, "live");
    fs::remove_file(&backup)?;
    store.restore(&review)?;
    assert_eq!(fs::read_to_string(&dest)?, "old");
    assert_eq!(store.contents(&rows[0])?, "live");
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
    let index = index(&store, &dest);
    raw[0]["path"] = serde_json::json!(source.with_file_name("other.txt"));
    fs::write(&index, serde_json::to_vec(&raw)?)?;
    assert!(store.review(store.list()?.remove(0)).is_err());
    raw[0]["path"] = serde_json::json!(dest);
    raw[0]["moved"]["paths"] = serde_json::json!([]);
    fs::write(&index, serde_json::to_vec(&raw)?)?;
    assert!(store.entries(&dest).is_err());
    raw[0]["moved"]["paths"] = serde_json::json!([source.with_file_name(".env")]);
    fs::write(&index, serde_json::to_vec(&raw)?)?;
    assert!(store.entries(&dest)?.is_empty() && store.list()?.is_empty());
    raw[0]["moved"]["paths"] = serde_json::json!([source]);
    raw[0]["moved"]["blob"] = serde_json::json!("../escape");
    fs::write(&index, serde_json::to_vec(&raw)?)?;
    assert!(store.entries(&dest).is_err());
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
    assert_eq!(store.contents(&moved)?, "same");
    assert_eq!(store.list()?.len(), PER_FILE + 1);
    store.clear(&store.all()?)?;
    assert_eq!(stored(&store)?, 0);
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
    let before = sorted(&store)?;
    assert_eq!(before.len(), 2 * PER_FILE);
    let expected = before
        .iter()
        .map(|row| store.contents(row))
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
        let rows = sorted(&store)?;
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
            assert_eq!(store.contents(new)?, expected[i]);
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
    let moved = store.entries(&dest.join("nested/text.txt"))?.remove(0);
    assert_eq!(store.contents(&moved)?, "before");
    for old in &before {
        match after.iter().find(|new| new.blob() == old.blob()) {
            Some(new) if old.path == tracked => assert_eq!(new, &moved),
            new => assert_eq!(new, Some(old)),
        }
    }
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
    assert_eq!(store.contents(&after[0])?, "replaced");
    assert_eq!(store.contents(&after[1])?, "live");
    assert_eq!(fs::read_to_string(&backups[0].path)?, "replaced");
    Ok(())
}

fn named_entry(store: &Store, path: &Path, name: &str, text: &str) -> Result<bool> {
    store.add(
        path,
        &[Version {
            event: Event::Created,
            name: Some(name),
            text,
        }],
    )
}

#[test]
fn entries_can_be_named_renamed_and_deleted_one_by_one() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    fs::write(&path, "one")?;
    store.record(&path, &[(Event::Saved, "one")])?;
    // A named entry is kept even when nothing changed since the last one.
    assert!(named_entry(&store, &path, "Before the cleanup", "one")?);
    assert!(named_entry(&store, &path, "Later", "two")?);
    assert!(!named_entry(
        &store,
        &path.with_file_name(".env"),
        "No",
        "x"
    )?);
    for bad in ["", "two\nlines", &"x".repeat(MAX_NAME + 1)] {
        assert!(named_entry(&store, &path, bad, "x").is_err());
    }
    let rows = store.entries(&path)?;
    let names = rows.iter().map(|r| r.name.as_deref()).collect::<Vec<_>>();
    assert_eq!(names, [Some("Later"), Some("Before the cleanup"), None]);
    let (review, _, _) = store.review(rows[2].clone())?;
    let renamed = store.rename(&rows[2], "First")?;
    assert_eq!(renamed.name.as_deref(), Some("First"));
    assert_eq!((renamed.time, renamed.event), (rows[2].time, Event::Saved));
    // An open comparison still belongs to the renamed entry.
    assert!(store.contains(&review) && store.rename(&renamed, "").is_err());
    assert_eq!(store.delete(&rows[1..2])?, 1);
    assert_eq!(store.contents(&renamed)?, "one");
    assert_eq!(store.delete(&rows[1..2])?, 0);
    assert_eq!(store.delete(&rows)?, 2);
    assert_eq!(stored(&store)?, 0);
    assert_eq!(fs::read_to_string(path)?, "one");
    Ok(())
}

#[test]
fn quick_saves_become_one_entry_but_texts_from_before_a_change_stay() -> Result<()> {
    let (_temp, mut store, path) = fixture()?;
    store.limits.merge = 60_000;
    let save = |old: &str, new: &str| {
        store.record(&path, &[(Event::BeforeSave, old), (Event::Saved, new)])
    };
    save("disk", "a")?;
    save("a", "ab")?;
    save("ab", "abc")?;
    let texts = || -> Result<Vec<_>> {
        let rows = store.entries(&path)?;
        rows.iter().map(|row| store.contents(row)).collect()
    };
    assert_eq!(texts()?, ["abc", "disk"]);
    assert_eq!(stored(&store)?, 3);
    // Another program changed the file between two saves.
    save("outside", "abcd")?;
    assert_eq!(texts()?, ["abcd", "outside", "abc", "disk"]);
    store.record(&path, &[(Event::Replaced, "x")])?;
    named_entry(&store, &path, "One", "y")?;
    named_entry(&store, &path, "Two", "y")?;
    named_entry(&store, &path, "Two", "z")?;
    assert_eq!(texts()?[..4], ["z", "y", "x", "abcd"]);
    let slow = store.entries(&path)?;
    store.record(&path.with_file_name("other"), &[(Event::Saved, "z")])?;
    assert_eq!(store.entries(&path)?, slow);
    Ok(())
}

#[test]
fn limits_apply_to_the_saved_file_only() -> Result<()> {
    let (_temp, mut store, path) = fixture()?;
    let other = path.with_file_name("other");
    for n in 0..5 {
        store.record(&path, &[(Event::Saved, &n.to_string())])?;
        store.record(&other, &[(Event::Saved, &n.to_string())])?;
    }
    store.limits.file = 2;
    assert_eq!(store.entries(&path)?.len(), 2);
    assert_eq!(store.list()?.len(), 10);
    store.record(&path, &[(Event::Saved, "new")])?;
    assert_eq!(store.list()?.len(), 7);
    store.limits.file = 0;
    store.record(&path, &[(Event::Saved, "none")])?;
    assert!(store.entries(&path)?.is_empty());
    assert_eq!(store.list()?.len(), 5);
    assert_eq!(stored(&store)?, 6);
    Ok(())
}

#[test]
fn moved_files_tell_where_they_were() -> Result<()> {
    let (_temp, store, source) = fixture()?;
    fs::write(&source, "live")?;
    store.record(
        &source,
        &[(Event::BeforeSave, "old"), (Event::Saved, "live")],
    )?;
    let step = |from: &Path, to: &Path| -> Result<Vec<Entry>> {
        let plan = store.plan_moves(&[(from, to)], |_| true)?.unwrap();
        let pairs = plan.pairs();
        fs::rename(from, to)?;
        assert_eq!(store.finish_moves(plan, |_, _| true)?, 0);
        store.mark_moves(&pairs, |_| PER_FILE)?;
        store.entries(to)
    };
    let renamed = source.with_file_name("new name.txt");
    let rows = step(&source, &renamed)?;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].event, Event::Renamed);
    let place = crate::workspace::full_label(&source);
    assert_eq!(rows[0].note.as_ref(), Some(&place));
    assert_eq!(store.contents(&rows[0])?, "live");
    let folder = source.with_file_name("folder");
    fs::create_dir(&folder)?;
    let moved = folder.join("new name.txt");
    let rows = step(&renamed, &moved)?;
    assert_eq!((rows.len(), rows[0].event), (4, Event::Moved));
    // Back to a place where it was before.
    let rows = step(&moved, &renamed)?;
    assert_eq!((rows.len(), rows[0].event), (5, Event::Moved));
    assert_eq!(stored(&store)?, 3);
    assert_eq!(store.contents(&rows[4])?, "old");
    assert!(store.mark_moves(&[(moved, renamed.clone())], |_| 2).is_ok());
    assert_eq!(store.entries(&renamed)?.len(), 2);
    Ok(())
}

#[test]
fn a_file_can_be_restored_after_its_folder_is_gone() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    let folder = path.with_file_name("folder");
    let file = folder.join("notes.txt");
    store.record(&file, &[(Event::Saved, "never there")])?;
    assert!(store.entries(&file)?.is_empty());
    store.record(&file, &[(Event::Deleted, "kept")])?;
    let entry = store.entries(&file)?.remove(0);
    assert_eq!(store.contents(&entry)?, "kept");
    // Something else has the name of the folder.
    fs::write(&folder, "")?;
    assert!(store.review(entry.clone()).is_err());
    fs::remove_file(&folder)?;
    let (review, _, saved) = store.review(entry.clone())?;
    assert_eq!((saved.as_str(), review.exists()), ("kept", false));
    // A new folder came while the question was open.
    fs::create_dir(&folder)?;
    assert!(store.restore(&review).is_err() && !file.exists());
    fs::remove_dir(&folder)?;
    store.restore(&review)?;
    assert_eq!(fs::read_to_string(&file)?, "kept");
    store.delete(std::slice::from_ref(&entry))?;
    assert!(store.contents(&entry).is_err());
    Ok(())
}

/// Save a text as the app does.
fn saved(store: &Store, path: &Path, text: &str) -> Result<()> {
    fs::write(path, text)?;
    store.record(path, &[(Event::Saved, text)])
}

fn found(store: &Store) -> Result<Vec<(String, String, bool)>> {
    let name = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
    let mut found: Vec<_> = (store.find(&store.lost()?)?.iter())
        .map(|found| (name(&found.from), name(&found.to), found.same))
        .collect();
    found.sort();
    Ok(found)
}

#[test]
fn a_file_that_another_program_renamed_takes_its_entries_along() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    let folder = path.parent().unwrap();
    let (old, new) = (folder.join("old.txt"), folder.join("deep/new.txt"));
    saved(&store, &old, "first")?;
    saved(&store, &old, "second")?;
    assert!(store.lost()?.is_empty());
    fs::create_dir(folder.join("deep"))?;
    fs::rename(&old, &new)?;
    // It was even changed since then.
    fs::write(&new, "third")?;
    let lost = store.lost()?;
    assert!(store.suspects(&lost, std::slice::from_ref(&new)));
    let found = store.find(&lost)?;
    assert_eq!(found.len(), 1);
    assert!(found[0].same && found[0].from == old && found[0].to == new);
    let plan = store.plan_found(&found, |_| true)?.unwrap();
    assert_eq!(store.finish_moves(plan, |_, _| true)?, 0);
    let entries = store.entries(&new)?;
    let texts = entries.iter().map(|entry| store.contents(entry).unwrap());
    assert_eq!(texts.collect::<Vec<_>>(), ["second", "first"]);
    assert!(store.entries(&old)?.is_empty() && store.lost()?.is_empty());
    assert_eq!(fs::read_to_string(&new)?, "third");
    Ok(())
}

#[test]
fn a_new_file_with_the_same_text_counts_if_there_is_only_one() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    let folder = path.parent().unwrap();
    let at = |name: &str| folder.join(name);
    // It was there before, so it is another file.
    fs::write(at("twin.txt"), "shared")?;
    let long_ago = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    fs::File::options()
        .write(true)
        .open(at("twin.txt"))?
        .set_modified(long_ago)?;
    std::thread::sleep(std::time::Duration::from_millis(20));
    for (name, text) in [("a", "one"), ("b", "two"), ("c", "shared"), ("d", " \n")] {
        saved(&store, &at(name), text)?;
    }
    std::thread::sleep(std::time::Duration::from_millis(20));
    // Git writes a new file and removes the old one.
    for (old, new, text) in [("a", "a2", "one"), ("b", "b2", "two"), ("d", "d2", " \n")] {
        fs::write(at(new), text)?;
        fs::remove_file(at(old))?;
    }
    fs::write(at("b3"), "two")?;
    fs::remove_file(at("c"))?;
    let name = |name: &str| name.to_owned();
    assert_eq!(found(&store)?, [(name("a"), name("a2"), false)]);
    // Something else took the old name, and its entries stay there.
    fs::write(at("a"), "other")?;
    assert!(found(&store)?.is_empty());
    fs::remove_file(at("a"))?;
    // A file with entries of its own is not a new one.
    store.record(&at("a2"), &[(Event::Saved, "one")])?;
    assert!(found(&store)?.is_empty());
    Ok(())
}

#[test]
fn a_file_that_was_deleted_here_is_not_looked_for() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    saved(&store, &path, "text")?;
    fs::rename(&path, path.with_file_name("other.txt"))?;
    assert_eq!(store.lost()?.len(), 1);
    store.record(&path, &[(Event::Deleted, "last")])?;
    assert!(store.lost()?.is_empty());
    Ok(())
}

#[test]
fn files_outside_of_all_folders_are_kept_and_shown_in_every_window() -> Result<()> {
    let (_temp, mut store, path) = fixture()?;
    let outside = path.parent().unwrap().with_file_name("outside.txt");
    store.record(&path, &[(Event::Saved, "in")])?;
    store.record(&outside, &[(Event::Saved, "out")])?;
    for bad in [".ssh/config", "secrets.json", "data/history/00/a"] {
        let bad = outside.with_file_name(bad);
        store.record(&bad, &[(Event::Saved, "no")])?;
    }
    assert_eq!(store.all()?.len(), 2);
    let folder = path.with_file_name("empty");
    fs::create_dir(&folder)?;
    store.project = Project::single(folder);
    let rows = store.list()?;
    assert_eq!(rows.len(), 2);
    assert_eq!(store.contents(&rows[0])?, "out");
    // Only a window that has a hidden folder open can say that it is wanted.
    let hidden = path.with_file_name(".config");
    fs::create_dir(&hidden)?;
    let notes = hidden.join("notes.txt");
    store.project = Project::single(hidden);
    store.record(&notes, &[(Event::Saved, "hidden")])?;
    assert!(store.entries(&notes)?.is_empty());
    Ok(())
}

#[test]
fn entries_of_a_workspace_come_to_those_of_the_app() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    let other = path.with_file_name("other.txt");
    for text in ["one", "two"] {
        store.record(&path, &[(Event::Saved, text)])?;
        store.record(&other, &[(Event::Saved, text)])?;
    }
    let before = sorted(&store)?;
    // As it was once: one folder with everything.
    let old = store.dir.with_file_name("old.history");
    fs::create_dir(&old)?;
    for entry in &before {
        fs::rename(store.file(entry), old.join(entry.blob()))?;
    }
    fs::write(old.join("entries.json"), serde_json::to_vec(&before)?)?;
    fs::write(old.join(before[3].blob()), "damaged")?;
    fs::remove_dir_all(&store.dir)?;
    store.record(&path, &[(Event::Saved, "three")])?;
    assert_eq!(store.adopt(&old)?, 4);
    // Only what nobody can use stays there.
    let left: Vec<_> = fs::read_dir(&old)?.collect::<Result<_, _>>()?;
    assert_eq!(left.len(), 1);
    assert_eq!(fs::read(left[0].path())?, b"damaged");
    let after = sorted(&store)?;
    assert_eq!((after.len(), &after[1..]), (4, &before[..3]));
    for entry in &after {
        store.contents(entry)?;
    }
    assert_eq!(store.adopt(&old)?, 0);
    Ok(())
}

#[test]
fn only_one_changes_the_entries_at_a_time() -> Result<()> {
    let (_temp, store, path) = fixture()?;
    std::thread::scope(|scope| {
        for name in ["a", "b", "c", "d"] {
            let (store, path) = (&store, path.with_file_name(name));
            scope.spawn(move || {
                for n in 0..5 {
                    store
                        .record(&path, &[(Event::Saved, &format!("{name}{n}"))])
                        .unwrap();
                }
            });
        }
    });
    assert_eq!(store.list()?.len(), 20);
    assert_eq!(stored(&store)?, 20 + fs::read_dir(&store.dir)?.count() - 1);
    Ok(())
}
