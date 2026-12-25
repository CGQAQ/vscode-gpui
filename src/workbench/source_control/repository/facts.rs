//! What a card says about a commit: who made it, all of its message, and how
//! much it has changed.
use super::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Facts {
    pub author: String,
    pub email: String,
    /// Seconds.
    pub time: i64,
    pub message: String,
    /// Files, new lines and lines that are gone, once Git has counted them.
    pub counts: Option<[usize; 3]>,
}

/// " 3 files changed, 5 insertions(+), 2 deletions(-)"
fn counts(text: &str) -> [usize; 3] {
    ["file", "insertion", "deletion"].map(|word| {
        let part = text.split(',').find(|part| part.contains(word));
        let number = part.and_then(|part| part.split_whitespace().next()?.parse().ok());
        number.unwrap_or(0)
    })
}

impl Facts {
    pub fn read(root: &Path, commit: &str) -> Result<Self> {
        let repo = graph::worktree(root)?;
        let commit = timeline::oid(commit)?;
        let data = output(
            git(repo)
                .args([
                    "log",
                    "-1",
                    "--no-color",
                    "--no-show-signature",
                    "--no-notes",
                    "--no-patch",
                    "--format=%P%x00%aN%x00%aE%x00%at%x00%B",
                ])
                .arg(&commit)
                .arg("--"),
            LIMIT,
        )?;
        let text = String::from_utf8_lossy(&data);
        let fields: Vec<_> = text.splitn(5, '\0').collect();
        let [parents, author, email, time, message] = fields[..] else {
            bail!("Unexpected Git commit");
        };
        // A merge is compared with its first parent, as in the graph.
        let parent = parents.split_whitespace().next();
        let mut count = git(repo);
        count.args(["diff-tree", "--shortstat", "--no-commit-id", "--root"]);
        count.args(["-r", "-M", "--no-ext-diff", "--no-textconv"]);
        count.args(parent.map(timeline::oid).transpose()?);
        let count = output(count.arg(&commit).arg("--"), LIMIT)?;
        Ok(Self {
            author: author.into(),
            email: email.into(),
            time: time.parse()?,
            message: message.trim().chars().take(8192).collect(),
            counts: Some(counts(&String::from_utf8_lossy(&count))),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixture::run;
    use std::fs;

    #[test]
    fn a_commit_says_who_made_it_and_how_much_changed() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(dir.path()).unwrap();
        run(&root, &["init", "--template=", "-b", "main"]);
        fs::write(root.join("one"), "1\n2\n3\n").unwrap();
        fs::write(root.join("two"), "1\n").unwrap();
        run(&root, &["add", "--all"]);
        run(&root, &["commit", "-m", "First\n\nMore\nto say"]);
        let read = |name| Facts::read(&root, &run(&root, &["rev-parse", name])).unwrap();
        let first = read("HEAD");
        assert_eq!(first.message, "First\n\nMore\nto say");
        assert_eq!(first.author, run(&root, &["log", "-1", "--format=%an"]));
        assert_eq!(first.email, run(&root, &["log", "-1", "--format=%ae"]));
        assert_eq!(first.counts, Some([2, 4, 0]));

        // A merge has the changes that its first parent did not have.
        run(&root, &["checkout", "-b", "side"]);
        fs::write(root.join("one"), "1\nzwei\n").unwrap();
        run(&root, &["commit", "-am", "Side"]);
        assert_eq!(read("HEAD").counts, Some([1, 1, 2]));
        run(&root, &["checkout", "main"]);
        run(&root, &["commit", "--allow-empty", "-m", "Nothing"]);
        assert_eq!(read("HEAD").counts, Some([0, 0, 0]));
        run(&root, &["merge", "--no-ff", "-m", "Merge", "side"]);
        assert_eq!(read("HEAD").counts, Some([1, 1, 2]));
        assert!(Facts::read(&root, "main").is_err());
    }
}
