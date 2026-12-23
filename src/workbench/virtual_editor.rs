//! Provider resources are keyed by the complete URI. Keeping this separate
//! from Document prevents a provider path entering file saves or recovery.
use super::*;
use crate::workbench::file_dialogs::{Ask, Kind};

/// Documents of the editor itself. The host counts its own from one.
pub(super) const NATIVE: u64 = 0;

pub(super) struct ProviderTab {
    pub uri: String,
    pub draft: Option<host::Untitled>,
    pub debug_session: Option<String>,
    pub debug_lines: Option<gpui_kit::component::input::LineDecorationCollection>,
    pub title: String,
    resource_label: Option<String>,
    pub description: Option<String>,
    pub language: String,
    pub editor: Entity<EditorState>,
    pub version: u64,
    pub model: u64,
    pub writable: bool,
    pub text: SharedString,
    saved: SharedString,
    pub crlf: bool,
    pub eol_history: document::EolHistory,
    saved_crlf: bool,
    pending: Option<Write>,
    delay: Option<Task<()>>,
    _changes: [gpui::Subscription; 2],
    selection: (Pos, Pos),
    secondary: Vec<(Pos, Pos)>,
    pub marks: document::Marks,
    pub cursor_style: Option<document::CursorStyle>,
    /// This is an entry of the local history and not from an extension.
    pub history: Option<std::rc::Rc<local_history::Shown>>,
    pub wraps: Option<bool>,
    _observer: gpui::Subscription,
}

struct Write {
    reason: saving::Reason,
    session: u64,
    version: u64,
    text: SharedString,
    crlf: bool,
    _timeout: Task<()>,
}

impl ProviderTab {
    fn before(&self) -> document::Before {
        document::Before::new(&self.text, self.selection, &self.secondary)
    }

    pub(super) fn path_label(&self) -> &str {
        self.resource_label
            .as_deref()
            .unwrap_or_else(|| self.uri.split(['?', '#']).next().unwrap_or_default())
    }

    pub(super) fn dirty(&self) -> bool {
        if let Some(draft) = &self.draft {
            return draft.associated || !self.text.is_empty();
        }
        self.text != self.saved || self.crlf != self.saved_crlf
    }
    pub(super) fn saving(&self) -> bool {
        self.pending.is_some()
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
        let state = self.editor.read(cx);
        let range = state.selected_range();
        let a = Pos::at(state.text(), range.start);
        let b = Pos::at(state.text(), range.end);
        if state.is_selection_reversed() {
            (b, a)
        } else {
            (a, b)
        }
    }
}

impl Workbench {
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
        let state = doc.editor.read(cx);
        let (selection, secondary) = document::selections(state);
        if doc.selection == selection && doc.secondary == secondary {
            return;
        }
        let limit = self.settings.most_cursors(None, &doc.language);
        if secondary.len() >= limit {
            let editor = doc.editor.clone();
            self.limit_cursors(&editor, limit, cx);
            return;
        }
        doc.marks.moved(document::Cursors {
            scroll: state.scroll_y_f64(),
            selections: (
                std::mem::replace(&mut doc.selection, selection),
                std::mem::replace(&mut doc.secondary, secondary),
            ),
        });
        self.cursor_goals
            .remove(&format!("virtual:{}", doc.editor.entity_id().as_u64()));
        let event = json!({"selectionSource":self.selection_input.source(&doc.editor),"type":"virtualSelection", "uri":doc.uri, "version":doc.version,
            "anchor":selection.0,"activePosition":selection.1,"secondary":doc.secondary,"model":doc.model});
        self.send(event);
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

    pub(super) fn virtual_document(
        &mut self,
        event: host::VirtualDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host::VirtualDocument {
            crlf,
            draft,
            draft_history,
            debug_session,
            debug_context,
            request_id,
            writable,
            label:
                host::VirtualLabel {
                    model,
                    uri,
                    title,
                    resource_label,
                    description,
                },
            language_id,
            text,
            version,
            anchor,
            active_position,
            mut placement,
        } = event;
        if let Some(owner) = &debug_session
            && (writable
                || !self
                    .debug
                    .accepts_source(owner, debug_context.as_deref(), &uri))
        {
            if let Some(id) = request_id {
                self.reply(id, false, Value::Null);
            }
            return;
        }
        let crlf = crlf.unwrap_or_else(|| text.contains("\r\n"));
        let text: SharedString = text.replace("\r\n", "\n").into();
        let existing = self
            .tabs
            .iter()
            .position(|tab| matches!(tab, Tab::Virtual(doc) if doc.uri == uri));
        let ix = if let Some(ix) = existing {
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
            if draft.is_some() && doc.language != language_id {
                doc.language = language_id;
                let grammar = document::highlighter(&doc.language).to_owned();
                doc.editor
                    .update(cx, |s, cx| s.set_highlighter(grammar, cx));
            }
            if version > doc.version && !doc.dirty() && !doc.saving() {
                let (a, b) = doc.current(cx);
                doc.version = version;
                doc.saved = text.clone();
                doc.crlf = crlf;
                doc.saved_crlf = crlf;
                doc.eol_history = Default::default();
                doc.text = text.clone();
                doc.editor.update(cx, |state, cx| {
                    let y = state.scroll_y_f64();
                    state.set_value(text, window, cx);
                    state.set_scroll_y_f64(y, cx);
                });
                super::multi_cursor::set(&doc.editor, (a, b), &doc.secondary, cx);
            }
            // A change event never reopens, repositions or activates an editor.
            if request_id.is_none() && model != NATIVE {
                self.virtual_selection(ix, cx);
                self.sync_tabs();
                return;
            }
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
            let mut history = document::EolHistory::default();
            let editor = cx.new(|cx| {
                let mut state = EditorState::new(window, cx)
                    .language(document::highlighter(&language_id))
                    .indent_guides(false)
                    .auto_close(false)
                    .searchable(false)
                    .tab_size(self.settings.tab_size(None, &language_id))
                    .default_value(text.clone());
                if draft.is_some()
                    && let Some(seed) = draft_history
                {
                    history =
                        edit_sequence::restore_draft(seed, &mut state, &text, crlf, window, cx);
                }
                state.set_readonly(!writable, cx);
                state
            });
            let typing = completions::Typing::attach(&editor, cx);
            let typed = typing.clone();
            let observer = cx.observe(&editor, move |app, editor, cx| {
                auto_indent::pairs::check(&editor, cx);
                if let Some(ix) = app
                    .tabs
                    .iter()
                    .position(|tab| matches!(tab, Tab::Virtual(doc) if doc.editor == editor))
                {
                    if let Tab::Virtual(doc) = &app.tabs[ix] {
                        typed.keep(|| doc.before());
                    }
                    app.virtual_selection(ix, cx);
                }
            });
            let edits = cx.subscribe(&editor, |app, editor, event, cx| {
                app.note_edits(&editor, event, cx)
            });
            let changes = cx.subscribe_in(
                &editor,
                window,
                move |app, editor, event: &InputEvent, window, cx| {
                    if let Some(ix) = app
                        .tabs
                        .iter()
                        .position(|t| matches!(t,Tab::Virtual(d) if d.editor == *editor))
                    {
                        match event {
                            InputEvent::Change => {
                                let Tab::Virtual(doc) = &app.tabs[ix] else {
                                    return;
                                };
                                let old = typing.before().unwrap_or_else(|| doc.before());
                                app.virtual_changed(ix, None, window, cx);
                                if ix == app.active {
                                    app.note_place(locations::Cause::Edit, cx);
                                }
                                app.take_line_break(editor);
                                if let Some((_, ch)) = typing.take()
                                    && let Tab::Virtual(doc) = &app.tabs[ix]
                                    && let new = doc.text.clone()
                                    && app.after_typing(editor, &old, &new, ch, window, cx)
                                {
                                    app.virtual_changed(ix, None, window, cx);
                                }
                            }
                            InputEvent::Blur => {
                                app.auto_save_virtual(ix, saving::Reason::Blur, window, cx)
                            }
                            _ => {}
                        }
                    }
                },
            );
            let icons = self.settings.has_icon_column(None, &language_id);
            let debug_lines = debug_session.as_ref().map(|_| {
                editor.update(cx, |state, cx| {
                    state.create_line_decorations_collection(
                        self.debug.source_markers(&uri, icons),
                        cx,
                    )
                })
            });
            self.tabs.push(Tab::Virtual(Box::new(ProviderTab {
                cursor_style: None,
                wraps: None,
                draft,
                debug_session,
                debug_lines,
                model,
                writable,
                saved: text.clone(),
                crlf,
                saved_crlf: crlf,
                eol_history: history,
                text,
                pending: None,
                delay: None,
                _changes: [edits, changes],
                uri,
                title,
                resource_label,
                description,
                language: language_id,
                editor,
                version,
                selection: Default::default(),
                secondary: Vec::new(),
                marks: Default::default(),
                history: None,
                _observer: observer,
            })));
            self.tabs.len() - 1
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
        let Tab::Virtual(doc) = &mut self.tabs[ix] else {
            return;
        };
        let text = doc.editor.read(cx).value();
        if reload.is_none() && (!doc.writable || doc.text == text) {
            return;
        }
        if reload.is_some() {
            doc.eol_history = Default::default();
        } else {
            let conversion = crlf.is_some_and(|value| value != doc.crlf);
            doc.crlf ^= doc.eol_history.text_changed(&doc.text, &text, conversion);
        }
        let edits = tracked::take(&doc.editor, &doc.text, &text, cx);
        doc.marks.shift(&edits);
        let spans = edits.spans(&doc.text, &text);
        doc.text = text;
        self.publish_virtual_change(ix, reload, &spans, w, cx);
    }

    pub(super) fn publish_virtual_change(
        &mut self,
        ix: usize,
        reload: Option<u64>,
        spans: &[document::Span],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Tab::Virtual(doc) = &mut self.tabs[ix] else {
            return;
        };
        doc.version += 1;
        if reload.is_some() {
            doc.saved = doc.text.clone();
            doc.saved_crlf = doc.crlf;
        }
        let event = json!({"type":"virtualChanged","uri":doc.uri,"model":doc.model,
            "version":doc.version,"dirty":doc.dirty(),"crlf":doc.crlf,"text":doc.text,"spans":spans,"reload":reload});
        self.send(event);
        self.virtual_selection(ix, cx);
        if let Tab::Virtual(doc) = &mut self.tabs[ix] {
            doc.marks.edited();
        }
        if reload.is_none() {
            self.keep_preview(ix, cx);
        }
        self.title(w);
        self.auto_save_virtual(ix, saving::Reason::Delay, w, cx);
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
                    let _ = this.update_in(cx,|app,w,cx| {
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
        if doc.draft.is_some() {
            let target = host::SaveTarget::Virtual {
                uri: doc.uri.clone(),
                version: doc.version,
                model: doc.model,
            };
            self.prompt_workspace_save(target, reason, w, cx);
            return;
        }
        if !doc.saving() && reason != Reason::Raw {
            self.tidy_provider(ix, reason, w, cx);
        }
        let Tab::Virtual(doc) = &mut self.tabs[ix] else {
            return;
        };
        let ready = doc.writable
            && !doc.saving()
            && doc.editor.read(cx).value() == doc.text
            && self.host.is_some();
        if !ready || !doc.dirty() {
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
        let version = doc.version;
        let timeout = cx.spawn_in(w, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(25))
                .await;
            let _ = this.update_in(cx, |app, w, cx| {
                if let Some(i) = app.tabs.iter().position(
                    |tab| matches!(tab,Tab::Virtual(d) if d.pending_write(session,version)),
                ) {
                    app.virtual_written(
                        i,
                        Some("Provider save timed out. Check the file before retrying.".into()),
                        w,
                        cx,
                    );
                }
            });
        });
        doc.pending = Some(Write {
            session,
            version,
            reason,
            text: doc.text.clone(),
            crlf: doc.crlf,
            _timeout: timeout,
        });
        let event = json!({"type":"virtualWrite","uri":doc.uri,"model":doc.model,"version":version,"session":session});
        self.send(event);
        cx.notify();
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
        let Some(job) = doc.pending.take() else {
            return;
        };
        if error.is_none() {
            doc.saved = job.text;
            doc.saved_crlf = job.crlf;
        }
        let clean = error.is_none() && !doc.dirty() && doc.editor.read(cx).value() == doc.text;
        if let saving::Reason::Extension(id) = job.reason {
            self.reply(id, clean, Value::Null);
        }
        self.title(w);
        if let Some(error) = error {
            self.message("error", error, cx);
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
            w.prompt(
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
        let event =
            json!({"type":"virtualRevert","uri":doc.uri,"model":doc.model,"version":version});
        cx.spawn_in(w, async move |this, cx| {
            if let Some(prompt) = ask && !matches!(prompt.await, Ok(1)) {
                return;
            }
            let _ = this.update_in(cx, |app, window, cx| {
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
                let _ = this.update_in(cx, |app, w, cx| {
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
