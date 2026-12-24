//! Both sides have renamed a file, and the files are not as the branches have
//! them: Git has put the changes of both into each, somebody has edited them,
//! or they are no plain text. Git then stages what is on the disk.
use super::*;
use tool::{Done, Failure, Tool};

#[derive(Debug)]
pub(in crate::workbench) struct Settling {
    pub group: Arc<Rename>,
    pub files: [PathBuf; 2],
    /// Nobody may lose what has changed since they were asked.
    stamps: [Stamp; 2],
}

/// Links count themselves, not what they lead to.
fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::symlink_metadata(path).ok()?;
    Stamp::new(&meta).filter(|_| !meta.is_dir())
}

/// A file out of the way until Git has agreed.
struct Aside {
    folder: tempfile::TempDir,
    path: PathBuf,
}

impl Aside {
    fn new(path: &Path) -> std::io::Result<Self> {
        let parent = path.parent().unwrap_or(path);
        let folder = tempfile::Builder::new()
            .prefix(".code-gpui-")
            .tempdir_in(parent)?;
        fs::rename(path, folder.path().join("file"))?;
        let path = path.to_owned();
        Ok(Self { folder, path })
    }

    fn back(self) -> std::io::Result<()> {
        let done = fs::rename(self.folder.path().join("file"), &self.path);
        if done.is_err() {
            // The only copy stays where it is.
            let _ = self.folder.keep();
        }
        done
    }
}

impl Settling {
    /// Nothing if one of the files is gone already.
    pub fn look(root: &Path, group: Arc<Rename>) -> Result<Option<Self>> {
        group.check_known(root)?;
        let [Some(current), Some(incoming)] = &group.sides else {
            bail!(STALE)
        };
        let files = [current.path.clone(), incoming.path.clone()];
        let [Some(current), Some(incoming)] = files.each_ref().map(|path| stamp(path)) else {
            return Ok(None);
        };
        let stamps = [current, incoming];
        Ok(Some(Self {
            group,
            files,
            stamps,
        }))
    }

    pub fn stamp(&self, side: usize) -> Stamp {
        self.stamps[side]
    }

    /// Keep one of the files or both, as they are on the disk.
    pub fn settle(&self, keeps: [bool; 2], git: &Tool) -> Done {
        let failed = |error: String| Failure::new(String::new(), error);
        let now = self.files.each_ref().map(|path| stamp(path));
        if now != self.stamps.map(Some) {
            let text = "The files have changed. Review the conflict again.";
            return Err(failed(text.into()));
        }
        let some = |kept: bool| -> Vec<PathBuf> {
            let files = self.files.iter().zip(keeps);
            let files = files.filter(|(_, keeps)| *keeps == kept);
            files.map(|(path, _)| path.clone()).collect()
        };
        let (stays, mut gone) = (some(true), some(false));
        // Two spellings of a name can be the same file.
        let [left, right] = self.files.each_ref().map(crate::workspace::canonicalize);
        let shared = matches!((left, right), (Ok(left), Ok(right)) if left == right);
        let aside = match gone.first().filter(|_| !shared) {
            Some(path) => Some(Aside::new(path).map_err(|error| failed(error.to_string()))?),
            None => None,
        };
        gone.push(self.group.source.clone());
        let done = git.add(&stays, false).and_then(|()| git.forget(&gone));
        if let (Err(error), Some(aside)) = (&done, aside)
            && let Err(lost) = aside.back()
        {
            let text = format!("{}\nCould not bring the file back. {lost}", error.stderr);
            return Err(failed(text));
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::source_control::staging::{RENAMED_MARKER, has_markers};
    use fixture::{list, renamed};

    /// The files of the conflict that the renamed `name` belongs to.
    fn look(root: &Path, name: &str) -> Settling {
        let repo = Repository::load(root);
        let change = repo.changes.iter().find(|c| c.path.ends_with(name));
        let group = repo.rename_for(change.unwrap()).unwrap().clone();
        // The other question is for files that are as the branches have them.
        assert!(rename::Pair::open(root, group.clone()).is_err());
        Settling::look(root, group).unwrap().unwrap()
    }

    fn staged(root: &Path, name: &str) -> Option<String> {
        let entry = Repository::index_entry(root, Path::new(name)).unwrap();
        entry.map(|_| fixture::show(root, name))
    }

    #[test]
    fn one_file_or_both_stay_as_they_are_on_the_disk() {
        for keeps in [[true, true], [true, false], [false, true]] {
            let (_dir, root) = renamed();
            let git = Tool::new(&root).unwrap();
            let others = list(&root, &["one", "main-one", "other-one"]);
            // Both have the lines of both sides, and conflicts.
            let files = look(&root, "plan-main.txt");
            let text = fs::read_to_string(&files.files[0]).unwrap();
            assert!(
                text.contains("<<<<<<<") && text.contains("main\n") && text.contains("other\n")
            );
            assert!(has_markers(&files.files[0], RENAMED_MARKER));
            fs::write(&files.files[0], "solved\n").unwrap();
            // That was not there when they were asked.
            assert!(files.settle(keeps, &git).is_err());
            assert!(files.files.iter().all(|path| path.exists()));
            let files = look(&root, "plan-main.txt");
            files.settle(keeps, &git).unwrap();
            let [current, incoming] = ["plan-main.txt", "plan-other.txt"];
            assert_eq!(files.files.each_ref().map(|path| path.exists()), keeps);
            let solved = keeps[0].then(|| "solved".to_owned());
            assert_eq!(staged(&root, current), solved);
            assert_eq!(staged(&root, incoming).is_some(), keeps[1]);
            assert_eq!(staged(&root, "plan.txt"), None);
            assert_eq!(list(&root, &["plan.txt", current, incoming]), "");
            assert_eq!(list(&root, &["one", "main-one", "other-one"]), others);
            let left = fs::read_dir(&root).unwrap();
            let mut left = left.map(|file| file.unwrap().file_name().into_string().unwrap());
            assert!(left.all(|name| !name.starts_with(".code-gpui")));
        }
    }

    #[test]
    fn a_file_comes_back_if_git_refuses() {
        let (_dir, root) = renamed();
        let git = Tool::new(&root).unwrap();
        let files = look(&root, "list-main.txt");
        let before = list(&root, &["list.txt", "list-main.txt", "list-other.txt"]);
        let text = fs::read_to_string(&files.files[1]).unwrap();
        fs::write(root.join(".git/index.lock"), "").unwrap();
        assert!(files.settle([true, false], &git).is_err());
        fs::remove_file(root.join(".git/index.lock")).unwrap();
        assert_eq!(fs::read_to_string(&files.files[1]).unwrap(), text);
        assert_eq!(
            list(&root, &["list.txt", "list-main.txt", "list-other.txt"]),
            before
        );
    }

    #[test]
    fn a_deleted_file_needs_no_question() {
        let (_dir, root) = renamed();
        let files = look(&root, "list-main.txt");
        fs::remove_file(&files.files[1]).unwrap();
        assert!(Settling::look(&root, files.group).unwrap().is_none());
    }

    #[test]
    fn names_that_are_only_in_the_index_can_be_staged_one_by_one() {
        let (_dir, root) = renamed();
        let git = Tool::new(&root).unwrap();
        for name in ["one", "main-one", "other-one"] {
            assert_ne!(list(&root, &[name]), "");
            git.add(&[root.join(name)], false).unwrap();
            assert_eq!(list(&root, &[name]), "");
            assert_eq!(staged(&root, name).is_some(), root.join(name).exists());
        }
    }
}
