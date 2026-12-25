//! Versions of a file by their addresses, for comparisons of many files.
use super::*;
use crate::address;

/// Where a version is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Version {
    Head,
    Index,
    Commit(String),
    /// The commit that a submodule is at in the worktree.
    Submodule,
}

pub(in crate::workbench) enum Content {
    Text(String, TextEncoding),
    /// Something that is no text.
    Data,
}

impl Version {
    /// The version and the file that an address names.
    pub fn parse(uri: &str) -> Option<(Self, PathBuf)> {
        let version = match uri.split_once(':')?.0 {
            "code-gpui-head" => Self::Head,
            "code-gpui-index" => Self::Index,
            "code-gpui-submodule" => Self::Submodule,
            "code-gpui-commit" => {
                let (_, id) = uri.split_once('?')?;
                Self::Commit(timeline::oid(id).ok()?)
            }
            _ => return None,
        };
        Some((version, address::place(uri)?))
    }

    pub fn address(&self, path: &Path) -> Option<String> {
        match self {
            Self::Head => address::with("code-gpui-head:", path),
            Self::Index => address::with("code-gpui-index:", path),
            Self::Submodule => address::with("code-gpui-submodule:", path),
            Self::Commit(id) => Some(format!(
                "{}?{id}",
                address::with("code-gpui-commit:", path)?
            )),
        }
    }

    fn place<'a>(root: &'a Path, path: &'a Path) -> Result<(&'a Path, &'a Path)> {
        let repo = graph::worktree(root)?;
        let inside = path.strip_prefix(repo)?;
        Ok((repo, file_path(inside.as_os_str().as_encoded_bytes())?))
    }

    fn find(&self, root: &Path, path: &Path) -> Result<(PathBuf, Option<Blob>)> {
        let (repo, inside) = Self::place(root, path)?;
        let found = match self {
            Self::Submodule => bail!("A submodule has no contents of its own"),
            Self::Head => Revision::tree_entry(repo, "HEAD", inside)?,
            Self::Index => Repository::index_entry(repo, inside)?,
            Self::Commit(id) => Revision::tree_entry(repo, id, inside)?,
        };
        Ok((repo.to_owned(), found))
    }

    pub fn read(&self, root: &Path, path: &Path, fallback: Encoding) -> Result<Content> {
        ahead::reading("version", path, || {
            if *self == Self::Submodule {
                let (repo, inside) = Self::place(root, path)?;
                let text = submodules::now(repo, inside)?;
                let text = text.context("The submodule is not there any more")?;
                return Ok(Content::Text(text, Default::default()));
            }
            let (repo, blob) = self.find(root, path)?;
            // A list can be a moment behind Git.
            let blob = blob.context("The file is not in this version any more")?;
            if blob.mode == submodules::MODE {
                let text = submodules::line(&blob.oid, false);
                return Ok(Content::Text(text, Default::default()));
            }
            ensure!(
                matches!(blob.mode.as_str(), "100644" | "100755"),
                "Unsupported Git object type"
            );
            let bytes = output(
                git(&repo).args(["cat-file", "blob", &blob.oid]),
                document::MOST,
            )
            .context("Cannot read local Git object (50 MiB limit)")?;
            let is_data = bytes[..bytes.len().min(8192)].contains(&0);
            match text(bytes, fallback) {
                Ok((text, encoding)) => Ok(Content::Text(text, encoding)),
                Err(_) if is_data => Ok(Content::Data),
                Err(error) => Err(error),
            }
        })
    }

    pub fn exists(&self, root: &Path, path: &Path) -> Result<bool> {
        if *self == Self::Submodule {
            let (repo, inside) = Self::place(root, path)?;
            return Ok(submodules::now(repo, inside)?.is_some());
        }
        Ok(self.find(root, path)?.1.is_some())
    }

    pub fn picture(&self, root: &Path, path: &Path) -> Result<Option<Source>> {
        let (repo, blob) = self.find(root, path)?;
        read_picture(&repo, path, blob.as_ref())
    }
}

/// Only regular files of the worktree are compared. A link could lead
/// anywhere.
pub(in crate::workbench) fn check_file(path: &Path) -> Result<()> {
    let is_file = files::symlink_metadata(path)?.is_file();
    ensure!(
        is_file,
        "Only regular files inside the Git worktree are supported"
    );
    Ok(())
}

impl Change {
    /// The addresses of both sides. New files have nothing before, and
    /// deleted ones nothing after.
    pub fn addresses(&self) -> [Option<String>; 2] {
        let of = |version: Version, blob: &Option<Blob>| {
            blob.as_ref().and_then(|_| version.address(&self.path))
        };
        let index = of(Version::Index, &self.index);
        if self.staged {
            return [of(Version::Head, &self.head), index];
        }
        let file = match self.is_submodule() {
            true => Version::Submodule.address(&self.path),
            false => address::of(&self.path),
        };
        [index, file.filter(|_| self.status != "D")]
    }

    /// Something else when Git has other versions behind the addresses.
    pub fn mark(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        for blob in [&self.head, &self.index] {
            blob.as_ref().map(|blob| &blob.oid).hash(&mut hasher);
        }
        let submodule = self.submodule.as_ref();
        submodule.map(Submodule::text).hash(&mut hasher);
        hasher.finish()
    }
}

/// The first parent of a commit, and the first line of its message.
pub(in crate::workbench) fn about(root: &Path, commit: &str) -> Result<(Option<String>, String)> {
    let repo = graph::worktree(root)?;
    let data = output(
        git(repo)
            .args([
                "log",
                "-1",
                "--no-color",
                "--no-show-signature",
                "--no-patch",
                "--format=%P%x00%s",
            ])
            .arg(timeline::oid(commit)?)
            .arg("--"),
        LIMIT,
    )?;
    let text = String::from_utf8_lossy(&data);
    let (parents, subject) = text.split_once('\0').context("Unexpected Git commit")?;
    let parent = parents.split_whitespace().next();
    let parent = parent.map(timeline::oid).transpose()?;
    let line = subject.chars().filter(|c| !c.is_control());
    Ok((parent, line.take(512).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use fixture::run;
    use std::fs;

    fn write(path: &Path, text: &str) {
        fs::write(path, text).unwrap();
    }

    fn content(version: &Version, root: &Path, path: &Path) -> Option<String> {
        match version.read(root, path, Encoding::Utf8) {
            Ok(Content::Text(text, _)) => Some(text),
            _ => None,
        }
    }

    #[test]
    fn addresses_lead_to_the_version_that_they_name() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(dir.path()).unwrap();
        run(&root, &["init", "--template=", "-b", "main"]);
        let path = root.join("a b").join("ü#1.txt");
        fs::create_dir(path.parent().unwrap()).unwrap();
        write(&path, "one\n");
        write(&root.join("data"), "a\0b");
        run(&root, &["add", "--all"]);
        run(&root, &["commit", "-m", "First\n\nMore"]);
        let first = run(&root, &["rev-parse", "HEAD"]);
        write(&path, "two\n");
        run(&root, &["add", "--all"]);
        run(&root, &["commit", "-m", "Second"]);
        let second = run(&root, &["rev-parse", "HEAD"]);
        write(&path, "three\n");
        run(&root, &["add", "--all"]);
        write(&path, "four\n");

        let commit = |id: &str| Version::Commit(id.into());
        for (version, text) in [
            (Version::Head, "two\n"),
            (Version::Index, "three\n"),
            (commit(&first), "one\n"),
            (commit(&second), "two\n"),
        ] {
            let address = version.address(&path).unwrap();
            assert_eq!(
                Version::parse(&address),
                Some((version.clone(), path.clone()))
            );
            assert_eq!(content(&version, &root, &path).as_deref(), Some(text));
        }
        let data = Version::Index.read(&root, &root.join("data"), Encoding::Utf8);
        assert!(matches!(data, Ok(Content::Data)));
        let gone = Version::Index.read(&root, &root.join("gone"), Encoding::Utf8);
        assert!(gone.is_err_and(|error| error.to_string().contains("any more")));
        let outside = root.with_file_name("elsewhere");
        assert!(
            Version::Index
                .read(&root, &outside, Encoding::Utf8)
                .is_err()
        );

        assert_eq!(about(&root, &first).unwrap(), (None, "First".into()));
        assert_eq!(
            about(&root, &second).unwrap(),
            (Some(first), "Second".into())
        );
        for uri in [
            "file:///a",
            "code-gpui-commit:///a",
            "code-gpui-commit:///a?x",
        ] {
            assert_eq!(Version::parse(uri), None);
        }
    }

    #[test]
    fn changes_name_only_the_sides_that_there_are() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::workspace::canonicalize(dir.path()).unwrap();
        run(&root, &["init", "--template=", "-b", "main"]);
        for name in ["both", "gone"] {
            write(&root.join(name), "one\n");
        }
        run(&root, &["add", "--all"]);
        run(&root, &["commit", "-m", "First"]);
        write(&root.join("both"), "two\n");
        write(&root.join("added"), "one\n");
        run(&root, &["add", "both", "added"]);
        write(&root.join("both"), "three\n");
        write(&root.join("new"), "one\n");
        fs::remove_file(root.join("gone")).unwrap();
        let sides = |name: &str, staged: bool| {
            let changes = Repository::load(&root).changes;
            let mut changes = changes.into_iter();
            let change = changes
                .find(|change| change.path == root.join(name) && change.staged == staged)
                .unwrap();
            let scheme = |uri: Option<String>| {
                uri.map(|uri| uri.split_once(':').unwrap().0.replace("code-gpui-", ""))
            };
            (change.addresses().map(scheme), change.mark())
        };
        let some = |name: &str| Some(name.to_owned());
        assert_eq!(sides("both", true).0, [some("head"), some("index")]);
        assert_eq!(sides("both", false).0, [some("index"), some("file")]);
        assert_eq!(sides("added", true).0, [None, some("index")]);
        assert_eq!(sides("new", false).0, [None, some("file")]);
        assert_eq!(sides("gone", false).0, [some("index"), None]);

        // Another version in the index counts, an edit of the file doesn't.
        let before = sides("both", false).1;
        write(&root.join("both"), "four\n");
        assert_eq!(sides("both", false).1, before);
        run(&root, &["add", "both"]);
        write(&root.join("both"), "five\n");
        assert_ne!(sides("both", false).1, before);
    }
}
