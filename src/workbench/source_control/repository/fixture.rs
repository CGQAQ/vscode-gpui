//! Disposable worktrees and a bare local transport shared by unit and GPUI probes.
use super::*;
use std::fs;
pub(in crate::workbench) fn run(root: &Path, args: &[&str]) -> String {
    run_at(root, None, args)
}

/// Commits get this time, in seconds, so that their order is always the same.
pub(in crate::workbench) fn run_at(root: &Path, time: Option<u64>, args: &[&str]) -> String {
    let dates = ["GIT_AUTHOR_DATE", "GIT_COMMITTER_DATE"];
    let dates = dates.map(|name| Some((name, format!("{} +0000", time?))));
    let data = output(
        git(root)
            .envs(dates.into_iter().flatten())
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

/// A file that is in no commit yet. Its folder comes with it.
pub(in crate::workbench) fn put(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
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

/// Start Git as a terminal of the window does, with this to read. It knows no
/// program that keeps passwords.
#[cfg(feature = "smoke")]
pub(in crate::workbench) fn start(
    root: &Path,
    env: Vec<(&'static str, String)>,
    args: &[&str],
    input: &str,
) -> std::process::Child {
    use std::io::Write;
    let mut child = git(root)
        .envs(env)
        .args(["-c", "credential.helper=", "-c", "core.askPass="])
        .args(args)
        .here()
        .unwrap()
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut pipe = child.stdin.take().unwrap();
    pipe.write_all(input.as_bytes()).unwrap();
    child
}
