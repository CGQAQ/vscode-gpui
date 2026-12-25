//! The folder of the app can lie behind a link, or have a short name in its
//! path. Files are read without following links, so find out first where the
//! folder really is.
use crate::workspace::{canonicalize, operations::open_config};
use anyhow::{Context, Result};
use std::{
    fs::File,
    path::{Path, absolute},
};

/// Opens a file, whose folder can be a link.
pub(super) fn open(path: &Path) -> Result<File> {
    let name = path.file_name().context("Missing file name")?;
    let dir = canonicalize(path.parent().context("Missing folder")?)?;
    open_config(&dir, &dir.join(name))
}

/// Opens a file inside of a folder. Only what is above that can have links.
pub(super) fn open_in(dir: &Path, file: &str) -> Result<File> {
    let mut dir = absolute(dir)?;
    if let (Some(above), Some(name)) = (dir.parent(), dir.file_name()) {
        dir = canonicalize(above)?.join(name);
    }
    open_config(&dir, &dir.join(file))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::fs;

    /// The kind of link that everybody can make.
    pub fn link(target: &Path, at: &Path) {
        #[cfg(windows)]
        {
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J"])
                // A slash begins an option there.
                .args([at, target].map(|path| path.to_string_lossy().replace('/', "\\")))
                .output()
                .unwrap();
            assert!(made.status.success(), "{made:?}");
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, at).unwrap();
    }

    #[test]
    fn links_are_only_allowed_above() {
        let root = tempfile::tempdir().unwrap();
        let real = root.path().join("real/extensions");
        fs::create_dir_all(real.join("one/media")).unwrap();
        fs::write(real.join("a.vsix"), "a").unwrap();
        fs::write(real.join("one/media/b.txt"), "b").unwrap();
        let data = root.path().join("data");
        link(&root.path().join("real"), &data);
        let list = data.join("extensions");
        assert!(open(&list.join("a.vsix")).is_ok());
        assert!(open_in(&list, "a.vsix").is_ok());
        assert!(open_in(&list.join("one"), "media/b.txt").is_ok());

        // The list can be a link, but not an extension or a folder in it.
        let list = root.path().join("list");
        link(&real, &list);
        assert!(open(&list.join("a.vsix")).is_ok());
        link(&real.join("one"), &real.join("two"));
        assert!(open_in(&real.join("two"), "media/b.txt").is_err());
        link(&real.join("one/media"), &real.join("one/more"));
        assert!(open_in(&real.join("one"), "more/b.txt").is_err());
        assert!(open_in(&real.join("one"), "media/none.txt").is_err());
    }
}
