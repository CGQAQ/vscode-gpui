//! A routed request can only reveal or open regular local text files in
//! this window. It cannot run startup actions or supply extension arguments.
use super::*;
use crate::cli::{
    StartupEditor,
    routing::{Call, Registration, Reply},
};
use anyhow::{Result, ensure};

#[cfg(feature = "smoke")]
pub(super) mod probe;

#[derive(Default)]
pub(super) struct State {
    endpoint: Option<Registration>,
    pending: Vec<(wait::Target, Reply)>,
    polling: bool,
    pub(super) closing: bool,
}

impl State {
    pub(super) fn sync(&mut self, tabs: &[Tab]) {
        let mut keep = Vec::new();
        for (mut target, reply) in self.pending.drain(..) {
            if reply.cancelled() {
                continue;
            }
            if target.closed(tabs) {
                reply.complete();
            } else {
                keep.push((target, reply));
            }
        }
        self.pending = keep;
    }

    pub(super) fn finish(&mut self) {
        self.closing = true;
        self.endpoint = None;
        for (_, reply) in self.pending.drain(..) {
            reply.complete();
        }
    }
}

impl Workbench {
    pub(super) fn start_routing(&mut self, cx: &mut Context<Self>) {
        #[cfg(feature = "smoke")]
        if services::smoke_test() && std::env::var_os("CODE_GPUI_ROUTING_PROBE").is_none() {
            return;
        }
        self.routes.endpoint = None;
        let revision = self.folder_changes.revision;
        let (endpoint, incoming) =
            match Registration::bind(&self.workspace.project, self.disable_extensions) {
                Ok(pair) => pair,
                Err(e) => {
                    self.log(format!("CLI window routing disabled. {e}"));
                    return;
                }
            };
        self.routes.endpoint = Some(endpoint);
        cx.spawn(async move |this, cx| {
            while let Ok(call) = incoming.recv().await {
                if this
                    .update_here(cx, |app, w, cx| {
                        // An old channel can drain after a folder change. The
                        // sender must receive failure, never a different editor.
                        if revision == app.folder_changes.revision && app.routes.endpoint.is_some()
                        {
                            let _ = app.accept_files(call, w, cx);
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn check_recipient(&self) -> Result<()> {
        self.check_folder_change()?;
        ensure!(self.trust_lasts()?, "Workspace trust changed");
        if !self.disable_extensions {
            ensure!(
                !self.gallery.review_profile
                    && self.gallery.installing.is_none()
                    && self.gallery.pending_install.is_none(),
                "Extension review pending"
            );
            self.gallery.profile.check_window(
                &self.workspace.project.profile()?,
                &self.installed,
                &self.gallery.disabled,
            )?;
        }
        Ok(())
    }

    fn accept_files(&mut self, call: Call, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        self.check_recipient()?;
        ensure!(
            !self.routes.closing
                && !self.folder_changes.pending
                && !self.changing_files()
                && self
                    .tabs
                    .get(self.active)
                    .and_then(Tab::editor)
                    .is_none_or(|input| !input.read(cx).is_composing())
                && self.picker.is_none()
                && self.search.review.is_none()
                && self.extension_paths.is_empty()
                && self.routes.pending.len() < 32,
            "Window is unavailable"
        );
        let mut editors = Vec::new();
        let mut contents = BTreeMap::new();
        let files = call.targets(&self.workspace.project, self.disable_extensions)?;
        for file in files {
            let path = &file.path;
            ensure!(
                !path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("code-workspace")
                        || ext.eq_ignore_ascii_case("code-search"))
                    && self.notebook_index(path).is_none()
                    && self.search_file_index(path).is_none(),
                "Expected a local text editor"
            );
            if let Some(ix) = self.index(path) {
                ensure!(
                    matches!(&self.tabs[ix], Tab::Doc(doc)
                    if !self.detached_tab(ix) && self.merge_for(doc).is_none() &&
                        !doc.editor.read(cx).is_composing()),
                    "Unsupported editor"
                );
            } else if !contents.contains_key(path) {
                let fallback = self.settings.default_encoding(Some(path)).encoding;
                let text = document::read_routed(path, fallback)?;
                contents.insert(path.clone(), text);
            }
            editors.push(StartupEditor::File(path.clone(), file.position));
        }
        // Preflight the complete batch before any editor or selection changes.
        // No asynchronous provider can claim the source between here and open.
        self.check_recipient()?;
        for file in files {
            file.current()?;
        }
        let (reply, wait) = call.claim()?;
        crate::workbench::front::bring_app(w, cx);
        for editor in &editors {
            let StartupEditor::File(path, position) = editor else {
                unreachable!()
            };
            let ix = if let Some(text) = contents.remove(path) {
                self.add_doc(Some(path.clone()), text, w, cx)
            } else {
                self.index(path).expect("preflighted editor")
            };
            self.keep_preview(ix, cx);
            self.activate(ix, w, cx);
            if let Some(point) = position {
                self.set_selection(self.active, *point, *point, cx);
            }
        }
        if wait {
            let mut target = wait::Target::new(&editors);
            let closed = target.closed(&self.tabs);
            ensure!(target.ready() && !closed, "Editor failed to attach");
            self.routes.pending.push((target, reply));
            if !self.routes.polling {
                self.routes.polling = true;
                // A cancelled launcher has no authority to close editors.
                // Reclaim abandoned reply handles even in an idle workbench.
                cx.spawn(async |this, cx| {
                    loop {
                        cx.background_executor().timer(Duration::from_secs(2)).await;
                        if !matches!(
                            this.update(cx, |app, _| {
                                app.routes.pending.retain(|(_, reply)| !reply.cancelled());
                                app.routes.polling = !app.routes.pending.is_empty();
                                app.routes.polling
                            }),
                            Ok(true)
                        ) {
                            break;
                        }
                    }
                })
                .detach();
            }
        } else {
            reply.complete();
        }
        Ok(())
    }
}
