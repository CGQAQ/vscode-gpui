use super::*;
use repository::{Repository, partial::merge::fixture};
use std::fs;

fn conflict(root: &Path) -> MergeReview {
    let status = Repository::load(root);
    let change = status.changes.iter().find(|change| change.conflict);
    MergeReview::open(change.unwrap(), root).unwrap()
}

#[test]
fn a_merge_starts_with_the_file_that_somebody_worked_on() {
    let temp = tempfile::tempdir().unwrap();
    let root = workspace::canonicalize(temp.path()).unwrap();
    let path = root.join("notes.txt");
    fixture::seed(&root, &path, "merge");
    let start = Start::git(&conflict(&root), true).unwrap();
    assert_eq!(start.titles, ["Incoming", "Current"]);
    assert!(start.details[0].ends_with(" • other") && start.details[1].ends_with(" • main"));
    assert!(start.model.inputs[0].raw().starts_with("incoming one\n"));
    // Conflicts have the lines of the base and not their markers.
    assert_eq!(start.draft.text.as_ref(), start.model.base.raw());
    assert_eq!(start.model.open_count(), 2);

    // Without markers the file has an answer for each conflict.
    let text = "current one\r\nalpha\r\nbravo\r\ncharlie\r\ndelta\r\nbase two\r\n";
    fs::write(&path, text).unwrap();
    let start = Start::git(&conflict(&root), true).unwrap();
    assert_eq!(start.draft.text.as_ref(), text.replace('\r', ""));
    assert!(start.draft.crlf);
    assert_eq!(start.model.states, [State::One(1), State::Base]);

    // Commits that move come from the right side.
    fs::create_dir(root.join(".git/rebase-merge")).unwrap();
    let start = Start::git(&conflict(&root), true).unwrap();
    assert_eq!(start.titles, ["Current", "Incoming"]);
    assert!(start.model.inputs[0].raw().starts_with("current one\n"));
}
