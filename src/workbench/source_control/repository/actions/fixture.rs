//! Disposable worktrees and a bare local transport shared by unit and GPUI probes.
use super::*;
pub(in crate::workbench) fn run(root: &Path, args: &[&str]) -> String {
    let data = output(
        git(root)
            .env("GIT_ALLOW_PROTOCOL", "file")
            .args([
                "-c",
                "user.name=Synthetic",
                "-c",
                "user.email=test@example.invalid",
            ])
            .args(args),
        1024 * 1024,
    )
    .unwrap_or_else(|e| panic!("git {args:?}: {e}"));
    String::from_utf8(data).unwrap().trim().to_owned()
}

fn commit(root: &Path, message: &str) -> String {
    run(root, &["add", "--all"]);
    run(root, &["commit", "-m", message]);
    run(root, &["rev-parse", "HEAD"])
}

pub(in crate::workbench) fn write(root: &Path, value: &str) -> String {
    fs::write(root.join("file"), value).unwrap();
    commit(root, value)
}

pub(in crate::workbench) fn seed(base: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let root = base.join("first");
    let other = base.join("other");
    let origin = base.join("bare.git");
    for path in [&root, &origin] {
        fs::create_dir(path).unwrap();
    }
    run(&origin, &["init", "--bare", "--template=", "-b", "main"]);
    run(&root, &["init", "--template=", "-b", "main"]);
    run(&root, &["config", "user.name", "Synthetic"]);
    run(&root, &["config", "user.email", "test@example.invalid"]);
    write(&root, "initial");
    run(
        &root,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    run(&root, &["push", "-u", "origin", "main"]);
    run(
        base,
        &[
            "clone",
            "--local",
            "--template=",
            origin.to_str().unwrap(),
            other.to_str().unwrap(),
        ],
    );
    (root, other, origin)
}
