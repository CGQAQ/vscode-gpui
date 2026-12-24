//! Small files of the profile that several windows read and change.
use crate::profile_lock::ProfileLock;
use anyhow::{Context as _, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::{ErrorKind, Read},
    path::Path,
};

const MAX_BYTES: u64 = 256 * 1024;

pub(super) fn load<T: Default + DeserializeOwned>(dir: &Path, name: &str) -> Result<T> {
    let file = match fs::File::open(dir.join(name)) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(T::default()),
        other => other?,
    };
    ensure!(file.metadata()?.len() <= MAX_BYTES, "{name} is too large");
    crate::small_file::read(file.take(MAX_BYTES)).with_context(|| format!("Cannot read {name}"))
}

/// Another window may have changed something else since this one read it.
pub(super) fn change<T: Default + DeserializeOwned + Serialize>(
    dir: &Path,
    name: &str,
    change: impl FnOnce(&mut T),
) -> Result<T> {
    fs::create_dir_all(dir)?;
    let lock = dir.join(name).with_extension("lock");
    let _lock = ProfileLock::acquire(lock, "Another window saves the same choices. Try again.")?;
    let mut kept = load(dir, name)?;
    change(&mut kept);
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    crate::small_file::write(file.as_file_mut(), &kept)?;
    crate::document::replace(file, &dir.join(name))?;
    Ok(kept)
}
