//! Serve GPUI's hover and definition hooks using the same Code - OSS providers
//! as the command palette. All positions on the host boundary count UTF-16.
use super::*;
use anyhow::{Context as _, Result, ensure};
use gpui::{App, EntityId, WeakEntity};
use gpui_kit::component::input::{DefinitionProvider, Rope};
use host::Lookup;
use lsp_types::LocationLink;
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};
use workspace::resource::{Operation, Origin, Plan, Snapshot};

#[derive(Default)]
pub(super) struct Language {
    sequence: u64,
    /// Who waits for the answers.
    pending: HashMap<u64, async_channel::Sender<Lookup>>,
}

impl Language {
    pub fn next_id(&mut self) -> u64 {
        self.sequence += 1;
        self.sequence
    }
}

#[derive(Clone)]
struct Provider {
    owner: WeakEntity<Workbench>,
    editor: EntityId,
}

impl Provider {
    fn lookup(&self, position: Pos, cx: &mut App) -> Task<Option<Lookup>> {
        let this = self.clone();
        // The editor can ask while Workbench is borrowed.
        cx.spawn(async move |cx| {
            let ask = |wb: &mut Workbench, cx: &mut Context<_>| {
                wb.ask_language("definition", this.editor, position, cx)
            };
            let response = this.owner.update(cx, ask).ok()??;
            response.recv().await.ok()
        })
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
        let task = self.lookup(Pos::at(text, offset), cx);
        cx.spawn(async move |_| Ok(task.await.map(|r| r.links).unwrap_or_default()))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Target {
    pub path: PathBuf,
    pub start: Pos,
    pub end: Pos,
}

pub(super) fn target(link: LocationLink) -> Option<Target> {
    let path = texts::key_of(&link.target_uri)?;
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
    pub(super) fn attach_language(&self, editor: &Entity<EditorState>, cx: &mut Context<Self>) {
        let owner = cx.weak_entity();
        let follow = move |window: &mut Window, cx: &mut App| {
            let owner = owner.clone();
            window.defer(cx, move |window, cx| {
                let at = window.mouse_position();
                let _ = owner.update(cx, |wb, cx| wb.go_to_click(at, false, cx));
            });
        };
        self.attach_definitions(editor, follow, cx);
    }

    /// Underline names that lead somewhere, and follow them in this way.
    pub(super) fn attach_definitions(
        &self,
        editor: &Entity<EditorState>,
        follow: impl Fn(&mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let provider = Rc::new(Provider {
            owner: cx.weak_entity(),
            editor: editor.entity_id(),
        });
        editor.update(cx, |state, _| {
            let lsp = state.lsp_mut();
            lsp.definition_provider = Some(provider);
            // GPUI would follow the first link. Settings decide about them all.
            lsp.show_document = Some(Rc::new(move |_, window, cx| {
                follow(window, cx);
                true
            }));
        });
    }

    /// Ask about a place in the active editor or in another window.
    pub(super) fn ask_language(
        &mut self,
        feature: &str,
        editor: EntityId,
        position: Pos,
        cx: &App,
    ) -> Option<async_channel::Receiver<Lookup>> {
        let active = self.tabs.get(self.active).and_then(Tab::text);
        let active = active.filter(|doc| doc.editor.entity_id() == editor);
        let elsewhere = active.is_none();
        let doc = active.or_else(|| self.window_text(editor, cx))?;
        let mut event = json!({"type":"language","feature":feature,"path":doc.key()?,
            "version":doc.version,"position":position,"elsewhere":elsewhere});
        self.host.as_ref()?;
        let id = self.language.next_id();
        event["id"] = json!(id);
        let (tx, rx) = async_channel::bounded(1);
        self.language.pending.retain(|_, tx| !tx.is_closed());
        self.language.pending.insert(id, tx);
        self.send(event);
        Some(rx)
    }

    pub(super) fn language_command(&mut self, feature: &str, cx: &mut Context<Self>) {
        if let Some(doc) = self.tabs.get(self.active).and_then(Tab::text)
            && let Some(path) = doc.key()
            && self.host.is_some()
        {
            let (anchor, position) = doc.current_selection(cx);
            self.send(
                json!({"type":"language","feature":feature,"path":path,"version":doc.version,
                "position":position,"anchor":anchor}),
            );
        } else {
            self.message(
                "info",
                "Open a document and load a language extension first.",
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
        if let Some(id) = result.id {
            if let Some(tx) = self.language.pending.remove(&id) {
                if result.feature == "hover" {
                    // Only its text is shown.
                    self.release_hovers(id);
                }
                let doc = self.text_at(&result.path);
                if doc.is_some_and(|doc| doc.version == result.version) {
                    let _ = tx.try_send(result);
                }
            } else if result.feature == "hover" {
                let debug = result.debug_context.as_ref();
                let hovers = match debug.is_none_or(|ctx| self.debug.context.as_ref() == Some(ctx))
                {
                    true => result.hovers,
                    false => vec![],
                };
                self.hover_answer(id, hovers, true, cx);
            }
        } else {
            self.places_found(result, window, cx);
        }
    }

    pub(super) fn go_to_target(
        &mut self,
        target: &Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.reveal_compared(&target.path, target.start, cx) {
            return;
        }
        // The file that the user comes from stays open. The one that they
        // only look at makes room for the next.
        if self.active_key() != Some(target.path.as_path())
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
            && self.active_key() == Some(target.path.as_path())
        {
            self.jump(target.start, target.end, cx);
            self.reveal_moved(self.active, target.start, cx);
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
        ensure!(self.edits_files(), "Restricted workspace");
        let plan = Plan::prepare(&self.workspace.project, &snapshots, &operations)?;
        self.check_notebooks(&operations)?;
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
            if self.notebook_index(&snapshot.path).is_some() {
                continue;
            }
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
        let refilled = self.refilled_notebooks(&operations);
        for op in &operations {
            events.extend(self.follow_operation(op, &refilled, window, cx));
        }
        self.refill_notebooks(&refilled, window, cx);
        self.apply_with_files(staged, operations, &discarded, window, cx);
        self.finish_files(events, discarded, cx);
        Ok(())
    }

    /// Open editors go along with a file. Answers what extensions hear of it.
    pub(super) fn follow_operation(
        &mut self,
        op: &Operation,
        refilled: &[PathBuf],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Value> {
        let mut event = json!({"type":"fileOperation"});
        match op {
            Operation::Rename { path, new_path } => {
                self.remap_entry(path, Some(new_path), w, cx);
                event["operation"] = json!("rename");
                event["path"] = json!(path);
                event["newPath"] = json!(new_path);
            }
            Operation::Delete { path, replaced } => {
                if !refilled.contains(path) {
                    self.remap_entry(path, None, w, cx);
                }
                if *replaced {
                    return None;
                }
                event["operation"] = json!("delete");
                event["path"] = json!(path);
            }
            Operation::Create { path, .. } => {
                event["operation"] = json!("create");
                event["path"] = json!(path);
            }
        }
        Some(event)
    }

    /// Files changed on disk, and these are left over.
    pub(super) fn finish_files(
        &mut self,
        events: Vec<Value>,
        discarded: Vec<workspace::resource::Backup>,
        cx: &mut Context<Self>,
    ) {
        for event in explorer::by_extension::grouped(events) {
            self.send(event);
        }
        let trash = self.settings.get("files.enableTrash", "") != false;
        for backup in discarded {
            cx.spawn(async move |this, cx| {
                let path = backup.path.clone();
                let discard = async move { backup.discard(trash) };
                if let Err(err) = cx.background_spawn(discard).await {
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
                || change.text.len() > document::MOST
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
                    .and_then(|ix| self.text_index(ix))
            };
            let open = index.and_then(|ix| match &self.tabs[ix] {
                Tab::Notebook(_) => self.text_at(path),
                tab => tab.text(),
            });
            // A stale view is not an unopened file. Reject the complete batch.
            if change.tab_id.is_some() && index.is_none() {
                anyhow::bail!(CHANGED);
            }
            let saved = match (index, change.version, &change.original) {
                (Some(_), Some(version), None)
                    if open.is_some_and(|d| {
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
                    .and_then(|ix| self.tabs[ix].text_editor())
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
        let link = self.link_changes(&staged);
        for (change, saved) in self.join_cell_changes(staged, link, window, cx) {
            let key = change.path.clone();
            self.in_text_at(&key, |app| {
                app.apply_change(change, saved, link, window, cx)
            });
        }
    }

    fn apply_change(
        &mut self,
        change: host::Change,
        saved: Option<document::FileContents>,
        link: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host::Change {
            tab_id,
            path,
            text,
            crlf,
            selection,
            tabstops,
            spans,
            format,
            ..
        } = change;
        let view = match saved {
            Some(file) => self.add_doc(Some(path), file, window, cx),
            None => self.text_view_index(&path, tab_id.as_deref()).unwrap(),
        };
        let ix = self.text_index(view).unwrap();
        let text = text.replace("\r\n", "\n");
        // The notebook knows how the lines of its cells end.
        let crlf = crlf.filter(|_| !matches!(self.tabs[ix], Tab::Notebook(_)));
        if let Some(crlf) = crlf
            && self.tabs[ix].text().unwrap().text.as_ref() == text
        {
            self.change_eol(ix, crlf, window, cx);
            if tabstops.is_empty() && selection.is_none() {
                return;
            }
        }
        if link != 0
            && let Some(doc) = self.tabs[ix].doc_mut()
            && doc.text.as_ref() != text
        {
            doc.eol_history.link_step(link);
        }
        // Every version and disk snapshot has passed preflight. Only
        // the focused text editor should start navigating placeholders.
        if self.is_active(view) && !tabstops.is_empty() && self.tabs[ix].open_text().is_some() {
            self.insert_suggestion_eol(text, None, tabstops, crlf, window, cx);
            return;
        }
        let doc = self.tabs[ix].text_mut().unwrap();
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
            && self.is_active(view)
            && let Some(editor) = self.tabs[view].text_editor()
        {
            editor.update(cx, scrolling::center);
        }
    }

    /// Give a cell of a notebook another text.
    pub(super) fn edit_cell(
        &mut self,
        path: PathBuf,
        version: Option<u64>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let change = host::Change {
            path,
            version,
            original: None,
            encoding: Default::default(),
            text,
            crlf: None,
            tab_id: None,
            tabstops: Vec::new(),
            selection: None,
            spans: Vec::new(),
            format: None,
        };
        self.workspace_edit(vec![change], window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
                     {"targetUri":"memfs:/a%20b.txt","targetRange":full,
                      "targetSelectionRange":selection}]
        }))
        .unwrap();
        let host::Event::Lookup(result) = event else {
            panic!()
        };
        let targets: Vec<_> = result.links.into_iter().filter_map(target).collect();
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[1].path, Path::new("memfs:/a%20b.txt"));
        assert_eq!(targets[0].path, path);
        assert_eq!(targets[0].start.character, 3);
        assert_eq!(targets[0].end.character, 6);
    }
}
