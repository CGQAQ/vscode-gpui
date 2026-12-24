//! Windows only takes a path of about 260 letters or more in its verbatim form,
//! `\\?\C:\…`. The standard library sees to that by itself. Direct calls of
//! Windows and `tempfile`, when a file gets its final name, don't. The other
//! way round, `dunce` leaves the verbatim form of a long path as it is, which
//! then differs from the name that the rest of the app uses.
use std::{borrow::Cow, fs::File, path::Path};
use tempfile::{NamedTempFile, PathPersistError, PersistError, TempPath};

/// The same path, in a form without a limit if it is long.
#[cfg(windows)]
pub fn unlimited(path: &Path) -> Cow<'_, Path> {
    use std::{
        ffi::OsString,
        os::windows::ffi::{OsStrExt, OsStringExt},
        path::{Component, PathBuf, Prefix, absolute},
    };
    // Where the standard library starts too.
    const LONG: usize = 248;
    let Ok(full) = absolute(path) else {
        return path.into();
    };
    let units: Vec<_> = full.as_os_str().encode_wide().collect();
    if units.len() < LONG {
        return path.into();
    }
    let kind = match full.components().next() {
        Some(Component::Prefix(prefix)) => prefix.kind(),
        _ => return path.into(),
    };
    let (start, rest) = match kind {
        Prefix::Disk(_) => (r"\\?\", &units[..]),
        Prefix::UNC(..) => (r"\\?\UNC\", &units[2..]),
        _ => return path.into(),
    };
    let mut name = OsString::from(start);
    name.push(OsString::from_wide(rest));
    PathBuf::from(name).into()
}

/// The usual form of a path, however long it is. Names that only work in the
/// verbatim form, such as `con.txt`, keep it.
#[cfg(windows)]
pub fn simplified(path: &Path) -> Cow<'_, Path> {
    use std::path::{Component, PathBuf, Prefix};
    let path = dunce::simplified(path);
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return path.into();
    };
    let Prefix::VerbatimDisk(_) = prefix.kind() else {
        return path.into();
    };
    // Each part alone is short.
    let usual = |part| match part {
        Component::RootDir => true,
        Component::Normal(name) => {
            let alone = Path::new(r"\\?\C:\").join(name);
            dunce::simplified(&alone) != alone
        }
        _ => false,
    };
    match path.to_str().and_then(|text| text.strip_prefix(r"\\?\")) {
        Some(text) if parts.all(usual) => PathBuf::from(text).into(),
        _ => path.into(),
    }
}

#[cfg(not(windows))]
pub fn unlimited(path: &Path) -> Cow<'_, Path> {
    path.into()
}

fn renamed(mut file: TempPath) -> TempPath {
    let path = unlimited(&file).into_owned();
    if path == *file {
        return file;
    }
    match TempPath::try_from_path(path) {
        Ok(same) => {
            file.disable_cleanup(true);
            same
        }
        Err(_) => file,
    }
}

fn prepared(file: NamedTempFile) -> NamedTempFile {
    let (file, path) = file.into_parts();
    NamedTempFile::from_parts(file, renamed(path))
}

/// Give a temporary file its final name, in place of a file that has it.
pub fn persist(file: NamedTempFile, path: impl AsRef<Path>) -> Result<File, PersistError> {
    prepared(file).persist(unlimited(path.as_ref()))
}

/// Give a temporary file its final name, unless a file has it.
pub fn persist_new(file: NamedTempFile, path: impl AsRef<Path>) -> Result<File, PersistError> {
    prepared(file).persist_noclobber(unlimited(path.as_ref()))
}

/// The same for a file that isn't open.
pub fn move_to(file: TempPath, path: impl AsRef<Path>) -> Result<(), PathPersistError> {
    renamed(file).persist(unlimited(path.as_ref()))
}

pub fn move_to_new(file: TempPath, path: impl AsRef<Path>) -> Result<(), PathPersistError> {
    renamed(file).persist_noclobber(unlimited(path.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, io::Write};

    #[cfg(windows)]
    #[test]
    fn only_long_paths_change_their_form() {
        let long = "x".repeat(120);
        let form = |path: String| unlimited(Path::new(&path)).to_str().unwrap().to_owned();
        assert_eq!(form(r"C:\a\b".into()), r"C:\a\b");
        assert_eq!(form("a/b".into()), "a/b");
        let local = format!(r"C:\{long}\{long}\{long}");
        assert_eq!(form(local.clone()), format!(r"\\?\{local}"));
        assert_eq!(form(local.replace('\\', "/")), format!(r"\\?\{local}"));
        assert_eq!(form(format!(r"\\?\{local}")), format!(r"\\?\{local}"));
        let shared = format!(r"server\share\{long}\{long}");
        assert_eq!(form(format!(r"\\{shared}")), format!(r"\\?\UNC\{shared}"));
    }

    #[cfg(windows)]
    #[test]
    fn long_paths_have_one_usual_form() {
        let long = "x".repeat(120);
        let form = |path: String| simplified(Path::new(&path)).to_str().unwrap().to_owned();
        for path in [r"C:\a\b".to_owned(), format!(r"C:\{long}\{long}\{long}")] {
            assert_eq!(form(path.clone()), path);
            assert_eq!(form(format!(r"\\?\{path}")), path);
            for name in ["con.txt", "end."] {
                let special = format!(r"\\?\{path}\{name}");
                assert_eq!(form(special.clone()), special);
            }
        }
        let shared = format!(r"\\?\UNC\server\share\{long}\{long}\{long}");
        assert_eq!(form(shared.clone()), shared);
        assert_eq!(form("a/b".into()), "a/b");
    }

    #[test]
    fn a_file_gets_a_long_name_in_a_short_or_long_folder() -> anyhow::Result<()> {
        let root = tempfile::tempdir()?;
        let short = root.path().join("f".repeat(100));
        let long = short.join("g".repeat(100)).join("h".repeat(100));
        fs::create_dir_all(&long)?;
        for dir in [short, long] {
            let path = dir.join("n".repeat(200));
            let made = |text: &str| -> anyhow::Result<NamedTempFile> {
                let mut file = NamedTempFile::new_in(&dir)?;
                file.write_all(text.as_bytes())?;
                Ok(file)
            };
            persist_new(made("first")?, &path)?;
            let failed = persist_new(made("second")?, &path).unwrap_err();
            assert_eq!(failed.error.kind(), std::io::ErrorKind::AlreadyExists);
            assert_eq!(fs::read_to_string(&path)?, "first");
            persist(failed.file, &path)?;
            assert_eq!(fs::read_to_string(&path)?, "second");
            let closed = made("third")?.into_temp_path();
            let failed = move_to_new(closed, &path).unwrap_err();
            assert_eq!(failed.error.kind(), std::io::ErrorKind::AlreadyExists);
            move_to(failed.path, &path)?;
            assert_eq!(fs::read_to_string(&path)?, "third");
            drop(made("gone")?);
            // Nothing is left of the temporary files.
            let files = fs::read_dir(&dir)?.filter(|own| {
                let kind = own.as_ref().unwrap().file_type().unwrap();
                kind.is_file()
            });
            assert_eq!(files.count(), 1);
        }
        Ok(())
    }
}
