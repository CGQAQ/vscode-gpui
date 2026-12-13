use super::*;

#[test]
fn maps_unsaved_and_staged_lines_and_leaves_index_and_disk_untouched() -> Result<()> {
    let f = Fixture::new();
    let root = f.root.join("src");
    fs::create_dir(&root)?;
    let name = "src/item[ab].rs";
    let file = f.root.join(name);
    let first = "alpha\nbeta\ngamma\ndelta\nend\n";
    let second = "alpha\nbeta 2\ngamma\ndelta\nend\n";
    f.write(name, first);
    f.write("src/itema.rs", "different");
    f.commit("First entry");
    f.write(name, second);
    f.run(&["add", "--", name]);
    f.run(&[
        "commit",
        "-qm",
        "Edit 🌱",
        "--author=Another Person <another@example.invalid>",
        "--date=2000-01-01T00:00:00Z",
    ]);
    let head = output(git(&root).args(["rev-parse", "HEAD"]), 128)?;
    let hash = std::str::from_utf8(&head)?.trim();
    f.write(name, "staged\nalpha\nbeta 2\ngamma staged\ndelta\nend\n");
    f.run(&["add", "--", name]);
    let index = fs::read(f.root.join(".git/index"))?;
    f.write(name, "disk only\n");
    let editor = "unsaved\nstaged\nbeta 2\ngamma staged\ndelta\ninserted\nend\n";
    let at = |line| Repository::blame(&root, &file, editor, line, false);
    for (line, staged) in [(1, false), (2, true), (4, true), (6, false)] {
        assert_eq!(at(line)?, Some(Blame::Uncommitted { staged }));
    }
    let blame = at(3)?.unwrap();
    assert_eq!(
        blame,
        Blame::Commit {
            author: "Another Person".into(),
            email: "another@example.invalid".into(),
            subject: "Edit 🌱".into(),
            timestamp: 946684800,
            hash: hash.into(),
            short_hash: hash[..7].into(),
            path: file.clone(),
            original_line: 2,
        }
    );
    let revision = Repository::blame_revision(&root, &blame)?;
    assert_eq!(revision.hash, hash);
    assert_eq!(revision.compare()?, (first.into(), second.into()));
    assert!(
        matches!(at(5)?, Some(Blame::Commit { original_line: 4, subject, .. }) if subject == "First entry")
    );
    assert!(matches!(
        at(7)?,
        Some(Blame::Commit {
            original_line: 5,
            ..
        })
    ));
    assert_eq!(fs::read(f.root.join(".git/index"))?, index);
    assert_eq!(fs::read_to_string(file)?, "disk only\n");
    Ok(())
}

#[test]
fn whitespace_preference_applies_to_local_edits_and_history() -> Result<()> {
    let f = Fixture::new();
    let path = f.root.join("file");
    f.write("file", "fn a() {}\r\n");
    f.commit("Create");
    f.write("file", "fn a() { }\r\n");
    f.commit("Format");
    let at = |text: &str, ignore| Repository::blame(&f.root, &path, text, 1, ignore);
    assert!(
        matches!(at("fn a() { }\n", false)?, Some(Blame::Commit { subject, .. }) if subject == "Format")
    );
    assert_eq!(
        at("\tfn a(){}\n", false)?,
        Some(Blame::Uncommitted { staged: false })
    );
    assert!(
        matches!(at("\tfn a(){}\n", true)?, Some(Blame::Commit { subject, .. }) if subject == "Create")
    );
    Ok(())
}

#[test]
fn follows_staged_and_committed_moves_even_after_old_path_reuse() -> Result<()> {
    let f = Fixture::new();
    let text = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";
    let edited = text.replace("three", "new");
    let old = "previous name.txt";
    let moved = "src/renamed.txt";
    let latest = "src/-other.txt";
    f.write(old, text);
    f.commit("First");
    let root = f.root.join("src");
    fs::create_dir(&root)?;
    f.run(&["mv", "--", old, moved]);
    f.write(moved, &edited);
    f.commit("Move and edit");
    f.write(old, "unrelated\n");
    f.commit("Reuse");
    f.run(&["mv", "--", moved, latest]);
    let at = |line| Repository::blame(&root, &f.root.join(latest), &edited, line, false);
    let early = at(1)?.unwrap();
    assert!(
        matches!(&early, Blame::Commit { path, subject, .. } if *path == f.root.join(old) && subject == "First")
    );
    let first = Repository::blame_revision(&root, &early)?;
    assert_eq!(first.compare()?, (String::new(), text.into()));
    let moved_revision = Repository::blame_revision(&root, &at(3)?.unwrap())?;
    assert_eq!(
        moved_revision.paths(),
        (f.root.join(old), f.root.join(moved))
    );
    assert_eq!(moved_revision.compare()?, (text.into(), edited));
    Ok(())
}

#[test]
fn untracked_unborn_and_out_of_range_have_distinct_results() -> Result<()> {
    let f = Fixture::new();
    let path = f.root.join("new");
    f.write("new", "new\n");
    let at = |line| Repository::blame(&f.root, &path, "new\n", line, false);
    assert_eq!(at(1)?, None);
    f.run(&["add", "new"]);
    assert_eq!(at(1)?, Some(Blame::Uncommitted { staged: true }));
    assert_eq!(at(0)?, None);
    assert_eq!(at(2)?, None);
    assert_eq!(Repository::blame(&f.root, &path, "", 1, false)?, None);
    assert!(Repository::blame_revision(&f.root, &Blame::Uncommitted { staged: true }).is_err());
    f.commit("Initial");
    f.write("other", "other");
    f.run(&["add", "other"]);
    assert_eq!(
        Repository::blame(&f.root, &f.root.join("other"), "other", 1, false)?,
        Some(Blame::Uncommitted { staged: true })
    );
    assert!(Repository::blame(&f.root.join("nested"), &path, "new", 1, false).is_err());
    assert!(Repository::blame(&f.root, &f.root.join(".git/HEAD"), "ref", 1, false).is_err());
    Ok(())
}

#[cfg(unix)]
#[test]
fn preserves_quoted_names_and_rejects_symlinks() -> Result<()> {
    use std::os::unix::fs::symlink;
    let f = Fixture::new();
    let original = f.root.join("old⏎\t\n\\\"");
    fs::write(&original, "before\n")?;
    f.commit("First");
    let latest = f.root.join("now");
    fs::rename(&original, &latest)?;
    f.commit("Rename");
    symlink(&latest, &original)?;
    let blame = Repository::blame(&f.root, &latest, "before\n", 1, false)?.unwrap();
    assert!(matches!(&blame, Blame::Commit { path, .. } if *path == original));
    assert_eq!(
        Repository::blame_revision(&f.root, &blame)?.compare()?.1,
        "before\n"
    );
    assert!(Repository::blame(&f.root, &original, "before\n", 1, false).is_err());
    Ok(())
}

#[test]
fn blame_and_revision_never_run_worktree_filters_or_external_diffs() -> Result<()> {
    let f = Fixture::new();
    f.write("sample", "base\n");
    f.write(".gitattributes", "* filter=probe diff=probe\n");
    f.commit("Create");
    f.write("sample", "updated\n");
    f.commit("Change");
    f.run(&["mv", "sample", "moved"]);
    for key in [
        "filter.probe.clean",
        "filter.probe.smudge",
        "filter.probe.process",
        "diff.probe.textconv",
        "diff.probe.command",
        "diff.external",
        "core.fsmonitor",
    ] {
        f.run(&["config", key, "echo invoked >> marker; exit 1"]);
    }
    let file = f.root.join("moved");
    let result = Repository::blame(&f.root, &file, "unsaved\nupdated\n", 2, false)?.unwrap();
    assert_eq!(
        Repository::blame_revision(&f.root, &result)?.compare()?,
        ("base\n".into(), "updated\n".into())
    );
    assert!(!f.root.join("marker").exists());
    Ok(())
}
