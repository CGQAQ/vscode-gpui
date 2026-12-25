//! A merge or a rebase that waits for somebody, and the message that Git has
//! ready for the next commit.
use super::*;

/// No template needs more.
const MOST: u64 = 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(in crate::workbench) struct Progress {
    pub merging: bool,
    /// A cherry-pick stopped.
    pub picking: bool,
    /// The message of the commit that a rebase stopped at.
    pub rebasing: Option<String>,
    /// From the merge, or from `commit.template`.
    pub template: String,
}

/// Take out what Git only explains.
fn without_comments(text: &str) -> String {
    let mut lines: Vec<&str> = vec![];
    for line in text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'))
    {
        let line = if line.trim().is_empty() { "" } else { line };
        if !(line.is_empty() && lines.last().is_some_and(|last| last.is_empty())) {
            lines.push(line);
        }
    }
    lines.join("\n").trim().to_owned()
}

fn read(path: &Path) -> Option<String> {
    let text = files::read_most(path, MOST).ok()?;
    Some(String::from_utf8_lossy(&text).into_owned())
}

/// The file that `commit.template` names.
fn template_path(value: &str, repo: &Path, home: Option<&Path>) -> Option<PathBuf> {
    let Some(rest) = value.strip_prefix('~') else {
        // This keeps an absolute path as it is.
        return Some(match remote::is(repo) {
            true => ground::named(repo, value),
            false => repo.join(value),
        });
    };
    let (user, rest) = rest.split_once('/')?;
    let home = home?;
    let home = if user.is_empty() {
        home.to_owned()
    } else {
        home.with_file_name(user)
    };
    Some(home.join(rest))
}

fn template(repo: &Path) -> Option<String> {
    let value = output(
        git(repo).args(["config", "--get", "commit.template"]),
        64 * 1024,
    )
    .ok()?;
    let value = String::from_utf8(value).ok()?;
    let home = ground::home(repo);
    let path = template_path(value.trim(), repo, home.as_deref())?;
    Some(without_comments(&read(&path)?))
}

impl Progress {
    pub(super) fn load(root: &Path, repo: &Path) -> Self {
        let Some(dir) = Repository::blame_directory(root) else {
            return Self::default();
        };
        let stopped = ["rebase-apply", "rebase-merge"].map(|name| dir.join(name));
        let rebasing = (stopped.iter().any(files::exists))
            .then(|| read(&dir.join("REBASE_HEAD")))
            .flatten()
            .and_then(|commit| {
                let commit = commit.trim();
                let safe = commit.bytes().all(|byte| byte.is_ascii_hexdigit());
                let args = ["show", "-s", "--no-show-signature", "--format=%B", commit];
                let text = output(git(repo).args(args), MOST as usize);
                let text = text.ok().filter(|_| safe && !commit.is_empty())?;
                Some(String::from_utf8_lossy(&text).trim_end().to_owned())
            });
        let mut ready = ["MERGE_MSG", "SQUASH_MSG"]
            .iter()
            .filter_map(|name| read(&dir.join(name)))
            .map(|text| without_comments(&text))
            .filter(|text| !text.is_empty());
        Self {
            merging: files::exists(dir.join("MERGE_HEAD")),
            picking: files::exists(dir.join("CHERRY_PICK_HEAD")),
            rebasing,
            template: (ready.next())
                .or_else(|| template(repo))
                .unwrap_or_default(),
        }
    }

    pub fn waits(&self) -> bool {
        self.merging || self.rebasing.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixture::{run, write};
    use std::fs;

    #[test]
    fn comments_are_no_message() {
        let text = "# Head\n\nOne  \n \n\n\n  # More\nTwo # three\n\n";
        assert_eq!(without_comments(text), "One  \n\nTwo # three");
        assert_eq!(without_comments("# Only\n#\n"), "");
    }

    #[test]
    fn a_template_is_found_at_home_or_in_the_repository() {
        let (repo, home) = (Path::new("/repo"), Path::new("/home/me"));
        let path = |value| template_path(value, repo, Some(home)).unwrap();
        assert_eq!(path("a/b.txt"), Path::new("/repo/a/b.txt"));
        assert_eq!(path("/c.txt"), Path::new("/c.txt"));
        assert_eq!(path("~/d.txt"), Path::new("/home/me/d.txt"));
        assert_eq!(path("~you/e.txt"), Path::new("/home/you/e.txt"));
        assert_eq!(template_path("~/d.txt", repo, None), None);
    }

    #[test]
    fn a_merge_and_a_rebase_wait_with_their_messages() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(dir.path()).unwrap();
        let load = || Progress::load(&root, &root);
        run(&root, &["init", "--template=", "-b", "main"]);
        run(&root, &["config", "user.name", "Test"]);
        run(&root, &["config", "user.email", "test@example.invalid"]);
        write(&root, "one");
        assert_eq!(load(), Progress::default());
        fs::write(root.join("message.txt"), "# Say why\nWhy: \n").unwrap();
        run(&root, &["config", "commit.template", "message.txt"]);
        assert_eq!(load().template, "Why:");

        run(&root, &["switch", "-c", "topic"]);
        write(&root, "two");
        run(&root, &["switch", "main"]);
        write(&root, "three");
        let stops = |args: &[&str]| {
            let status = git(&root).args(args).output().unwrap().status;
            assert!(!status.success());
        };
        stops(&["merge", "topic"]);
        let progress = load();
        assert!(progress.merging && progress.waits() && progress.rebasing.is_none());
        assert_eq!(progress.template, "Merge branch 'topic'");
        run(&root, &["merge", "--abort"]);
        run(&root, &["switch", "topic"]);
        stops(&["rebase", "main"]);
        let progress = load();
        assert!(!progress.merging && progress.waits());
        assert_eq!(progress.rebasing.as_deref(), Some("two"));
    }
}
