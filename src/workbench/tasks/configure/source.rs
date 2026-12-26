//! Reads and writes one configuration file of a folder, or the workspace file.
//! One of another computer has to be here before (`Workbench::with_newest`).
use super::*;
use crate::{
    disk,
    document::{Conflict, Encoding, FileContents, Stamp},
    remote,
};
use std::{
    fs,
    io::{ErrorKind, Read, Write},
};
use workspace::operations;

#[derive(Debug, Clone)]
pub(in crate::workbench) struct Target {
    root: PathBuf,
    pub path: PathBuf,
    pub folder: Option<usize>,
}

#[derive(PartialEq)]
struct Snapshot {
    bytes: String,
    stamp: Stamp,
    /// Another computer looks after them itself.
    permissions: Option<fs::Permissions>,
}

pub(in crate::workbench) struct Source {
    pub target: Target,
    disk: Option<Snapshot>,
    editor: Option<(u64, u64)>,
}

impl Target {
    pub fn new(project: &workspace::Project, folder: Option<usize>) -> Self {
        Self::named(project, folder, "tasks.json")
    }

    pub fn named(project: &workspace::Project, folder: Option<usize>, file: &str) -> Self {
        if let Some(index) = folder {
            let root = project.folders[index].path.clone();
            Self {
                path: root.join(".vscode").join(file),
                root,
                folder,
            }
        } else {
            let path = project.file.clone().expect("saved workspace");
            Self {
                root: path.parent().unwrap().to_owned(),
                path,
                folder,
            }
        }
    }

    fn parent(&self) -> &Path {
        self.path.parent().unwrap()
    }

    /// Whether nothing is known about the file right now.
    pub fn is_away(&self) -> bool {
        remote::is(&self.path) && !disk::is_loaded(&self.path)
    }

    fn read_there(&self) -> Result<Option<Snapshot>> {
        let file = match disk::fetch(&self.path, LIMIT as u64) {
            Err(error) if error.kind() == ErrorKind::NotFound && self.folder.is_some() => {
                return Ok(None);
            }
            file => file?,
        };
        ensure!(file.meta.file, "Expected a configuration file");
        let bytes = file.bytes.context("Configuration exceeds 2 MiB")?;
        Ok(Some(Snapshot {
            bytes: String::from_utf8(bytes)?,
            stamp: Stamp::there(&file.meta).context("Cannot read configuration timestamp")?,
            permissions: None,
        }))
    }

    fn read(&self) -> Result<Option<Snapshot>> {
        if remote::is(&self.path) {
            return self.read_there();
        }
        ensure!(
            workspace::canonicalize(&self.root)? == self.root,
            "The workspace root changed"
        );
        // A dangling link must not be treated as a missing config or folder.
        if self.folder.is_some() {
            match fs::symlink_metadata(self.parent()) {
                Ok(m) => ensure!(
                    m.is_dir() && workspace::canonicalize(self.parent())? == self.parent(),
                    "Expected a local .vscode directory"
                ),
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(e.into()),
            }
        }
        match fs::symlink_metadata(&self.path) {
            Ok(m) => ensure!(
                m.is_file() && workspace::canonicalize(&self.path)? == self.path,
                "Expected a local configuration file"
            ),
            Err(e) if e.kind() == ErrorKind::NotFound && self.folder.is_some() => return Ok(None),
            Err(e) => return Err(e.into()),
        }
        let file = operations::open_config(&self.root, &self.path)?;
        let meta = file.metadata()?;
        let stamp = Stamp::new(&meta).context("Cannot read configuration timestamp")?;
        let mut bytes = String::new();
        file.take(LIMIT as u64 + 1).read_to_string(&mut bytes)?;
        ensure!(bytes.len() <= LIMIT, "Configuration exceeds 2 MiB");
        Ok(Some(Snapshot {
            bytes,
            stamp,
            permissions: Some(meta.permissions()),
        }))
    }
}

impl Source {
    pub(super) fn load(target: Target) -> Result<Self> {
        Ok(Self {
            disk: target.read()?,
            editor: None,
            target,
        })
    }

    pub fn open(target: Target, app: &Workbench, cx: &App) -> Result<Self> {
        let mut source = Self::load(target)?;
        source.editor = source.editor_state(app, cx)?;
        Ok(source)
    }

    fn editor_state(&self, app: &Workbench, cx: &App) -> Result<Option<(u64, u64)>> {
        let path = &self.target.path;
        ensure!(
            app.notebook_index(path).is_none(),
            "Close the notebook before editing this configuration"
        );
        let Some(ix) = app.index(path) else {
            return Ok(None);
        };
        let doc = app.tabs[ix]
            .doc()
            .context("Close the custom editor of this file first")?;
        let editor = doc.editor.read(cx);
        ensure!(
            !doc.dirty()
                && !editor.is_composing()
                && editor.value() == doc.text
                && self
                    .disk
                    .as_ref()
                    .is_some_and(|disk| doc.saved.matches_original(&disk.bytes, Encoding::Utf8)),
            "Save or revert {} before continuing",
            name(path)
        );
        Ok(Some((doc.view_id, doc.version)))
    }

    pub fn existing(&self) -> bool {
        self.disk.is_some()
    }

    /// The file as it is, if there is one.
    pub fn original(&self) -> Option<&str> {
        self.disk.as_ref().map(|disk| disk.bytes.as_str())
    }

    pub fn text(&self) -> &str {
        self.original()
            .unwrap_or("{\n    \"version\": \"2.0.0\",\n    \"tasks\": [\n    ]\n}\n")
    }

    pub(super) fn file(&self) -> Result<edit::File<'_>> {
        edit::File::parse(self.text(), self.target.folder.is_none())
    }

    /// A save on another computer looks at the file by itself.
    fn check_disk(&self) -> Result<()> {
        ensure!(
            self.target.is_away() || self.disk == self.target.read()?,
            "{} changed on disk. Try again.",
            name(&self.target.path)
        );
        Ok(())
    }

    pub fn verify(&self, app: &Workbench, cx: &App) -> Result<()> {
        self.check_disk()?;
        ensure!(
            self.editor == self.editor_state(app, cx)?,
            "Editor changed. Try again."
        );
        if self.target.folder.is_none() {
            ensure!(
                workspace::Project::open(vec![self.target.path.clone()])? == app.workspace.project,
                "Workspace folders changed. Reopen the workspace."
            );
        }
        Ok(())
    }

    fn write(&self, text: &str) -> Result<Stamp> {
        self.check_disk()?;
        let target = &self.target;
        if self.disk.is_none() && !target.parent().try_exists()? {
            operations::create(&target.root, &target.root, ".vscode", true)?;
        }
        self.check_disk()?;
        let mut temp = match self.disk {
            Some(_) => tempfile::NamedTempFile::new_in(target.parent())?,
            None => crate::document::unnamed(target.parent())?,
        };
        temp.write_all(text.as_bytes())?;
        if let Some(old) = self.disk.as_ref().and_then(|disk| disk.permissions.clone()) {
            ensure!(!old.readonly(), "{} is read-only", name(&target.path));
            temp.as_file().set_permissions(old)?;
        }
        temp.as_file().sync_all()?;
        let stamp = Stamp::new(&temp.as_file().metadata()?)
            .context("Cannot read new configuration timestamp")?;
        self.check_disk()?;
        if self.existing() {
            crate::long_path::persist(temp, &target.path)?;
        } else {
            crate::long_path::persist_new(temp, &target.path)?;
        }
        Ok(stamp)
    }

    pub fn reveal(
        &self,
        change: Option<String>,
        position: Option<Pos>,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) -> Result<()> {
        let path = self.target.path.clone();
        let show = move |app: &mut Workbench, w: &mut Window, cx: &mut Context<Workbench>| {
            let placement = host::Placement {
                preview: Some(false),
                ..Default::default()
            };
            app.open_file_as(&path, position, false, placement, w, cx);
        };
        if let Some(text) = change {
            return self.save_then(text, app, w, cx, show);
        }
        self.verify(app, cx)?;
        show(app, w, cx);
        Ok(())
    }

    /// Write the file, and reload its tab if there is one.
    pub fn save(
        &self,
        text: String,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) -> Result<()> {
        self.save_then(text, app, w, cx, |_, _, _| {})
    }

    fn save_then(
        &self,
        text: String,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
        then: impl FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static,
    ) -> Result<()> {
        self.verify(app, cx)?;
        let path = self.target.path.clone();
        if self.original() != Some(&text) {
            if remote::is(&path) {
                self.save_there(text, w, cx, then);
                return Ok(());
            }
            let stamp = self.write(&text)?;
            saved(&path, text, Some(stamp), self.disk.is_none(), app, w, cx);
        }
        then(app, w, cx);
        Ok(())
    }

    fn save_there(
        &self,
        text: String,
        w: &mut Window,
        cx: &mut Context<Workbench>,
        then: impl FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static,
    ) {
        use disk::there;
        let path = self.target.path.clone();
        let before = self.disk.as_ref();
        let before = before.map(|disk| (disk.stamp, disk.bytes.clone()));
        cx.spawn_in(w, async move |this, cx| {
            let is_new = before.is_none();
            let bytes = text.as_bytes();
            let written = match before {
                Some((stamp, before)) => {
                    let before = before.as_bytes();
                    let meta = there::save(&path, bytes, Some(stamp), before, Default::default());
                    meta.await.map(|meta| Stamp::there(&meta))
                }
                None => there::create(&path, Some(bytes)).await.map(|()| None),
            };
            let _ = this.update_here(cx, |app, w, cx| match written {
                Ok(stamp) => {
                    saved(&path, text, stamp, is_new, app, w, cx);
                    then(app, w, cx);
                }
                Err(error) => {
                    let why = match error.is::<Conflict>() {
                        true => "It changed meanwhile. Try again.".to_owned(),
                        false => format!("{error:#}"),
                    };
                    let text = format!("Could not save {}. {why}", name(&path));
                    app.message("error", text, cx);
                }
            });
        })
        .detach();
    }
}

/// The file has a new text, and everybody should know.
fn saved(
    path: &Path,
    text: String,
    stamp: Option<Stamp>,
    is_new: bool,
    app: &mut Workbench,
    w: &mut Window,
    cx: &mut Context<Workbench>,
) {
    if let Some(ix) = app.index(path) {
        let contents = FileContents::from_disk(text, Encoding::Utf8, stamp);
        app.reload_encoded(ix, contents, w, cx);
    }
    if is_new {
        app.send(json!({"type":"fileOperation","operation":"create","path":path,"folder":false}));
    }
    app.workspace.refresh();
    app.refresh_git(cx);
    if remote::is(path) && path.ends_with(".vscode/extensions.json") {
        app.refresh_recommendations(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reading_missing_tasks_is_inert_and_both_creation_and_update_reject_stale_data() {
        let tmp = tempfile::tempdir().unwrap();
        let root = workspace::canonicalize(tmp.path()).unwrap();
        let target = Target::new(
            &workspace::Project::open(vec![root.clone()]).unwrap(),
            Some(0),
        );
        let first = Source::load(target.clone()).unwrap();
        assert!(!root.join(".vscode").exists());
        first.write("{}").unwrap();
        assert!(first.write("[]").is_err());
        let next = Source::load(target.clone()).unwrap();
        fs::write(&target.path, "// in flight\n{}").unwrap();
        assert!(next.write("[]").is_err());
        assert_eq!(
            fs::read_to_string(&target.path).unwrap(),
            "// in flight\n{}"
        );
    }
    #[cfg(unix)]
    #[test]
    fn never_follow_links_to_tasks_files_or_directories() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let root = workspace::canonicalize(tmp.path()).unwrap();
        let target = Target::new(
            &workspace::Project::open(vec![root.clone()]).unwrap(),
            Some(0),
        );
        let first = Source::load(target.clone()).unwrap();
        symlink(&root, target.parent()).unwrap();
        assert!(first.write("{}").is_err());
        fs::remove_file(target.parent()).unwrap();
        fs::create_dir(target.parent()).unwrap();
        symlink(root.join("missing"), &target.path).unwrap();
        assert!(first.write("{}").is_err());
        assert!(!root.join("missing").exists());
    }
}
