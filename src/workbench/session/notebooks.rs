//! What is not saved in notebooks lies in files beside the session, which the
//! extension host writes. The folder tells what comes back. The tabs of the
//! session only tell where.
use super::*;
use std::io::{BufRead as _, BufReader, Read as _};

const FOLDER: &str = "notebooks";
const END: &str = "notebook-draft";
/// The first line of such a file is about the notebook.
const HEAD: u64 = 64 * 1024;

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(in crate::workbench) struct KeptNotebook {
    #[serde(skip)]
    pub file: PathBuf,
    pub uri: String,
    /// Untitled notebooks and those of extensions have none.
    #[serde(default, deserialize_with = "place")]
    pub path: Option<PathBuf>,
}

/// The host writes the address of a file that isn't on this computer.
fn place<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Option<PathBuf>, D::Error> {
    let path = Option::<PathBuf>::deserialize(from)?;
    Ok(path.map(|path| path.to_str().and_then(crate::remote::parse).unwrap_or(path)))
}

impl KeptNotebook {
    pub fn read(file: &Path) -> Result<Self> {
        let mut head = vec![];
        BufReader::new(File::open(file)?.take(HEAD)).read_until(b'\n', &mut head)?;
        let mut kept: Self = serde_json::from_slice(&head).context("Unreadable first line")?;
        kept.file = file.to_owned();
        Ok(kept)
    }

    pub fn title(&self) -> String {
        if let Some(path) = &self.path {
            return name(path);
        }
        let Some(uri) = self.uri.strip_prefix("untitled:") else {
            return name(Path::new(&self.uri));
        };
        uri.split(['?', '#']).next().unwrap_or(uri).to_owned()
    }

    /// The name of the page that waits for it.
    pub fn page(&self) -> &Path {
        self.path.as_deref().unwrap_or(&self.file)
    }
}

/// Whether this is a file of a session and not one of the user.
pub(in crate::workbench) fn is_kept_notebook(path: &Path) -> bool {
    let folder = path.parent().and_then(Path::file_name);
    path.extension().is_some_and(|end| end == END) && folder.is_some_and(|name| name == FOLDER)
}

impl Store {
    pub(in crate::workbench) fn notebooks(&self) -> PathBuf {
        self.path.with_file_name(FOLDER)
    }

    /// A name for the changes of a notebook.
    pub(in crate::workbench) fn notebook_file(&self, id: &str) -> PathBuf {
        self.notebooks().join(id).with_extension(END)
    }

    fn notebook_files(&self) -> Vec<PathBuf> {
        let files = fs::read_dir(self.notebooks()).into_iter().flatten();
        files.flatten().map(|file| file.path()).collect()
    }

    /// Also those that can't be read, as they may still hold work.
    pub(super) fn has_notebooks(&self) -> bool {
        (self.notebook_files().iter()).any(|file| is_kept_notebook(file))
    }

    pub(in crate::workbench) fn kept_notebooks(&self) -> Vec<KeptNotebook> {
        let files = self.notebook_files();
        let files = files.iter().filter(|file| is_kept_notebook(file));
        let read = files.filter_map(|file| {
            let read = KeptNotebook::read(file);
            read.inspect_err(|error| eprintln!("Could not read {}. {error:#}", file.display()))
                .ok()
        });
        let mut kept: Vec<_> = read.collect();
        kept.sort_by(|a, b| a.uri.cmp(&b.uri));
        kept
    }

    /// The host was writing these when the last session ended.
    pub(super) fn drop_unfinished_notebooks(&self) {
        for file in self.notebook_files() {
            if !is_kept_notebook(&file) {
                let _ = fs::remove_file(file);
            }
        }
    }

    /// Take what the host has written, unless the session is over.
    pub(in crate::workbench) fn keep_notebook(&self, written: &Path, file: &Path) -> Result<()> {
        let writer = self.writer.lock().expect("session write lock");
        ensure!(!writer.finished, "Session already closed");
        fs::rename(written, file)?;
        Ok(())
    }

    /// Bring the files to the session that this window goes on with.
    pub(super) fn move_notebooks(&self, next: &Self) -> Result<()> {
        for file in self.notebook_files() {
            if is_kept_notebook(&file)
                && let Some(name) = file.file_name()
            {
                fs::create_dir_all(next.notebooks())?;
                fs::rename(&file, next.notebooks().join(name))?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::dirty_snapshot;
    use super::*;

    fn write(store: &Store, name: &str, head: &str) -> PathBuf {
        fs::create_dir_all(store.notebooks()).unwrap();
        let file = store.notebooks().join(name);
        fs::write(&file, format!("{head}\nthe cells")).unwrap();
        file
    }

    #[test]
    fn a_file_tells_its_notebook() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?.0;
        assert!(store.kept_notebooks().is_empty());
        let path = dir.path().join("a book.ipynb");
        let head = json!({"version":1, "uri":"file:///a%20book.ipynb", "path":path});
        write(&store, "a.notebook-draft", &head.to_string());
        let head = r#"{"version":1,"uri":"untitled:Untitled-2.ipynb?jupyter-notebook"}"#;
        let second = write(&store, "b.notebook-draft", head);
        let head = r#"{"version":1,"uri":"shelf://birds/old/nest%20box.gpnb"}"#;
        write(&store, "d.notebook-draft", head);
        write(&store, "broken.notebook-draft", "[");
        let part = write(&store, "c.part", head);
        assert!(store.has_notebooks());
        let kept = store.kept_notebooks();
        let titles: Vec<_> = kept.iter().map(KeptNotebook::title).collect();
        assert_eq!(
            titles,
            ["a book.ipynb", "nest box.gpnb", "Untitled-2.ipynb"]
        );
        assert_eq!(kept[0].page(), path);
        assert_eq!(kept[2].page(), second);
        assert!(is_kept_notebook(&second) && !is_kept_notebook(&path));
        // The broken one stays, as it may still hold work.
        store.drop_unfinished_notebooks();
        assert!(!part.exists());
        assert_eq!(store.notebook_files().len(), 4);
        Ok(())
    }

    #[test]
    fn nothing_is_kept_after_the_session() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path())?.0;
        let (part, file) = (write(&store, "a.part", "{}"), store.notebook_file("a"));
        store.keep_notebook(&part, &file)?;
        assert!(!part.exists() && file.exists());
        fs::remove_file(&file)?;
        store.write(&dirty_snapshot(), true)?;
        let part = write(&store, "a.part", "{}");
        assert!(store.keep_notebook(&part, &file).is_err());
        assert!(!file.exists());
        Ok(())
    }

    #[test]
    fn the_changes_go_along_with_a_window() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = Store::open(&dir.path().join("old"))?.0;
        let new = Store::open(&dir.path().join("new"))?.0;
        old.move_notebooks(&new)?;
        assert!(!new.notebooks().exists());
        write(&old, "a.notebook-draft", "{}");
        write(&old, "b.part", "{}");
        old.move_notebooks(&new)?;
        assert!(new.notebooks().join("a.notebook-draft").exists());
        assert_eq!(old.notebook_files(), [old.notebooks().join("b.part")]);
        Ok(())
    }
}
