//! Serve GPUI's hover and definition hooks using the same Code - OSS providers
//! as the command palette. All positions on the host boundary count UTF-16.
use super::*;
use anyhow::{Context as _, Result, ensure};
use gpui::{App, EntityId, WeakEntity};
use gpui_kit::component::input::{DefinitionProvider, HoverProvider, Rope, RopeExt};
use host::Lookup;
use lsp_types::{Hover, HoverContents, LocationLink, MarkedString};
use std::{cell::RefCell, collections::HashSet, rc::Rc};
use workspace::resource::{Operation, Origin, Plan, Snapshot};

#[derive(Default)]
pub(super) struct Language {
    sequence: u64,
    pending: Option<async_channel::Sender<Lookup>>,
    debug_editor: Option<WeakEntity<EditorState>>,
}

// The editor drops its hover task when the pointer moves, Escape is
// pressed or the buffer changes. Forward cancellation to the adapter.
struct CancelLookup<F: FnOnce()>(Option<F>);

impl<F: FnOnce()> Drop for CancelLookup<F> {
    fn drop(&mut self) {
        if let Some(cancel) = self.0.take() {
            cancel();
        }
    }
}

#[derive(Clone)]
struct Provider {
    owner: WeakEntity<Workbench>,
    editor: EntityId,
    // GPUI follows the first link. Keep all links for the native chooser.
    definitions: Rc<RefCell<Option<Lookup>>>,
}

impl Provider {
    fn lookup(&self, feature: &'static str, position: Pos, cx: &mut App) -> Task<Option<Lookup>> {
        let this = self.clone();
        // A keyboard-triggered hover may be called while Workbench is borrowed.
        cx.spawn(async move |cx| {
            let (response, mut cancel) = this
                .owner
                .update(cx, |wb, _| {
                    let doc = wb.tabs.get(wb.active)?.doc()?;
                    if doc.editor.entity_id() != this.editor {
                        return None;
                    }
                    let host = wb.host.as_ref()?;
                    let path = doc.path.as_ref()?;
                    let (tx, rx) = async_channel::bounded(1);
                    wb.language.sequence += 1;
                    wb.language.pending = Some(tx);
                    let id = wb.language.sequence;
                    let context = if feature == "hover" {
                        wb.debug.local_frame_context(path)
                    } else {
                        None
                    };
                    let cancel = context.map(|_| {
                        wb.language.debug_editor = Some(doc.editor.downgrade());
                        let sender = host.sender.clone();
                        move || {
                            let _ = sender.send(json!({"type":"cancelLookup","id":id}));
                        }
                    });
                    host.send(
                        json!({"type":"language","feature":feature,"id":id,"debugContext":context,
                                 "path":path,"version":doc.version,"position":position}),
                    );
                    Some((rx, CancelLookup(cancel)))
                })
                .ok()??;
            let result = response.recv().await.ok();
            cancel.0 = None;
            result
        })
    }
}

fn hover_result(text: &Rope, result: Lookup) -> Option<Hover> {
    // The bridge uses UTF-16 columns. GPUI's hover overlay expects scalar
    // columns, even on lines containing supplementary Unicode characters.
    let position = |p: lsp_types::Position| {
        let pos = Pos {
            line: p.line as usize,
            character: p.character as usize,
        };
        text.offset_to_position(pos.byte(text))
    };
    let markdown = result.markdown.filter(|s| !s.is_empty())?;
    Some(Hover {
        contents: HoverContents::Scalar(MarkedString::String(markdown)),
        range: result
            .range
            .map(|r| lsp_types::Range::new(position(r.start), position(r.end))),
    })
}

impl HoverProvider for Provider {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Option<Hover>>> {
        let task = self.lookup("hover", Pos::at(text, offset), cx);
        let text = text.clone();
        cx.spawn(async move |_| Ok(task.await.and_then(|result| hover_result(&text, result))))
    }
}

impl DefinitionProvider for Provider {
    fn definitions(
        &self,
        text: &Rope,
        offset: usize,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<Result<Vec<LocationLink>>> {
        let task = self.lookup("definition", Pos::at(text, offset), cx);
        let cache = self.definitions.clone();
        cx.spawn(async move |_| {
            let result = task.await;
            let links = result.as_ref().map(|r| r.links.clone()).unwrap_or_default();
            *cache.borrow_mut() = result;
            Ok(links)
        })
    }
}

pub(super) struct Target {
    pub path: PathBuf,
    pub start: Pos,
    pub end: Pos,
}

fn target(link: LocationLink) -> Option<Target> {
    let path = url::Url::parse(link.target_uri.as_str())
        .ok()?
        .to_file_path()
        .ok()?;
    let pos = |p: lsp_types::Position| Pos {
        line: p.line as usize,
        character: p.character as usize,
    };
    Some(Target {
        path,
        start: pos(link.target_selection_range.start),
        end: pos(link.target_selection_range.end),
    })
}

impl Workbench {
    pub(super) fn clear_debug_hover(&mut self, cx: &mut Context<Self>) {
        if let Some(editor) = self.language.debug_editor.take().and_then(|e| e.upgrade()) {
            editor.update(cx, |state, cx| state.clear_hover_state(cx));
        }
    }

    pub(super) fn attach_language(&self, editor: &Entity<EditorState>, cx: &mut Context<Self>) {
        let provider = Rc::new(Provider {
            owner: cx.weak_entity(),
            editor: editor.entity_id(),
            definitions: Default::default(),
        });
        editor.update(cx, |state, _| {
            let lsp = state.lsp_mut();
            lsp.hover_provider = Some(provider.clone());
            lsp.definition_provider = Some(provider.clone());
            lsp.show_document = Some(Rc::new(move |params, window, cx| {
                if let Some(result) = provider.definitions.borrow().as_ref()
                    && result.links.first().is_some_and(|link| {
                        link.target_uri == params.uri
                            && Some(link.target_selection_range) == params.selection
                    })
                {
                    let mut result = result.clone();
                    result.id = None;
                    let owner = provider.owner.clone();
                    window.defer(cx, move |window, cx| {
                        let _ = owner.update(cx, |wb, cx| wb.lookup_result(result, window, cx));
                    });
                }
                true
            }));
        });
    }

    pub(super) fn language_command(
        &mut self,
        feature: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(doc) = self.tabs.get(self.active).and_then(Tab::doc)
            && let Some(path) = &doc.path
            && self.host.is_some()
        {
            if feature == "hover" {
                doc.editor
                    .update(cx, |state, cx| state.show_hover(window, cx));
            } else {
                let (anchor, position) = doc.current_selection(cx);
                self.send(
                    json!({"type":"language","feature":feature,"path":path,"version":doc.version,
                    "position":position,"anchor":anchor}),
                );
            }
        } else {
            self.message(
                "info",
                "Open a saved document and load a language extension first.",
                cx,
            );
        }
    }

    pub(super) fn lookup_result(
        &mut self,
        result: Lookup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.active_path() == Some(&result.path)
            && self.tabs[self.active]
                .doc()
                .is_some_and(|d| d.version == result.version);
        if let Some(id) = result.id {
            if id == self.language.sequence
                && let Some(tx) = self.language.pending.take()
                && current
                && result
                    .debug_context
                    .as_ref()
                    .is_none_or(|ctx| self.debug.context.as_ref() == Some(ctx))
            {
                let _ = tx.try_send(result);
            }
            return;
        }
        if !current {
            return;
        }
        let targets: Vec<_> = result.links.into_iter().filter_map(target).collect();
        if targets.is_empty() {
            self.message("info", "No matching locations found.", cx);
        } else if targets.len() == 1 && result.feature != "references" {
            self.go_to_target(&targets[0], window, cx);
        } else {
            self.pick(
                Picker::Locations {
                    targets,
                    references: result.feature == "references",
                },
                window,
                cx,
            );
        }
    }

    pub(super) fn go_to_target(
        &mut self,
        target: &Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The file that the user comes from stays open. The one that they
        // only look at makes room for the next.
        if self.active_path() != Some(target.path.as_path())
            && self
                .settings
                .get("workbench.editor.enablePreviewFromCodeNavigation", "")
                != true
        {
            self.keep_preview(self.active, cx);
        }
        let placement = host::Placement {
            preview: Some(true),
            ..Default::default()
        };
        let start = Some(target.start);
        if self
            .open_file_as(&target.path, start, false, placement, window, cx)
            .is_some()
            && self.active_path() == Some(target.path.as_path())
        {
            self.jump(target.start, target.end, cx);
        }
    }

    // Validate the *entire* edit before changing any tab. Opening closed files
    // as dirty tabs keeps undo, Save All and the normal disk-conflict checks.
    pub(super) fn workspace_edit(
        &mut self,
        changes: Vec<host::Change>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.stage_changes(changes, None, cx) {
            Ok(staged) => {
                self.apply_changes(staged, window, cx);
                true
            }
            Err(error) => {
                let text = format!("Edits were not applied. {error:#}");
                if error.is::<readonly::Refused>() {
                    self.message("warn", text, cx);
                } else {
                    self.log(text);
                }
                false
            }
        }
    }

    pub(super) fn resource_edit(
        &mut self,
        snapshots: Vec<Snapshot>,
        operations: Vec<Operation>,
        changes: Vec<host::Change>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(self.trust.trusted, "Restricted workspace");
        let plan = Plan::prepare(&self.workspace.project, &snapshots, &operations)?;
        for snapshot in &snapshots {
            if snapshot.directory.is_some() {
                self.check_entry(&snapshot.path, false)?;
                // A folder can move an open document without a corresponding
                // text edit. Don't remap a view during an uncommitted input.
                for (ix, tab) in self.tabs.iter().enumerate() {
                    if let Tab::Doc(doc) = tab
                        && doc
                            .path
                            .as_ref()
                            .is_some_and(|p| p.starts_with(&snapshot.path))
                    {
                        let input = doc.editor.read(cx);
                        ensure!(
                            !self.detached_unsynced(ix, cx)
                                && !input.is_composing()
                                && input.value() == doc.text,
                            "A document in the folder is changing"
                        );
                    }
                }
            } else if plan.directories.contains(&snapshot.path) {
                self.check_move_destination(&snapshot.path)?;
            }
            ensure!(
                self.notebook_index(&snapshot.path).is_none(),
                "Notebook is open"
            );
            match (self.index(&snapshot.path), snapshot.version) {
                (None, None) => {}
                (Some(ix), Some(version))
                    if matches!(&self.tabs[ix], Tab::Doc(doc)
                    if doc.version == version && !self.detached_unsynced(ix, cx) && doc.editor.read(cx).value() == doc.text && !doc.editor.read(cx).is_composing() && (!doc.dirty() || !plan.deleted.contains(&snapshot.path))) =>
                    {}
                _ => anyhow::bail!("A document changed or would lose unsaved edits"),
            }
        }
        let mut staged = self.stage_changes(changes, Some(&plan), cx)?;
        let history = self.plan_resource_history(&plan);
        let discarded = plan.commit()?;
        self.finish_resource_history(history);
        for (change, saved) in &mut staged {
            if let Some(file) = saved
                && file.stamp.is_none()
            {
                file.stamp = document::Stamp::read(&change.path);
            }
        }
        let mut events = Vec::new();
        for op in operations {
            match op {
                Operation::Rename { path, new_path } => {
                    self.remap_entry(&path, Some(&new_path), window, cx);
                    events.push(json!({"type":"fileOperation","operation":"rename","path":path,"newPath":new_path}));
                }
                Operation::Delete { path, replaced } => {
                    self.remap_entry(&path, None, window, cx);
                    if !replaced {
                        events
                            .push(json!({"type":"fileOperation","operation":"delete","path":path}));
                    }
                }
                Operation::Create { path, .. } => {
                    events.push(json!({"type":"fileOperation","operation":"create","path":path}));
                }
            }
        }
        self.apply_changes(staged, window, cx);
        for event in events {
            self.send(event);
        }
        for backup in discarded {
            cx.spawn(async move |this, cx| {
                let path = backup.path.clone();
                if let Err(err) = cx.background_spawn(async move { backup.trash() }).await {
                    let _ = this.update(cx, |app, cx| {
                        app.message(
                            "warn",
                            format!("Saved a recovery copy at {}. {err}", path.display()),
                            cx,
                        )
                    });
                }
            })
            .detach();
        }
        self.workspace.refresh();
        self.refresh_git(cx);
        cx.notify();
        Ok(())
    }

    pub(super) fn stage_changes(
        &self,
        changes: Vec<host::Change>,
        plan: Option<&Plan>,
        cx: &App,
    ) -> anyhow::Result<Vec<(host::Change, Option<document::FileContents>)>> {
        const CHANGED: &str = "A document changed";
        let mut staged = Vec::new();
        let mut paths = HashSet::new();
        for change in changes {
            if change.text.contains('\0')
                || change.text.len() > 16 * 1024 * 1024
                || self.notebook_index(&change.path).is_some()
                || !paths.insert(change.path.clone())
            {
                anyhow::bail!(CHANGED);
            }
            let origin = match plan {
                None => None,
                Some(plan) if plan.directories.contains(&change.path) => anyhow::bail!(CHANGED),
                Some(plan) => Some(plan.files.get(&change.path).context(CHANGED)?),
            };
            let path = match origin {
                Some(Origin::Existing(path)) => path,
                _ => &change.path,
            };
            // A new file in a read-only location can still get its contents.
            if !matches!(origin, Some(Origin::Created(_))) && self.readonly_reason(path).is_some() {
                return Err(readonly::Refused(name(path)).into());
            }
            let index = if matches!(origin, Some(Origin::Created(_))) {
                None
            } else {
                self.text_view_index(path, change.tab_id.as_deref())
                    .and_then(|ix| self.model_index(ix))
            };
            // A stale view is not an unopened file. Reject the complete batch.
            if change.tab_id.is_some() && index.is_none() {
                anyhow::bail!(CHANGED);
            }
            let saved = match (index, change.version, &change.original) {
                (Some(ix), Some(version), None)
                    if self.tabs[ix].doc().is_some_and(|d| {
                        d.version == version
                            && d.editor.read(cx).value() == d.text
                            && d.editor.read(cx).is_editable()
                            && !d.editor.read(cx).is_composing()
                    }) =>
                {
                    None
                }
                (None, None, Some(raw)) => {
                    // Use the source path for renames. Never let the host choose
                    // a decoder that would reinterpret a stale disk snapshot.
                    let fallback = self.settings.default_encoding(Some(path)).encoding;
                    let file = if let Some(Origin::Created(bytes)) = origin {
                        let (text, encoding) = document::decode_as(bytes.clone(), None, fallback)?;
                        document::FileContents::from_disk(text, encoding, None)
                    } else {
                        if workspace::canonicalize(path).as_ref().ok() != Some(path) {
                            anyhow::bail!(CHANGED);
                        }
                        document::read_as(path, None, fallback)?
                    };
                    if !file.matches_original(raw, change.encoding) {
                        anyhow::bail!(CHANGED);
                    }
                    let output = document::serialized(
                        &change.text.replace("\r\n", "\n"),
                        &file,
                        change.crlf.unwrap_or(file.crlf),
                        file.format(),
                    );
                    document::checked_bytes(&output, file.format())?;
                    Some(file)
                }
                _ => anyhow::bail!(CHANGED),
            };
            // The caret can move after the host computed the edit but before
            // this event reaches GPUI. Never restore a stale selection.
            if let Some(selection) = &change.selection
                && !self
                    .text_view_index(path, change.tab_id.as_deref())
                    .filter(|&ix| change.tab_id.is_some() || ix == self.active)
                    .and_then(|ix| self.tabs[ix].editor())
                    .is_some_and(|editor| {
                        document::selections(editor.read(cx)).0 == selection.before
                    })
            {
                anyhow::bail!(CHANGED);
            }
            staged.push((change, saved));
        }
        Ok(staged)
    }

    pub(super) fn apply_changes(
        &mut self,
        staged: Vec<(host::Change, Option<document::FileContents>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for (
            host::Change {
                tab_id,
                path,
                text,
                crlf,
                selection,
                tabstops,
                spans,
                format,
                ..
            },
            saved,
        ) in staged
        {
            let view = match saved {
                Some(file) => self.add_doc(Some(path), file, window, cx),
                None => self.text_view_index(&path, tab_id.as_deref()).unwrap(),
            };
            let ix = self.model_index(view).unwrap();
            let text = text.replace("\r\n", "\n");
            if let Some(crlf) = crlf
                && self.tabs[ix].doc().unwrap().text.as_ref() == text
            {
                self.change_eol(ix, crlf, window, cx);
                if tabstops.is_empty() && selection.is_none() {
                    continue;
                }
            }
            // Every version and disk snapshot has passed preflight. Only
            // the focused text editor should start navigating placeholders.
            if view == self.active && !tabstops.is_empty() && matches!(self.tabs[ix], Tab::Doc(_)) {
                self.insert_suggestion_eol(text, None, tabstops, crlf, window, cx);
                continue;
            }
            let doc = self.tabs[ix].doc_mut().unwrap();
            doc.snippet = None;
            if doc.text.as_ref() != text {
                let keep = format.map(|_| tracked::Keep::Cursor);
                self.edit_for_extension(ix, &text, &spans, keep, window, cx);
            }
            let after = selection.and_then(|selection| selection.after);
            if let Some((a, b)) = after.filter(|_| view == ix) {
                self.set_selection(ix, a, b, cx);
            }
            self.changed_with_eol(ix, crlf, window, cx);
            if let Some((a, b)) = after.filter(|_| view != ix) {
                self.set_selection(view, a, b, cx);
            }
            if format == Some(host::Format::Reveal)
                && view == self.active
                && let Some(editor) = self.tabs[view].editor()
            {
                editor.update(cx, scrolling::center);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_range_after_emoji_uses_editor_columns() {
        let lookup: Lookup = serde_json::from_value(json!({
            "feature":"hover","version":1,"path":"/tmp/program","debugContext":"session:1",
            "range":{"start":{"line":0,"character":3},"end":{"line":0,"character":8}},
            "markdown":"count = 7"
        }))
        .unwrap();
        assert_eq!(lookup.debug_context.as_deref(), Some("session:1"));
        let text = Rope::from("😀 count");
        let range = hover_result(&text, lookup).unwrap().range.unwrap();
        assert_eq!(range.start.character, 2);
        assert_eq!(range.end.character, 7);
        assert_eq!(text.position_to_offset(&range.start), "😀 ".len());
        assert_eq!(text.position_to_offset(&range.end), text.len());
    }

    #[test]
    fn lookup_uses_target_selection_and_decodes_local_file_urls() {
        let full = json!({"start":{"line":0,"character":0},"end":{"line":0,"character":7}});
        let path = std::env::temp_dir().join("target #1.txt");
        let uri = url::Url::from_file_path(&path).unwrap();
        let selection = json!({"start":{"line":0,"character":3},"end":{"line":0,"character":6}});
        let event: host::Event = serde_json::from_value(json!({
            "type":"lookup","feature":"definition","version":1,"path":"/tmp/a",
            "links":[{"targetUri":uri.as_str(),"targetRange":full,
                      "targetSelectionRange":selection},
                     {"targetUri":"https://example.com/a","targetRange":full,
                      "targetSelectionRange":selection}]
        }))
        .unwrap();
        let host::Event::Lookup(result) = event else {
            panic!()
        };
        let targets: Vec<_> = result.links.into_iter().filter_map(target).collect();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].path, path);
        assert_eq!(targets[0].start.character, 3);
        assert_eq!(targets[0].end.character, 6);
    }
}
