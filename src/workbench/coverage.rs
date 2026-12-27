//! File summaries are cheap. Resolve one matching task's details only while
//! a clean native source editor is active. Tie every response to that exact
//! run, document version and request, independently of Test Explorer history.
mod commands;
mod filter;
mod hits;
mod others;
mod sums;
mod tree;
use super::*;
use crate::disk;
pub(super) use commands::{handles, needs_coverage};
use document::Stamp;
pub(super) use filter::Menu;
use gpui::App;
use gpui_kit::component::input::TextDecorationCollection;
pub(super) use hits::{Hits, Part, Place, tint};
use host::testing::{CoverageCount, CoverageDetails, CoverageEntry, CoverageFile, CoverageTest};
use others::Others;
pub(super) use others::Seat;
use std::rc::Rc;
pub(super) use sums::{Grade, Limits, Method, Sums, part, percent};
use tree::Functions;
pub(super) use tree::{Kind, Order, Row, Tree};

pub(super) const OPEN: &str = "testing.openCoverage";
pub(super) const FILTER: &str = "testing.coverageFilterToTest";
pub(super) const FILTER_EDITOR: &str = "testing.coverageFilterToTestInEditor";
pub(super) const CLEAR_FILTER: &str = "testing.clearCoverageFilter";
pub(super) const CLOSE: &str = "testing.coverage.close";
pub(super) const NEXT: &str = "testing.coverage.goToNextMissedLine";
pub(super) const PREVIOUS: &str = "testing.coverage.goToPreviousMissedLine";
pub(super) const INLINE: &str = "testing.toggleInlineCoverage";
pub(super) const VIEW: &str = "workbench.view.testCoverage.focus";
pub(super) const SORT: &str = "testing.coverageViewChangeSorting";
pub(super) const COLLAPSE: &str = "testing.coverageViewCollapseAll";
pub(super) const EXPLORER: &str = "testing.toggleCoverageInExplorer";
pub(super) const TOOLBAR: &str = "testing.coverageToggleToolbar";

pub(super) struct Report {
    pub file: CoverageFile,
    stamp: Stamp,
}

struct Selection {
    id: String,
    request: u64,
    test: Option<usize>,
    version: u64,
    path: PathBuf,
    editor: gpui::WeakEntity<EditorState>,
    stamp: Stamp,
}

#[cfg(feature = "smoke")]
type ProbeHits = Vec<(usize, u64, bool)>;

#[derive(Default)]
pub(super) struct Coverage {
    pub files: Vec<Report>,
    pub rows: Vec<usize>,
    tests: Rc<[CoverageTest]>,
    filter: Option<usize>,
    pub message: Option<String>,
    preferred: Option<String>,
    selection: Option<Selection>,
    /// What ran in the file of the selection.
    hits: Option<Rc<Hits>>,
    /// The other editors on the screen.
    others: Others,
    /// Whether the text itself has colors too, and not only its lines.
    pub inline: bool,
    pub tree: Tree,
    pub order: Order,
    pub focus: Option<FocusHandle>,
    pub scroll: UniformListScrollHandle,
    /// Whether only the header of the view is shown.
    pub closed: bool,
    loading: Option<Task<()>>,
    layers: BTreeMap<gpui::WeakEntity<EditorState>, TextDecorationCollection>,
    sequence: u64,
}

const LARGEST: u64 = 16 * 1024 * 1024;

fn local_stamp(path: &Path) -> Option<Stamp> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| c == std::path::Component::ParentDir)
        || workspace::canonicalize(path).ok()? != path
    {
        return None;
    }
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > LARGEST {
        return None;
    }
    Stamp::new(&meta)
}

async fn stamp(path: &Path) -> Option<Stamp> {
    if !crate::remote::is(path) {
        return local_stamp(path);
    }
    let meta = disk::look(path).await.ok()?;
    let fits = meta.file && meta.len <= LARGEST;
    fits.then(|| Stamp::there(&meta)).flatten()
}

impl Coverage {
    pub fn new(cx: &mut Context<Workbench>) -> Self {
        Self {
            focus: Some(cx.focus_handle().tab_stop(true)),
            ..Default::default()
        }
    }

    pub fn selected(&self, id: &str) -> bool {
        self.selection.as_ref().is_some_and(|s| s.id == id)
    }

    fn shows(&self, doc: &Document) -> bool {
        self.selection.as_ref().is_some_and(|current| {
            doc.version == current.version
                && doc.editor.downgrade() == current.editor
                && doc.path.as_ref() == Some(&current.path)
        })
    }

    pub fn label(&self, doc: &Document, cx: &App) -> Option<String> {
        let hits = self.hits.as_ref().filter(|_| self.shows(doc))?;
        let line = doc.current_selection(cx).1.line;
        Some(hits.lines.get(&line)?.label())
    }

    /// What ran in an editor, if it shows that.
    pub fn hits(&self, editor: &Entity<EditorState>) -> Option<&Rc<Hits>> {
        let editor = editor.downgrade();
        match &self.selection {
            Some(own) if own.editor == editor => self.hits.as_ref(),
            _ => self.others.hits(&editor),
        }
    }

    /// The report of a document that shows its coverage.
    pub fn report(&self, doc: &Document) -> Option<&CoverageFile> {
        let own = self.selection.as_ref().filter(|_| self.shows(doc));
        let other = || self.others.id(&doc.editor.downgrade());
        let id = own.map(|own| &own.id).or_else(other)?;
        let report = self.files.iter().find(|r| r.file.id == *id)?;
        Some(&report.file)
    }

    pub fn is_open(&self) -> bool {
        !self.files.is_empty()
    }

    /// Color the text or take the colors away.
    pub(super) fn paint(&mut self, cx: &mut App) {
        let own = self.selection.as_ref();
        let own = own.map(|own| (own.editor.clone(), self.hits.clone()));
        let all: Vec<_> = own.into_iter().chain(self.others.painted()).collect();
        for (editor, hits) in all {
            self.paint_one(&editor, hits, cx);
        }
    }

    fn paint_one(
        &mut self,
        editor: &gpui::WeakEntity<EditorState>,
        hits: Option<Rc<Hits>>,
        cx: &mut App,
    ) {
        let old = self.layers.get(editor);
        let Some(hits) = hits.filter(|_| self.inline) else {
            if let Some(layer) = old {
                layer.clear(cx);
            }
            return;
        };
        let marks = hits.highlights(cx);
        if let Some(layer) = old {
            layer.set(marks, cx);
        } else if let Some(state) = editor.upgrade() {
            let layer = state.update(cx, |e, cx| e.create_decorations_collection(marks, cx));
            self.layers.insert(editor.clone(), layer);
        }
    }

    fn hide(&mut self, cx: &mut App) {
        self.message = None;
        self.hits = None;
        if let Some(own) = self.selection.take() {
            self.paint_one(&own.editor, None, cx);
        }
        self.loading = None;
        self.layers.retain(|editor, _| editor.upgrade().is_some());
    }

    pub fn clear(&mut self, cx: &mut App) {
        self.hide(cx);
        self.files.clear();
        self.rows.clear();
        self.tree = Tree::default();
        self.tests = Rc::default();
        self.filter = None;
        self.preferred = None;
    }

    pub fn invalidate(&mut self, path: &Path, host: Option<&Host>, cx: &mut App) {
        let before = self.files.len();
        self.files.retain(|r| r.file.path != path);
        if before != self.files.len() {
            self.tree.count(&self.files);
            self.update_rows();
        }
        if self.selection.as_ref().is_some_and(|s| s.path == path) {
            self.hide(cx);
            if let Some(host) = host {
                host.send(json!({"type":"testing","op":"cancelCoverage"}));
            }
        }
    }

    #[cfg(feature = "smoke")]
    pub fn probe_text(&self) -> TextDecorationCollection {
        self.layers[&self.selection.as_ref().unwrap().editor].clone()
    }

    #[cfg(feature = "smoke")]
    pub fn probe(&self, cx: &App) -> Option<(ProbeHits, usize)> {
        let lines = &self.hits.as_ref()?.lines;
        let layer = self.layers.get(&self.selection.as_ref()?.editor);
        Some((
            lines
                .iter()
                .map(|(&i, l)| (i, l.hits, l.uncovered()))
                .collect(),
            layer.map_or(0, |layer| layer.get_ranges(cx).len()),
        ))
    }
}

impl Workbench {
    pub(super) fn coverage_files(
        &mut self,
        files: Vec<CoverageFile>,
        tests: Vec<CoverageTest>,
        cx: &mut Context<Self>,
    ) {
        self.coverage.clear(cx);
        if files.is_empty() || !self.require_trust_in_folder(cx) {
            return;
        }
        let project = self.workspace.project.clone();
        let files = files.into_iter().take(4096);
        let files = files.filter(|file| project.folder(&file.path).is_some());
        // Another computer can look at many files at once.
        let pending: Vec<_> = files
            .map(|file| {
                cx.background_spawn(async move {
                    let stamp = stamp(&file.path).await?;
                    Some(Report { file, stamp })
                })
            })
            .collect();
        self.coverage.loading = Some(cx.spawn(async move |this, cx| {
            let mut reports = vec![];
            for report in pending {
                reports.extend(report.await);
            }
            let _ = this.update(cx, |app, cx| {
                if app.workspace.project != project || !app.require_trust_in_folder(cx) {
                    return;
                }
                app.coverage.files = reports;
                app.coverage.tests = tests.into();
                app.coverage.tree.count(&app.coverage.files);
                app.coverage.update_rows();
                app.sync_coverage(cx);
                cx.notify();
            });
        }));
    }

    pub(super) fn sync_coverage(&mut self, cx: &mut Context<Self>) {
        if self.coverage.files.is_empty() {
            return;
        }
        let target = match self.tabs.get(self.active) {
            Some(Tab::Doc(doc)) => self.covered_doc(doc).map(|r| {
                (
                    r.file.id.clone(),
                    r.file.path.clone(),
                    r.stamp,
                    doc.version,
                    doc.editor.downgrade(),
                    doc.text.clone(),
                )
            }),
            _ => None,
        };
        if let Some((id, _, _, version, editor, _)) = &target
            && self.coverage.selection.as_ref().is_some_and(|s| {
                &s.id == id
                    && &s.version == version
                    && &s.editor == editor
                    && s.test == self.coverage.filter
            })
        {
            return;
        }
        if self.coverage.selection.is_some() {
            self.coverage.hide(cx);
            self.test_action("cancelCoverage", None, cx);
        }
        let Some((id, path, stamp, version, editor, text)) = target else {
            return;
        };
        self.coverage.sequence += 1;
        let request = self.coverage.sequence;
        let test = self.coverage.filter;
        let known = self.coverage.others.known(&id, test, &text);
        if known.is_none() {
            self.send(
                json!({"type":"testing","op":"coverageDetails","id":id,"request":request,"test":test}),
            );
        }
        self.coverage.selection = Some(Selection {
            id,
            test,
            path,
            stamp,
            editor,
            version,
            request,
        });
        if known.is_some() {
            // It is on the screen in another editor already.
            self.coverage.hits = known;
            return self.coverage.paint(cx);
        }
        self.coverage.message = Some("Loading coverage…".into());
    }

    pub(super) fn coverage_details(&mut self, details: CoverageDetails, cx: &mut Context<Self>) {
        if details.view {
            return self.coverage_functions(details, cx);
        }
        if details.beside {
            return self.others_details(details, cx);
        }
        let Some(current) = &self.coverage.selection else {
            return;
        };
        if current.id != details.id
            || current.request != details.request
            || current.test != details.test
        {
            return;
        }
        let Some(Tab::Doc(doc)) = self.tabs.get(self.active) else {
            return;
        };
        if doc.version != current.version
            || doc.editor.downgrade() != current.editor
            || doc.dirty()
            || doc.disk_warning
        {
            return;
        }
        if let Some(error) = details.error {
            self.coverage.message = Some(error);
            return;
        }
        let text = doc.text.clone();
        let path = current.path.clone();
        let stamp = current.stamp;
        let request = current.request;
        let worker = cx.background_spawn(async move {
            if self::stamp(&path).await != Some(stamp) {
                return Err("File changed. Run coverage again.");
            }
            Hits::from_entries(&text, &details.entries).ok_or("Too many coverage ranges.")
        });
        self.coverage.loading = Some(cx.spawn(async move |this, cx| {
            let hits = worker.await;
            let _ = this.update(cx, |app, cx| {
                if !app.require_trust_in_folder(cx) {
                    return;
                }
                let Some(current) = &app.coverage.selection else {
                    return;
                };
                let Some(Tab::Doc(doc)) = app.tabs.get(app.active) else {
                    return;
                };
                if current.request != request
                    || doc.editor.downgrade() != current.editor
                    || doc.version != current.version
                    || doc.dirty()
                    || doc.disk_warning
                    || doc.saved.stamp != Some(stamp)
                    || doc.editor.read(cx).value() != doc.text
                {
                    return;
                }
                cx.notify();
                let hits = match hits {
                    Ok(h) if !h.lines.is_empty() => Rc::new(h),
                    Ok(_) => {
                        app.coverage.message = Some(if current.test.is_some() {
                            "No coverage details for this test.".into()
                        } else {
                            "No detailed coverage for this file.".into()
                        });
                        return;
                    }
                    Err(e) => {
                        app.coverage.message = Some(e.into());
                        return;
                    }
                };
                let (id, test) = (current.id.clone(), current.test);
                (app.coverage.others).learn(&id, test, &doc.text, &hits);
                app.coverage.message = None;
                app.coverage.hits = Some(hits);
                app.coverage.paint(cx);
            });
        }));
    }

    pub(super) fn open_coverage(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.require_trust_in_folder(cx) {
            return;
        }
        let Some(report) = self.coverage.visible().find(|r| r.file.id == id) else {
            return;
        };
        let (path, seen) = (report.file.path.clone(), report.stamp);
        if !crate::remote::is(&path) {
            let same = local_stamp(&path) == Some(seen);
            return self.show_coverage(id, &path, same, w, cx);
        }
        let id = id.to_owned();
        cx.spawn_in(w, async move |this, cx| {
            let same = stamp(&path).await == Some(seen);
            let _ = this.update_here(cx, |app, w, cx| {
                if app.coverage.files.iter().any(|report| report.file.id == id) {
                    app.show_coverage(&id, &path, same, w, cx);
                }
            });
        })
        .detach();
    }

    fn show_coverage(
        &mut self,
        id: &str,
        path: &Path,
        same: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.workspace.project.folder(path).is_none() || !same {
            self.coverage.invalidate(path, self.host.as_ref(), cx);
            return self.message("warn", "File changed. Run coverage again.", cx);
        }
        let (report, file) = (id.to_owned(), path.to_owned());
        if self.goes_later(path, w, cx, move |app, w, cx| {
            app.show_coverage(&report, &file, same, w, cx);
        }) {
            return;
        }
        self.coverage.preferred = Some(id.to_owned());
        if self.active_path() != Some(path)
            && self
                .open_file_as(path, None, false, Default::default(), w, cx)
                .is_none()
        {
            return;
        }
        self.sync_coverage(cx);
        if !self.coverage.selected(id) {
            self.message(
                "info",
                "Coverage requires a saved source editor matching this run.",
                cx,
            );
        }
        cx.notify();
    }
}
