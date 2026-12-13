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

// Each unmerged path is independent. Keep other conflicts and unrelated
// staged/unstaged work present throughout every single-file completion.
pub(in crate::workbench) fn seed_file_choices(root: &Path, current_deleted: &Path) {
    run(root, &["init", "--template=", "-b", "main"]);
    run(root, &["config", "core.autocrlf", "false"]);
    let incoming_deleted = root.join("take.txt");
    let mode = root.join("mode.sh");
    for side in ["base", "other", "main"] {
        if side == "other" {
            run(root, &["checkout", "-b", "other"]);
        } else if side == "main" {
            run(root, &["checkout", "main"]);
        }
        for (path, deleted_by) in [
            (current_deleted, "main"),
            (&incoming_deleted, "other"),
            (&mode, ""),
        ] {
            if side == deleted_by {
                fs::remove_file(path).unwrap();
            } else {
                fs::write(
                    path,
                    format!("{side} {}\n", path.file_name().unwrap().to_string_lossy()),
                )
                .unwrap();
            }
        }
        fs::write(root.join("keep"), "base\n").unwrap();
        run(root, &["add", "--all"]);
        if side == "main" {
            #[cfg(unix)]
            for path in [&mode, &incoming_deleted] {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
            }
            run(
                root,
                &["update-index", "--chmod=+x", "--", "mode.sh", "take.txt"],
            );
        }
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
    assert_eq!(
        merge.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&merge.stderr)
    );
    fs::write(root.join("keep"), "staged\n").unwrap();
    run(root, &["add", "keep"]);
    fs::write(root.join("keep"), "unstaged\n").unwrap();
}

// Three independent Git-attributed moves plus two duplicate sources where
// path pairing would be ambiguous. No fetch or external repository.
pub(in crate::workbench) fn seed_renames(root: &Path) {
    run(root, &["init", "--template=", "-b", "main"]);
    run(root, &["config", "core.autocrlf", "false"]);
    for (file, content) in [
        ("original [A].txt", "shared content\n"),
        ("left", "left\n"),
        ("right", "right\n"),
        ("one", "duplicate\n"),
        ("two", "duplicate\n"),
        ("keep", "base\n"),
    ] {
        fs::write(root.join(file), content).unwrap();
    }
    run(
        root,
        &[
            "add",
            "--",
            "original [A].txt",
            "left",
            "right",
            "one",
            "two",
            "keep",
        ],
    );
    run(root, &["commit", "-m", "base"]);
    for (branch, name, keep, drop) in [
        ("other", "incoming copy.txt", "right", "left"),
        ("main", "notes.txt", "left", "right"),
    ] {
        if branch == "other" {
            run(root, &["checkout", "-b", "other"]);
        } else {
            run(root, &["checkout", "main"]);
        }
        fs::rename(root.join("original [A].txt"), root.join(name)).unwrap();
        for old in [keep, "one", "two"] {
            fs::rename(root.join(old), root.join(format!("{branch}-{old}"))).unwrap();
        }
        fs::remove_file(root.join(drop)).unwrap();
        run(root, &["add", "-u"]);
        run(
            root,
            &[
                "add",
                "--",
                name,
                &format!("{branch}-{keep}"),
                &format!("{branch}-one"),
                &format!("{branch}-two"),
            ],
        );
        run(root, &["commit", "-m", branch]);
    }
    let result = git(root)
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
    assert_eq!(result.status.code(), Some(1));
    fs::write(root.join("keep"), "staged\n").unwrap();
    run(root, &["add", "keep"]);
    fs::write(root.join("keep"), "unstaged\n").unwrap();
}
