//! What a start names on another computer, by its address or with `--remote`,
//! and the folders of extensions, which have an address too.
use super::{Args, Asked, Launch, StartupEditor, WindowMode, goto_target};
use crate::{
    document::Pos,
    remote::{self, provided},
    workbench::windows::window_id,
    workspace::{self, is_workspace},
};
use anyhow::{Context as _, Result, ensure};
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub(crate) struct There {
    /// How the resolver knows the computer. Folders of extensions are on none.
    place: Option<String>,
    folders: Vec<PathBuf>,
    files: Vec<(PathBuf, Option<Pos>)>,
}

impl There {
    pub fn is_empty(&self) -> bool {
        self.place.is_none() && self.folders.is_empty() && self.files.is_empty()
    }

    fn on(&mut self, place: &str) -> Result<()> {
        ensure!(
            remote::path(place, "/").is_some(),
            "Invalid name of a computer: {place}"
        );
        let before = self.place.get_or_insert_with(|| place.into());
        ensure!(
            before.eq_ignore_ascii_case(place),
            "Open folders of different computers one after the other."
        );
        Ok(())
    }

    /// Something with an address of its own.
    pub fn address(&mut self, text: &str, folder: bool, goto: bool) -> Result<()> {
        let path = provided::folder(text).with_context(|| format!("Invalid address {text}"))?;
        if let Some(place) = remote::authority(&path) {
            self.on(place)?;
        }
        // A workspace file is as good as a folder.
        match folder || (remote::authority(&path).is_some() && is_workspace(&path)) {
            true => self.folders.push(path),
            false => self.file(path, goto)?,
        }
        Ok(())
    }

    fn file(&mut self, path: PathBuf, goto: bool) -> Result<()> {
        let (path, position) = match goto {
            true => goto_target(&path).map(|(path, at)| (path.to_owned(), at))?,
            false => (path, None),
        };
        self.files.push((path, position));
        Ok(())
    }

    /// Paths behind `--remote`. Nobody here knows whether they lead to a file
    /// or to a folder, so their names tell, as in VS Code.
    pub fn remote(&mut self, place: &str, paths: Vec<String>, goto: bool) -> Result<()> {
        self.on(place)?;
        for text in paths {
            let mut there = text.clone();
            if matches!(text.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic()) {
                there = there.replace('\\', "/");
            }
            if !there.starts_with('/') {
                there.insert(0, '/');
            }
            let path = remote::path(place, &there);
            let path = path.with_context(|| format!("Cannot open {text} on {place}"))?;
            let last = there.rsplit('/').next().unwrap_or_default();
            let file = !is_workspace(Path::new(last)) && (goto || last.contains('.'));
            match !last.is_empty() && file {
                true => self.file(path, goto)?,
                false => self.folders.push(path),
            }
        }
        Ok(())
    }

    pub fn ask(&self, args: &Args, extensions: Vec<PathBuf>) -> Result<Asked> {
        ensure!(
            args.paths.is_empty(),
            "Open files of this computer and of another place one after the other."
        );
        for name in ["diff", "merge", "add", "remove"] {
            ensure!(
                !args.has(name),
                "--{name} doesn't work with another computer or a virtual folder yet."
            );
        }
        let place = self.place.as_deref().unwrap_or_default();
        let files = self.files.iter().map(|(path, _)| path);
        for path in self.folders.iter().chain(files) {
            ensure!(
                remote::authority(path)
                    .unwrap_or_default()
                    .eq_ignore_ascii_case(place),
                "Open folders of different computers one after the other."
            );
            let is_known = |folder| provided::scheme(folder) == provided::scheme(path);
            ensure!(
                !place.is_empty() || self.folders.iter().any(|folder| is_known(folder)),
                "Open {} together with its folder.",
                remote::full_label(path)
            );
        }
        let project = match self.folders.is_empty() {
            true => workspace::Project::empty_at(window_id(), place)
                .with_context(|| format!("Invalid name of a computer: {place}"))?,
            false => workspace::Project::open(self.folders.clone())?,
        };
        let files = self.files.iter().cloned();
        Ok(Asked {
            launch: Launch {
                project,
                files: files
                    .map(|(path, at)| StartupEditor::File(path, at))
                    .collect(),
                extensions,
                disable_extensions: args.has("disable-extensions"),
            },
            wait: args.has("wait"),
            mode: match args.has("new-window") {
                true => WindowMode::New,
                false => WindowMode::Default,
            },
            roots: self.folders.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(path: &str) -> PathBuf {
        remote::path("ssh+box", path).unwrap()
    }

    #[test]
    fn names_tell_what_a_path_leads_to() -> Result<()> {
        let mut there = There::default();
        let paths = [
            "/work",
            "home/me",
            "/work/.git",
            "/work/v1.2/",
            "a.txt",
            "C:\\x",
        ];
        there.remote("ssh+box", paths.map(String::from).into(), false)?;
        let folders = ["/work", "/home/me", "/work/v1.2", "/c:/x"].map(at);
        assert_eq!(there.folders, folders);
        assert_eq!(
            there.files,
            [(at("/work/.git"), None), (at("/a.txt"), None)]
        );

        let mut there = There::default();
        there.remote("ssh+box", vec!["/work/Makefile:3:2".into()], true)?;
        let position = Pos {
            line: 2,
            character: 1,
        };
        assert_eq!(there.files, [(at("/work/Makefile"), Some(position))]);
        assert!(there.remote("no name", vec![], false).is_err());
        assert!(there.remote("ssh+other", vec![], false).is_err());
        Ok(())
    }

    #[test]
    fn folders_of_extensions_open_by_their_addresses() -> Result<()> {
        let args = |texts: &[&str]| {
            let texts: Vec<_> = texts.iter().map(Into::into).collect();
            Args::parse(&texts)
        };
        let mut there = There::default();
        there.address("memfs:/a.txt", false, false)?;
        assert!(!there.is_empty());
        let error = there.ask(&args(&[]), vec![]).err().unwrap();
        assert_eq!(
            error.to_string(),
            "Open memfs:/a.txt together with its folder."
        );
        there.address("memfs:/", true, false)?;
        there.address("zip://x/y", true, false)?;
        let asked = there.ask(&args(&[]), vec![])?;
        let folders = asked.launch.project.folders.iter();
        let folders: Vec<_> = folders.map(|folder| remote::uri(&folder.path)).collect();
        assert_eq!(folders, [Some("memfs:/".into()), Some("zip://x/y".into())]);
        assert_eq!(asked.launch.files.len(), 1);
        assert_eq!(asked.roots.len(), 2);
        there.address("vscode-remote://ssh%2Bbox/work", true, false)?;
        assert!(there.ask(&args(&[]), vec![]).is_err());
        Ok(())
    }

    #[test]
    fn one_folder_or_an_empty_window_opens_there() -> Result<()> {
        let args = |texts: &[&str]| {
            let texts: Vec<_> = texts.iter().map(Into::into).collect();
            Args::parse(&texts)
        };
        let mut there = There::default();
        assert!(there.is_empty());
        there.address("vscode-remote://ssh%2Bbox/work/a.txt", false, false)?;
        let asked = there.ask(&args(&[]), vec![])?;
        let project = &asked.launch.project;
        assert_eq!(
            (project.authority(), project.is_empty()),
            (Some("ssh+box"), true)
        );
        assert_eq!(asked.launch.files, [at("/work/a.txt").into()]);

        there.address("vscode-remote://ssh%2Bbox/work", true, false)?;
        let asked = there.ask(&args(&["--new-window"]), vec![])?;
        assert_eq!(asked.launch.project.folders[0].path, at("/work"));
        assert_eq!(asked.mode, WindowMode::New);
        for wrong in [&["a.txt"][..], &["--diff"], &["--add"]] {
            assert!(there.ask(&args(wrong), vec![]).is_err(), "{wrong:?}");
        }
        let mut other = There::default();
        other.address(
            "vscode-remote://ssh%2Bbox/work/x.code-workspace",
            false,
            false,
        )?;
        let project = other.ask(&args(&[]), vec![])?.launch.project;
        assert_eq!(project.file, Some(at("/work/x.code-workspace")));
        there.address("vscode-remote://ssh%2Bbox/other", true, false)?;
        there.address("memfs:/", true, false)?;
        assert!(there.ask(&args(&[]), vec![]).is_err());
        assert!(
            there
                .address("vscode-remote://ssh%2Belse/x", true, false)
                .is_err()
        );
        Ok(())
    }
}
