//! A CustomTextEditorProvider renders the same GPUI document through a webview.
//! A CustomEditorProvider owns its separate model and receives save/history RPCs.
use super::*;
use crate::workbench::file_dialogs::{Ask, Kind};
use gpui::{Div, div, px};
use gpui_kit::component::input::{Editor, Redo, Undo};

pub(super) mod awaited;
mod choice;
pub(super) mod compared;
mod shared;

pub(super) struct CustomEditor {
    pub pane: WebPane,
    pub path: PathBuf,
    pub document: Option<Box<Document>>,
    /// The editor of the text while another tab has it.
    pub owner: Option<Entity<EditorState>>,
    /// The extension can only have one page for the file.
    pub single: bool,
    pub navigation: Option<custom_navigation::Navigation>,
    pub dirty: bool,
    pub revision: u64,
    pub backed_up: bool,
}

pub(super) fn configure(pane: &WebPane) {
    #[cfg(target_os = "macos")]
    {
        pane.panel.reserve::<Cmd>();
        pane.panel.reserve::<Undo>();
        pane.panel.reserve::<Redo>();
    }
    #[cfg(windows)]
    pane.panel.reserve_history();
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = pane;
}

impl Tab {
    pub(super) fn path(&self) -> Option<&Path> {
        match self {
            Self::Custom(editor) => editor.file(),
            Self::Linked(view) => view.path.as_deref(),
            Self::Unopened(page) => Some(&page.path),
            Self::Image(page) => Some(&page.path),
            _ => self.doc()?.path.as_deref(),
        }
    }

    pub(super) fn doc_mut(&mut self) -> Option<&mut Document> {
        match self {
            Self::Doc(doc) => Some(doc),
            Self::Custom(editor) => editor.document.as_deref_mut(),
            _ => None,
        }
    }

    pub(super) fn pane(&self) -> Option<&WebPane> {
        match self {
            Self::Web(pane) => Some(pane),
            Self::Custom(editor) => Some(&editor.pane),
            _ => None,
        }
    }

    pub(super) fn pane_mut(&mut self) -> Option<&mut WebPane> {
        match self {
            Self::Web(pane) => Some(pane),
            Self::Custom(editor) => Some(&mut editor.pane),
            _ => None,
        }
    }

    pub(super) fn binary(&self) -> Option<&CustomEditor> {
        if let Self::Custom(editor) = self
            && editor.document.is_none()
            && editor.owner.is_none()
        {
            return Some(editor);
        }
        None
    }
}

impl CustomEditor {
    /// The file of the page. New documents and those of other file systems
    /// have an address instead.
    pub(super) fn file(&self) -> Option<&Path> {
        Some(self.path.as_path()).filter(|path| document::scheme(path).is_none())
    }

    /// A new document has to get a place before it can be saved.
    pub(super) fn is_untitled(&self) -> bool {
        document::scheme(&self.path) == Some("untitled")
    }

    pub(super) fn view(&self, page: Div, cx: &mut Context<Workbench>) -> Div {
        let surface = div()
            .flex_1()
            .min_h_0()
            .size_full()
            .key_context("CustomEditor")
            .child(page);
        if let Some(doc) = &self.document {
            // Keep the editor's GPUI dispatch node mounted. Replaying its actual
            // history preserves a single undo stack across Reopen Editor With.
            let undo = doc.editor.focus_handle(cx);
            let redo = undo.clone();
            div()
                .relative()
                .flex()
                .flex_1()
                .min_h_0()
                .size_full()
                .child(
                    div()
                        .absolute()
                        .size(px(1.))
                        .overflow_hidden()
                        .child(Editor::new(&doc.editor).size_full()),
                )
                .child(
                    surface
                        .on_action(move |action: &Undo, w, cx| undo.dispatch_action(action, w, cx))
                        .on_action(move |action: &Redo, w, cx| redo.dispatch_action(action, w, cx)),
                )
        } else {
            surface
                .on_action(cx.listener(|this, _: &Undo, _, _| {
                    this.binary_action(this.active, "undo", false)
                }))
                .on_action(cx.listener(|this, _: &Redo, _, _| {
                    this.binary_action(this.active, "redo", false)
                }))
        }
    }
}

impl Workbench {
    pub(super) fn checkpoint_custom(
        &mut self,
        id: &str,
        revision: u64,
        draft: host::CustomDraft,
    ) -> anyhow::Result<bool> {
        let Some(ix) = self.panel_index(id) else {
            return Ok(false);
        };
        let trusted = self.is_trusted();
        let Some(store) = &self.session else {
            return Ok(false);
        };
        let Tab::Custom(editor) = &mut self.tabs[ix] else {
            return Ok(false);
        };
        if !trusted
            || !editor.dirty
            || editor.document.is_some()
            || editor.revision != revision
            || editor.path != draft.path
            || editor.pane.view_type.as_deref() != Some(&draft.view_type)
            || self.workspace.project.folder(&draft.path).is_none()
            || !self.extensions.iter().any(|ext| ext.id == draft.extension)
        {
            return Ok(false);
        }
        let schemes = &self.workspace.schemes;
        schemes.during(|| store.update_custom(&[], Some(draft)))?;
        for other in 0..self.tabs.len() {
            if self.looks_same(ix, other)
                && let Tab::Custom(page) = &mut self.tabs[other]
            {
                page.backed_up = true;
            }
        }
        Ok(true)
    }

    /// Tell the extensions what was not saved in their editors the last time.
    /// They keep copies of changes from then on.
    pub(super) fn recover_custom(&mut self, cx: &mut Context<Self>) {
        self.send_drafts(cx);
        self.ask_after_drafts();
    }

    fn send_drafts(&mut self, cx: &mut Context<Self>) {
        let Some(store) = self.session.as_ref().filter(|_| self.is_trusted()) else {
            return;
        };
        match self.workspace.schemes.during(|| store.custom_drafts()) {
            Ok(mut drafts) => {
                drafts.retain(|draft| self.workspace.project.folder(&draft.path).is_some());
                // Each of them opens where its editor was.
                let drafts = drafts.into_iter().map(|draft| {
                    let mut item = json!(draft);
                    item["replaces"] = json!(self.awaits_draft(&draft));
                    item
                });
                let drafts: Vec<_> = drafts.collect();
                self.send(json!({"type":"customRecovery","drafts":drafts}));
            }
            Err(e) => self.message("warn", format!("Custom editor recovery disabled. {e}"), cx),
        }
    }

    pub(super) fn choose_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.choose_compared_editor(w, cx) {
            return;
        }
        let path = match self.tabs.get(self.active) {
            Some(Tab::Notebook(book)) => book.path.as_deref(),
            _ => self.text_key(self.active),
        };
        if let Some(path) = path
            && self.host.is_some()
            && !self.groups.is_inner(self.active)
        {
            let mut event = json!({"type":"openEditor", "path":path,"pick":true});
            if matches!(self.tabs[self.active], Tab::Image(_)) {
                event["readError"] = media::SHOWN.into();
            }
            self.send(event);
        } else {
            self.message(
                "info",
                "Open a file and load a custom editor extension first.",
                cx,
            );
        }
    }

    // Linux has no pages, so nobody gets to the end of this there.
    #[cfg_attr(
        not(any(target_os = "macos", windows)),
        allow(unreachable_code, unused_mut, unused_variables)
    )]
    pub(super) fn attach_custom(
        &mut self,
        pane: WebPane,
        custom: host::Custom,
        placement: host::Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(place) = &custom.compared {
            configure(&pane);
            let page = self.new_custom_page(pane, &custom);
            return self.attach_compared(page, &custom, place, window, cx);
        }
        let path = custom.path.clone();
        // Only the window knows where a file without a text was to open.
        let wanted = self.asked_placement(&path);
        let wanted = wanted.filter(|_| custom.auto && custom.replaces.is_none());
        let placement = wanted.unwrap_or(placement);
        let text = self
            .key_index(&path)
            .filter(|&ix| self.tabs[ix].doc().is_some());
        let place = match &custom.replaces {
            Some(id) => self.tabs.iter().position(|tab| &tab.tab_id() == id),
            None => self.replaced_by(&path, custom.auto, &placement),
        };
        let lost = |ix: usize| self.tabs[ix].dirty() && self.sibling_view(ix).is_none();
        if (!custom.binary && text.is_none())
            || (custom.replaces.is_some() || custom.auto && text.is_some()) && place.is_none()
            || (custom.reopen.is_some() && custom.binary && self.index(&path).is_some())
            || (custom.binary && place.is_some_and(lost))
        {
            self.send(json!({"type":"dispose","id":pane.id}));
            return;
        }
        self.unopened_answered(&path);
        let group = self.group_for(&placement);
        let image = self
            .image_index(&path)
            .filter(|&ix| placement.column.is_none() || self.groups.group_of(ix) == group);
        // Tabs of the last session get their pages wherever the user is.
        let waits = custom.replaces.as_ref();
        let waits = waits.is_some_and(|tab| self.awaited.has(tab));
        let types_here = self.types_in_editors(window, cx);
        let stays = custom.auto && text.is_some() || custom.replaces.is_some();
        let foreground = !stays || place == Some(self.active) || image == Some(self.active);
        configure(&pane);
        let mut page = self.new_custom_page(pane, &custom);
        if !custom.binary
            && let Some(doc) = text.and_then(|ix| self.tabs[ix].doc())
        {
            page.owner = Some(doc.editor.clone());
            page.follow(doc);
        }
        let index = match place {
            Some(ix) => {
                if !waits {
                    self.groups.keep(ix);
                }
                self.replace_with_page(ix, page, window, cx);
                ix
            }
            None => {
                self.tabs.push(Tab::Custom(Box::new(page)));
                self.tabs.len() - 1
            }
        };
        if waits {
            self.sync_panels();
            self.sync_tabs();
            if index == self.active {
                self.title(window);
                if types_here {
                    self.focus_editor(window, cx);
                }
            }
        } else if foreground {
            let index = self.place_tab(index, placement, window, cx);
            if let Some(slot) = custom.reopen {
                self.place_reopened(index, slot);
            }
        } else {
            self.sync_panels();
            self.sync_tabs();
        }
        if image.is_some() {
            self.image_replaced(&path, window, cx);
        }
    }

    fn new_custom_page(&self, pane: WebPane, custom: &host::Custom) -> CustomEditor {
        let mut page = CustomEditor {
            pane,
            path: custom.path.clone(),
            document: None,
            owner: None,
            single: custom.single,
            navigation: None,
            dirty: custom.restored || custom.dirty,
            revision: 0,
            backed_up: custom.restored,
        };
        if custom.binary {
            let twin = self.tabs.iter().filter_map(Tab::binary);
            let mut twin = twin.filter(|other| other.path == custom.path);
            if let Some(twin) = twin.find(|other| other.pane.view_type == page.pane.view_type) {
                (page.dirty, page.revision) = (twin.dirty, twin.revision);
                page.backed_up = twin.backed_up;
            }
        }
        page
    }

    fn replace_with_page(
        &mut self,
        ix: usize,
        mut page: CustomEditor,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let binary = page.owner.is_none();
        if binary
            && self.tabs[ix].doc().is_some()
            && let Some(other) = self.sibling_view(ix)
        {
            self.promote_linked(other, window, cx);
        }
        self.page_to_text(ix, window, cx);
        match &mut self.tabs[ix] {
            Tab::Doc(doc) if binary => {
                let key = doc.key().map(Path::to_owned);
                self.send(json!({"type":"close","path":key}));
                self.tabs[ix] = Tab::Custom(Box::new(page));
            }
            Tab::Doc(_) => {
                page.owner = None;
                let old = std::mem::replace(&mut self.tabs[ix], Tab::Custom(Box::new(page)));
                if let (Tab::Doc(doc), Tab::Custom(page)) = (old, &mut self.tabs[ix]) {
                    page.document = Some(doc);
                }
            }
            tab => *tab = Tab::Custom(Box::new(page)),
        }
    }

    /// Show the text in place of a page. A document of an extension closes.
    pub(super) fn detach_custom(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs[ix].binary().is_some() {
            // Detaching a host-owned panel is an editor replacement.
            let next = self.discard_tab(ix, window, cx);
            self.activate(next, window, cx);
        } else if matches!(self.tabs[ix], Tab::Custom(_)) {
            self.page_to_text(ix, window, cx);
            if self.active == ix {
                self.activate(ix, window, cx);
            } else {
                self.sync_tabs();
            }
        }
    }

    pub(super) fn prompt_binary_save_as(
        &self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(editor) = self.tabs[ix].binary() else {
            return;
        };
        let id = editor.pane.id.clone();
        let folder = editor.file().and_then(Path::parent);
        let folder = folder.map_or_else(|| self.file_folder(), Path::to_owned);
        let ask = Ask::new(Kind::Save, folder)
            .title("Save As")
            .name(&name(&editor.path))
            .there();
        let prompt = self.ask_path(ask, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(path) = prompt.await {
                let _ = this.update(cx, |app, cx| {
                    if let Some(ix) = app.panel_index(&id)
                        && let Err(e) = app.save_binary_as(ix, path, false)
                    {
                        app.message("error", e.to_string(), cx);
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn save_binary_as(
        &self,
        ix: usize,
        destination: PathBuf,
        close: bool,
    ) -> anyhow::Result<()> {
        let (_, mut action) = self.binary_save_as_action(ix, destination)?;
        action["close"] = close.into();
        self.send(action);
        Ok(())
    }

    pub(super) fn binary_save_as_action(
        &self,
        ix: usize,
        destination: PathBuf,
    ) -> anyhow::Result<(PathBuf, Value)> {
        use anyhow::{Context as _, ensure};
        let editor = self.tabs[ix]
            .binary()
            .context("The binary editor was closed")?;
        let (target, existing) = match crate::remote::is(&destination) {
            // The dialog has asked already whether it may replace a file.
            true => (destination, true),
            false => {
                let folder = destination.parent().context("Invalid destination")?;
                let target = workspace::canonicalize(folder)?
                    .join(destination.file_name().context("Enter a file name")?);
                match target.try_exists()? {
                    true => {
                        let is_file = std::fs::symlink_metadata(&target)?.is_file();
                        ensure!(is_file, "Select a regular file");
                        (workspace::canonicalize(target)?, true)
                    }
                    false => (target, false),
                }
            }
        };
        if target == editor.path {
            return Ok((
                target,
                json!({"type":"customAction","id":editor.pane.id,"action":"save","close":false}),
            ));
        }
        ensure!(
            self.index(&target).is_none() && self.notebook_index(&target).is_none(),
            "The destination is open in another tab"
        );
        let action = json!({"type":"customAction", "id":editor.pane.id, "action":"saveAs",
            "revision":editor.revision, "destination":target, "overwrite":existing});
        Ok((target, action))
    }

    pub(super) fn binary_action(&self, ix: usize, action: &str, close: bool) {
        if let Some(editor) = self.tabs.get(ix).and_then(Tab::binary) {
            self.send(
                json!({"type":"customAction","id":editor.pane.id, "action":action, "close":close}),
            );
        }
    }
}
