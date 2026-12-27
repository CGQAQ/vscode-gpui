//! Notebooks that nobody has opened are text files for a search, unless the
//! user wants results for their cells. Extensions read them for that, and
//! nothing opens.
use super::*;
use crate::{disk::Meta, workbench::distant::search::Told, workspace::search::cells::Book};
use gpui::{AsyncApp, FutureExt, WeakEntity};
use std::{collections::HashMap, sync::Arc, time::SystemTime};

const SETTING: &str = "search.experimental.closedNotebookRichContentResults";
/// Others are searched as text files.
const MOST: usize = 5_000;
/// How long an extension can take for one of them.
const PATIENCE: Duration = Duration::from_secs(10);

/// The last change of a file, and its size.
type Stamp = (Option<SystemTime>, u64);

/// The cells of closed notebooks that the last search has read.
#[derive(Default)]
pub(in crate::workbench) struct Shelf(HashMap<PathBuf, (Stamp, Arc<Book>)>);

impl Shelf {
    pub fn books(&self) -> impl Iterator<Item = (&PathBuf, &Arc<Book>)> {
        self.0.iter().map(|(path, (_, book))| (path, book))
    }

    fn get(&self, path: &Path, stamp: &Stamp) -> Option<&Arc<Book>> {
        let (known, book) = self.0.get(path)?;
        (known == stamp).then_some(book)
    }
}

fn stamp(path: &Path) -> Option<Stamp> {
    let Meta { len, modified, .. } = crate::disk::metadata(path).ok()?;
    Some((modified, len))
}

impl Workbench {
    /// Give a search the cells of notebooks that no tab shows. With `some`,
    /// only these files count.
    pub(in crate::workbench) async fn read_closed(
        this: &WeakEntity<Self>,
        query: &Query,
        some: Option<Vec<PathBuf>>,
        buffers: &mut Buffers,
        cx: &mut AsyncApp,
    ) -> anyhow::Result<()> {
        buffers.books.retain(|_, book| book.open);
        let wanted = this.update(cx, |app, _| {
            let wants = app.settings.get(SETTING, "") == true;
            let kinds = app.notebook_kinds().filter(|_| wants && !query.only_open);
            if kinds.is_none() {
                app.found.closed = Default::default();
            }
            let project = app.workspace.project.clone();
            Some((kinds?, project, app.workspace.excludes.clone()))
        })?;
        let Some((kinds, project, excludes)) = wanted else {
            return Ok(());
        };
        let all = some.is_none();
        let is_far = project.authority().is_some();
        let names = match some {
            Some(some) => Some(some),
            None if is_far => Some(Self::searched_there(this, query, cx).await?),
            None => None,
        };
        let (query, open) = (query.clone(), buffers.clone());
        // Dropping the search also stops this.
        let guard = Arc::new(());
        let weak = Arc::downgrade(&guard);
        let found = cx.background_spawn(async move {
            let is_book = |path: &Path| kinds.fit(path) && !open.is_known(path);
            let paths: Vec<_> = match names {
                Some(names) => names.into_iter().filter(|path| is_book(path)).collect(),
                None => {
                    let stopped = || weak.strong_count() == 0;
                    let files = search::list(&project, &excludes, &query, is_book, stopped);
                    files.unwrap_or_default()
                }
            };
            let paths = paths.into_iter().take(MOST);
            let found = paths.filter_map(|path| Some((stamp(&path)?, path)));
            found.collect::<Vec<_>>()
        });
        let found = found.await;
        drop(guard);
        let asked = this.update(cx, |app, _| {
            let mut shelf = Shelf::default();
            let mut missing = vec![];
            for (stamp, path) in found {
                let Some(kind) = app.usual_notebook(&path) else {
                    continue;
                };
                match app.found.closed.get(&path, &stamp) {
                    Some(book) => _ = shelf.0.insert(path, (stamp, book.clone())),
                    None => missing.push((path, stamp, kind)),
                }
            }
            if missing.is_empty() {
                return (shelf, HashMap::new(), None);
            }
            let files = missing.iter();
            let files: Vec<_> = files
                .map(|(path, _, kind)| json!({"path": path, "viewType": kind}))
                .collect();
            let question = json!({"type": "readNotebooks", "files": files});
            // Without extensions, all of them are text files.
            let told = app.ask_there(question).ok();
            let stamps = missing.into_iter().map(|(path, stamp, _)| (path, stamp));
            (shelf, stamps.collect(), told)
        });
        let (mut shelf, mut stamps, told) = asked?;
        if let Some(told) = told {
            let executor = cx.background_executor().clone();
            while let Ok(Ok(Told::Cells(path, cells))) =
                told.recv().with_timeout(PATIENCE, &executor).await
            {
                if let Some(stamp) = stamps.remove(&path) {
                    let book = (stamp, Arc::new(Book::closed(cells)));
                    shelf.0.insert(path.clone(), book.clone());
                    // Another search can take the place of this one meanwhile.
                    this.update(cx, |app, _| app.found.closed.0.insert(path, book))?;
                }
            }
        }
        let books = shelf
            .books()
            .map(|(path, book)| (path.clone(), book.clone()));
        buffers.books.extend(books);
        this.update(cx, |app, _| match all {
            true => app.found.closed = shelf,
            false => app.found.closed.0.extend(shelf.0),
        })
    }
}
