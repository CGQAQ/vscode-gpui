//! Node.js keeps the compiled code of the extension host and of extensions
//! here, so that the next window has them sooner.
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
};

const FOLDER: &str = "code-cache";

/// Each version of the app has a folder of its own, and removes the others.
pub(super) fn folder(data: &Path) -> PathBuf {
    let all = data.join(FOLDER);
    let own = all.join(env!("CARGO_PKG_VERSION"));
    if !own.is_dir() {
        thread::spawn(move || forget(&all));
    }
    own
}

fn forget(all: &Path) {
    let Ok(folders) = fs::read_dir(all) else {
        return;
    };
    for folder in folders.flatten() {
        let name = folder.file_name();
        let is_version = |name: &str| {
            name.split('.').count() == 3
                && (name.split('.')).all(|part| part.parse::<u32>().is_ok())
                && name != env!("CARGO_PKG_VERSION")
        };
        if folder.file_type().is_ok_and(|kind| kind.is_dir())
            && name.to_str().is_some_and(is_version)
        {
            let _ = fs::remove_dir_all(folder.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_folders_of_other_versions_are_removed() -> std::io::Result<()> {
        let data = tempfile::tempdir()?;
        let all = data.path().join(FOLDER);
        for name in ["0.1.0", "0.1.1/v24", "notes", env!("CARGO_PKG_VERSION")] {
            fs::create_dir_all(all.join(name))?;
        }
        fs::write(all.join("0.2.0"), "a file")?;
        forget(&all);
        let mut left: Vec<_> = fs::read_dir(&all)?
            .map(|entry| entry.map(|entry| entry.file_name().into_string().unwrap()))
            .collect::<Result<_, _>>()?;
        left.sort();
        let mut kept = vec!["0.2.0", env!("CARGO_PKG_VERSION"), "notes"];
        kept.sort_unstable();
        assert_eq!(left, kept);
        assert_eq!(folder(data.path()), all.join(env!("CARGO_PKG_VERSION")));
        Ok(())
    }
}
