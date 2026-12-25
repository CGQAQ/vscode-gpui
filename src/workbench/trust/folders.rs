//! The folders that are trusted, together with everything inside of them.
//! Each one has a file named after its identity, so another folder that takes
//! its place starts without trust.
use super::*;
use serde::{Deserialize, Serialize};

const LIMIT: u64 = 64 * 1024;

/// What a window remembers about its folder besides the decision.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(in crate::workbench) struct Memory {
    /// The folder or the workspace file.
    #[serde(with = "crate::remote::written::maybe")]
    pub path: Option<PathBuf>,
    /// Whether the decision counts for everything in there. The one for a
    /// workspace file or for several folders does not.
    pub folder: bool,
    /// Files from outside may open without a question.
    pub outside: bool,
}

fn note(marker: &Path) -> PathBuf {
    marker.with_extension("trust.json")
}

pub(in crate::workbench) fn memory(marker: &Path) -> Memory {
    let file = note(marker);
    let is_ours = (file.symlink_metadata()).is_ok_and(|meta| meta.is_file() && meta.len() <= LIMIT);
    if !is_ours {
        return Memory::default();
    }
    let text = fs::read(file).unwrap_or_default();
    serde_json::from_slice(&text).unwrap_or_default()
}

pub(in crate::workbench) fn remember(marker: &Path, memory: &Memory) -> Result<()> {
    let parent = marker.parent().context("Missing trust directory")?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(&serde_json::to_vec(memory)?)?;
    crate::long_path::persist(file, note(marker))?;
    Ok(())
}

fn marker(known: &Path, folder: &Path) -> Result<PathBuf> {
    Ok(crate::installed::beside(known, folder)?.with_extension("trust"))
}

/// The next folder around a path that somebody said something about decides.
/// `known` is any marker.
pub(in crate::workbench) fn trusts(known: &Path, path: &Path) -> bool {
    let Ok(path) = workspace::canonicalize(path) else {
        return false;
    };
    let mut folders = path.ancestors();
    let said = folders.find_map(|folder| {
        // Folders of another computer count by their address.
        if !folder.is_dir() && !crate::remote::is(folder) {
            return None;
        }
        // Where nobody can tell what was said, nothing is trusted.
        let Ok(marker) = marker(known, folder) else {
            return Some(false);
        };
        let trusted = decision(&marker).unwrap_or(Some(false))?;
        // An earlier decision counted for a window and not for what is inside.
        (!trusted || memory(&marker).folder).then_some(trusted)
    });
    said == Some(true)
}

pub(in crate::workbench) fn trust(known: &Path, folder: &Path) -> Result<()> {
    let folder = workspace::canonicalize(folder)
        .with_context(|| format!("Cannot open {}", folder.display()))?;
    // Git has just found the one of another computer.
    ensure!(
        crate::remote::is(&folder) || folder.is_dir(),
        "Expected a folder at {}",
        folder.display()
    );
    let marker = marker(known, &folder)?;
    let mut memory = memory(&marker);
    memory.path = Some(folder);
    memory.folder = true;
    remember(&marker, &memory)?;
    record(&marker, true)
}

/// Nobody has said anything about it from now on.
pub(in crate::workbench) fn forget(marker: &Path) -> Result<()> {
    for file in [marker.to_owned(), note(marker)] {
        match fs::remove_file(file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
    }
    Ok(())
}

/// A row in the list of what is trusted.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Entry {
    pub path: PathBuf,
    pub folder: bool,
    /// Whether the same folder is still there. Another one is not trusted.
    pub there: bool,
    pub marker: PathBuf,
}

/// Folders come first and workspace files after them.
pub(in crate::workbench) fn list(known: &Path) -> Vec<Entry> {
    let files = known.parent().and_then(|dir| fs::read_dir(dir).ok());
    let mut all: Vec<_> = files
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let path = file.ok()?.path();
            let marker = (path.extension()? == "trust").then_some(path)?;
            if decision(&marker).ok()? != Some(true) {
                return None;
            }
            let memory = memory(&marker);
            let path = memory.path?;
            Some(Entry {
                there: match memory.folder {
                    true => {
                        (path.is_dir() || crate::remote::is(&path))
                            && self::marker(known, &path).is_ok_and(|same| same == marker)
                    }
                    false => path.is_file(),
                },
                folder: memory.folder,
                path,
                marker,
            })
        })
        .collect();
    all.sort_by(|a, b| (!a.folder, &a.path).cmp(&(!b.folder, &b.path)));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(dir: &Path) -> Result<(PathBuf, PathBuf)> {
        let base = workspace::canonicalize(dir)?.join("code");
        fs::create_dir_all(base.join("app/src"))?;
        let known = dir.join("installed/any.trust");
        fs::create_dir_all(known.parent().unwrap())?;
        Ok((base, known))
    }

    #[test]
    fn everything_in_a_trusted_folder_is_trusted_until_somebody_says_otherwise() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (base, known) = place(dir.path())?;
        let file = base.join("app/src/a.rs");
        fs::write(&file, "")?;
        assert!(!trusts(&known, &file));
        trust(&known, &base)?;
        assert!(trusts(&known, &file) && trusts(&known, &base.join("app")));
        assert!(!trusts(&known, dir.path()));
        // The next folder decides.
        let app = marker(&known, &base.join("app"))?;
        record(&app, false)?;
        assert!(!trusts(&known, &file) && trusts(&known, &base));
        forget(&app)?;
        assert!(trusts(&known, &file));
        // A file that is not there has no place.
        assert!(!trusts(&known, &base.join("missing.rs")));
        Ok(())
    }

    #[test]
    fn earlier_decisions_count_for_their_window_alone() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (base, known) = place(dir.path())?;
        let own = marker(&known, &base)?;
        record(&own, true)?;
        assert!(!trusts(&known, &base.join("app")));
        assert_eq!(list(&known), vec![]);
        trust(&known, &base)?;
        assert!(trusts(&known, &base.join("app")));
        Ok(())
    }

    #[test]
    fn a_folder_that_takes_the_place_of_another_is_not_trusted() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (base, known) = place(dir.path())?;
        trust(&known, &base)?;
        assert!(list(&known)[0].there);
        fs::rename(&base, base.with_file_name("old"))?;
        fs::create_dir_all(base.join("app"))?;
        assert!(!trusts(&known, &base) && !trusts(&known, &base.join("app")));
        assert!(!trusts(&known, &base.with_file_name("old")));
        let [entry] = &list(&known)[..] else {
            panic!("Expected the old entry");
        };
        assert_eq!((&entry.path, entry.there), (&base, false));
        Ok(())
    }

    #[test]
    fn the_list_has_folders_before_workspaces() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let (base, known) = place(dir.path())?;
        let file = base.join("a.code-workspace");
        fs::write(&file, "{}")?;
        let own = known.with_file_name("workspace.trust");
        record(&own, true)?;
        let memory = Memory {
            path: Some(file.clone()),
            outside: true,
            ..Default::default()
        };
        remember(&own, &memory)?;
        assert_eq!(super::memory(&own), memory);
        trust(&known, &base.join("app"))?;
        trust(&known, &base)?;
        let paths = || list(&known).into_iter().map(|e| e.path).collect::<Vec<_>>();
        assert_eq!(paths(), [base.clone(), base.join("app"), file]);
        // A workspace file says nothing about the files beside it.
        forget(&marker(&known, &base)?)?;
        assert!(!trusts(&known, &base.join("a.code-workspace")));
        assert!(trust(&known, &base.join("a.code-workspace")).is_err());
        assert_eq!(paths().len(), 2);
        Ok(())
    }
}
