//! File summaries are cheap. Resolve one matching task's details only while
//! a clean native source editor is active. Tie every response to that exact
//! run, document version and request, independently of Test Explorer history.
mod filter;
mod hits;
use super::*;
use document::Stamp;
pub(super) use filter::Menu;
use gpui::App;
use gpui_kit::component::input::{LineDecorationCollection, TextDecorationCollection};
use hits::Hits;
use host::testing::{CoverageDetails, CoverageFile, CoverageTest};
use std::rc::Rc;

pub(super) const OPEN: &str = "testing.openCoverage";
pub(super) const FILTER: &str = "testing.coverageFilterToTest";
pub(super) const FILTER_EDITOR: &str = "testing.coverageFilterToTestInEditor";
pub(super) const CLEAR_FILTER: &str = "testing.clearCoverageFilter";
pub(super) const CLOSE: &str = "testing.coverage.close";
pub(super) const NEXT: &str = "testing.coverage.goToNextMissedLine";
pub(super) const PREVIOUS: &str = "testing.coverage.goToPreviousMissedLine";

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

struct Overlay {
    lines: LineDecorationCollection,
    text: TextDecorationCollection,
    hits: Rc<Hits>,
}

#[derive(Default)]
pub(super) struct Coverage {
    pub files: Vec<Report>,
    pub rows: Vec<usize>,
    tests: Rc<[CoverageTest]>,
    filter: Option<usize>,
    pub message: Option<String>,
    preferred: Option<String>,
    selection: Option<Selection>,
    overlay: Option<Overlay>,
    loading: Option<Task<()>>,
    layers: BTreeMap<gpui::WeakEntity<EditorState>, TextDecorationCollection>,
    sequence: u64,
}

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
    if !meta.is_file() || meta.len() > 16 * 1024 * 1024 {
        return None;
    }
    Stamp::new(&meta)
}

impl Coverage {
    pub fn selected(&self, id: &str) -> bool {
        self.selection.as_ref().is_some_and(|s| s.id == id)
    }

    pub fn label(&self, doc: &Document, cx: &App) -> Option<String> {
        let current = self.selection.as_ref()?;
        if doc.version != current.version
            || doc.editor.downgrade() != current.editor
            || doc.path.as_ref() != Some(&current.path)
        {
            return None;
        }
        let line = doc.current_selection(cx).1.line;
        Some(self.overlay.as_ref()?.hits.lines.get(&line)?.label())
    }

    fn hide(&mut self, cx: &mut App) {
        self.message = None;
        self.selection = None;
        self.loading = None;
        if let Some(overlay) = self.overlay.take() {
            overlay.lines.dispose(cx);
            overlay.text.clear(cx);
        }
        self.layers.retain(|editor, _| editor.upgrade().is_some());
    }

    pub fn clear(&mut self, cx: &mut App) {
        self.hide(cx);
        self.files.clear();
        self.rows.clear();
        self.tests = Rc::default();
        self.filter = None;
        self.preferred = None;
    }

    pub fn invalidate(&mut self, path: &Path, host: Option<&Host>, cx: &mut App) {
        let before = self.files.len();
        self.files.retain(|r| r.file.path != path);
        if before != self.files.len() {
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
        self.overlay.as_ref().unwrap().text.clone()
    }

    #[cfg(feature = "smoke")]
    pub fn probe(&self, cx: &App) -> Option<(ProbeHits, usize)> {
        let overlay = self.overlay.as_ref()?;
        Some((
            overlay
                .hits
                .lines
                .iter()
                .map(|(&i, l)| (i, l.hits, l.uncovered()))
                .collect(),
            overlay.text.get_ranges(cx).len(),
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
        if files.is_empty() || !self.require_trust(cx) {
            return;
        }
        let project = self.workspace.project.clone();
        let pending = cx.background_spawn(async move {
            let reports = files
                .into_iter()
                .take(4096)
                .filter_map(|file| {
                    project.folder(&file.path)?;
                    let stamp = local_stamp(&file.path)?;
                    Some(Report { file, stamp })
                })
                .collect::<Vec<_>>();
            (reports, project)
        });
        self.coverage.loading = Some(cx.spawn(async move |this, cx| {
            let (reports, project) = pending.await;
            let _ = this.update(cx, |app, cx| {
                if app.workspace.project != project || !app.require_trust(cx) {
                    return;
                }
                app.coverage.files = reports;
                app.coverage.tests = tests.into();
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
            Some(Tab::Doc(doc)) if !doc.dirty() && !doc.disk_warning && self.trust.trusted => {
                let path = doc.path.as_deref();
                self.coverage
                    .visible()
                    .filter(|r| {
                        Some(r.file.path.as_path()) == path
                            && Some(r.stamp) == doc.saved.stamp
                            && self.workspace.project.folder(&r.file.path).is_some()
                    })
                    .min_by_key(|r| self.coverage.preferred.as_ref() != Some(&r.file.id))
                    .map(|r| {
                        (
                            r.file.id.clone(),
                            r.file.path.clone(),
                            r.stamp,
                            doc.version,
                            doc.editor.downgrade(),
                        )
                    })
            }
            _ => None,
        };
        if let Some((id, _, _, version, editor)) = &target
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
        let Some((id, path, stamp, version, editor)) = target else {
            return;
        };
        self.coverage.sequence += 1;
        let request = self.coverage.sequence;
        let test = self.coverage.filter;
        self.send(
            json!({"type":"testing","op":"coverageDetails","id":id,"request":request,"test":test}),
        );
        self.coverage.selection = Some(Selection {
            id,
            test,
            path,
            stamp,
            editor,
            version,
            request,
        });
        self.coverage.message = Some("Loading coverage…".into());
    }

    pub(super) fn coverage_details(&mut self, details: CoverageDetails, cx: &mut Context<Self>) {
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
            if local_stamp(&path) != Some(stamp) {
                return Err("File changed. Run coverage again.");
            }
            Hits::from_entries(&text, &details.entries).ok_or("Too many coverage ranges.")
        });
        self.coverage.loading = Some(cx.spawn(async move |this, cx| {
            let hits = worker.await;
            let _ = this.update(cx, |app, cx| {
                if !app.require_trust(cx) {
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
                let editor = doc.editor.clone();
                let lines = editor.update(cx, |e, cx| {
                    e.create_line_decorations_collection(hits.clone(), cx)
                });
                let marks = hits.highlights(cx);
                let text = if let Some(layer) = app.coverage.layers.get(&editor.downgrade()) {
                    layer.set(marks, cx);
                    layer.clone()
                } else {
                    let layer =
                        editor.update(cx, |e, cx| e.create_decorations_collection(marks, cx));
                    app.coverage
                        .layers
                        .insert(editor.downgrade(), layer.clone());
                    layer
                };
                app.coverage.message = None;
                app.coverage.overlay = Some(Overlay { lines, text, hits });
            });
        }));
    }

    pub(super) fn open_coverage(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.require_trust(cx) {
            return;
        }
        let Some(report) = self.coverage.visible().find(|r| r.file.id == id) else {
            return;
        };
        let path = report.file.path.clone();
        if self.workspace.project.folder(&path).is_none()
            || local_stamp(&path) != Some(report.stamp)
        {
            self.coverage.invalidate(&path, self.host.as_ref(), cx);
            return self.message("warn", "File changed. Run coverage again.", cx);
        }
        self.coverage.preferred = Some(id.to_owned());
        if self.active_path() != Some(&path)
            && self
                .open_file_as(&path, None, false, Default::default(), w, cx)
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

    pub(super) fn coverage_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(id, FILTER | FILTER_EDITOR) {
            return self.pick_coverage_test(id == FILTER_EDITOR, w, cx);
        }
        if id == CLEAR_FILTER {
            return self.set_coverage_test(None, cx);
        }
        if id == CLOSE {
            self.coverage.clear(cx);
            self.test_action("closeCoverage", None, cx);
            return;
        }
        if id == OPEN {
            self.show_side(Sidebar::Testing, w, cx);
            let first = self.coverage.visible().next().map(|r| r.file.id.clone());
            if let Some(id) = first {
                self.open_coverage(&id, w, cx);
            } else if self.coverage.filter.is_some() {
                self.message(
                    "info",
                    "No files remain for this test. Clear the coverage filter.",
                    cx,
                );
            } else {
                self.message("info", "Run tests with coverage first.", cx);
            }
            return;
        }
        let Some(overlay) = &self.coverage.overlay else {
            return;
        };
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::doc) else {
            return;
        };
        let row = doc.current_selection(cx).1.line;
        if let Some(line) = overlay.hits.next(row, id == NEXT) {
            let pos = Pos { line, character: 0 };
            self.set_selection(self.active, pos, pos, cx);
            self.focus_editor(w, cx);
        } else {
            self.message("info", "No uncovered lines in this file.", cx);
        }
    }
}
