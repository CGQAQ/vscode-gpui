//! The computer that a repository is on. Git and what reads its files go
//! through here, so they work the same with a folder of another computer.
//! Nothing that has a marked path ever uses this one instead.
pub mod ahead;
pub mod files;
mod links;
mod program;
mod temp;

use crate::remote;
pub use program::{Child, Command, Stdio};
use std::path::{Path, PathBuf};
pub use temp::Temp;

/// No computer has a file with this name. It stands for one over there that
/// can't have a path here.
const NOWHERE: &str = "\0";

/// A path that Git has written, for a repository with this path.
pub fn named(root: &Path, text: &str) -> PathBuf {
    match remote::is(root) {
        true => inside(root, text),
        false => PathBuf::from(text),
    }
}

/// A path that starts at this folder, unless it is a whole one. It never
/// leads to another computer than the folder.
pub fn typed(from: &Path, text: &str) -> PathBuf {
    let text = text.trim();
    if remote::is(from) {
        return inside(from, text);
    }
    crate::workspace::normalize(from.join(text).components().collect())
}

fn inside(from: &Path, text: &str) -> PathBuf {
    let Some((authority, folder)) = remote::authority(from).zip(remote::there(from)) else {
        return from.join(NOWHERE);
    };
    let whole = remote::git::path(authority, text);
    whole
        .or_else(|| {
            // `/c:/work` is a folder of Windows.
            let is_windows = folder.as_bytes().get(2) == Some(&b':');
            let rest = match is_windows {
                true => text.replace('\\', "/"),
                false => text.into(),
            };
            let is_whole = rest.starts_with('/');
            (!is_whole).then(|| remote::path(authority, &format!("{folder}/{rest}")))?
        })
        .unwrap_or_else(|| from.join(NOWHERE))
}

/// A part of a path in a repository, as its computer writes it.
pub fn part(root: &Path, relative: &Path) -> String {
    let text = remote::label(relative);
    match remote::is(root) {
        true => text.replace(std::path::MAIN_SEPARATOR, "/"),
        false => text,
    }
}

/// The home folder of the user on that computer.
pub fn home(root: &Path) -> Option<PathBuf> {
    match remote::authority(root) {
        Some(authority) => {
            let ready = remote::git::to(root).ok()?.ready()?;
            remote::git::path(authority, &ready.home)
        }
        None => std::env::home_dir(),
    }
}

/// Whether files on that computer say if they are programs.
pub fn has_modes(root: &Path) -> bool {
    match remote::is(root) {
        true => remote::git::to(root)
            .ok()
            .and_then(|runner| runner.ready())
            .is_some_and(|ready| ready.system != "win32"),
        false => cfg!(unix),
    }
}

/// Where the user on that computer wants new clones.
pub fn clones(root: &Path) -> Option<String> {
    remote::git::to(root).ok()?.ready()?.clones
}

/// How Git on that computer writes a path, always with slashes.
pub fn written(path: &Path) -> String {
    match remote::is(path) {
        true => remote::label(path),
        false => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_never_leads_to_another_computer() {
        let there = |path: &str| remote::path("test+box", path).unwrap();
        let root = there("/home/me/work");
        for (text, path) in [
            ("/srv/b", "/srv/b"),
            ("one/two", "/home/me/work/one/two"),
            ("../beside", "/home/me/beside"),
            (" ./a ", "/home/me/work/a"),
        ] {
            assert_eq!(typed(&root, text), there(path));
        }
        let windows = there("/c:/work");
        assert_eq!(typed(&windows, "D:\\b"), there("/d:/b"));
        assert_eq!(typed(&windows, "..\\b"), there("/c:/b"));
        for text in ["/a\0b", "\0", "a\0"] {
            let path = typed(&root, text);
            assert!(remote::is(&path) && path != root, "{path:?}");
        }
        #[cfg(windows)]
        for text in ["/a\\b", "a\\b", "/x/c:notes", "c:notes"] {
            let path = typed(&root, text);
            assert!(remote::is(&path) && path != root, "{path:?}");
        }
        let part = part(
            &root,
            there("/home/me/work/a/b").strip_prefix(&root).unwrap(),
        );
        assert_eq!(part, "a/b");
    }
}
