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
    for (i, label) in ["base", "current", "incoming"].iter().enumerate() {
        assert!(inputs[i].as_ref().unwrap().starts_with(label));
    }
    let blocks = markers::parse(merge.original(), 7)?;
    assert_eq!(blocks.len(), 2);
    let one = blocks[0].apply(merge.original(), true, false);
    assert!(merge.prepare(&one).is_err());
    let next = markers::parse(&one, 7)?[0].apply(&one, false, true);
    assert_eq!(
        next,
        "current one\nalpha\nbravo\ncharlie\ndelta\nincoming two\n"
    );
    let result = merge.prepare(&next)?.publish()?.unwrap();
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
