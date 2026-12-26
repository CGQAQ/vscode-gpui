//! The place whose files a dialog shows, and how it writes a path.
use crate::remote;
use std::path::{Component, MAIN_SEPARATOR, Path, PathBuf};

#[derive(Clone)]
pub(in crate::workbench) struct Computer {
    /// Any path of another one, or of an extension. Otherwise it is this one.
    pub there: Option<PathBuf>,
    pub home: Option<PathBuf>,
}

/// Paths are shown with an upper case drive letter.
fn upper(mut text: String) -> String {
    let drive = text.as_bytes().get(1) == Some(&b':');
    if drive && text.as_bytes()[0].is_ascii_alphabetic() {
        text[..1].make_ascii_uppercase();
    }
    text
}

/// Follow `.` and `..`, which the path of a folder can't have.
pub(in crate::workbench) fn clean(path: &Path) -> PathBuf {
    let is_far = remote::is(path);
    let mut clean = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                // Nothing leads away from another computer.
                let is_top = |parent: &Path| parent.as_os_str().is_empty();
                if !is_far || !clean.parent().is_none_or(is_top) {
                    clean.pop();
                }
            }
            // The drive of another computer is a name like others.
            part if is_far && !clean.as_os_str().is_empty() => {
                let text = clean.as_mut_os_string();
                text.push(std::path::MAIN_SEPARATOR_STR);
                text.push(part);
            }
            part => clean.push(part),
        }
    }
    clean
}

/// The folder around a path. The name of a computer isn't one.
pub(super) fn parent(path: &Path) -> Option<PathBuf> {
    match remote::there(path) {
        Some(there) => {
            let (parent, name) = there.trim_end_matches('/').rsplit_once('/')?;
            // A drive of Windows is the top of its files.
            let top = name.is_empty() || name.ends_with(':');
            (!top).then(|| remote::beside(path, &format!("{parent}/")))?
        }
        None => path.parent().map(Path::to_owned),
    }
}

impl Computer {
    pub fn here() -> Self {
        Self {
            there: None,
            home: std::env::home_dir(),
        }
    }

    pub fn main(&self) -> char {
        match self.there {
            Some(_) => '/',
            None => MAIN_SEPARATOR,
        }
    }

    pub fn separates(&self, c: char) -> bool {
        c == '/' || c == self.main()
    }

    fn display(&self, path: &Path) -> String {
        match self.there {
            Some(_) => upper(remote::label(path)),
            None if cfg!(windows) => upper(path.to_string_lossy().into_owned()),
            None => path.to_string_lossy().into_owned(),
        }
    }

    /// The text of a folder ends with a separator.
    pub fn inside(&self, folder: &Path) -> String {
        let mut text = self.display(folder);
        if !text.ends_with(|c| self.separates(c)) {
            text.push(self.main());
        }
        text
    }

    /// The folder that is typed, if the text is a whole path.
    fn folder(&self, text: &str) -> Option<PathBuf> {
        let Some(there) = &self.there else {
            let folder = clean(Path::new(text));
            return folder.is_absolute().then_some(folder);
        };
        let drive = matches!(text.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic());
        match drive {
            // A computer with Windows. Its paths are often copied like this.
            true => remote::beside(there, &format!("/{}", text.replace('\\', "/"))),
            false => remote::beside(there, text),
        }
    }

    /// The folder and the name that are typed.
    pub fn split<'a>(&self, text: &'a str) -> (Option<PathBuf>, &'a str) {
        let at = text.rfind(|c| self.separates(c)).map_or(0, |at| at + 1);
        (self.folder(&text[..at]), &text[at..])
    }

    /// The path of a name in a folder. Some names would lead somewhere else.
    pub fn join(&self, folder: &Path, name: &str) -> Option<PathBuf> {
        match self.there {
            Some(_) if name.is_empty() => Some(folder.to_owned()),
            Some(_) => remote::usable(name).then(|| folder.join(name)),
            None => Some(folder.join(name)),
        }
    }

    pub fn same(&self, one: &Path, other: &Path) -> bool {
        match cfg!(windows) && self.there.is_none() {
            true => self.display(one).to_lowercase() == self.display(other).to_lowercase(),
            false => one == other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_in_paths_stay_on_their_computer() {
        let at = |text: &str| remote::path("test+box", text).unwrap();
        for folder in ["/home/me", "/d:/work/me"] {
            let folder = at(folder);
            let found = |name: &str| clean(&folder.join(name));
            assert_eq!(found("./a/../b c.png"), folder.join("b c.png"));
            assert_eq!(found("../a.txt"), folder.with_file_name("a.txt"));
            let far = found("../../../../../../etc/hosts");
            assert!(remote::is(&far), "{far:?}");
            assert_eq!(far, at("/etc/hosts"));
        }
        let here = std::env::temp_dir();
        assert_eq!(clean(&here.join("a/../b")), here.join("b"));
    }

    #[test]
    fn paths_of_another_computer_never_lead_here() {
        let home = remote::path("test+box", "/home/me").unwrap();
        let there = Computer {
            there: Some(home.clone()),
            home: Some(home.clone()),
        };
        assert_eq!(there.inside(&home), "/home/me/");
        assert_eq!(there.split("/home/me/a.txt"), (Some(home.clone()), "a.txt"));
        assert_eq!(there.split("/home/x/../me/"), (Some(home.clone()), ""));
        assert_eq!(there.split("notes"), (None, "notes"));
        assert_eq!(there.join(&home, "").unwrap(), home);
        assert!(remote::is(&there.join(&home, "a.txt").unwrap()));
        for name in ["..", "a/b"] {
            assert_eq!(there.join(&home, name), None, "{name}");
        }
        if cfg!(windows) {
            assert_eq!(there.join(&home, "C:"), None);
        }

        let notes = remote::provided::folder("memfs://box/my%20notes").unwrap();
        let virtual_ = Computer {
            there: Some(notes.clone()),
            home: None,
        };
        assert_eq!(virtual_.inside(&notes), "/my notes/");
        assert_eq!(virtual_.split("/my notes/a"), (Some(notes.clone()), "a"));
        assert_eq!(parent(&notes), remote::provided::folder("memfs://box/"));

        let root = remote::path("test+box", "/").unwrap();
        assert_eq!(there.inside(&root), "/");
        assert_eq!(parent(&home), remote::path("test+box", "/home"));
        assert_eq!(
            parent(&remote::path("test+box", "/home").unwrap()),
            Some(root.clone())
        );
        assert_eq!(parent(&root), None);

        let drive = remote::path("test+box", "/c:/Work").unwrap();
        assert_eq!(there.inside(&drive), "C:/Work/");
        let top = parent(&drive).unwrap();
        assert_eq!((there.inside(&top).as_str(), parent(&top)), ("C:/", None));
        for text in ["C:/Work/", "c:\\Work/", "/C:/Work/"] {
            assert_eq!(there.split(text), (Some(drive.clone()), ""), "{text}");
        }
    }
}
