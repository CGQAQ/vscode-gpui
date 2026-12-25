use super::super::fixture::run;
use super::*;
use crate::workbench::diff::{DiffEditor, Prepared};
use std::fs;

struct Repo {
    _dir: tempfile::TempDir,
    root: PathBuf,
    path: PathBuf,
}

impl Repo {
    fn new(old: &str, current: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(dir.path()).unwrap();
        // Ensure a partial change can never expand into another pathspec.
        let path = root.join("file[1]");
        run(&root, &["init", "--template=", "-b", "main"]);
        fs::write(root.join("file1"), "unchanged\n").unwrap();
        fs::write(&path, old).unwrap();
        run(&root, &["add", "--all"]);
        run(&root, &["commit", "-m", "baseline"]);
        fs::write(root.join("file1"), "unrelated\n").unwrap();
        run(&root, &["add", "file1"]);
        fs::write(&path, current).unwrap();
        Self {
            _dir: dir,
            root,
            path,
        }
    }

    fn change(&self, staged: bool) -> Change {
        Repository::load(&self.root)
            .changes
            .into_iter()
            .find(|c| c.path == self.path && c.staged == staged)
            .unwrap()
    }

    fn editor(&self, staged: bool) -> DiffEditor {
        let change = self.change(staged);
        let (old, new) = change.compare(None).unwrap();
        let mut editor = DiffEditor::new(
            "Test".into(),
            "a".into(),
            "b".into(),
            Prepared::new(old, new),
        );
        editor.enable_partial(Some(change.partial_review(&self.root).unwrap()));
        editor
    }

    fn check(&self, index: &str, disk: &str) {
        assert_eq!(
            String::from_utf8(output(git(&self.root).args(["show", ":file[1]"]), LIMIT).unwrap())
                .unwrap(),
            index
        );
        assert_eq!(run(&self.root, &["show", ":file1"]), "unrelated");
        assert_eq!(fs::read_to_string(&self.path).unwrap(), disk);
        assert!(!self.root.join(".git/index.lock").exists());
    }
}

fn prepare(editor: &DiffEditor, op: Operation, line: bool) -> Result<Update> {
    editor
        .partial
        .as_ref()
        .unwrap()
        .prepare(&editor.selection(line).unwrap(), op)
}

#[test]
fn partial_hunks_preserve_unrelated_index_and_worktree_edits() -> Result<()> {
    let old = "first\nsecond\nmiddle\nlast\n";
    let current = "1\n2\nmiddle\n3\n";
    let repo = Repo::new(old, current);
    let editor = repo.editor(false);
    editor.navigate(true);
    prepare(&editor, Operation::Stage, false)?.publish()?;
    repo.check("first\nsecond\nmiddle\n3\n", current);
    // Even when the next operation is on a different hunk the old diff is stale.
    editor.navigate(true);
    assert!(prepare(&editor, Operation::Revert, false).is_err());
    prepare(&repo.editor(false), Operation::Revert, false)?.publish()?;
    repo.check("first\nsecond\nmiddle\n3\n", "first\nsecond\nmiddle\n3\n");
    prepare(&repo.editor(true), Operation::Unstage, false)?.publish()?;
    repo.check(old, "first\nsecond\nmiddle\n3\n");
    Ok(())
}

#[test]
fn partial_lines_bom_crlf_unicode_eof_and_executable_mode() -> Result<()> {
    let old = "\u{feff}α\r\nβ\r\nlast";
    let current = "\u{feff}one\r\ntwo\r\nthree";
    let repo = Repo::new(old, current);
    fs::write(&repo.path, old)?;
    run(&repo.root, &["update-index", "--chmod=+x", "file[1]"]);
    fs::write(&repo.path, current)?;
    let editor = repo.editor(false);
    assert!(editor.selection(true).is_none());
    editor.select_line(true);
    editor.select_line(true);
    prepare(&editor, Operation::Stage, true)?.publish()?;
    repo.check("\u{feff}α\r\ntwo\r\nlast", current);
    assert!(run(&repo.root, &["ls-files", "--stage", "file[1]"]).starts_with("100755 "));
    let staged = repo.editor(true);
    staged.select_line(true);
    prepare(&staged, Operation::Unstage, true)?.publish()?;
    repo.check(old, current);
    let editor = repo.editor(false);
    editor.select_line(false);
    let mode = fs::metadata(&repo.path)?.permissions();
    prepare(&editor, Operation::Revert, true)?.publish()?;
    repo.check(old, "\u{feff}one\r\ntwo\r\nlast");
    assert_eq!(fs::metadata(&repo.path)?.permissions(), mode);
    Ok(())
}

#[test]
fn partial_insertions_deletions_and_empty_index() -> Result<()> {
    let repo = Repo::new("", "a\nb\nc");
    let diff = repo.editor(false);
    diff.select_line(true);
    diff.select_line(true);
    prepare(&diff, Operation::Stage, true)?.publish()?;
    repo.check("b\n", "a\nb\nc");
    prepare(&repo.editor(true), Operation::Unstage, false)?.publish()?;
    repo.check("", "a\nb\nc");
    let repo = Repo::new("a\nb\nc", "");
    let diff = repo.editor(false);
    diff.select_line(true);
    prepare(&diff, Operation::Stage, true)?.publish()?;
    repo.check("b\nc", "");
    prepare(&repo.editor(false), Operation::Revert, false)?.publish()?;
    repo.check("b\nc", "b\nc");
    Ok(())
}

#[test]
fn partial_rejects_changed_disk_index_and_branch_even_if_text_matches() -> Result<()> {
    let repo = Repo::new("a\n", "b\n");
    let diff = repo.editor(false);
    fs::write(&repo.path, "edited\n")?;
    assert!(prepare(&diff, Operation::Stage, false).is_err());
    assert!(prepare(&diff, Operation::Revert, false).is_err());
    repo.check("a\n", "edited\n");
    let diff = repo.editor(false);
    run(&repo.root, &["switch", "-c", "other"]);
    assert!(prepare(&diff, Operation::Stage, false).is_err());
    let diff = repo.editor(false);
    run(&repo.root, &["add", "file[1]"]);
    fs::write(&repo.path, "another edit\n")?;
    assert!(prepare(&diff, Operation::Revert, false).is_err());
    repo.check("edited\n", "another edit\n");
    Ok(())
}

#[test]
fn partial_rechecks_bytes_before_publication_and_respects_locks() -> Result<()> {
    let repo = Repo::new("a\n", "b\n");
    let diff = repo.editor(false);
    let update = prepare(&diff, Operation::Stage, false)?;
    assert!(prepare(&diff, Operation::Revert, false).is_err());
    assert!(repo.root.join(".git/index.lock").is_file());
    drop(update);
    repo.check("a\n", "b\n");
    let update = prepare(&diff, Operation::Revert, false)?;
    fs::write(&repo.path, "external\n")?;
    assert!(update.publish().is_err());
    repo.check("a\n", "external\n");
    Ok(())
}

#[test]
fn partial_rejects_unsupported_inputs_and_wrong_direction() -> Result<()> {
    let repo = Repo::new("text\n", "after\n");
    let diff = repo.editor(false);
    assert!(prepare(&diff, Operation::Unstage, false).is_err());
    fs::write(repo.root.join(".gitattributes"), "* filter=transform\n")?;
    assert!(prepare(&diff, Operation::Stage, false).is_err());
    repo.check("text\n", "after\n");
    let repo = Repo::new("old\n", "\u{feff}after\n");
    assert!(prepare(&repo.editor(false), Operation::Stage, false).is_err());
    repo.check("old\n", "\u{feff}after\n");
    let repo = Repo::new("short\n", &"x".repeat(5000));
    assert!(repo.editor(false).selection(false).is_none());
    Ok(())
}

#[cfg(unix)]
#[test]
fn partial_rejects_symlink_substitution_and_reverting_a_hardlink() -> Result<()> {
    let repo = Repo::new("a\n", "b\n");
    let diff = repo.editor(false);
    let other = repo.root.join("other");
    fs::hard_link(&repo.path, &other)?;
    assert!(prepare(&diff, Operation::Revert, false).is_err());
    fs::remove_file(&repo.path)?;
    std::os::unix::fs::symlink(&other, &repo.path)?;
    assert!(prepare(&diff, Operation::Stage, false).is_err());
    assert_eq!(fs::read_to_string(other)?, "b\n");
    Ok(())
}

#[test]
fn partial_autocrlf_keeps_the_destination_eols() -> Result<()> {
    let repo = Repo::new("a\nsame\nb\n", "one\r\nsame\r\ntwo\r\n");
    run(&repo.root, &["config", "core.autocrlf", "true"]);
    prepare(&repo.editor(false), Operation::Stage, false)?.publish()?;
    repo.check("one\nsame\nb\n", "one\r\nsame\r\ntwo\r\n");
    prepare(&repo.editor(false), Operation::Revert, false)?.publish()?;
    repo.check("one\nsame\nb\n", "one\r\nsame\r\nb\r\n");
    Ok(())
}

#[test]
fn partial_linked_worktree_updates_only_the_selected_index() -> Result<()> {
    let repo = Repo::new("a\nsame\nb\n", "unchanged local edit\n");
    let dir = tempfile::tempdir()?;
    let root = crate::workspace::canonicalize(dir.path())?.join("other");
    run(
        &repo.root,
        &["worktree", "add", "-b", "alternate", root.to_str().unwrap()],
    );
    let path = root.join("file[1]");
    fs::write(&path, "1\nsame\n2\n")?;
    let linked = Repo {
        _dir: dir,
        root,
        path,
    };
    let diff = linked.editor(false);
    let review = diff.partial.as_ref().unwrap();
    prepare(&diff, Operation::Stage, false)?.publish()?;
    assert_eq!(run(&linked.root, &["show", ":file[1]"]), "1\nsame\nb");
    assert!(!review.git_dir.join("index.lock").exists());
    repo.check("a\nsame\nb\n", "unchanged local edit\n");
    Ok(())
}
