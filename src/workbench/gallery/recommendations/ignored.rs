//! The recommendations that this user does not want to see in any workspace.
use anyhow::{Result, ensure};
use std::{
    fs::{self, File},
    io::ErrorKind,
    path::Path,
};

const FILE: &str = "ignored-recommendations.json";
const MAX_BYTES: u64 = 1024 * 1024;

pub fn read(dir: &Path) -> Result<Vec<String>> {
    match File::open(dir.join(FILE)) {
        Ok(file) => {
            let size = file.metadata()?.len();
            ensure!(
                size <= MAX_BYTES,
                "Too many ignored extension recommendations"
            );
            Ok(crate::small_file::read(file)?)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(vec![]),
        Err(error) => Err(error.into()),
    }
}

pub fn change(dir: &Path, id: &str, ignored: bool) -> Result<Vec<String>> {
    fs::create_dir_all(dir)?;
    let _lock = crate::profile_lock::ProfileLock::acquire(
        dir.join("ignored-recommendations.lock"),
        "Another window is changing ignored recommendations",
    )?;
    let mut ids = read(dir)?;
    ids.retain(|old| old != id);
    if ignored {
        ids.push(id.to_owned());
    }
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    crate::small_file::write(file.as_file_mut(), &ids)?;
    crate::document::replace(file, &dir.join(FILE))?;
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_share_the_list_and_a_broken_file_is_kept() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let dir = dir.path().join("profile");
        assert!(read(&dir)?.is_empty());
        change(&dir, "a.b", true)?;
        change(&dir, "c.d", true)?;
        assert_eq!(change(&dir, "a.b", true)?, ["c.d", "a.b"]);
        assert_eq!(change(&dir, "c.d", false)?, ["a.b"]);
        assert_eq!(read(&dir)?, ["a.b"]);
        fs::write(dir.join(FILE), "{bad")?;
        assert!(change(&dir, "c.d", true).is_err());
        assert_eq!(fs::read_to_string(dir.join(FILE))?, "{bad");
        Ok(())
    }
}
