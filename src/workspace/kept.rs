//! Keep what a deletion takes away in memory, so that undo can bring it back.
use super::{operations, transfer};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

/// VS Code does not bring back larger files either.
const FILE: u64 = 5 << 20;
/// For everything that one deletion takes.
pub const TOTAL: u64 = 50 << 20;
const ENTRIES: usize = 5_000;

#[derive(Clone)]
struct Node {
    /// Empty for the item itself.
    path: PathBuf,
    contents: Option<Vec<u8>>,
    permissions: fs::Permissions,
}

#[derive(Clone)]
pub struct Kept {
    root: PathBuf,
    path: PathBuf,
    nodes: Vec<Node>,
    bytes: u64,
}

impl Kept {
    /// Read an item of at most this many bytes before it goes. Each error says
    /// why it cannot come back.
    pub fn read(root: &Path, path: &Path, most: u64) -> Result<Self> {
        let mut kept = Self {
            root: root.to_owned(),
            path: path.to_owned(),
            nodes: vec![],
            bytes: 0,
        };
        kept.add(Path::new(""), most)?;
        Ok(kept)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn folder(&self) -> bool {
        self.nodes[0].contents.is_none()
    }

    /// The files in it with their contents.
    pub fn files(&self) -> impl Iterator<Item = (PathBuf, &[u8])> {
        let nodes = self.nodes.iter();
        nodes.filter_map(|node| Some((self.at(&node.path), node.contents.as_deref()?)))
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    fn add(&mut self, relative: &Path, most: u64) -> Result<()> {
        let path = self.at(relative);
        ensure!(self.nodes.len() < ENTRIES, "It had too many files.");
        let meta = transfer::inspect(&self.root, &path)?;
        let folder = meta.is_dir();
        let contents = if folder {
            None
        } else {
            let left = most.saturating_sub(self.bytes).min(FILE);
            ensure!(meta.len() <= left, "It was too large.");
            let contents = fs::read(&path)?;
            self.bytes += contents.len() as u64;
            Some(contents)
        };
        self.nodes.push(Node {
            path: relative.to_owned(),
            contents,
            permissions: meta.permissions(),
        });
        if folder {
            for entry in fs::read_dir(&path)? {
                let name = entry?.file_name();
                // Finder writes this one again.
                if name != ".DS_Store" {
                    self.add(&relative.join(name), most)?;
                }
            }
        }
        Ok(())
    }

    fn at(&self, relative: &Path) -> PathBuf {
        // Joining an empty path would add a separator.
        if relative.as_os_str().is_empty() {
            self.path.clone()
        } else {
            self.path.join(relative)
        }
    }

    /// Put everything back, or nothing if one item fails.
    pub fn restore(&self) -> Result<()> {
        let mut made = Vec::new();
        let result = self.write(&mut made);
        if result.is_err() {
            for (path, folder) in made.iter().rev() {
                let _ = operations::remove_staged(&self.root, path, *folder);
            }
        }
        result
    }

    fn write(&self, made: &mut Vec<(PathBuf, bool)>) -> Result<()> {
        if let Some(parent) = self.path.parent().filter(|parent| !parent.exists()) {
            operations::create_path(&self.root, parent, true)?;
            made.push((parent.to_owned(), true));
        }
        for node in &self.nodes {
            let path = self.at(&node.path);
            let failed = || format!("Cannot bring back {}", path.display());
            let Some(contents) = &node.contents else {
                operations::create_path(&self.root, &path, true).with_context(failed)?;
                made.push((path, true));
                continue;
            };
            let mut file = operations::create_file(&self.root, &path).with_context(failed)?;
            made.push((path.clone(), false));
            file.write_all(contents).with_context(failed)?;
            file.set_permissions(node.permissions.clone())?;
        }
        // Folders last. One that nobody may write to could not be filled.
        #[cfg(unix)]
        for node in self.nodes.iter().rev().filter(|n| n.contents.is_none()) {
            fs::set_permissions(self.at(&node.path), node.permissions.clone())?;
        }
        Ok(())
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux", windows)))]
mod tests {
    use super::*;

    #[test]
    fn deleted_items_come_back_with_their_contents() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = super::super::canonicalize(dir.path())?;
        fs::create_dir_all(root.join("a/b/empty"))?;
        fs::write(root.join("a/one"), [0, 159, 146, 150])?;
        fs::write(root.join("a/b/two"), "two")?;
        let folder = Kept::read(&root, &root.join("a"), TOTAL)?;
        let file = Kept::read(&root, &root.join("a/b/two"), TOTAL)?;
        assert!(folder.folder() && !file.folder());
        assert_eq!((folder.bytes(), file.bytes()), (7, 3));
        // Something else has the name now.
        assert!(folder.restore().is_err());
        assert_eq!(fs::read(root.join("a/b/two"))?, b"two");
        fs::remove_dir_all(root.join("a"))?;
        // Folders above come back too.
        file.restore()?;
        assert_eq!(root.join("a").read_dir()?.count(), 1);
        fs::remove_dir_all(root.join("a"))?;
        folder.restore()?;
        assert_eq!(fs::read(root.join("a/one"))?, [0, 159, 146, 150]);
        assert_eq!(fs::read(root.join("a/b/two"))?, b"two");
        assert!(root.join("a/b/empty").is_dir());
        Ok(())
    }

    #[test]
    fn what_does_not_fit_or_is_protected_is_refused() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = super::super::canonicalize(dir.path())?;
        fs::create_dir_all(root.join("repo/.git"))?;
        assert!(Kept::read(&root, &root.join("repo"), TOTAL).is_err());
        fs::create_dir(root.join("big"))?;
        fs::File::create(root.join("big/file"))?.set_len(FILE + 1)?;
        assert!(Kept::read(&root, &root.join("big"), TOTAL).is_err());
        fs::File::create(root.join("big/file"))?.set_len(FILE)?;
        assert!(Kept::read(&root, &root.join("big"), TOTAL).is_ok());
        assert!(Kept::read(&root, &root.join("big"), FILE - 1).is_err());
        Ok(())
    }
}
