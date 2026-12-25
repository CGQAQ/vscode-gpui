//! What `git status` writes, read piece by piece and only up to a limit.
use super::*;
use std::{
    collections::HashSet,
    io::{BufRead, BufReader},
};

/// What the settings say about reading a repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Reading {
    /// How many changes to read. There is no limit with 0.
    pub most: usize,
    /// How much of a file has to stay for it to be the same one with a new
    /// name, in percent.
    pub similarity: u8,
    /// Whether changed submodules count.
    pub submodules: bool,
}

impl Default for Reading {
    fn default() -> Self {
        Self {
            most: 10_000,
            similarity: 50,
            submodules: true,
        }
    }
}

impl Reading {
    /// Everything there is.
    pub fn all() -> Self {
        Self {
            most: 0,
            ..Self::default()
        }
    }

    /// Git has 50 % by itself. Leave it alone then, as the user may have told
    /// it something else in its configuration.
    pub(super) fn renames(self) -> Option<String> {
        let percent = self.similarity.min(100);
        (!matches!(percent, 0 | 50)).then(|| format!("--find-renames={percent}%"))
    }
}

/// The records for the changes, and whether there were more of them.
pub(super) fn records(git: &mut Command, most: usize) -> Result<(Vec<u8>, bool)> {
    let mut child = git
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("Could not start Git")?;
    let mut out = BufReader::new(child.stdout.take().unwrap());
    let mut data = vec![];
    let mut count = 0;
    let mut read = || {
        loop {
            let start = data.len();
            if out.read_until(0, &mut data)? == 0 {
                return std::io::Result::Ok(false);
            }
            if data[start..].starts_with(b"# ") {
                continue;
            }
            count += 1;
            if most > 0 && count > most {
                data.truncate(start);
                return Ok(true);
            }
            if data[start..].starts_with(b"2 ") {
                // The old name is a record of its own.
                out.read_until(0, &mut data)?;
            }
        }
    };
    let more = read();
    if !matches!(more, Ok(false)) {
        let _ = child.kill();
    }
    let status = child.wait()?;
    let more = more?;
    ensure!(more || status.success(), "Git exited with {status}");
    Ok((data, more))
}

/// Whether Git leaves this file or folder out.
pub(in crate::workbench) fn ignores(root: &Path, path: &Path) -> bool {
    let check = git(root)
        // This command can't take names literally.
        .args(["--no-literal-pathspecs", "check-ignore", "-q", "--"])
        .arg(path)
        .stderr(Stdio::null())
        .output();
    check.is_ok_and(|output| output.status.success())
}

/// Which of these files and folders Git leaves out. Those that it follows
/// anyway don't count.
pub(in crate::workbench) fn ignored(root: &Path, paths: &[PathBuf]) -> Result<HashSet<PathBuf>> {
    let mut names = vec![];
    for path in paths {
        names.extend(ground::written(path).bytes());
        names.push(0);
    }
    let output = git(root)
        .args([
            "--no-literal-pathspecs",
            "check-ignore",
            "-v",
            "-z",
            "--stdin",
        ])
        .input(&names)
        .stderr(Stdio::null())
        .output()
        .context("Could not start Git")?;
    // It says 1 if it leaves none of them out.
    ensure!(
        matches!(output.status.code(), Some(0 | 1)),
        "Git exited with {}",
        output.status
    );
    let text = String::from_utf8_lossy(&output.stdout);
    let words: Vec<_> = text.split('\0').collect();
    // The file with the rule, its line, the rule and the name.
    let (records, _) = words.as_chunks::<4>();
    let left_out = records.iter().filter(|record| !record[2].starts_with('!'));
    Ok(left_out
        .map(|record| ground::named(root, record[3]))
        .collect())
}

impl Repository {
    /// While another Git works on the index, all files can look changed.
    pub(super) fn is_locked(repo: &Path) -> bool {
        Self::blame_directory(repo).is_some_and(|dir| files::exists(dir.join("index.lock")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixture::{put, run};

    fn repo() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(dir.path()).unwrap();
        run(&root, &["init", "--template=", "-b", "main"]);
        (dir, root)
    }

    fn list(root: &Path, reading: Reading) -> Vec<String> {
        let changes = Repository::load_as(root, reading).changes.into_iter();
        changes
            .map(|change| {
                let place = if change.staged { "staged " } else { "" };
                let from = change.from.as_deref().map(name_of);
                let from = from.map_or_else(String::new, |from| format!("{from} > "));
                format!("{place}{} {from}{}", change.status, name_of(&change.path))
            })
            .collect()
    }

    fn name_of(path: &Path) -> String {
        path.file_name().unwrap().to_string_lossy().into_owned()
    }

    #[test]
    fn names_that_git_leaves_out() {
        let (_dir, root) = repo();
        put(&root, ".gitignore", "target/\n*.log\n!kept.log\n");
        for file in [
            "target/a.txt",
            "b.log",
            "kept.log",
            "followed.log",
            "ä c.log",
            "d.txt",
        ] {
            put(&root, file, "");
        }
        run(&root, &["add", "--force", "followed.log"]);
        let all = [
            "target",
            "target/a.txt",
            "b.log",
            "kept.log",
            "followed.log",
            "ä c.log",
            "d.txt",
        ];
        let paths = all.map(|name| root.join(Path::new(name)));
        let found = ignored(&root, &paths).unwrap();
        let found: Vec<_> = (all.iter().zip(&paths))
            .filter_map(|(name, path)| found.contains(path).then_some(*name))
            .collect();
        assert_eq!(found, ["target", "target/a.txt", "b.log", "ä c.log"]);
        assert!(ignored(&root, &[root.join("d.txt")]).unwrap().is_empty());
    }

    fn lines(range: std::ops::Range<usize>) -> String {
        range.map(|line| format!("line {line}\n")).collect()
    }

    #[test]
    fn a_file_with_a_new_name_is_one_change() {
        let (_dir, root) = repo();
        // This name looks like a record of its own.
        put(&root, "1 old", &lines(0..100));
        run(&root, &["add", "."]);
        run(&root, &["commit", "-qm", "one"]);
        run(&root, &["mv", "1 old", "new"]);
        put(&root, "other", "");
        let reading = Reading::default();
        assert_eq!(list(&root, reading), ["staged R 1 old > new", "U other"]);
        // Work goes on in the new file.
        put(&root, "new", &lines(0..101));
        assert_eq!(
            list(&root, reading),
            ["staged R 1 old > new", "M 1 old > new", "U other"]
        );
        let changes = Repository::load(&root).changes;
        for change in &changes[..2] {
            let sides = change.compare(None).unwrap();
            assert_eq!(sides.0, lines(0..100));
            assert_eq!(sides.1, lines(0..100 + usize::from(!change.staged)));
        }
        // Parts of it can be staged, although one file alone is no rename.
        changes[1].partial_review(&root).unwrap();
    }

    #[test]
    fn the_setting_says_what_is_still_the_same_file() {
        let (_dir, root) = repo();
        put(&root, "old", &lines(0..100));
        run(&root, &["add", "."]);
        run(&root, &["commit", "-qm", "one"]);
        run(&root, &["mv", "old", "new"]);
        put(&root, "new", &(lines(0..70) + &lines(500..530)));
        run(&root, &["add", "."]);
        let with = |similarity| {
            let most = 10;
            let submodules = true;
            list(
                &root,
                Reading {
                    most,
                    similarity,
                    submodules,
                },
            )
        };
        assert_eq!(with(50), ["staged R old > new"]);
        assert_eq!(with(20), ["staged R old > new"]);
        assert_eq!(with(95), ["staged A new", "staged D old"]);
        // As in VS Code, nothing means the usual.
        assert_eq!(with(0), ["staged R old > new"]);
    }

    #[test]
    fn a_long_list_ends_at_the_limit() {
        let (_dir, root) = repo();
        for ix in 0..5 {
            put(&root, &format!("{ix}"), "");
        }
        let load = |most| {
            let similarity = 50;
            let reading = Reading {
                most,
                similarity,
                ..Default::default()
            };
            let git = Repository::load_as(&root, reading);
            assert_eq!((git.error, git.branch.as_str()), (None, "main"));
            (git.changes.len(), git.limited)
        };
        assert_eq!(load(3), (3, Some(3)));
        assert_eq!(load(5), (5, None));
        assert_eq!(load(0), (5, None));
        assert!(!ignores(&root, &root.join("0")));
        put(&root, ".gitignore", "0\n");
        assert!(ignores(&root, &root.join("0")) && !ignores(&root, &root.join("1")));
        // Nobody should hear about a list that is wrong anyway.
        put(&root, ".git/index.lock", "");
        assert_eq!(load(3), (3, None));
    }
}
