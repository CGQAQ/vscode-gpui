//! Provider resources are keyed by the complete URI. The text itself is a
//! Document like any other. `Tab::doc` leaves it out, which prevents a
//! provider path entering file saves or recovery.
use super::*;
use crate::workbench::file_dialogs::{Ask, Kind};
use crate::workbench::locale::say;
use std::borrow::Cow;

/// Documents of the editor itself. The host counts its own from one.
pub(super) const NATIVE: u64 = 0;

pub(super) struct ProviderTab {
    pub uri: String,
    pub draft: Option<host::Untitled>,
    pub debug_session: Option<String>,
    resource_label: Option<String>,
    pub description: Option<String>,
    pub language: String,
    pub model: u64,
    pub writable: bool,
    pending: Option<Write>,
    delay: Option<Task<()>>,
    /// This is an entry of the local history and not from an extension.
    pub history: Option<std::rc::Rc<local_history::Shown>>,
    /// The other pieces of code, if this is the editor playground.
    pub page: Option<Box<playground::Page>>,
    document: Document,
}

impl std::ops::Deref for ProviderTab {
    type Target = Document;

    fn deref(&self) -> &Document {
        &self.document
    }
}

impl std::ops::DerefMut for ProviderTab {
    fn deref_mut(&mut self) -> &mut Document {
        &mut self.document
    }
}

struct Write {
    reason: saving::Reason,
    session: u64,
    version: u64,
    text: SharedString,
    crlf: bool,
    /// Extensions work on the text.
    slow: Option<saving::slow::Slow>,
    /// The provider writes.
    _timeout: Option<Task<()>>,
}

impl ProviderTab {
    pub(super) fn new(label: host::VirtualLabel, version: u64, mut document: Document) -> Self {
        // The host does not know the documents of the editor itself.
        document.address = (label.model != NATIVE).then(|| label.uri.clone().into());
        document.version = version;
        Self {
            uri: label.uri,
            model: label.model,
            resource_label: label.resource_label,
            description: label.description,
            language: document.language().to_owned(),
            draft: None,
            debug_session: None,
            writable: false,
            pending: None,
            delay: None,
            history: None,
            page: None,
            document,
        }
    }

    pub(super) fn set_language(&mut self, language: String) {
        self.mode = Some(language.clone());
        self.language = language;
    }

    /// The text on disk, or what the extension keeps instead.
    fn save_point(&mut self, text: SharedString, crlf: bool) {
        self.saved.text = text;
        self.saved.crlf = crlf;
    }

    pub(super) fn change_event(&self, spans: &[document::Span], reload: Option<u64>) -> Value {
        json!({"type":"virtualChanged","uri":self.uri,"model":self.model,"version":self.version,
            "dirty":self.dirty(),"crlf":self.crlf,"text":self.text,"spans":spans,"reload":reload})
    }

    pub(super) fn revert_event(&self) -> Value {
        json!({"type":"virtualRevert","uri":self.uri,"model":self.model,"version":self.version})
    }

    pub(super) fn selection_event(&self, source: &str) -> Value {
        json!({"type":"virtualSelection","uri":self.uri,"model":self.model,"version":self.version,
            "selectionSource":source,
            "anchor":self.selection.0,"activePosition":self.selection.1,"secondary":self.secondary})
    }

    /// What the bar above the text says about the file as a whole.
    pub(super) fn state_label(&self) -> Option<&'static str> {
        match (self.saving(), self.writable || self.draft.is_some()) {
            (true, _) => Some(say("Saving…")),
            (_, false) => Some(say("Read-only")),
            _ => None,
        }
    }

    pub(super) fn path_label(&self) -> Cow<'_, str> {
        match &self.resource_label {
            Some(label) => label.into(),
            None => readable(&self.uri),
        }
    }

    pub(super) fn dirty(&self) -> bool {
        if playground::is_piece(Path::new(&self.uri)) {
            return false;
        }
        if let Some(draft) = &self.draft {
            return draft.associated || !self.text.is_empty();
        }
        self.document.dirty()
    }
    pub(super) fn saving(&self) -> bool {
        self.pending.is_some()
    }
    /// The save in progress writes this version instead.
    pub(super) fn prepared(&mut self, session: u64, version: u64, cx: &gpui::App) -> bool {
        let current = self.version == version && self.editor.read(cx).value() == self.text;
        let (text, crlf) = (self.text.clone(), self.crlf);
        match &mut self.pending {
            Some(job) if job.session == session && current => {
                (job.version, job.text, job.crlf) = (version, text, crlf);
                true
            }
            _ => false,
        }
    }

    pub(super) fn slow_save(&self) -> Option<&saving::slow::Slow> {
        self.pending.as_ref()?.slow.as_ref()
    }

    pub(super) fn slow_save_mut(&mut self) -> Option<&mut saving::slow::Slow> {
        self.pending.as_mut()?.slow.as_mut()
    }

    pub(super) fn pending_write(&self, session: u64, version: u64) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| p.session == session && p.version == version)
    }

    pub(super) fn select(&self, anchor: Pos, active: Pos, cx: &mut Context<Workbench>) {
        self.editor.update(cx, |state, cx| {
            let a = anchor.byte(state.text());
            let b = active.byte(state.text());
            state.set_selected_range_with_direction(a.min(b)..a.max(b), a > b, cx);
        });
    }

    pub(super) fn current(&self, cx: &gpui::App) -> (Pos, Pos) {
        self.current_selection(cx)
    }
}

/// An address without the letters that only a program needs.
fn readable(uri: &str) -> Cow<'_, str> {
    let uri = uri.split(['?', '#']).next().unwrap_or_default();
    // A debugger names its sources by their paths.
    let name = uri.strip_prefix("debug:").unwrap_or(uri);
    percent_encoding::percent_decode_str(name).decode_utf8_lossy()
}

impl Workbench {
    /// The name in the bar above the text, which has no parts for folders.
    pub(super) fn provider_label(&self, doc: &ProviderTab) -> String {
        let running = |id: &String| self.debug.sessions.iter().find(|session| session.id == *id);
        if let Some(session) = doc.debug_session.as_ref().and_then(running) {
            return format!("{} · {} · {}", session.name, doc.title, doc.language);
        }
        let short = self.settings.get("breadcrumbs.filePath", "") == "last";
        match short || doc.draft.is_some() {
            true => doc.title.clone(),
            false => doc.path_label().into_owned(),
        }
    }

    pub(super) fn virtual_editor(&self, uri: &str) -> Option<&ProviderTab> {
        self.tabs.iter().find_map(|tab| match tab {
            Tab::Virtual(doc) if doc.uri == uri => Some(doc.as_ref()),
            _ => None,
        })
    }

    pub(super) fn virtual_selection(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(Tab::Virtual(doc)) = self.tabs.get_mut(ix) else {
            return;
        };
        if !doc.capture_selections(cx) {
            return;
        }
        let limit = self.settings.most_cursors(None, &doc.language);
        if doc.secondary.len() >= limit {
            let editor = doc.editor.clone();
            self.limit_cursors(&editor, limit, cx);
            return;
        }
        self.cursor_goals.remove(&self.tabs[ix].tab_id());
        self.send_selection(ix);
        if ix == self.active {
            self.note_place(locations::Cause::Move, cx);
        }
        cx.notify();
    }

    pub(super) fn virtual_labels(
        &mut self,
        labels: Vec<host::VirtualLabel>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut labels: BTreeMap<_, _> = labels.into_iter().map(|l| (l.model, l)).collect();
        let mut changed = false;
        for tab in &mut self.tabs {
            if let Tab::Virtual(doc) = tab
                && let Some(label) = labels.remove(&doc.model)
                && doc.uri == label.uri
            {
                doc.title = label.title;
                doc.resource_label = label.resource_label;
                doc.description = label.description;
                changed = true;
            }
        }
        if changed {
            self.title(window);
            cx.notify();
        }
    }

    /// The file has another address, or is gone if there is none.
    pub(super) fn virtual_move(
        &mut self,
        (uri, model, version): (&str, u64, u64),
        to: Option<(host::VirtualLabel, String, bool)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let taken = to
            .as_ref()
            .is_some_and(|(label, ..)| self.virtual_editor(&label.uri).is_some());
        let found = self
            .tabs
            .iter_mut()
            .enumerate()
            .find_map(|(ix, tab)| match tab {
                Tab::Virtual(doc)
                    if doc.uri == uri && doc.model == model && doc.version == version =>
                {
                    (!taken && !doc.saving()).then_some((ix, doc))
                }
                _ => None,
            });
        let Some((ix, doc)) = found else {
            return false;
        };
        let Some((label, language, writable)) = to else {
            doc.save_point(doc.text.clone(), doc.crlf);
            let id = self.tabs[ix].tab_id();
            return self.close_tabs(&[id], true, w, cx);
        };
        doc.address = Some(label.uri.clone().into());
        doc.uri = label.uri;
        doc.model = label.model;
        doc.version = 1;
        doc.title = label.title;
        doc.resource_label = label.resource_label;
        doc.description = label.description;
        doc.writable = writable;
        let changed = doc.language != language;
        (doc.editor).update(cx, |state, cx| state.set_readonly(!writable, cx));
        if changed {
            self.set_mode(ix, language, false, cx);
        }
        self.sync_diagnostics(cx);
        self.sync_tabs();
        self.title(w);
        cx.notify();
        true
    }

    pub(super) fn virtual_document(
        &mut self,
        event: host::VirtualDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (request_id, model) = (event.request_id, event.label.model);
        let (anchor, active_position) = (event.anchor, event.active_position);
        let mut placement = event.placement.clone();
        if let Some(owner) = &event.debug_session
            && (event.writable
                || !self.debug.accepts_source(
                    owner,
                    event.debug_context.as_deref(),
                    &event.label.uri,
                )
                // Instructions stay on the screen instead of their source.
                || event.debug_context.is_some() && self.in_disassembly())
        {
            if let Some(id) = request_id {
                self.reply(id, false, Value::Null);
            }
            return;
        }
        let uri = &event.label.uri;
        let existing = self
            .tabs
            .iter()
            .position(|tab| matches!(tab, Tab::Virtual(doc) if doc.uri == *uri));
        // It gets a tab of its own. The comparison that had it only shows it
        // from now on.
        let existing = existing.map(|ix| self.take_supplied_out(ix, window, cx));
        let ix = if let Some(ix) = existing {
            let host::VirtualDocument {
                crlf,
                draft,
                debug_session,
                label:
                    host::VirtualLabel {
                        title,
                        resource_label,
                        description,
                        ..
                    },
                language_id,
                text,
                version,
                ..
            } = event;
            let crlf = crlf.unwrap_or_else(|| text.contains("\r\n"));
            let text: SharedString = text.replace("\r\n", "\n").into();
            let Tab::Virtual(doc) = &mut self.tabs[ix] else {
                unreachable!()
            };
            if model != doc.model
                || doc.debug_session != debug_session
                || doc.draft.is_some() != draft.is_some()
            {
                if let Some(id) = request_id {
                    self.reply(id, false, Value::Null);
                }
                return;
            }
            let changed = (doc.language != language_id).then_some(language_id);
            if version > doc.version && !doc.dirty() && !doc.saving() {
                let (a, b) = doc.current(cx);
                doc.version = version;
                doc.save_point(text.clone(), crlf);
                doc.crlf = crlf;
                doc.eol_history = Default::default();
                doc.text = text.clone();
                doc.editor.update(cx, |state, cx| {
                    let y = state.scroll_y_f64();
                    state.set_value(text, window, cx);
                    state.set_scroll_y_f64(y, cx);
                });
                super::multi_cursor::set(&doc.editor, (a, b), &doc.secondary, cx);
            }
            if let Some(language) = changed {
                self.set_mode(ix, language, false, cx);
            }
            // A change event never reopens, repositions or activates an editor.
            if request_id.is_none() && model != NATIVE {
                self.virtual_selection(ix, cx);
                self.sync_tabs();
                return;
            }
            let Tab::Virtual(doc) = &mut self.tabs[ix] else {
                unreachable!()
            };
            doc.title = title;
            doc.resource_label = resource_label;
            doc.description = description;
            if placement.preview == Some(true) {
                placement.preview = None;
            }
            ix
        } else {
            if request_id.is_none() && model != NATIVE {
                return;
            }
            self.add_provider_tab(event, window, cx)
        };
        if matches!(&self.tabs[ix], Tab::Virtual(doc) if doc.draft.is_some())
            || self.settings.at(None, "workbench.editor.enablePreview", "") == false
        {
            placement.preview = Some(false);
        }
        let ix = self.place_tab(ix, placement, window, cx);
        if let (Some(a), Some(b), Tab::Virtual(doc)) = (anchor, active_position, &self.tabs[ix]) {
            doc.select(a, b, cx);
            if doc.debug_session.is_some() {
                Self::reveal_editor(&doc.editor, a, b, 2, cx);
            }
            self.virtual_selection(ix, cx);
        }
        if let Some(id) = request_id {
            self.reply(id, true, Value::Null);
        }
    }

    /// A tab for a text of an extension, which has no place yet.
    pub(super) fn add_provider_tab(
        &mut self,
        event: host::VirtualDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let host::VirtualDocument {
            crlf,
            draft,
            draft_history,
            debug_session,
            writable,
            label,
            language_id,
            text,
            version,
            ..
        } = event;
        let crlf = crlf.unwrap_or_else(|| text.contains("\r\n"));
        let text: SharedString = text.replace("\r\n", "\n").into();
        let mut history = document::EolHistory::default();
        let editor = self.new_text_editor(text.clone(), &language_id, window, cx);
        editor.update(cx, |state, cx| {
            if draft.is_some()
                && let Some(seed) = draft_history
            {
                history = edit_sequence::restore_draft(seed, state, &text, crlf, window, cx);
            }
            state.set_readonly(!writable, cx);
        });
        let saved = document::FileContents {
            text,
            crlf,
            ..Default::default()
        };
        let title = label.title.clone();
        let mut document = self.new_text(None, title, &language_id, saved, editor, window, cx);
        document.eol_history = history;
        document.mode = Some(language_id);
        let mut tab = ProviderTab::new(label, version, document);
        tab.draft = draft;
        tab.writable = writable;
        if let Some(session) = debug_session {
            let icons = self.settings.has_icon_column(None, &tab.language);
            let markers = self.debug.source_markers(&tab.uri, icons, cx);
            tab.debug_lines.set_provider(markers, cx);
            tab.debug_session = Some(session);
        }
        self.tabs.push(Tab::Virtual(Box::new(tab)));
        self.sync_diagnostics(cx);
        self.send_indentation(self.tabs.len() - 1);
        self.tabs.len() - 1
    }
}

impl Workbench {
    pub(super) fn validate_virtual_edits(
        &self,
        edits: &[host::VirtualChange],
        cx: &gpui::App,
    ) -> bool {
        let mut seen = std::collections::HashSet::new();
        edits.iter().all(|change| {
            !change.text.contains('\0')
                && change.text.len() <= 16 * 1024 * 1024
                && seen.insert(&change.uri)
                && self.virtual_editor(&change.uri).is_some_and(|doc| {
                    doc.model == change.model
                        && doc.version == change.version
                        && doc.editor.read(cx).value() == doc.text
                        && !doc.editor.read(cx).is_composing()
                        && if change.reload.is_some() {
                            !doc.saving() && (change.force || !doc.dirty())
                        } else {
                            doc.writable
                        }
                })
        })
    }

    pub(super) fn virtual_edit(
        &mut self,
        edit: host::VirtualChange,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self
            .tabs
            .iter()
            .position(|t| matches!(t,Tab::Virtual(d) if d.uri == edit.uri))
        else {
            return;
        };
        let Tab::Virtual(doc) = &mut self.tabs[ix] else {
            return;
        };
        let text = edit.text.replace("\r\n", "\n");
        if edit.reload.is_some() {
            doc.writable = edit.writable;
            doc.crlf = edit.crlf.unwrap_or_else(|| edit.text.contains("\r\n"));
        } else if let Some(crlf) = edit.crlf
            && text == doc.text.as_ref()
        {
            self.change_eol(ix, crlf, w, cx);
            return;
        }
        if edit.reload.is_some() {
            doc.editor.update(cx, |state, cx| {
                let edits = document::Tracked::between(&doc.text, &text);
                let ranges = edits.follow(&state.selections());
                let scroll = state.scroll_y_f64();
                state.set_value(text, w, cx);
                state.set_readonly(!doc.writable, cx);
                state.set_selections(ranges, cx);
                state.set_scroll_y_f64(scroll, cx);
            });
        } else {
            self.edit_for_extension(ix, &text, &edit.spans, None, w, cx);
        }
        self.virtual_changed_with_eol(ix, edit.reload, edit.crlf, w, cx);
    }

    pub(super) fn virtual_changed(
        &mut self,
        ix: usize,
        reload: Option<u64>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.virtual_changed_with_eol(ix, reload, None, w, cx);
    }

    pub(super) fn virtual_changed_with_eol(
        &mut self,
        ix: usize,
        reload: Option<u64>,
        crlf: Option<bool>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if reload.is_none() {
            return self.changed_with_eol(ix, crlf, w, cx);
        }
        // The extension replaced the contents, so there is nothing to undo
        // or to save.
        let Tab::Virtual(doc) = &mut self.tabs[ix] else {
            return;
        };
        let text = doc.editor.read(cx).value();
        doc.eol_history = Default::default();
        doc.edits = tracked::take(&doc.editor, &doc.text, &text, cx);
        doc.document.marks.shift(&doc.document.edits);
        let spans = doc.edits.spans(&doc.text, &text);
        doc.text = text.clone();
        doc.snippet = None;
        doc.version += 1;
        let crlf = doc.crlf;
        doc.save_point(text, crlf);
        let (editor, edits) = (doc.editor.entity_id(), doc.edits.clone());
        let event = doc.change_event(&spans, reload);
        self.folds_edited(editor, &edits);
        self.send(event);
        self.virtual_selection(ix, cx);
        if let Tab::Virtual(doc) = &mut self.tabs[ix] {
            doc.marks.edited();
        }
        self.text_changed(ix, w, cx);
        self.title(w);
        cx.notify();
    }

    pub(super) fn auto_save_virtual(
        &mut self,
        ix: usize,
        reason: saving::Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use saving::Reason;
        let Tab::Virtual(doc) = &self.tabs[ix] else {
            return;
        };
        if doc.draft.is_some() || !doc.dirty() || doc.saving() || !doc.writable {
            return;
        }
        // A provider's files are not in a workspace folder.
        if self.auto_save_skips_other_files(None, &doc.language) {
            return;
        }
        match (reason, self.auto_mode(None, &doc.language)) {
            (Reason::Blur, "onFocusChange")
            | (Reason::Window, "onFocusChange" | "onWindowChange")
                if !doc.editor.read(cx).is_composing() =>
            {
                self.save_virtual(ix, reason, w, cx)
            }
            (Reason::Delay, "afterDelay") => {
                let delay = self
                    .settings
                    .at(None, "files.autoSaveDelay", &doc.language)
                    .as_u64()
                    .unwrap_or(1000)
                    .min(i32::MAX as u64);
                let (editor, version) = (doc.editor.clone(), doc.version);
                let Tab::Virtual(doc) = &mut self.tabs[ix] else {
                    return;
                };
                doc.delay = Some(cx.spawn_in(w, async move |this,cx| {
                    cx.background_executor().timer(Duration::from_millis(delay)).await;
                    let _ = this.update_here(cx,|app,w,cx| {
                        if let Some(i) = app.tabs.iter().position(|tab| matches!(tab,Tab::Virtual(d)
                            if d.editor == editor && d.version == version && d.dirty() && !d.saving()
                            && !d.editor.read(cx).is_composing() && app.auto_mode(None,&d.language) == "afterDelay")) {
                            app.save_virtual(i,reason,w,cx);
                        }
                    });
                }));
            }
            _ => {}
        }
    }

    pub(super) fn save_virtual(
        &mut self,
        ix: usize,
        reason: saving::Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use saving::Reason;
        let Tab::Virtual(doc) = &mut self.tabs[ix] else {
            return;
        };
        doc.delay = None;
        if let Some(draft) = &doc.draft {
            let target = host::SaveTarget::Virtual {
                path: draft.path.clone(),
                uri: doc.uri.clone(),
                version: doc.version,
                model: doc.model,
            };
            self.prompt_workspace_save(target, reason, w, cx);
            return;
        }
        // Nothing in the playground is saved.
        if !doc.saving() && reason != Reason::Raw && doc.page.is_none() {
            self.tidy_provider(ix, reason, w, cx);
        }
        let Tab::Virtual(doc) = &mut self.tabs[ix] else {
            return;
        };
        let ready = doc.writable
            && !doc.saving()
            && doc.editor.read(cx).value() == doc.text
            && self.host.is_some();
        // The command writes a file even if nothing changed.
        let asked = matches!(reason, Reason::Manual | Reason::Extension(_));
        if !ready || (!asked && !doc.dirty()) {
            if let Reason::Extension(id) = reason {
                self.reply(id, ready, Value::Null);
            }
            if ready && reason == Reason::Close {
                self.remove(ix, w, cx);
            }
            return;
        }
        self.version += 1;
        let session = self.version;
        let (version, text, crlf) = (doc.version, doc.text.clone(), doc.crlf);
        let (title, unsaved) = (doc.title.clone(), doc.dirty());
        let (slow, timeout) = match reason {
            Reason::Raw => (None, Some(self.provider_deadline(session, w, cx))),
            _ => (Some(self.watch_save(title, unsaved, cx)), None),
        };
        let Tab::Virtual(doc) = &mut self.tabs[ix] else {
            return;
        };
        doc.pending = Some(Write {
            session,
            version,
            reason,
            text,
            crlf,
            slow,
            _timeout: timeout,
        });
        let wanted = (reason != Reason::Raw).then(|| reason.name());
        let event = json!({"type":"virtualWrite","uri":doc.uri,"model":doc.model,"version":version,"session":session,"reason":wanted});
        self.send(event);
        cx.notify();
    }

    /// A provider that does not answer must not keep the text locked.
    fn provider_deadline(&self, session: u64, w: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(25))
                .await;
            let _ = this.update_here(cx, |app, w, cx| {
                if let Some(ix) = app.provider_write(session) {
                    let error = "Provider save timed out. Check the file before retrying.";
                    app.virtual_written(ix, Some(error.into()), w, cx);
                }
            });
        })
    }

    fn provider_write(&self, session: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| {
            let job = match tab {
                Tab::Virtual(doc) => doc.pending.as_ref(),
                _ => None,
            };
            job.is_some_and(|job| job.session == session)
        })
    }

    /// The extensions have changed the text, and its provider writes it.
    pub(super) fn provider_writes(
        &mut self,
        uri: &str,
        session: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.provider_write(session) else {
            return;
        };
        let timeout = self.provider_deadline(session, w, cx);
        if let Tab::Virtual(doc) = &mut self.tabs[ix]
            && doc.uri == uri
            && let Some(job) = &mut doc.pending
        {
            job._timeout = Some(timeout);
            if let Some(slow) = job.slow.take() {
                self.forget_slow(slow);
            }
        }
    }

    /// Stop the extensions that prepare a save. The provider writes the text
    /// as it is, or nothing happens.
    pub(super) fn end_provider_wait(&mut self, ix: usize, skips: bool) {
        let Tab::Virtual(doc) = &mut self.tabs[ix] else {
            return;
        };
        let Some(job) = &mut doc.pending else { return };
        let session = format!("{}#{}", doc.uri, job.session);
        let event = json!({"type":"cancelSave","path":doc.uri,"session":session,"skip":skips});
        let slow = job.slow.take();
        let reason = job.reason;
        if !skips {
            doc.pending = None;
        }
        self.send(event);
        if let Some(slow) = slow {
            self.forget_slow(slow);
        }
        if !skips && let saving::Reason::Extension(id) = reason {
            self.reply(id, false, Value::Null);
        }
    }

    pub(super) fn virtual_written(
        &mut self,
        ix: usize,
        error: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Tab::Virtual(doc) = &mut self.tabs[ix] else {
            return;
        };
        let Some(mut job) = doc.pending.take() else {
            return;
        };
        let slow = job.slow.take();
        if error.is_none() {
            doc.save_point(job.text, job.crlf);
        }
        let clean = error.is_none() && !doc.dirty() && doc.editor.read(cx).value() == doc.text;
        if let saving::Reason::Extension(id) = job.reason {
            self.reply(id, clean, Value::Null);
        }
        if let Some(slow) = slow {
            self.forget_slow(slow);
        }
        self.title(w);
        if let Some(error) = error {
            self.provider_save_failed(ix, &error, cx);
        } else if clean && job.reason == saving::Reason::Close {
            self.remove(ix, w, cx);
        } else if !clean {
            self.auto_save_virtual(ix, saving::Reason::Delay, w, cx);
        }
        cx.notify();
    }

    pub(super) fn revert_virtual(&self, doc: &ProviderTab, w: &mut Window, cx: &mut Context<Self>) {
        if !doc.writable || doc.saving() {
            return;
        }
        let draft = doc.draft.is_some();
        let ask = doc.dirty().then(|| {
            w.ask(
                PromptLevel::Warning,
                &format!("Revert {}?", doc.title),
                Some(if draft {
                    "The untitled editor will close and its changes will be lost."
                } else {
                    "Unsaved edits will be replaced with the provider's current contents."
                }),
                &["Cancel", "Revert"],
                cx,
            )
        });
        let editor = doc.editor.clone();
        let version = doc.version;
        let event = doc.revert_event();
        cx.spawn_in(w, async move |this, cx| {
            if let Some(prompt) = ask && !matches!(prompt.await, Ok(1)) {
                return;
            }
            let _ = this.update_here(cx, |app, window, cx| {
                if let Some(ix) = app.tabs.iter().position(|t| matches!(t, Tab::Virtual(d) if d.editor == editor && d.version == version && !d.saving())) {
                    if draft {
                        app.remove(ix, window, cx);
                    } else {
                        app.send(event);
                    }
                }
            });
        })
        .detach();
    }

    pub(super) fn save_provider_copy(
        &self,
        doc: &ProviderTab,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = doc.editor.clone();
        let ask = Ask::new(Kind::Save, self.file_folder())
            .title("Save As")
            .name(&doc.title);
        let prompt = self.ask_path(ask, w, cx);
        cx.spawn_in(w, async move |this, cx| {
            if let Some(path) = prompt.await {
                let _ = this.update_here(cx, |app, w, cx| {
                    let Some(Tab::Virtual(doc)) =
                        app.tabs.iter().find(|t| t.editor() == Some(&editor))
                    else {
                        return;
                    };
                    let text = editor.read(cx).value();
                    if app.index(&path).is_some() || app.notebook_index(&path).is_some() {
                        app.message("error", "The destination is open in another tab.", cx);
                        return;
                    }
                    let (saved, format) = Default::default();
                    match document::save_as(&path, &text, &saved, doc.crlf, format) {
                        Ok(_) => {
                            app.workspace.refresh();
                            app.open_encoded(
                                &path,
                                Some(document::Encoding::Utf8),
                                Default::default(),
                                w,
                                cx,
                            );
                        }
                        Err(e) => app.message("error", e.to_string(), cx),
                    }
                });
            }
        })
        .detach();
    }
}

#[test]
fn addresses_are_readable() {
    for (uri, name) in [
        (
            "debug:c%3A%5Cwork%5Cmy%20app.js?session=1",
            "c:\\work\\my app.js",
        ),
        (
            "bundle://north/one%20two/readme#top",
            "bundle://north/one two/readme",
        ),
        ("untitled:Notes", "untitled:Notes"),
        ("demo:100%", "demo:100%"),
    ] {
        assert_eq!(readable(uri), name);
    }
}
