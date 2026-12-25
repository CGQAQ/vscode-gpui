//! Coverage in the editors beside the active one, in comparisons and in the
//! view for definitions and references. All of them use the same answer for a
//! file.
use super::*;
use gpui::{SharedString, WeakEntity};
use std::collections::BTreeSet;

/// What a run says about a file. There are no hits before the answer, and none
/// if it doesn't help.
struct Known {
    test: Option<usize>,
    request: u64,
    /// The text of the file, if an editor has it.
    text: Option<SharedString>,
    hits: Option<Rc<Hits>>,
    _loading: Option<Task<()>>,
}

/// An editor with the report of its file.
struct Shown {
    id: String,
    hits: Option<Rc<Hits>>,
}

/// A text in a comparison that nobody can change. It can be older than the
/// file, so it is compared once.
struct Read {
    text: usize,
    of: Rc<Hits>,
    fits: bool,
}

/// The number of a comparison, and of its side.
pub(in crate::workbench) type Seat = (u64, usize);

#[derive(Default)]
pub(super) struct Others {
    files: BTreeMap<String, Known>,
    editors: BTreeMap<WeakEntity<EditorState>, Shown>,
    sides: BTreeMap<Seat, Read>,
}

/// What is on the screen.
#[derive(Default)]
struct Places {
    editors: BTreeMap<WeakEntity<EditorState>, String>,
    sides: Vec<(Seat, usize, String)>,
    texts: BTreeMap<String, SharedString>,
}

impl Others {
    fn is_empty(&self) -> bool {
        self.files.is_empty() && self.editors.is_empty() && self.sides.is_empty()
    }

    pub fn hits(&self, editor: &WeakEntity<EditorState>) -> Option<&Rc<Hits>> {
        self.editors.get(editor)?.hits.as_ref()
    }

    pub fn id(&self, editor: &WeakEntity<EditorState>) -> Option<&String> {
        Some(&self.editors.get(editor)?.id)
    }

    /// The active editor has got an answer.
    pub fn learn(&mut self, id: &str, test: Option<usize>, text: &SharedString, hits: &Rc<Hits>) {
        let known = Known {
            test,
            request: 0,
            text: Some(text.clone()),
            hits: Some(hits.clone()),
            _loading: None,
        };
        self.files.insert(id.to_owned(), known);
    }

    /// An answer for this text that is here already.
    pub fn known(&self, id: &str, test: Option<usize>, text: &SharedString) -> Option<Rc<Hits>> {
        let known = self.files.get(id).filter(|known| known.test == test)?;
        let hits = known.hits.as_ref().filter(|hits| !hits.lines.is_empty())?;
        (known.text.as_ref() == Some(text)).then(|| hits.clone())
    }

    fn found(&self, id: &str) -> Option<Rc<Hits>> {
        self.files.get(id)?.hits.clone()
    }

    pub fn painted(&self) -> impl Iterator<Item = (WeakEntity<EditorState>, Option<Rc<Hits>>)> {
        (self.editors.iter()).map(|(editor, shown)| (editor.clone(), shown.hits.clone()))
    }
}

impl Workbench {
    /// The report of a file without changes.
    pub(super) fn covered_file(&self, path: &Path, stamp: Option<Stamp>) -> Option<&Report> {
        let same = |report: &&Report| {
            report.file.path == path
                && stamp.is_none_or(|stamp| stamp == report.stamp)
                && self.workspace.project.folder(path).is_some()
        };
        let preferred = self.coverage.preferred.as_ref();
        (self.coverage.visible().filter(same))
            .min_by_key(|report| preferred != Some(&report.file.id))
    }

    pub(super) fn covered_doc(&self, doc: &Document) -> Option<&Report> {
        if doc.dirty() || doc.disk_warning || !self.runs_programs() {
            return None;
        }
        self.covered_file(doc.path.as_deref()?, Some(doc.saved.stamp?))
    }

    fn covered_places(&self) -> Places {
        let mut places = Places::default();
        if !self.runs_programs() || !self.coverage.is_open() {
            return places;
        }
        let active = (self.coverage.selection.as_ref()).map(|own| own.editor.clone());
        let mut add = |doc: &Document, editor: &Entity<EditorState>| {
            let Some(report) = self.covered_doc(doc) else {
                return;
            };
            let id = &report.file.id;
            (places.texts.entry(id.clone())).or_insert_with(|| doc.text.clone());
            let editor = editor.downgrade();
            if active.as_ref() != Some(&editor) {
                places.editors.insert(editor, id.clone());
            }
        };
        let owner = |view: &linked::View| {
            let mut docs = self.tabs.iter().filter_map(Tab::doc);
            docs.find(|doc| doc.editor == view.owner)
        };
        let shown = (0..self.groups.len()).filter(|&group| !self.groups.hides(group));
        for ix in shown.filter_map(|group| self.groups.selected(group)) {
            for ix in [ix].into_iter().chain(self.groups.inside(ix)) {
                match self.tabs.get(ix) {
                    Some(Tab::Doc(doc)) => add(doc, &doc.editor),
                    Some(Tab::Linked(view)) => {
                        owner(view)
                            .into_iter()
                            .for_each(|doc| add(doc, &view.editor));
                    }
                    _ => {}
                }
                if let Some(view) = self.mirrored(ix)
                    && let Some(doc) = owner(view)
                {
                    add(doc, &view.editor);
                }
            }
        }
        if let Some(preview) = self.peek.as_ref().and_then(|peek| peek.preview.as_ref()) {
            let report = match self.text_at(&preview.path) {
                Some(doc) => self.covered_doc(doc),
                None => self.covered_file(&preview.path, None),
            };
            if let Some(report) = report {
                let id = &report.file.id;
                let text = places.texts.entry(id.clone());
                text.or_insert_with(|| preview.text.clone());
                (places.editors).insert(preview.editor.downgrade(), id.clone());
            }
        }
        for (seat, path, text) in self.compared_files() {
            if let Some(report) = self.covered_file(&path, None) {
                places.sides.push((seat, text, report.file.id.clone()));
            }
        }
        places
    }

    /// Let every editor on the screen show what ran in its file.
    pub(in crate::workbench) fn sync_covered(&mut self, cx: &mut Context<Self>) {
        if !self.coverage.is_open() && self.coverage.others.is_empty() {
            return;
        }
        let Places {
            editors,
            sides,
            texts,
        } = self.covered_places();
        let ids = editors.values().chain(sides.iter().map(|side| &side.2));
        let ids: BTreeSet<_> = ids.cloned().collect();
        self.ask_about_others(&ids, &texts);
        let coverage = &mut self.coverage;
        let mut before = std::mem::take(&mut coverage.others.editors);
        let mut changed = Vec::new();
        for (editor, id) in editors {
            let hits = coverage.others.found(&id);
            let old = before.remove(&editor).and_then(|shown| shown.hits);
            if old.as_ref().map(Rc::as_ptr) != hits.as_ref().map(Rc::as_ptr) {
                changed.push((editor.clone(), hits.clone()));
            }
            coverage.others.editors.insert(editor, Shown { id, hits });
        }
        let active = coverage.selection.as_ref().map(|own| own.editor.clone());
        let gone = before
            .into_keys()
            .filter(|editor| active.as_ref() != Some(editor));
        changed.extend(gone.map(|editor| (editor, None)));
        for (editor, hits) in changed {
            coverage.paint_one(&editor, hits, cx);
        }
        self.compare_covered(sides);
    }

    fn ask_about_others(&mut self, ids: &BTreeSet<String>, texts: &BTreeMap<String, SharedString>) {
        let test = self.coverage.filter;
        let own = self.coverage.selection.as_ref().map(|own| own.id.clone());
        let files = &mut self.coverage.others.files;
        files.retain(|id, known| {
            known.test == test && (ids.contains(id) || own.as_ref() == Some(id))
        });
        for id in ids {
            // The active editor asks for itself, and tells its answer.
            if files.contains_key(id) || own.as_ref() == Some(id) {
                continue;
            }
            self.coverage.sequence += 1;
            let request = self.coverage.sequence;
            let known = Known {
                test,
                request,
                text: texts.get(id).cloned(),
                hits: None,
                _loading: None,
            };
            files.insert(id.clone(), known);
            if let Some(host) = &self.host {
                host.send(json!({
                    "type": "testing", "op": "coverageDetails", "id": id, "request": request,
                    "test": test, "beside": true,
                }));
            }
        }
    }

    fn compare_covered(&mut self, sides: Vec<(Seat, usize, String)>) {
        let mut before = std::mem::take(&mut self.coverage.others.sides);
        for (seat, text, id) in sides {
            let Some(known) = self.coverage.others.files.get(&id) else {
                continue;
            };
            let (Some(of), Some(whole)) = (known.hits.clone(), &known.text) else {
                continue;
            };
            let old = before.remove(&seat);
            let old = old.filter(|old| old.text == text && Rc::ptr_eq(&old.of, &of));
            let read = old.unwrap_or_else(|| Read {
                text,
                fits: self.is_compared_text(seat, whole),
                of,
            });
            self.coverage.others.sides.insert(seat, read);
        }
    }

    /// The answer for a file that is not in the active editor.
    pub(super) fn others_details(&mut self, details: CoverageDetails, cx: &mut Context<Self>) {
        let CoverageDetails {
            id,
            request,
            entries,
            error,
            ..
        } = details;
        let reports = &self.coverage.files;
        let report = reports.iter().find(|report| report.file.id == id);
        let Some((path, stamp)) = report.map(|report| (report.file.path.clone(), report.stamp))
        else {
            return;
        };
        let fallback = self.comparison_encoding(&path);
        let known = self.coverage.others.files.get_mut(&id);
        let Some(known) = known.filter(|known| known.request == request && error.is_none()) else {
            return;
        };
        let text = known.text.clone();
        let worker = cx.background_spawn(async move {
            if local_stamp(&path) != Some(stamp) {
                return None;
            }
            let text = match text {
                Some(text) => text,
                None => document::read_as(&path, None, fallback).ok()?.text,
            };
            let hits = Hits::from_entries(&text, &entries)?;
            Some((text, hits))
        });
        known._loading = Some(cx.spawn(async move |this, cx| {
            let Some((text, hits)) = worker.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                let known = app.coverage.others.files.get_mut(&id);
                if let Some(known) = known.filter(|known| known.request == request) {
                    known.text = Some(text);
                    known.hits = Some(Rc::new(hits));
                    cx.notify();
                }
            });
        }));
    }

    /// What ran in a side of a comparison that nobody can change.
    pub(in crate::workbench) fn covered_side(&self, seat: Seat) -> Option<&Rc<Hits>> {
        let read = self.coverage.others.sides.get(&seat)?;
        read.fits.then_some(&read.of)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_only_good_for_its_text_and_test() {
        let text: SharedString = "one\ntwo\n".into();
        let place = json!({"line": 0, "character": 0});
        let entry = json!({
            "start": place, "end": place, "count": 1, "declaration": false, "missedBranches": 0,
        });
        let entry = serde_json::from_value(entry).unwrap();
        let hits = Rc::new(Hits::from_entries(&text, &[entry]).unwrap());
        let mut others = Others::default();
        assert!(others.is_empty());
        others.learn("file", None, &text, &hits);
        assert!(!others.is_empty());
        let known = |test, text: &str| others.known("file", test, &text.to_owned().into());
        assert!(known(None, "one\ntwo\n").is_some_and(|known| Rc::ptr_eq(&known, &hits)));
        assert!(known(Some(1), "one\ntwo\n").is_none());
        assert!(known(None, "one\nother\n").is_none());
        // The active editor says itself that there is nothing.
        others.learn("file", None, &text, &Default::default());
        assert!(others.known("file", None, &text).is_none());
    }
}
