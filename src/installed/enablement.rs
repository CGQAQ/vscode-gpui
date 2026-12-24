//! Negative preferences live beside installed packages, outside the project.
//! Callers hold the install lock across read/modify/write and host replacement.
use super::*;
use std::collections::BTreeSet;

pub type Disabled = BTreeSet<String>;
pub(super) const FILE: &str = "disabled.json";
const MAX_BYTES: u64 = 64 * 1024;

pub fn read(dir: &Path) -> Result<Disabled> {
    let path = dir.join(FILE);
    let meta = match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Disabled::new()),
        other => other?,
    };
    ensure!(
        meta.is_file() && meta.len() <= MAX_BYTES,
        "Invalid extension preferences"
    );
    let disabled: Disabled = crate::small_file::read(File::open(path)?.take(MAX_BYTES + 1))
        .context("Cannot read disabled extensions")?;
    for id in &disabled {
        ensure!(plan::identity(id)? == *id, "Invalid disabled extension ID");
    }
    Ok(disabled)
}

#[cfg(any(test, feature = "smoke"))]
pub fn change(dir: &Path, before: &Disabled, id: &str, enabled: bool) -> Result<Disabled> {
    change_all(dir, before, &[id], enabled)
}

pub fn change_all(dir: &Path, before: &Disabled, ids: &[&str], enabled: bool) -> Result<Disabled> {
    ensure!(
        read(dir)? == *before,
        "Extension preferences changed. Reopen this workspace."
    );
    let mut next = before.clone();
    for id in ids {
        let id = plan::identity(id)?;
        if enabled {
            next.remove(&id);
        } else {
            next.insert(id);
        }
    }
    if next != *before {
        let mut tmp = NamedTempFile::new_in(dir)?;
        crate::small_file::write(&mut tmp, &next)?;
        ensure!(
            tmp.as_file().metadata()?.len() <= MAX_BYTES,
            "Too many disabled extensions"
        );
        tmp.as_file().sync_all()?;
        crate::document::replace(tmp, &dir.join(FILE))
            .context("Cannot save extension preferences")?;
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_updates_preserve_other_ids_and_reject_stale_or_invalid_changes() -> Result<()> {
        let profile = tempfile::tempdir()?;
        let dir = profile.path();
        let _lock = plan::lock(dir)?;
        let start = read(dir)?;
        let first = change(dir, &start, "Sample.Demo", false)?;
        assert!(first.contains("sample.demo"));
        assert_eq!(first, read(dir)?);
        assert!(read(tempfile::tempdir()?.path())?.is_empty());
        assert!(change(dir, &start, "other.ext", false).is_err());
        assert!(change(dir, &first, "../../outside", true).is_err());
        let both = change(dir, &first, "other.ext", false)?;
        let one = change(dir, &both, "SAMPLE.demo", true)?;
        assert_eq!(one.iter().collect::<Vec<_>>(), ["other.ext"]);
        let all = change_all(dir, &one, &["c.d", "A.b"], false)?;
        assert_eq!(all.iter().collect::<Vec<_>>(), ["a.b", "c.d", "other.ext"]);
        assert!(change_all(dir, &all, &["a.b", "../x"], true).is_err());
        assert_eq!(read(dir)?, all);
        assert_eq!(change_all(dir, &all, &["a.b", "c.d"], true)?, one);
        assert!(list(dir)?.is_empty());
        fs::write(dir.join(FILE), "broken")?;
        assert!(read(dir).is_err());
        assert!(change(dir, &both, "other.ext", true).is_err());
        assert_eq!(fs::read_to_string(dir.join(FILE))?, "broken");
        Ok(())
    }
}
