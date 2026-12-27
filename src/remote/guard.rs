//! Files that also serve folders of other computers. A path of such a folder
//! fails in every call of `std`, so a new one would break the window there.
//! These counts are what was looked at and is right as it is.
use std::{fs, path::Path};

/// The file and how often it uses this computer directly.
const LOOKED_AT: &[(&str, usize)] = &[
    ("src/workspace/tree.rs", 3),
    ("src/workspace/project.rs", 4),
    ("src/workbench/distant.rs", 0),
    ("src/workbench/distant/begin.rs", 0),
    ("src/workbench/distant/changes.rs", 0),
    ("src/workbench/distant/code.rs", 0),
    ("src/workbench/distant/code/extensions.rs", 0),
    ("src/workbench/distant/mounts.rs", 0),
    ("src/workbench/distant/ports.rs", 0),
    ("src/workbench/distant/search.rs", 0),
    ("src/workbench/distant/settings.rs", 0),
    ("src/workbench/distant/shells.rs", 0),
    ("src/disk/kept.rs", 0),
    ("src/workbench/coverage.rs", 3),
    ("src/workbench/debug.rs", 0),
    ("src/workbench/debug/links.rs", 1),
    ("src/workbench/debug/there.rs", 0),
    ("src/workbench/debug/tree.rs", 2),
    ("src/workbench/terminals/debug_there.rs", 0),
    ("src/workbench/test_results/viewer.rs", 3),
    ("src/workspace/carry.rs", 11),
    ("src/workbench/media.rs", 1),
    ("src/workbench/media/browse.rs", 2),
    ("src/workbench/media/carousel.rs", 1),
    ("src/workbench/media/player.rs", 1),
    ("src/workbench/explorer.rs", 0),
    ("src/workbench/explorer/deletion.rs", 0),
    ("src/workbench/explorer/there.rs", 0),
    ("src/workbench/file_dialogs.rs", 3),
    ("src/workbench/file_dialogs/computer.rs", 0),
    ("src/workbench/file_dialogs/simple.rs", 0),
    ("src/workbench/file_dialogs/there.rs", 0),
    ("src/workbench/files.rs", 4),
    ("src/workbench/file_commands.rs", 4),
    ("src/workbench/reload.rs", 1),
    ("src/workbench/saving.rs", 0),
    ("src/workbench/session/there.rs", 0),
    ("src/workbench/saving/there.rs", 0),
    ("src/workbench/unopened.rs", 3),
    ("src/remote/known.rs", 0),
    ("src/remote/provided.rs", 0),
    // Git. Most of these are methods of types that serve both computers.
    ("src/address.rs", 0),
    ("src/remote/git.rs", 0),
    ("src/workbench/source_control.rs", 0),
    ("src/workbench/source_control/artifacts.rs", 1),
    ("src/workbench/source_control/elsewhere.rs", 1),
    ("src/workbench/source_control/files.rs", 0),
    ("src/workbench/source_control/finding.rs", 3),
    ("src/workbench/source_control/flow.rs", 0),
    ("src/workbench/source_control/ground.rs", 0),
    ("src/workbench/source_control/ground/ahead.rs", 0),
    ("src/workbench/source_control/ground/files.rs", 30),
    ("src/workbench/source_control/ground/program.rs", 1),
    ("src/workbench/source_control/ground/temp.rs", 1),
    ("src/workbench/source_control/helper.rs", 1),
    ("src/workbench/source_control/migrating.rs", 1),
    ("src/workbench/source_control/ref_changes.rs", 0),
    ("src/workbench/source_control/staging.rs", 1),
    ("src/workbench/source_control/start.rs", 0),
    ("src/workbench/source_control/there.rs", 1),
    ("src/workbench/source_control/worktrees.rs", 0),
    ("src/workbench/source_control/merge/complete.rs", 0),
    ("src/workbench/source_control/merge/rename.rs", 0),
    ("src/workbench/source_control/repository.rs", 6),
    ("src/workbench/source_control/repository/blame.rs", 3),
    ("src/workbench/source_control/repository/discovery.rs", 1),
    ("src/workbench/source_control/repository/graph.rs", 0),
    ("src/workbench/source_control/repository/partial.rs", 1),
    (
        "src/workbench/source_control/repository/partial/merge/disk.rs",
        1,
    ),
    ("src/workbench/source_control/repository/progress.rs", 0),
    ("src/workbench/source_control/repository/remotes.rs", 0),
    ("src/workbench/source_control/repository/renames.rs", 2),
    ("src/workbench/source_control/repository/status.rs", 0),
    ("src/workbench/source_control/repository/versions.rs", 1),
    // The program that keeps the connection.
    ("src/remote/link.rs", 1),
];

const DIRECT: &[&str] = &[
    "fs::",
    "File::",
    "Command::new(",
    ".is_dir()",
    ".is_file()",
    ".exists()",
    "Path::is_dir",
    "Path::is_file",
    "Path::exists",
    ".canonicalize()",
    "workspace::canonicalize(",
    "super::canonicalize(",
];

fn direct(code: &str) -> Vec<(usize, &str)> {
    let code = code.split("\n#[cfg(test)]\nmod ").next().unwrap();
    let mut found = vec![];
    for (row, line) in code.lines().enumerate() {
        if line.trim_start().starts_with("//") {
            continue;
        }
        // `fs::File::open` is one use, not two.
        let line_uses = DIRECT.iter().filter(|name| starts(line, name));
        found.extend(line_uses.take(1).map(|_| (row + 1, line.trim())));
    }
    found
}

/// Whether a line has this as a name of its own, not as the end of another.
fn starts(line: &str, name: &str) -> bool {
    line.match_indices(name).any(|(at, _)| {
        let before = line[..at].chars().next_back();
        name.starts_with('.') || !before.is_some_and(|c| c.is_alphanumeric() || c == '_')
    })
}

#[test]
fn nothing_new_uses_this_computer_directly() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    for &(file, known) in LOOKED_AT {
        let code = fs::read_to_string(root.join(file))
            .unwrap()
            .replace('\r', "");
        let found = direct(&code);
        assert!(
            found.len() <= known,
            "{file} may use files or programs of this computer in {known} lines, but {} do. \
             A path here can lead to another computer. Read files with `crate::disk`, and call \
             `crate::remote::here` before a program starts. If the new line can never get such a \
             path, count it in `src/remote/guard.rs`.\n{found:#?}",
            found.len()
        );
        assert!(
            found.len() == known,
            "{file} has only {} such lines now. Lower its number in `src/remote/guard.rs`.",
            found.len()
        );
    }
}

#[test]
fn the_guard_knows_a_direct_use() {
    for line in [
        "    let text = std::fs::read(path)?;",
        "let file = File::open(path)?;",
        "if path.is_dir() {",
        "std::process::Command::new(\"sh\")",
        "paths.retain(|path| Path::is_file(path));",
        "let path = workspace::canonicalize(path)?;",
    ] {
        assert_eq!(direct(line).len(), 1, "{line}");
    }
    for line in [
        "// `fs::read` would fail here.",
        "let file = disk::fetch(path, limit)?;",
        "if disk::is_dir(path) {",
        "Row::File(path)",
        "let kind = StartupEditor::File(path, None);",
        "Placement::default()",
    ] {
        assert_eq!(direct(line).len(), 0, "{line}");
    }
}
