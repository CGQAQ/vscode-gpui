//! What a session keeps of the tabs in a group, in any window.
use super::*;
use std::collections::HashSet;

/// The places of tabs while they are saved: a group, and a tab in it. Groups of
/// other windows are counted after the ones of the main window.
pub(super) struct Places {
    slots: Vec<Option<usize>>,
    /// The first view of each text.
    models: Vec<Option<(usize, usize)>>,
    discard: bool,
}

/// What is known while tabs come back.
#[derive(Default)]
pub(super) struct Recall {
    /// Tabs that stayed open and take their place again.
    pub known: Vec<usize>,
    models: BTreeMap<(usize, usize), usize>,
    /// Tabs which an earlier version showed in other windows.
    pub earlier: Vec<(String, placement::Placement, others::Part)>,
    conflicts: usize,
    recovered: usize,
    /// The groups by the numbers that they had when they were saved.
    pub groups: BTreeMap<usize, u64>,
}

/// A tab in its group again.
#[derive(Clone, Copy)]
pub(super) struct Recalled {
    pub ix: usize,
    /// The changed text of a comparison.
    inside: Option<usize>,
    pub pinned: bool,
    pub preview: bool,
    pub selected: bool,
}

impl Recall {
    pub fn new(known: Vec<usize>) -> Self {
        Self {
            known,
            ..Default::default()
        }
    }
}

impl Places {
    pub fn new(tabs: usize, discard: bool) -> Self {
        Self {
            slots: vec![None; tabs],
            models: vec![None; tabs],
            discard,
        }
    }
}

impl Workbench {
    /// The editors of a group and `more`, and the order in which they were used.
    pub(super) fn saved_group(
        &self,
        at: usize,
        group: usize,
        more: &[usize],
        places: &mut Places,
    ) -> (Vec<Entry>, Vec<usize>) {
        let mut pane = vec![];
        let own = self.groups.indices(group).iter();
        // A changed file of a list comes back in a tab, and so does that of the
        // side that somebody left.
        let listed = own.clone().flat_map(|&ix| self.groups.inside(ix));
        let listed = listed.filter(|&inner| {
            let ix = self.groups.outer(inner);
            let comes = match &self.tabs[ix] {
                Tab::Changes(_) | Tab::Images(_) => true,
                Tab::Diff(..) => self.groups.text_tab(ix) != inner,
                _ => false,
            };
            comes && self.unsaved_inside(inner)
        });
        let listed = listed.collect::<Vec<_>>();
        for (slot, &ix) in own.chain(&listed).chain(more).enumerate() {
            let place = (at, pane.len());
            let Some(entry) = self.saved_tab(ix, place, places) else {
                continue;
            };
            places.slots[ix] = Some(pane.len());
            pane.push(Entry {
                selected: self.groups.selected(group) == Some(ix),
                pinned: slot < self.groups.pinned_count(group),
                preview: entry.preview && self.groups.preview(group) == Some(ix),
                ..entry
            });
        }
        let order = self.groups.recent_editors(group);
        (pane, remap_recent(order, &mut places.slots))
    }

    fn saved_tab(&self, ix: usize, place: (usize, usize), places: &mut Places) -> Option<Entry> {
        let discard = places.discard;
        // Its comparison comes back around a changed file.
        let own = self.groups.text_tab(ix);
        let compares = matches!(self.tabs.get(ix)?, Tab::Diff(..));
        let supplied = matches!(self.tabs.get(own), Some(Tab::Virtual(_)));
        let inner = own != ix && !discard && compares && !supplied && self.unsaved_inside(own);
        let shown = if inner { own } else { ix };
        let tab = self.tabs.get(shown)?;
        if discard && tab.is_dirty_window() {
            return None;
        }
        if let Tab::Search(page) = tab {
            return self.saved_search(page, discard);
        }
        // What is not saved in a notebook has files of its own.
        let path = match tab {
            Tab::Twin(_) => self.tabs[self.own_index(ix)?].notebook_path(),
            tab => tab.notebook_path(),
        };
        if let Some(path) = path {
            if discard && is_kept_notebook(path) {
                return None;
            }
            return Some(Entry {
                path: Some(path.to_owned()),
                notebook: true,
                kind: self.notebook_kind(ix),
                place: tab.last_place(),
                preview: true,
                ..Default::default()
            });
        }
        let custom = self.kept_editor(shown);
        match tab {
            Tab::Custom(_) | Tab::Unopened(_) if custom.as_ref().is_some_and(|page| page.bytes) => {
                return Some(Entry {
                    path: Some(tab.path()?.to_owned()),
                    custom,
                    // Without the extension, this is what remains.
                    unopened: true,
                    preview: true,
                    ..Default::default()
                });
            }
            // A picture, sound, video or PDF file.
            Tab::Image(page) => {
                return Some(Entry {
                    path: Some(page.path.clone()),
                    image: Some(page.view()),
                    media: Some(page.kind).filter(|kind| *kind != Default::default()),
                    preview: true,
                    ..Default::default()
                });
            }
            Tab::Unopened(page) if page.why == unopened::Why::Opening => return None,
            Tab::Unopened(page) => {
                return Some(Entry {
                    path: Some(page.path.clone()),
                    unopened: true,
                    preview: true,
                    ..Default::default()
                });
            }
            Tab::Changes(page) if refactor::is_preview(page) => return None,
            Tab::Changes(page) => {
                return Some(Entry {
                    changes: Some(page.saved()),
                    ..Default::default()
                });
            }
            Tab::Images(pair) => {
                let (kept, shown) = pair.kept()?;
                return Some(Entry {
                    compared: Some(kept),
                    shown: Some(shown),
                    preview: true,
                    ..Default::default()
                });
            }
            Tab::Browser(page) => {
                return Some(Entry {
                    browser: Some(page.saved()),
                    ..Default::default()
                });
            }
            Tab::Terminal(page) => {
                let shell = page.shell()?;
                return Some(Entry {
                    terminal: Some(shell),
                    process: self.process_of_shell(shell),
                    ..Default::default()
                });
            }
            _ => {}
        }
        let (compared, pictures) = match self.tabs.get(ix)? {
            Tab::Diff(diff, _) => (diff.kept(), diff.kept_pictures()),
            _ => (None, None),
        };
        if !inner && compared.is_some() {
            return Some(Entry {
                compared,
                shown: pictures,
                preview: true,
                ..Default::default()
            });
        }
        let model = self.model_index(shown).unwrap_or(shown);
        let doc = self.tabs.get(model)?.doc()?;
        if discard && doc.path.is_none() {
            return None;
        }
        // The writable editor can live in a later pane. Save its model at the
        // first view so links point backwards.
        let linked = places.models[model];
        places.models[model].get_or_insert(place);
        let (selection, secondary) = match tab {
            Tab::Linked(view) => (view.selection, view.secondary.clone()),
            _ => (doc.selection, doc.secondary.clone()),
        };
        let first = linked.is_none();
        let merge = self.kept_merge(doc).filter(|_| first);
        let has_draft = doc.dirty() || merge.is_some();
        Some(Entry {
            path: doc.path.clone(),
            compared,
            custom,
            linked,
            fallback: first
                .then(|| doc.saved.format().fallback())
                .filter(|e| *e != document::Encoding::Utf8),
            saved_crlf: (first && !doc.saved.text.contains('\n')).then_some(doc.saved.crlf),
            merge,
            draft: (first && !discard && has_draft).then(|| Draft {
                crlf: Some(doc.crlf),
                original: doc.saved.original.clone(),
                encoding: doc.saved.encoding,
                output_encoding: doc.output_encoding,
                text: doc.text.clone(),
                binary: doc.saved.raw.is_some(),
            }),
            preview: true,
            half: self.saved_half(ix),
            selection,
            secondary,
            mode: doc.mode.clone().filter(|_| first && !doc.guessed),
            ..Default::default()
        })
    }

    /// A search with a file is read again. Without one, its results stay only
    /// if someone changed them.
    fn saved_search(&self, page: &search_editor::Editor, discard: bool) -> Option<Entry> {
        let path = page.path();
        if discard && path.is_none() {
            return None;
        }
        let is_unsaved = page.dirty && !discard;
        let draft = is_unsaved.then(|| {
            let saved = page.saved();
            Draft {
                crlf: None,
                original: saved.original,
                encoding: saved.encoding,
                output_encoding: None,
                text: page.doc.text.clone(),
                binary: false,
            }
        });
        Some(Entry {
            path: path.map(Path::to_owned),
            search: true,
            searched: (is_unsaved || path.is_none()).then(|| page.kept()),
            draft,
            selection: page.doc.selection,
            secondary: page.doc.secondary.clone(),
            preview: true,
            ..Default::default()
        })
    }

    /// Open a search again, with a text that was not saved. Tells whether its
    /// file has changed since then.
    fn recall_search_tab(
        &mut self,
        entry: &Entry,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(usize, bool)> {
        let path = entry.path.as_deref();
        // A text that is not saved needs no file.
        let missing = |path: &Path| match entry.draft {
            Some(_) => !path.is_absolute() && !crate::remote::is(path),
            None => workspace::canonicalize(path).as_deref().ok() != Some(path),
        };
        if path.is_some_and(|path| missing(path) || self.search_file_index(path).is_some()) {
            return None;
        }
        let Some(kept) = &entry.searched else {
            return Some((self.add_search_file(path?, w, cx).ok()?, false));
        };
        let Some(draft) = &entry.draft else {
            let ix = self.recall_search_editor(path, kept, None, w, cx)?;
            return Some((ix, false));
        };
        // Compare the file with all that a save would write.
        let mut whole = entry.clone();
        whole.draft.as_mut()?.text = format!("{}{}", kept.header, draft.text).into();
        let (base, conflict) = whole.contents().ok()?;
        let text = Some((draft.text.to_string(), base));
        let ix = self.recall_search_editor(path, kept, text, w, cx)?;
        let doc = self.tabs[ix].text_mut()?;
        crate::workbench::multi_cursor::set(&doc.editor, entry.selection, &entry.secondary, cx);
        doc.capture_selections(cx);
        Some((ix, conflict))
    }

    /// Open the tabs of a group again. A tab that can't be opened leaves a hole.
    pub(super) fn recall_group(
        &mut self,
        at: usize,
        group: usize,
        pane: Vec<Entry>,
        recall: &mut Recall,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Option<Recalled>> {
        let mut models = HashSet::new();
        let pane = pane.into_iter().enumerate();
        pane.map(|(slot, entry)| {
            let tab = self.recall_tab((at, slot), entry, &mut models, recall, w, cx)?;
            self.groups.restore_tab(group, tab.ix);
            if let Some(own) = tab.inside {
                self.groups.restore_inside(own, tab.ix);
            }
            if tab.pinned {
                self.groups.set_pinned(tab.ix, true);
            } else if tab.preview {
                self.groups.preview_tab(tab.ix);
            }
            Some(tab)
        })
        .collect()
    }

    fn recall_tab(
        &mut self,
        place: (usize, usize),
        entry: Entry,
        here: &mut HashSet<usize>,
        recall: &mut Recall,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Recalled> {
        let path = entry.path.as_deref();
        let mut known = recall.known.iter();
        let stayed = known.position(|&ix| {
            entry.linked.is_none() && path.is_some() && self.tabs[ix].path() == path
        });
        let earlier = entry.detached.is_some();
        let mut inside = None;
        let (ix, model) = if let Some(stayed) = stayed {
            let ix = recall.known.remove(stayed);
            recall.models.insert(place, ix);
            (ix, ix)
        } else if let Some(page) = entry.browser.clone() {
            let ix = self.restore_browser(page, w, cx)?;
            (ix, ix)
        } else if let Some(changes) = entry.changes.clone() {
            let ix = self.restore_multi_diff(changes, cx);
            (ix, ix)
        } else if let (Some(kept), Some(shown)) = (entry.compared.clone(), entry.shown.clone()) {
            let ix = self.add_kept_pair(kept, shown, w, cx)?;
            (ix, ix)
        } else if let Some(kept) = entry.compared.clone()
            && let Some(ix) = self.add_kept(kept)
        {
            // A text that is not saved is in its comparison again.
            let draft = entry.draft.as_ref();
            let own = draft.and_then(|_| self.restore_document(&entry, w, cx));
            if let Some((own, conflict)) = own {
                recall.recovered += 1;
                recall.conflicts += usize::from(conflict);
                recall.models.insert(place, own);
                inside = Some(own);
            }
            (ix, inside.unwrap_or(ix))
        } else if entry.compared.is_some() && entry.draft.is_none() {
            return None;
        } else if entry.search {
            let (ix, conflict) = self.recall_search_tab(&entry, w, cx)?;
            recall.recovered += usize::from(entry.draft.is_some());
            recall.conflicts += usize::from(conflict);
            (ix, ix)
        } else if let Some(shell) = entry.terminal {
            let ix = self.recall_terminal_editor(shell)?;
            (ix, ix)
        } else if entry.image.is_some() {
            let ix = self.recall_media(&entry, w, cx)?;
            (ix, ix)
        } else if entry.custom.as_ref().is_some_and(|page| page.bytes) && !self.disable_extensions {
            let path = path.filter(|path| path.is_absolute() || crate::remote::is(path))?;
            let ix = self.add_opening(path.to_owned(), w, cx);
            (ix, ix)
        } else if let Some(path) = path
            && entry.notebook
            && let Some(page) = self.page_of_draft(path).or_else(|| {
                let restores = self.can_restore_notebook(path);
                restores.then(|| path.to_owned())
            })
        {
            let why = unopened::Why::Notebook(None);
            let ix = self.add_unopened(page, why, w, cx);
            self.unopened_as(ix, entry.kind.clone());
            self.keep_place(ix, entry.place.clone());
            (ix, ix)
        } else if let Some(path) = path
            && entry.notebook
            && let Some(ix) = self.add_waiting_page(path)
        {
            self.keep_place(ix, entry.place.clone());
            (ix, ix)
        } else if path.is_some_and(is_kept_notebook) {
            // Without its extension, nothing can show it.
            return None;
        } else if let Some(source) = entry.linked {
            // Refer to saved slots, not compacted pane or tab indices. A
            // missing file leaves a hole for all of its views.
            let owner = *recall.models.get(&source)?;
            if entry.draft.is_some()
                || self.tabs[owner].path() != path
                || (!earlier && here.contains(&owner))
            {
                return None;
            }
            let ix = self.add_linked_view(owner, w, cx);
            let Tab::Linked(view) = &mut self.tabs[ix] else {
                unreachable!()
            };
            crate::workbench::multi_cursor::set(
                &view.editor,
                entry.selection,
                &entry.secondary,
                cx,
            );
            (view.selection, view.secondary) = document::selections(view.editor.read(cx));
            (ix, owner)
        } else if let Some((path, why)) = self.cannot_restore(&entry) {
            let ix = self.add_unopened(path, why, w, cx);
            (ix, ix)
        } else {
            let (ix, conflict) = self.restore_document(&entry, w, cx)?;
            recall.recovered += usize::from(entry.is_unsaved());
            recall.conflicts += usize::from(conflict);
            recall.models.insert(place, ix);
            if let Some(kept) = entry.merge.clone() {
                self.await_merge(ix, kept);
            }
            (ix, ix)
        };
        if let Some(half) = &entry.half {
            self.restore_half(ix, half, w, cx);
        }
        if let Some(kept) = entry.custom.clone()
            && inside.is_none()
        {
            self.await_editor(ix, kept);
        }
        match entry.detached {
            Some(placement) => recall.earlier.push((
                self.tabs[ix].tab_id(),
                placement,
                entry.part.unwrap_or_default(),
            )),
            None => {
                here.insert(model);
            }
        }
        let key = "workbench.editor.enablePreview";
        let previews = self.settings.at(self.tabs[model].path(), key, "") != false;
        Some(Recalled {
            ix,
            inside,
            pinned: entry.pinned,
            preview: entry.preview && previews && !self.tabs[model].dirty(),
            selected: entry.selected,
        })
    }

    pub(super) fn tell_recovered(&mut self, recall: &Recall, cx: &mut Context<Self>) {
        let (conflicts, recovered) = (recall.conflicts, recall.recovered);
        if conflicts > 0 {
            let drafts = match conflicts {
                1 => "a draft whose file has changed or is missing".to_owned(),
                count => format!("{count} drafts whose files have changed or are missing"),
            };
            self.message(
                "warn",
                format!("Recovered {drafts}. Use Save As to keep both versions."),
                cx,
            );
        } else if recovered > 0 {
            self.message(
                "info",
                if recovered == 1 {
                    "Restored 1 unsaved editor.".into()
                } else {
                    format!("Restored {recovered} unsaved editors.")
                },
                cx,
            );
        }
    }
}
