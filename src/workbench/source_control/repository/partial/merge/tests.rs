use super::super::super::actions::fixture::run;
use super::*;

fn sample(style: &str) -> (tempfile::TempDir, PathBuf, MergeReview) {
    let temp = tempfile::tempdir().unwrap();
    let root = crate::workspace::canonicalize(temp.path()).unwrap();
    let path = root.join("notes[1].txt");
    fixture::seed(&root, &path, style);
    let status = Repository::load(&root);
    let change = status
        .changes
        .iter()
        .find(|change| change.conflict)
        .unwrap();
    (
        temp,
        root.clone(),
        MergeReview::open(change, &root).unwrap(),
    )
}

fn unchanged(root: &Path) {
    assert_eq!(run(root, &["show", ":keep"]), "staged");
    assert_eq!(fs::read_to_string(root.join("keep")).unwrap(), "unstaged\n");
    assert!(!root.join(".git/index.lock").exists());
    assert!(root.join(".git/MERGE_HEAD").exists());
}

#[test]
fn conflict_three_inputs_and_partial_acceptance_publish_one_path() -> Result<()> {
    let (_temp, root, merge) = sample("diff3");
    let inputs = merge.inputs()?;
    for (side, name) in [(Side::Current, "main"), (Side::Incoming, "other")] {
        let commit = merge.commit(side).unwrap();
        let (hash, branch) = commit.split_once(" • ").unwrap();
        assert_eq!((hash.len(), branch), (7, name));
    }
    assert!(!merge.is_stash() && !merge.rebasing());
    for (i, label) in ["base", "current", "incoming"].iter().enumerate() {
        assert!(inputs[i].as_ref().unwrap().starts_with(label));
    }
    assert_eq!(markers::count(merge.original(), 7)?, 2);
    let (_, rest) = merge.original().split_once("alpha\n").unwrap();
    let one = format!("current one\nalpha\n{rest}");
    assert_eq!(markers::count(&one, 7)?, 1);
    assert!(merge.prepare(&one).is_err());
    let next = "current one\nalpha\nbravo\ncharlie\ndelta\nincoming two\n";
    let result = merge.prepare(next)?.publish()?.unwrap();
    assert_eq!(result.1.original.as_ref(), next);
    assert_eq!(run(&root, &["show", ":notes[1].txt"]), next.trim_end());
    assert_eq!(fs::read_to_string(merge.path())?, next);
    assert!(run(&root, &["ls-files", "-u"]).is_empty());
    unchanged(&root);
    Ok(())
}

#[test]
fn conflict_cancellation_incomplete_markers_and_manual_resolution() -> Result<()> {
    let (_temp, root, merge) = sample("merge");
    let before = run(&root, &["ls-files", "-u"]);
    assert!(merge.prepare(merge.original()).is_err());
    assert!(merge.prepare("manual\n>>>>>>> other\n").is_err());
    assert!(merge.prepare("binary\0").is_err());
    drop(merge.prepare("discarded edit\n")?);
    assert_eq!(run(&root, &["ls-files", "-u"]), before);
    assert_eq!(fs::read_to_string(merge.path())?, merge.original());
    unchanged(&root);
    let manual = "manual β no final newline";
    merge.prepare(manual)?.publish()?;
    assert_eq!(fs::read_to_string(merge.path())?, manual);
    assert_eq!(run(&root, &["show", ":notes[1].txt"]), manual);
    assert!(merge.prepare("stale edit\n").is_err());
    unchanged(&root);
    Ok(())
}

#[test]
fn conflict_disk_edit_or_index_replacement_cannot_be_overwritten() -> Result<()> {
    let (_temp, root, merge) = sample("merge");
    let prepared = merge.prepare("approved\n")?;
    fs::write(merge.path(), "newer edit\n")?;
    assert!(prepared.publish().is_err());
    assert!(merge.prepare("approved\n").is_err());
    assert_eq!(fs::read_to_string(merge.path())?, "newer edit\n");
    assert!(!run(&root, &["ls-files", "-u"]).is_empty());
    unchanged(&root);
    let (_temp, root, merge) = sample("merge");
    run(&root, &["add", "notes[1].txt"]);
    assert!(merge.prepare("approved\n").is_err());
    assert_eq!(fs::read_to_string(merge.path())?, merge.original());
    unchanged(&root);
    Ok(())
}

#[test]
fn a_draft_is_written_without_resolving_the_conflict() -> Result<()> {
    let (_temp, root, merge) = sample("merge");
    let stages = run(&root, &["ls-files", "-u"]);
    let stale = merge.prepare_draft("other\n")?;
    // Markers may stay, because nothing is staged.
    let text = format!("{}more\n", merge.original());
    let (before, after) = merge.publish_draft(merge.prepare_draft(&text)?)?;
    assert_eq!(before.original.as_ref(), merge.original());
    assert_eq!(after.original.as_ref(), text);
    assert_eq!(after.stamp, Some(stamp(merge.path())?));
    assert_eq!(fs::read_to_string(merge.path())?, text);
    assert!(merge.publish_draft(stale).is_err() && merge.prepare_draft("x").is_err());
    assert_eq!(fs::read_to_string(merge.path())?, text);
    assert_eq!(run(&root, &["ls-files", "-u"]), stages);
    unchanged(&root);

    let (_dir, root) = choices();
    let stages = run(&root, &["ls-files", "-u"]);
    fs::remove_file(root.join("gone[1].txt"))?;
    let absent = review(&root, "gone[1].txt")?;
    let stale = absent.prepare_draft("stale\n")?;
    absent.publish_draft(absent.prepare_draft("again\n")?)?;
    assert!(absent.publish_draft(stale).is_err());
    assert_eq!(fs::read_to_string(absent.path())?, "again\n");
    assert_eq!(run(&root, &["ls-files", "-u"]), stages);
    unchanged(&root);
    Ok(())
}

#[test]
fn conflict_preexisting_manual_edits_can_be_staged_without_rewriting_disk() -> Result<()> {
    let (_temp, root, merge) = sample("merge");
    fs::write(merge.path(), "edited\r\nfile\r\n")?;
    let saved = stamp(merge.path())?;
    let review = MergeReview::open(&merge.snapshot.change, &root)?;
    assert!(review.prepare("edited\nfile\n")?.publish()?.is_none());
    assert_eq!(stamp(merge.path())?, saved);
    assert_eq!(fs::read_to_string(merge.path())?, "edited\r\nfile\r\n");
    unchanged(&root);
    Ok(())
}

#[test]
fn conflict_incoming_stage_changed_without_touching_worktree_or_current() -> Result<()> {
    let (_temp, root, merge) = sample("merge");
    let mut file = tempfile::tempfile()?;
    let current = merge.stages[1].as_ref().unwrap();
    writeln!(file, "{} {} 3\tnotes[1].txt", current.mode, current.oid)?;
    file.rewind()?;
    output(
        git(&root)
            .args(["update-index", "--index-info"])
            .stdin(file),
        4096,
    )?;
    let (stages, _) = unmerged(&merge.snapshot.change)?;
    assert_eq!(stages[1], merge.stages[1]);
    assert_ne!(stages[2], merge.stages[2]);
    assert!(merge.prepare("approved\n").is_err());
    assert_eq!(fs::read_to_string(merge.path())?, merge.original());
    unchanged(&root);
    Ok(())
}

#[test]
fn conflict_failed_index_publication_restores_worktree_and_preserves_conflict() -> Result<()> {
    let (_temp, root, merge) = sample("merge");
    let before = run(&root, &["ls-files", "-u"]);
    let update = merge.prepare("approved\n")?;
    let error = update.publish_with(|_, _| {
        assert_eq!(fs::read_to_string(merge.path())?, "approved\n");
        bail!("synthetic commit failure")
    });
    assert!(error.is_err());
    assert_eq!(fs::read_to_string(merge.path())?, merge.original());
    assert_eq!(run(&root, &["ls-files", "-u"]), before);
    unchanged(&root);
    Ok(())
}

fn choices() -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = crate::workspace::canonicalize(temp.path()).unwrap();
    fixture::seed_file_choices(&root, &root.join("gone[1].txt"));
    (temp, root)
}

fn review(root: &Path, path: &str) -> Result<MergeReview> {
    let repo = Repository::load(root);
    let change = repo
        .changes
        .iter()
        .find(|change| change.conflict && change.path == root.join(path))
        .context("Missing conflict")?;
    MergeReview::open(change, root)
}

#[test]
fn modify_delete_requires_a_choice_and_stages_one_literal_path() -> Result<()> {
    let (_dir, root) = choices();
    let before = run(&root, &["ls-files", "-u"]);
    let merge = review(&root, "gone[1].txt")?;
    assert_eq!(merge.deleted(), Some(Side::Current));
    assert!(merge.prepare(merge.original()).is_err());
    assert!(merge.prepare_choice("edited", Some(Side::Current)).is_err());
    let peers = run(&root, &["ls-files", "-u", "--", "take.txt", "mode.sh"]);
    drop(merge.prepare_choice(merge.original(), Some(Side::Current))?);
    assert_eq!(before, run(&root, &["ls-files", "-u"]));
    assert_eq!(fs::read_to_string(merge.path())?, merge.original());
    merge
        .prepare_choice(merge.original(), Some(Side::Current))?
        .publish()?;
    assert!(!merge.path().try_exists()?);
    assert!(run(&root, &["ls-files", "--stage", "--", "gone[1].txt"]).is_empty());
    assert_eq!(peers, run(&root, &["ls-files", "-u"]));
    let other = review(&root, "take.txt")?;
    assert_eq!(other.deleted(), Some(Side::Incoming));
    other
        .prepare_choice(other.original(), Some(Side::Incoming))?
        .publish()?;
    assert!(!other.path().try_exists()?);
    assert!(run(&root, &["ls-files", "--stage", "--", "take.txt"]).is_empty());
    unchanged(&root);
    Ok(())
}

#[test]
fn surviving_side_accepts_manual_edits_and_stage_mode() -> Result<()> {
    let (_dir, root) = choices();
    let merge = review(&root, "take.txt")?;
    merge
        .prepare_choice("manual\n", Some(Side::Current))?
        .publish()?;
    assert_eq!(run(&root, &["show", ":take.txt"]), "manual");
    assert!(run(&root, &["ls-files", "-s", "take.txt"]).starts_with("100755 "));
    assert_eq!(fs::read_to_string(merge.path())?, "manual\n");
    #[cfg(unix)]
    assert_ne!(
        std::os::unix::fs::PermissionsExt::mode(&fs::metadata(merge.path())?.permissions()) & 0o100,
        0
    );
    let merge = review(&root, "gone[1].txt")?;
    merge
        .prepare_choice(merge.original(), Some(Side::Incoming))?
        .publish()?;
    assert_eq!(
        run(&root, &["show", ":gone[1].txt"]),
        merge.original().trim_end()
    );
    unchanged(&root);
    Ok(())
}

#[test]
fn conflicting_modes_are_selected_independently_of_the_result_text() -> Result<()> {
    for (side, mode) in [(Side::Current, "100755"), (Side::Incoming, "100644")] {
        let (_dir, root) = choices();
        let merge = review(&root, "mode.sh")?;
        assert!(merge.needs_choice() && merge.deleted().is_none());
        assert!(merge.prepare("ready").is_err());
        assert!(merge.prepare_choice(merge.original(), Some(side)).is_err());
        merge.prepare_choice("ready", Some(side))?.publish()?;
        assert_eq!(run(&root, &["show", ":mode.sh"]), "ready");
        assert!(run(&root, &["ls-files", "-s", "mode.sh"]).starts_with(mode));
        #[cfg(unix)]
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(&fs::metadata(merge.path())?.permissions())
                & 0o100
                != 0,
            side == Side::Current
        );
        unchanged(&root);
    }
    Ok(())
}

#[test]
fn failed_deletion_rolls_back_without_overwriting_a_concurrent_writer() -> Result<()> {
    let (_dir, root) = choices();
    let before = run(&root, &["ls-files", "-u"]);
    let merge = review(&root, "gone[1].txt")?;
    let delete = || merge.prepare_choice(merge.original(), Some(Side::Current));
    let err = delete()?.publish_with(|_, _| {
        assert!(!merge.path().try_exists()?);
        bail!("synthetic failure")
    });
    assert!(err.is_err());
    assert_eq!(fs::read_to_string(merge.path())?, merge.original());
    assert_eq!(run(&root, &["ls-files", "-u"]), before);
    let err = delete()?.publish_with(|_, _| {
        fs::write(merge.path(), "outside edit")?;
        bail!("synthetic failure with race")
    });
    let error = err.err().context("Expected commit failure")?.to_string();
    let (_, backup) = error
        .split_once("Recover it from ")
        .context("No recovery path")?;
    assert_eq!(fs::read_to_string(backup)?, merge.original());
    assert_eq!(fs::read_to_string(merge.path())?, "outside edit");
    assert_eq!(run(&root, &["ls-files", "-u"]), before);
    unchanged(&root);
    Ok(())
}

#[test]
fn missing_leaf_is_explicit_never_clobbered_and_can_remain_deleted() -> Result<()> {
    let (_dir, root) = choices();
    let name = "gone[1].txt";
    fs::remove_file(root.join(name))?;
    let absent = review(&root, name)?;
    assert!(absent.stamp().is_none());
    let create = || absent.prepare_choice(absent.original(), Some(Side::Incoming));
    let err = create()?.publish_with(|_, _| {
        assert_eq!(fs::read_to_string(absent.path())?, absent.original());
        bail!("synthetic failure")
    });
    assert!(err.is_err() && !absent.path().try_exists()?);
    let stale = create()?;
    fs::write(absent.path(), "unexpected")?;
    assert!(stale.publish().is_err());
    assert_eq!(fs::read_to_string(absent.path())?, "unexpected");
    fs::remove_file(absent.path())?;
    create()?.publish()?;
    assert_eq!(fs::read_to_string(absent.path())?, absent.original());
    fs::remove_file(root.join("take.txt"))?;
    let absent = review(&root, "take.txt")?;
    absent
        .prepare_choice(absent.original(), Some(Side::Incoming))?
        .publish()?;
    assert!(!absent.path().try_exists()?);
    assert!(run(&root, &["ls-files", "-s", "take.txt"]).is_empty());
    unchanged(&root);
    Ok(())
}

#[test]
fn late_worktree_changes_block_delete_and_preserve_the_index() -> Result<()> {
    let (_dir, root) = choices();
    let before = run(&root, &["ls-files", "-u"]);
    let merge = review(&root, "take.txt")?;
    let deletion = merge.prepare_choice(merge.original(), Some(Side::Incoming))?;
    fs::write(merge.path(), "more edits")?;
    assert!(deletion.publish().is_err());
    assert_eq!(fs::read_to_string(merge.path())?, "more edits");
    assert_eq!(run(&root, &["ls-files", "-u"]), before);
    unchanged(&root);
    Ok(())
}

#[cfg(unix)]
#[test]
fn file_choices_reject_link_substitution_and_late_mode_changes() -> Result<()> {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let (_dir, root) = choices();
    let before = run(&root, &["ls-files", "-u"]);
    let merge = review(&root, "take.txt")?;
    let update = merge.prepare_choice(merge.original(), Some(Side::Incoming))?;
    let old = fs::metadata(merge.path())?.permissions();
    fs::set_permissions(merge.path(), fs::Permissions::from_mode(old.mode() ^ 0o100))?;
    assert!(update.publish().is_err());
    fs::set_permissions(merge.path(), old)?;
    let update = merge.prepare_choice(merge.original(), Some(Side::Incoming))?;
    fs::hard_link(merge.path(), root.join("alias"))?;
    assert!(update.publish().is_err());
    fs::remove_file(merge.path())?;
    symlink(root.join("keep"), merge.path())?;
    assert!(review(&root, "take.txt").is_err());
    assert_eq!(run(&root, &["ls-files", "-u"]), before);
    unchanged(&root);
    Ok(())
}

#[cfg(unix)]
#[test]
fn mode_only_resolution_preserves_other_permissions_and_rolls_back_on_failure() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let (_dir, root) = choices();
    let path = root.join("mode.sh");
    fs::write(&path, "my result\n")?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640))?;
    let before = run(&root, &["ls-files", "-u"]);
    let merge = review(&root, "mode.sh")?;
    let mode = || fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    let err = merge
        .prepare_choice(merge.original(), Some(Side::Current))?
        .publish_with(|_, _| {
            assert_eq!(mode(), 0o750);
            bail!("synthetic index failure")
        });
    assert!(err.is_err());
    assert_eq!(mode(), 0o640);
    assert_eq!(run(&root, &["ls-files", "-u"]), before);
    let merge = review(&root, "mode.sh")?;
    merge
        .prepare_choice(merge.original(), Some(Side::Current))?
        .publish()?;
    assert_eq!(mode(), 0o750);
    assert_eq!(fs::read_to_string(&path)?, "my result\n");
    assert!(run(&root, &["ls-files", "-s", "mode.sh"]).starts_with("100755 "));
    unchanged(&root);
    Ok(())
}

#[test]
fn changed_prepared_result_or_rollback_never_overwrites_the_original() -> Result<()> {
    let (_dir, root) = choices();
    let before = run(&root, &["ls-files", "-u"]);
    let merge = review(&root, "take.txt")?;
    for rollback in [true, false] {
        let update = merge.prepare_choice("manual\n", Some(Side::Current))?;
        let temp = if rollback {
            update.rollback.as_ref().unwrap()
        } else {
            &update.replacement.as_ref().unwrap().0
        };
        fs::write(temp.path(), "tampered\n")?;
        assert!(update.publish().is_err());
        assert_eq!(fs::read_to_string(merge.path())?, merge.original());
        assert_eq!(run(&root, &["ls-files", "-u"]), before);
        unchanged(&root);
    }
    Ok(())
}

mod renames {
    use super::super::rename::{Keep, Pair};
    use super::*;

    fn sample() -> (tempfile::TempDir, PathBuf, Repository) {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(dir.path()).unwrap();
        fixture::seed_renames(&root);
        let repo = Repository::load(&root);
        (dir, root, repo)
    }

    fn at(repo: &Repository, file: &str) -> Change {
        repo.changes
            .iter()
            .find(|c| c.conflict && c.path.ends_with(file))
            .unwrap()
            .clone()
    }

    fn review(root: &Path, repo: &Repository) -> Result<Pair> {
        Pair::open(
            root,
            repo.rename_for(&at(repo, "notes.txt"))
                .context("Missing rename group")?
                .clone(),
        )
    }

    #[test]
    fn joins_only_proven_paths_and_preserves_ambiguous_conflicts() -> Result<()> {
        let (_dir, root, repo) = sample();
        let group = review(&root, &repo)?.group;
        assert!(group.both());
        assert_eq!(group.source, root.join("original [A].txt"));
        for path in ["notes.txt", "incoming copy.txt", "original [A].txt"] {
            let c = at(&repo, path);
            assert_eq!(repo.visible_change(&c), path == "notes.txt");
            assert_eq!(repo.rename_for(&c), Some(&group));
        }
        for path in ["one", "two", "other-one", "main-two"] {
            let c = at(&repo, path);
            assert!(repo.visible_change(&c) && repo.rename_for(&c).is_none());
        }
        let pair = review(&root, &repo)?;
        let update = pair.prepare(Keep::Current)?;
        let head = fs::read_to_string(root.join(".git/MERGE_HEAD"))?;
        fs::write(root.join(".git/MERGE_HEAD"), head.repeat(2))?;
        assert!(!Repository::load(&root).grouped_changes());
        assert!(group.validate(&root).is_err());
        assert!(pair.publish(update).is_err());
        assert!(root.join("incoming copy.txt").exists());
        unchanged(&root);
        Ok(())
    }

    #[test]
    fn resolves_each_destination_choice_in_one_index_update() -> Result<()> {
        for keep in [Keep::Both, Keep::Incoming, Keep::Current] {
            let (_dir, root, repo) = sample();
            let pair = review(&root, &repo)?;
            let unrelated = run(
                &root,
                &["ls-files", "-u", "--", "one", "main-left", "other-right"],
            );
            pair.publish(pair.prepare(keep)?)?;
            assert_eq!(
                run(
                    &root,
                    &["ls-files", "-u", "--", "one", "main-left", "other-right"]
                ),
                unrelated
            );
            for (path, kept) in [
                ("original [A].txt", false),
                ("notes.txt", keep != Keep::Incoming),
                ("incoming copy.txt", keep != Keep::Current),
            ] {
                let tracked = Repository::index_entry(&root, Path::new(path))?;
                assert_eq!(tracked.is_some(), kept);
                assert_eq!(root.join(path).exists(), kept);
                if kept {
                    assert_eq!(fs::read_to_string(root.join(path))?, "shared content\n");
                    assert_eq!(run(&root, &["show", &format!(":{path}")]), "shared content");
                }
            }
            unchanged(&root);
        }
        Ok(())
    }

    #[test]
    fn rename_delete_both_directions_show_the_source_and_resolve_only_the_destination() -> Result<()>
    {
        let (_dir, root, repo) = sample();
        for (old, path, deleted, choice) in [
            ("left", "main-left", Side::Incoming, Side::Current),
            ("right", "other-right", Side::Current, Side::Current),
        ] {
            let c = at(&repo, path);
            let group = repo.rename_for(&c).unwrap().clone();
            assert_eq!(group.source, root.join(old));
            assert!(!group.both());
            let review = MergeReview::open_file(&c, &root, Some(group))?;
            assert_eq!(review.deleted(), Some(deleted));
            review
                .prepare_choice(review.original(), Some(choice))?
                .publish()?;
            assert_eq!(root.join(path).exists(), choice != deleted);
            assert!(!root.join(old).exists());
            unchanged(&root);
        }
        assert!(Repository::load(&root).grouped_changes());
        Ok(())
    }

    #[test]
    fn rejects_replaced_sources_destinations_and_index_while_under_review() -> Result<()> {
        let (_dir, root, repo) = sample();
        let pair = review(&root, &repo)?;
        let old = run(&root, &["ls-files", "-u"]);
        fs::write(&pair.group.source, "created independently")?;
        assert!(pair.prepare(Keep::Both).is_err());
        fs::remove_file(&pair.group.source)?;
        let update = pair.prepare(Keep::Current)?;
        fs::write(root.join("notes.txt"), "external edit")?;
        assert!(pair.publish(update).is_err());
        assert!(review(&root, &repo).is_err());
        assert_eq!(
            fs::read_to_string(root.join("incoming copy.txt"))?,
            "shared content\n"
        );
        assert_eq!(run(&root, &["ls-files", "-u"]), old);
        unchanged(&root);
        fs::write(root.join("notes.txt"), "shared content\n")?;
        let pair = review(&root, &repo)?;
        fs::write(root.join("another"), "someone staged me")?;
        run(&root, &["add", "another"]);
        assert!(pair.prepare(Keep::Incoming).is_err());
        assert_eq!(run(&root, &["show", ":another"]), "someone staged me");
        unchanged(&root);
        Ok(())
    }

    #[test]
    fn rolls_back_the_discarded_copy_if_publishing_fails() -> Result<()> {
        let (_dir, root, repo) = sample();
        let pair = review(&root, &repo)?;
        let old = run(&root, &["ls-files", "-u"]);
        let update = pair.prepare(Keep::Incoming)?;
        assert!(
            update
                .publish_with(|_, _| bail!("test publication failure"))
                .is_err()
        );
        assert_eq!(
            fs::read_to_string(root.join("notes.txt"))?,
            "shared content\n"
        );
        assert_eq!(run(&root, &["ls-files", "-u"]), old);
        unchanged(&root);
        Ok(())
    }
}
