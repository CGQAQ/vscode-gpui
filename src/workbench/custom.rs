//! A CustomTextEditorProvider renders the same GPUI document through a webview.
//! A CustomEditorProvider owns its separate model and receives save/history RPCs.
use super::*;
use crate::workbench::file_dialogs::{Ask, Kind};
use gpui::{Div, div, px};
use gpui_kit::component::input::{Editor, Redo, Undo};

pub(super) struct CustomEditor {
    pub pane: WebPane,
    pub path: PathBuf,
    pub document: Option<Box<Document>>,
    pub navigation: Option<custom_navigation::Navigation>,
    pub dirty: bool,
    pub revision: u64,
    pub backed_up: bool,
}

pub(super) fn configure(pane: &WebPane) {
    #[cfg(target_os = "macos")]
    {
        pane.panel.native().reserve_action::<Cmd>();
        pane.panel.native().reserve_action::<Undo>();
        pane.panel.native().reserve_action::<Redo>();
    }
    #[cfg(windows)]
    pane.panel.reserve_history();
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = pane;
}

impl Tab {
    pub(super) fn path(&self) -> Option<&Path> {
        match self {
            Self::Custom(editor) => Some(&editor.path),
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
        {
            return Some(editor);
        }
        None
    }
}

impl CustomEditor {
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
        let Some(store) = &self.session else {
            return Ok(false);
        };
        let Tab::Custom(editor) = &mut self.tabs[ix] else {
            return Ok(false);
        };
        if !self.trust.trusted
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
        store.update_custom(&[], Some(draft))?;
        editor.backed_up = true;
        Ok(true)
    }

    pub(super) fn choose_editor(&mut self, cx: &mut Context<Self>) {
        let path = match self.tabs.get(self.active) {
            Some(Tab::Notebook(book)) => book.path.as_deref(),
            tab => tab.and_then(Tab::path),
        };
        if let Some(path) = path
            && self.host.is_some()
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

    pub(super) fn attach_custom(
        &mut self,
        pane: WebPane,
        custom: host::Custom,
        placement: host::Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = custom.path;
        let ix = self.index(&path);
        if (custom.reopen.is_some() && custom.binary && ix.is_some())
            || (!custom.binary && ix.is_none())
            || ix.is_some_and(|i| {
                !matches!(self.tabs[i], Tab::Doc(_))
                    || self.detached_tab(i)
                    || self.sibling_view(i).is_some()
                    || (custom.binary && self.tabs[i].dirty())
            })
        {
            if ix.is_some_and(|ix| self.sibling_view(ix).is_some()) {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                let text = format!(
                    "{name} is open in more than one group. Close the other editors to change how it opens."
                );
                self.message("warn", text, cx);
            }
            self.send(json!({"type":"dispose","id":pane.id}));
            return;
        }
        // The page in place of a file gives way to an editor for it.
        let page = self.unopened_index(&path).filter(|_| ix.is_none());
        self.unopened_answered(&path);
        let index = ix.or(page).unwrap_or(self.tabs.len());
        self.groups.keep(index);
        let image = self.image_index(&path);
        let foreground =
            !custom.auto || ix.is_none() || self.active == index || image == Some(self.active);
        let mut document = None;
        if ix.is_some()
            && let Tab::Doc(doc) = self.tabs.remove(index)
        {
            if custom.binary {
                self.send(json!({"type":"close","path":path}));
            } else {
                document = Some(doc);
            }
        } else if page.is_some() {
            self.tabs.remove(index);
        }
        configure(&pane);
        let shown = path.clone();
        self.tabs.insert(
            index,
            Tab::Custom(Box::new(CustomEditor {
                pane,
                path,
                document,
                navigation: None,
                dirty: custom.restored,
                revision: 0,
                backed_up: custom.restored,
            })),
        );
        if foreground {
            let index = self.place_tab(index, placement, window, cx);
            if let Some(slot) = custom.reopen {
                self.place_reopened(index, slot);
            }
        } else {
            self.sync_panels();
            self.sync_tabs();
        }
        if image.is_some() {
            self.image_replaced(&shown, window, cx);
        }
    }

    pub(super) fn detach_custom(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Tab::Custom(editor) = &mut self.tabs[ix] {
            let id = editor.pane.id.clone();
            if let Some(doc) = editor.document.take() {
                self.tabs[ix] = Tab::Doc(doc);
                if self.active == ix {
                    self.activate(ix, window, cx);
                } else {
                    self.sync_tabs();
                }
            } else {
                // Detaching a host-owned panel is an editor replacement.
                let next = self.discard_tab(ix, window, cx);
                self.activate(next, window, cx);
                return;
            }
            self.send(json!({"type":"dispose","id":id}));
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
        let folder = editor.path.parent().unwrap_or(&self.workspace.root);
        let ask = Ask::new(Kind::Save, folder.to_owned())
            .title("Save As")
            .name(&name(&editor.path));
        let prompt = self.ask_path(ask, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(path) = prompt.await {
                let _ = this.update(cx, |app, cx| {
                    if let Some(ix) = app.panel_index(&id)
                        && let Err(e) = app.save_binary_as(ix, path)
                    {
                        app.message("error", e.to_string(), cx);
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn save_binary_as(&self, ix: usize, destination: PathBuf) -> anyhow::Result<()> {
        let (_, action) = self.binary_save_as_action(ix, destination)?;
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
        let target = workspace::canonicalize(destination.parent().context("Invalid destination")?)?
            .join(destination.file_name().context("Enter a file name")?);
        let existing = target.try_exists()?;
        if existing {
            ensure!(
                std::fs::symlink_metadata(&target)?.is_file(),
                "Select a regular file"
            );
        }
        let target = if existing {
            workspace::canonicalize(target)?
        } else {
            target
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
