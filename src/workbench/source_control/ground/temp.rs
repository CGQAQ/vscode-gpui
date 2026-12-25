//! Files that get their place once all is well. Without that they go away.
use super::files::{self, Metadata, Rights};
use crate::{long_path, remote};
use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::{NamedTempFile, TempPath};

pub enum Temp {
    Here(TempPath),
    There(There),
}

/// A file on another computer, which the other side removes.
pub struct There {
    path: PathBuf,
    goes: bool,
}

impl Drop for There {
    fn drop(&mut self) {
        if self.goes {
            files::forget(&self.path);
        }
    }
}

impl Temp {
    fn there(path: PathBuf, goes: bool) -> Self {
        Self::There(There { path, goes })
    }

    /// A file with this text in the folder of another one. Without rights it
    /// gets those of a new file.
    pub fn beside(path: &Path, text: &str, rights: Option<Rights>) -> io::Result<Self> {
        if remote::is(path) {
            let path = files::beside(path, text.as_bytes(), rights)?;
            return Ok(Self::there(path, true));
        }
        let folder = path.parent().unwrap_or(path);
        let mut file = match rights {
            Some(_) => NamedTempFile::new_in(folder)?,
            None => crate::document::unnamed(folder)?,
        };
        file.write_all(text.as_bytes())?;
        if let Some(rights) = rights {
            files::set_rights(file.path(), rights)?;
        }
        file.as_file().sync_all()?;
        Ok(Self::Here(file.into_temp_path()))
    }

    /// An empty file that tells others to wait. Fails if there is one.
    pub fn lock(path: PathBuf) -> io::Result<Self> {
        files::create(&path, b"")?;
        Ok(match remote::is(&path) {
            true => Self::there(path, true),
            false => Self::Here(TempPath::try_from_path(path)?),
        })
    }

    /// Give a file another name for a while. It stays there unless somebody
    /// says that nobody needs it any more.
    pub fn aside(path: &Path) -> io::Result<Self> {
        if remote::is(path) {
            return Ok(Self::there(files::aside(path)?, false));
        }
        let folder = path.parent().unwrap_or(path);
        let mut place = NamedTempFile::new_in(folder)?.into_temp_path();
        fs::rename(path, &place)?;
        place.disable_cleanup(true);
        Ok(Self::Here(place))
    }

    pub fn path(&self) -> &Path {
        match self {
            Self::Here(path) => path,
            Self::There(there) => &there.path,
        }
    }

    pub fn metadata(&self) -> io::Result<Metadata> {
        files::symlink_metadata(self.path())
    }

    fn moved(self, to: &Path, over: bool) -> Result<(), (io::Error, Self)> {
        match self {
            Self::Here(place) => {
                let done = match over {
                    true => long_path::move_to(place, to),
                    false => long_path::move_to_new(place, to),
                };
                done.map_err(|error| (error.error, Self::Here(error.path)))
            }
            Self::There(mut there) => {
                let done = match over {
                    true => files::rename(&there.path, to),
                    false => files::rename_new(&there.path, to),
                };
                match done {
                    Ok(()) => {
                        there.goes = false;
                        Ok(())
                    }
                    Err(error) => Err((error, Self::There(there))),
                }
            }
        }
    }

    /// Take the place of a file.
    pub fn replace(self, path: &Path) -> io::Result<()> {
        self.moved(path, true).map_err(|(error, _)| error)
    }

    /// Take a place that is free.
    pub fn settle(self, path: &Path) -> io::Result<()> {
        self.moved(path, false).map_err(|(error, _)| error)
    }

    /// Give a file its name back. If that isn't free, the file stays where
    /// it is, and the error tells the place.
    pub fn back(self, path: &Path) -> Result<(), PathBuf> {
        self.moved(path, false).map_err(|(_, mut left)| {
            left.goes(false);
            left.path().to_owned()
        })
    }

    fn goes(&mut self, now: bool) {
        match self {
            Self::Here(path) => path.disable_cleanup(!now),
            Self::There(there) => there.goes = now,
        }
    }

    /// Nobody needs it any more.
    pub fn discard(mut self) {
        self.goes(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_gets_its_place_or_goes_away() {
        let dir = tempfile::tempdir().unwrap();
        let count = || fs::read_dir(dir.path()).unwrap().count();
        let read = |path: &Path| fs::read_to_string(path).unwrap();
        let path = dir.path().join("a.txt");
        drop(Temp::beside(&path, "gone", None).unwrap());
        assert_eq!(count(), 0);
        let new = Temp::beside(&path, "new", None).unwrap();
        let stamp = new.metadata().unwrap().stamp();
        new.settle(&path).unwrap();
        assert_eq!(files::metadata(&path).unwrap().stamp(), stamp);
        assert!(
            Temp::beside(&path, "x", None)
                .unwrap()
                .settle(&path)
                .is_err()
        );
        assert_eq!((read(&path).as_str(), count()), ("new", 1));
        let rights = files::metadata(&path).unwrap().rights();
        let next = Temp::beside(&path, "next", Some(rights)).unwrap();
        assert_eq!(next.metadata().unwrap().rights(), rights);
        next.replace(&path).unwrap();
        assert_eq!((read(&path).as_str(), count()), ("next", 1));

        let aside = Temp::aside(&path).unwrap();
        assert!(!path.exists() && read(aside.path()) == "next");
        aside.back(&path).unwrap();
        let aside = Temp::aside(&path).unwrap();
        fs::write(&path, "other").unwrap();
        let place = aside.back(&path).unwrap_err();
        assert_eq!((read(&place).as_str(), count()), ("next", 2));
        drop(Temp::aside(&place).unwrap());
        assert_eq!(count(), 2);
        Temp::aside(&path).unwrap().discard();
        assert_eq!(count(), 1);

        let lock = Temp::lock(path.clone()).unwrap();
        assert!(Temp::lock(path.clone()).is_err());
        drop(lock);
        assert!(!path.exists());
    }

    #[test]
    fn nothing_is_made_here_for_another_computer() {
        let path = remote::path("test+nobody", "/a/b").unwrap();
        assert!(Temp::beside(&path, "", None).is_err());
        assert!(Temp::lock(path.clone()).is_err() && Temp::aside(&path).is_err());
    }
}
