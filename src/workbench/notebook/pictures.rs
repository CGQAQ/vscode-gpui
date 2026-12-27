//! Pictures in Markdown cells: those that a Jupyter notebook keeps inside the
//! cell, data URLs, and files in the folder of the notebook. Nothing is
//! loaded from the network.
use super::*;
use base64::prelude::*;
use gpui::{ImageCacheError, ImageSource};
use preview::{Budget, Raster};
use std::{
    cell::LazyCell,
    collections::{BTreeSet, HashMap},
    fs,
    sync::{Arc, Mutex},
};

const MOST: usize = 64;

/// Decoded pictures by their address. One that can't be shown has none.
type Shelf = Arc<Mutex<HashMap<String, Option<Raster>>>>;

#[derive(Default)]
pub(super) struct Pictures {
    attachments: Arc<BTreeMap<String, String>>,
    shelf: Shelf,
    /// The text whose pictures are on the shelf.
    text: Option<SharedString>,
    loading: Option<Task<()>>,
}

fn addresses(text: &str) -> BTreeSet<String> {
    use markdown::mdast::Node;
    fn collect(node: &Node, found: &mut BTreeSet<String>) {
        match node {
            Node::Image(image) => _ = found.insert(image.url.clone()),
            Node::Definition(link) => _ = found.insert(link.url.clone()),
            _ => {}
        }
        for child in node.children().into_iter().flatten() {
            collect(child, found);
        }
    }
    let mut found = BTreeSet::new();
    // The parser goes one level down for each of these.
    let is_deep = text.matches(['>', '[', '*', '_', '~']).take(4096).count() >= 4096;
    if text.contains("![")
        && !is_deep
        && let Ok(root) = markdown::to_mdast(text, &markdown::ParseOptions::gfm())
    {
        collect(&root, &mut found);
    }
    found
}

fn decoded(name: &str) -> String {
    percent_encoding::percent_decode_str(name)
        .decode_utf8_lossy()
        .into_owned()
}

fn from_data(url: &str) -> Option<Vec<u8>> {
    let (kind, data) = url.strip_prefix("data:image/")?.split_once(',')?;
    let data: String = data.chars().filter(|c| !c.is_whitespace()).collect();
    kind.ends_with(";base64")
        .then(|| BASE64_STANDARD.decode(data).ok())?
}

/// A picture in the folder of the notebook or in the opened folder.
fn from_file(name: &str, folder: &Path, root: &Path) -> Option<Vec<u8>> {
    let name = decoded(name.split(['?', '#']).next()?);
    // Looking at a share tells its server who the user is.
    if name.contains(':') || name.starts_with(['/', '\\']) {
        return None;
    }
    if crate::remote::is(folder) {
        let path = file_dialogs::clean(&folder.join(name));
        let inside = path.starts_with(folder) || path.starts_with(root);
        return inside.then(|| crate::disk::fetch(&path, 8 << 20).ok()?.bytes)?;
    }
    let path = workspace::canonicalize(folder.join(name)).ok()?;
    let inside = |folder: &Path| workspace::canonicalize(folder).is_ok_and(|f| path.starts_with(f));
    let is_small = path
        .metadata()
        .is_ok_and(|data| data.is_file() && data.len() <= 8 << 20);
    ((inside(folder) || inside(root)) && is_small).then(|| fs::read(&path).ok())?
}

impl Pictures {
    pub(super) fn new(attachments: BTreeMap<String, String>) -> Self {
        Self {
            attachments: Arc::new(attachments),
            shelf: Shelf::default(),
            text: None,
            loading: None,
        }
    }

    pub(super) fn attachments(&self) -> BTreeMap<String, String> {
        (*self.attachments).clone()
    }

    /// The cell keeps other pictures now. They load when it is drawn.
    pub(super) fn set(&mut self, attachments: BTreeMap<String, String>) {
        let mut shelf = self.shelf.lock().unwrap_or_else(|e| e.into_inner());
        shelf.retain(|url, _| !url.starts_with("attachment:"));
        self.attachments = Arc::new(attachments);
        self.text = None;
    }

    #[cfg(feature = "smoke")]
    pub(super) fn is_loaded(&self) -> bool {
        let shelf = self.shelf.lock().unwrap();
        !shelf.is_empty() && shelf.values().all(Option::is_some)
    }

    /// What to draw for an address in the text of the cell.
    pub(super) fn source(
        &self,
    ) -> impl Fn(&gpui::SharedUri) -> ImageSource + Send + Sync + 'static {
        let shelf = self.shelf.clone();
        move |url| {
            let shelf = shelf.clone();
            let url = url.to_string();
            ImageSource::from(move |_: &mut Window, _: &mut App| {
                let shelf = shelf.lock().unwrap_or_else(|error| error.into_inner());
                match shelf.get(&url) {
                    Some(Some(raster)) => Some(Ok(raster.image.clone())),
                    Some(None) => {
                        let text = "Images are not loaded here".into();
                        Some(Err(ImageCacheError::Asset(text)))
                    }
                    None => None,
                }
            })
        }
    }

    /// Get the pictures of a new text. `done` runs when they can be drawn.
    fn load(
        &mut self,
        text: &SharedString,
        folders: (PathBuf, PathBuf),
        budget: &Budget,
        done: impl FnOnce(&mut Workbench, &mut Context<Workbench>) + 'static,
        cx: &mut Context<Workbench>,
    ) {
        if self.text.as_ref() == Some(text) {
            return;
        }
        self.text = Some(text.clone());
        self.loading = None;
        if !text.contains("![") {
            return;
        }
        let (shelf, attachments) = (self.shelf.clone(), self.attachments.clone());
        let (text, budget) = (text.clone(), budget.clone());
        let load = cx.background_spawn(async move {
            let urls = addresses(&text);
            let mut old = std::mem::take(&mut *shelf.lock().unwrap_or_else(|e| e.into_inner()));
            for (at, url) in urls.into_iter().enumerate() {
                let raster = old.remove(&url).flatten().or_else(|| {
                    let data = match url.strip_prefix("attachment:") {
                        _ if at >= MOST => None,
                        Some(name) => {
                            let kept = attachments.get(name);
                            from_data(kept.or_else(|| attachments.get(&decoded(name)))?)
                        }
                        None if url.starts_with("data:") => from_data(&url),
                        None => from_file(&url, &folders.0, &folders.1),
                    };
                    preview::picture(data?, &budget)
                });
                let mut shelf = shelf.lock().unwrap_or_else(|error| error.into_inner());
                shelf.insert(url, raster);
            }
        });
        self.loading = Some(cx.spawn(async move |this, cx| {
            load.await;
            let _ = this.update(cx, done);
        }));
    }
}

impl Workbench {
    /// Load the pictures, formulas and diagrams of the Markdown cells that
    /// show formatted text.
    pub(super) fn sync_pictures(&mut self, ix: usize, cx: &mut Context<Self>) {
        let root = self.workspace.root.clone();
        let Some(book) = self.tabs[ix].book_mut() else {
            return;
        };
        let folder = book.path.as_deref().and_then(Path::parent);
        let folder = folder.unwrap_or(&root).to_owned();
        let mut events = vec![];
        let look = LazyCell::new(|| formulas::look(&self.settings, self.editor_zoom, cx));
        for cell in &mut book.cells {
            let parts = cell.rendered.iter_mut();
            events.extend(parts.filter_map(|part| part.load_formulas(&book.id, &look)));
            if cell.is_formatted() {
                events.extend(cell.formulas.load(&cell.sent, &book.id, &look));
            }
        }
        drop(look);
        for cell in book.cells.iter_mut().filter(|cell| cell.is_formatted()) {
            let view = cell.formatted.get().cloned();
            cell.pictures.load(
                &cell.sent,
                (folder.clone(), root.clone()),
                &book.budget,
                move |_, cx| {
                    if let Some(view) = view {
                        view.update(cx, |_, cx| cx.notify());
                    }
                    cx.notify();
                },
                cx,
            );
        }
        for event in events {
            self.send(event);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::details::TEST_PNG;

    #[test]
    fn addresses_come_from_pictures_and_references() {
        let text = "![a](attachment:a%20b.png \"title\") [no](c.png)\n\n![x][ref]\n\n[ref]: d.png\n\n`![](e.png)`";
        let found: Vec<_> = addresses(text).into_iter().collect();
        assert_eq!(found, ["attachment:a%20b.png", "d.png"]);
        assert!(addresses(&"![".repeat(5000)).is_empty());
    }

    #[test]
    fn data_has_to_be_a_picture_in_base64() {
        let data = BASE64_STANDARD.encode(TEST_PNG);
        let wrapped = data.replacen('A', "A\n", 1);
        assert_eq!(
            from_data(&format!("data:image/png;base64,{wrapped}")).unwrap(),
            TEST_PNG
        );
        assert!(from_data(&format!("data:text/html;base64,{data}")).is_none());
        assert!(from_data("data:image/svg+xml,<svg/>").is_none());
    }

    #[test]
    fn files_stay_in_the_folder_of_the_notebook_or_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("project");
        let books = root.join("books");
        fs::create_dir_all(&books).unwrap();
        fs::write(books.join("a b.png"), TEST_PNG).unwrap();
        fs::write(root.join("up.png"), TEST_PNG).unwrap();
        fs::write(dir.path().join("secret.png"), TEST_PNG).unwrap();
        let file = |name: &str| from_file(name, &books, &root).is_some();
        assert!(file("a%20b.png?raw=1") && file("../up.png"));
        assert!(!file("../../secret.png") && !file("gone.png"));
        let whole = root.join("up.png").display().to_string();
        assert!(from_file(&whole, &books, &root).is_none());
        assert!(!file("https://example.com/a.png") && !file("//server/a.png"));
        let whole =
            percent_encoding::utf8_percent_encode(&whole, percent_encoding::NON_ALPHANUMERIC);
        assert!(!file(&whole.to_string()) && !file("%5C%5Cserver%5Cshare%5Ca.png"));
    }
}
