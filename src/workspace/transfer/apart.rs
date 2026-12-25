//! Nothing can move to another disk in one step. The files are copied there,
//! and the originals go away when all copies are in their places.
use super::*;
use std::collections::HashMap;

#[cfg(unix)]
fn disk(path: &Path) -> Option<u64> {
    Some(std::os::unix::fs::MetadataExt::dev(
        &path.symlink_metadata().ok()?,
    ))
}

#[cfg(windows)]
fn disk(path: &Path) -> Option<u64> {
    let handle = winapi_util::Handle::from_path_any(path).ok()?;
    let info = winapi_util::file::information(handle).ok()?;
    Some(info.volume_serial_number())
}

/// The disks of the folders of one move.
#[derive(Default)]
pub(super) struct Disks(HashMap<PathBuf, Option<u64>>);

impl Disks {
    fn of(&mut self, folder: &Path) -> Option<u64> {
        // A test has one disk only.
        #[cfg(any(test, feature = "smoke"))]
        if folder.iter().any(|part| part == "another disk") {
            return Some(u64::MAX);
        }
        if let Some(known) = self.0.get(folder) {
            return *known;
        }
        *self.0.entry(folder.to_owned()).or_insert(disk(folder))
    }

    /// Whether a file has to be copied to get into a folder.
    pub fn are_apart(&mut self, path: &Path, folder: &Path) -> bool {
        let from = path.parent().and_then(|parent| self.of(parent));
        matches!((from, self.of(folder)), (Some(from), Some(to)) if from != to)
    }
}

impl Replaced {
    /// The original of what is on another disk now.
    pub fn delete(&self) -> Result<()> {
        check_stamp(&self.root, &self.path, self.stamp)?;
        let deleted = match self.path.is_dir() {
            true => fs::remove_dir_all(&self.path),
            false => fs::remove_file(&self.path),
        };
        deleted.map_err(|error| {
            // What is left gets its name back.
            let named = operations::move_file(&self.root, &self.path, &self.to);
            let left = named.map_or(&self.path, |()| &self.to);
            anyhow::anyhow!("Check {}. {error}", left.display())
        })
    }
}
