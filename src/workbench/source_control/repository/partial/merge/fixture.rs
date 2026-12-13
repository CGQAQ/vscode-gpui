use super::super::super::actions::fixture::run;
use super::*;

pub(in crate::workbench) fn seed(root: &Path, file: &Path, style: &str) {
    run(root, &["init", "--template=", "-b", "main"]);
    run(root, &["config", "merge.conflictStyle", style]);
    for (side, text) in [("base", "base"), ("other", "incoming"), ("main", "current")] {
        if side == "other" {
            run(root, &["checkout", "-b", "other"]);
        }
        if side == "main" {
            run(root, &["checkout", "main"]);
        }
        fs::write(
            file,
            format!("{text} one\nalpha\nbravo\ncharlie\ndelta\n{text} two\n"),
        )
        .unwrap();
        fs::write(root.join("keep"), "base\n").unwrap();
        run(root, &["add", "--all"]);
        run(root, &["commit", "-m", side]);
    }
    let merge = git(root)
        .args([
            "-c",
            "user.name=Synthetic",
            "-c",
            "user.email=test@example.invalid",
            "merge",
            "--no-edit",
            "other",
        ])
        .output()
        .unwrap();
    assert_eq!(merge.status.code(), Some(1));
    fs::write(root.join("keep"), "staged\n").unwrap();
    run(root, &["add", "keep"]);
    fs::write(root.join("keep"), "unstaged\n").unwrap();
}
