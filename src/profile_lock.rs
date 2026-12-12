//! Nonblocking coordination across windows and running app instances.
use anyhow::{Context as _, Result};
use std::{fs::File, path::Path};

pub(crate) struct ProfileLock(File);

impl ProfileLock {
    pub fn acquire(path: impl AsRef<Path>, busy: &'static str) -> Result<Self> {
        let file = File::options()
            .create(true)
            .write(true)
            .truncate(false)
            .open(path)?;
        file.try_lock().context(busy)?;
        Ok(Self(file))
    }
}

impl Drop for ProfileLock {
    fn drop(&mut self) {
        // Closing only our descriptor may leave an inherited copy holding
        // the lock between a concurrent child's fork and exec.
        let _ = self.0.unlock();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excludes_other_writers_and_releases_with_an_inherited_descriptor() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("state.lock");
        let lock = ProfileLock::acquire(&path, "busy")?;
        assert!(ProfileLock::acquire(&path, "busy").is_err());
        let _inherited = lock.0.try_clone()?;
        drop(lock);
        let _next = ProfileLock::acquire(&path, "busy")?;
        Ok(())
    }
}
