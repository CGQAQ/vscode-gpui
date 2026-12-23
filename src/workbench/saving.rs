//! One versioned save per file. Only edits carrying the current save session
//! can advance its version. Ordinary typing cancels the save instead.
use super::*;
use settings::Settings;
mod workspace_save;

#[derive(Default)]
pub(super) struct Saves {
    #[cfg(feature = "smoke")]
    pub(super) destinations: VecDeque<Option<PathBuf>>,
    next: u64,
    pending: BTreeMap<PathBuf, Pending>,
    delays: BTreeMap<PathBuf, Task<()>>,
    applying: bool,
    review: BTreeMap<PathBuf, u64>,
    auto_override: Option<bool>,
}

struct Pending {
    session: u64,
    version: u64,
    reason: Reason,
    _timeout: Task<()>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Reason {
    Manual,
    Close,
    Extension(u64),
    Delay,
    Blur,
    Window,
}

impl Reason {
    fn name(self) -> &'static str {
        match self {
            Self::Delay => "afterDelay",
            Self::Blur => "focusChange",
            Self::Window => "windowChange",
            _ => "manual",
        }
    }
}

impl Workbench {
    pub(super) fn reload_settings(&mut self, cx: &mut Context<Self>) {
        self.settings = Default::default();
        match Settings::load(&self.workspace.project, self.trust.trusted) {
            Ok(settings) => self.settings = settings,
            Err(e) => self.message("warn", format!("Settings ignored. {e:#}"), cx),
        }
        self.apply_settings(cx);
    }

    pub(super) fn changing_files(&self) -> bool {
        !self.saves.pending.is_empty() || !self.saves.review.is_empty() || self.saves.applying
    }

    pub(super) fn watch_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.watch_project_settings(cx);
        cx.observe_window_activation(window, |this, w, cx| {
            if !w.is_window_active() {
                for ix in 0..this.tabs.len() {
                    if !this.detaching_tab(ix) {
                        this.auto_save(ix, Reason::Window, w, cx);
                    }
                }
            }
        })
        .detach();
    }

    pub(super) fn watch_project_settings(&mut self, cx: &mut Context<Self>) {
        let revision = self.folder_changes.revision;
        let project = self.workspace.project.clone();
        let Ok(user) = settings::profile() else {
            return;
        };
        let mut files = vec![user.join("settings.json")];
        files.extend(project.file.iter().cloned());
        files.extend(
            project
                .folders
                .iter()
                .map(|f| f.path.join(".vscode/settings.json")),
        );
        let stamps_of = |paths: &[PathBuf]| {
            paths
                .iter()
                .map(|p| document::Stamp::read(p))
                .collect::<Vec<_>>()
        };
        let mut stamps = stamps_of(&files);
        self.reload_settings(cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let Ok(Some(trusted)) = this.read_with(cx, |app, _| {
                    (revision == app.folder_changes.revision).then_some(app.trust.trusted)
                }) else {
                    break;
                };
                let paths = files.clone();
                let folder = project.clone();
                let (next, updated) = cx
                    .background_spawn(async move {
                        let next = stamps_of(&paths);
                        let updated = (next != stamps).then(|| Settings::load(&folder, trusted));
                        (next, updated)
                    })
                    .await;
                stamps = next;
                if this
                    .update(cx, |app, cx| match updated {
                        _ if revision != app.folder_changes.revision => {}
                        Some(Ok(settings)) if app.trust.trusted == trusted => {
                            app.settings = settings;
                            app.apply_settings(cx);
                        }
                        Some(Err(e)) => {
                            app.message("warn", format!("Settings unchanged. {e:#}"), cx)
                        }
                        Some(Ok(_)) | None => {}
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn apply_settings(&mut self, cx: &mut Context<Self>) {
        self.refresh_preferences(cx);
        self.refresh_closing_pairs(cx);
        self.refresh_blinking(cx);
        #[cfg(target_os = "macos")]
        self.recheck_proxy_authorization();
        if self.settings.update_excludes(&mut self.workspace) {
            self.workspace.refresh();
            self.quick_files.clear();
            if matches!(self.picker, Some(Picker::Files)) {
                self.filter(cx);
                self.index_quick_files(cx);
            }
            self.run_search(cx);
            self.refresh_search_editors(cx);
        }
        self.refresh_folder_tasks(cx);
        self.refresh_zen(cx);
        self.groups.set_focus_recent(
            self.settings
                .get("workbench.editor.focusRecentEditorAfterClose", "")
                != false,
        );
        self.groups
            .set_close_empty(self.settings.get("workbench.editor.closeEmptyGroups", "") != false);
        self.groups.set_open_position(
            self.settings
                .get("workbench.editor.openPositioning", "")
                .as_str()
                .unwrap_or("right"),
        );
        self.refresh_color_themes(None, cx);
        self.refresh_file_icons(cx);
        self.configure_terminals(cx);
        for group in 0..self.groups.len() {
            if let Some(ix) = self.groups.preview(group)
                && self
                    .settings
                    .at(self.tabs[ix].path(), "workbench.editor.enablePreview", "")
                    == false
            {
                self.keep_preview(ix, cx);
            }
        }
        self.sync_tabs();
        self.saves.auto_override = None;
        self.saves.delays.clear();
        for tab in &mut self.tabs {
            match tab {
                Tab::Doc(doc) => doc.configure_editor(&self.settings, self.host.as_ref(), cx),
                Tab::Virtual(doc) => {
                    let size = self.settings.tab_size(None, &doc.language);
                    doc.editor.update(cx, |s, cx| s.set_tab_size(size, cx));
                }
                _ => {}
            }
        }
        cx.notify();
    }

    pub(super) fn auto_mode(&self, path: Option<&Path>, language: &str) -> &str {
        match self.saves.auto_override {
            Some(true) => "afterDelay",
            Some(false) => "off",
            None => self
                .settings
                .at(path, "files.autoSave", language)
                .as_str()
                .unwrap_or("off"),
        }
    }

    pub(super) fn toggle_auto_save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let on = self.auto_mode(self.active_path(), "") == "off";
        self.saves.auto_override = Some(on);
        self.saves.delays.clear();
        if on {
            for ix in 0..self.tabs.len() {
                self.auto_save(ix, Reason::Delay, w, cx);
            }
        }
        self.message(
            "info",
            if on {
                "Auto Save enabled for this window."
            } else {
                "Auto Save disabled for this window."
            },
            cx,
        );
    }

    pub(super) fn auto_save(
        &mut self,
        ix: usize,
        reason: Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.tabs.get(ix), Some(Tab::Virtual(_))) {
            self.auto_save_virtual(ix, reason, w, cx);
            return;
        }
        let Some(Tab::Doc(doc)) = self.tabs.get(ix) else {
            return;
        };
        let Some(path) = doc.path.clone() else { return };
        if self.saves.applying || self.saves.review.get(&path) == Some(&doc.version) {
            return;
        }
        if reason == Reason::Delay {
            self.cancel_save(&path);
        }
        let doc = self.tabs[ix].doc().unwrap();
        if !doc.dirty() || doc.disk_warning || self.saves.pending.contains_key(&path) {
            return;
        }
        let version = doc.version;
        let mode = self.auto_mode(doc.path.as_deref(), doc.language());
        match (reason, mode) {
            (Reason::Blur, "onFocusChange")
            | (Reason::Window, "onWindowChange" | "onFocusChange") => {
                if !doc.editor.read(cx).is_composing() {
                    self.request_save(ix, reason, w, cx);
                }
            }
            (Reason::Delay, "afterDelay") => {
                let delay = self
                    .settings
                    .at(doc.path.as_deref(), "files.autoSaveDelay", doc.language())
                    .as_u64()
                    .unwrap_or(1000)
                    .min(i32::MAX as u64);
                self.saves.delays.insert(
                    path.clone(),
                    cx.spawn_in(w, async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(delay))
                            .await;
                        let _ = this.update_in(cx, |app, w, cx| {
                            if let Some(ix) = app.index(&path)
                                && let Some(Tab::Doc(doc)) = app.tabs.get(ix)
                                && doc.version == version
                                && doc.dirty()
                                && !doc.disk_warning
                                && !doc.editor.read(cx).is_composing()
                                && app.auto_mode(doc.path.as_deref(), doc.language())
                                    == "afterDelay"
                            {
                                app.request_save(ix, Reason::Delay, w, cx);
                            }
                        });
                    }),
                );
            }
            _ => {}
        }
    }

    pub(super) fn moved_save(
        &mut self,
        old: &Path,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let review = self.saves.review.contains_key(old);
        self.cancel_save(old);
        if review
            && let Some(Tab::Doc(doc)) = self.tabs.get(ix)
            && let Some(path) = &doc.path
        {
            self.saves.review.insert(path.clone(), doc.version);
        } else {
            self.auto_save(ix, Reason::Delay, w, cx);
        }
    }

    pub(super) fn cancel_save(&mut self, path: &Path) {
        self.saves.review.remove(path);
        self.saves.delays.remove(path);
        if let Some(job) = self.saves.pending.remove(path) {
            self.send(json!({"type":"cancelSave","path":path,"session":job.session}));
            if let Reason::Extension(id) = job.reason {
                self.reply(id, false, Value::Null);
            }
        }
    }

    pub(super) fn disconnect_saves(&mut self, cx: &mut Context<Self>) {
        if !self.saves.pending.is_empty() {
            self.saves.pending.clear();
            self.message(
                "warn",
                "Save interrupted by an extension host restart. Save again to retry.",
                cx,
            );
        }
    }

    pub(super) fn request_save(
        &mut self,
        ix: usize,
        reason: Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ix = self.model_index(ix).unwrap_or(ix);
        if self.detached_unsynced(ix, cx) {
            match reason {
                Reason::Extension(id) => self.reply(id, false, Value::Null),
                Reason::Manual | Reason::Close => self.message(
                    "info",
                    "Finish editing in the detached window before saving.",
                    cx,
                ),
                _ => {}
            }
            return;
        }
        if self.groups.is_preview(ix) {
            self.keep_preview(ix, cx);
            self.sync_tabs();
            cx.notify();
        }
        if matches!(self.tabs.get(ix), Some(Tab::Virtual(_))) {
            self.save_virtual(ix, reason, w, cx);
            return;
        }
        if self.host.is_some()
            && let Some(Tab::Doc(doc)) = self.tabs.get(ix)
            && let Some(path) = doc.path.clone()
        {
            let version = doc.version;
            if self.saves.pending.contains_key(&path)
                && let Reason::Extension(id) = reason
            {
                self.reply(id, false, Value::Null);
                return;
            }
            self.cancel_save(&path);
            self.saves.next += 1;
            let session = self.saves.next;
            let target = path.clone();
            let timeout = cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_secs(12))
                    .await;
                let _ = this.update(cx, |app, cx| {
                    if app
                        .saves
                        .pending
                        .get(&target)
                        .is_some_and(|p| p.session == session)
                    {
                        app.cancel_save(&target);
                        app.message(
                            "error",
                            format!(
                                "Save timed out for {}. Your edits are still open.",
                                name(&target)
                            ),
                            cx,
                        );
                    }
                });
            });
            self.send(json!({"type":"prepareSave","session":session,"path":path,"version":version,"reason":reason.name()}));
            self.saves.pending.insert(
                path,
                Pending {
                    session,
                    version,
                    reason,
                    _timeout: timeout,
                },
            );
        } else {
            self.write_ready(ix, reason, w, cx);
        }
    }

    fn write_ready(&mut self, ix: usize, reason: Reason, w: &mut Window, cx: &mut Context<Self>) {
        let result = self.save(ix, None, w, cx);
        if let Reason::Extension(id) = reason {
            self.reply(id, result.is_ok(), Value::Null);
        }
        match result {
            Err(err) => self.message("error", err.to_string(), cx),
            Ok(()) if reason == Reason::Close => self.remove(ix, w, cx),
            _ => {}
        }
    }

    // Replace in Files leaves edits open for review even when a delayed or
    // focus-triggered save was already pending. New typing resumes Auto Save.
    pub(super) fn replace_edit(
        &mut self,
        changes: Vec<host::Change>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let paths: Vec<_> = changes.iter().map(|c| c.path.clone()).collect();
        self.saves.applying = true;
        let ok = self.workspace_edit(changes, w, cx);
        self.saves.applying = false;
        if ok {
            for path in paths {
                self.cancel_save(&path);
                if let Some(doc) = self.index(&path).and_then(|i| self.tabs[i].doc()) {
                    self.saves.review.insert(path, doc.version);
                }
            }
        }
        ok
    }

    pub(super) fn save_edit(
        &mut self,
        session: u64,
        change: host::Change,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let path = change.path.clone();
        if !self
            .saves
            .pending
            .get(&path)
            .is_some_and(|p| p.session == session && Some(p.version) == change.version)
        {
            return false;
        }
        self.saves.applying = true;
        let ok = self.workspace_edit(vec![change], w, cx);
        self.saves.applying = false;
        if ok
            && let Some(doc) = self.index(&path).and_then(|ix| self.tabs[ix].doc())
            && let Some(p) = self.saves.pending.get_mut(&path)
        {
            p.version = doc.version;
        }
        ok
    }

    pub(super) fn prepared_save(
        &mut self,
        path: PathBuf,
        session: u64,
        version: u64,
        error: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self
            .saves
            .pending
            .get(&path)
            .is_some_and(|p| p.session == session)
        {
            return;
        }
        let job = self.saves.pending.remove(&path).unwrap();
        if error.is_none()
            && version == job.version
            && let Some(ix) = self.index(&path)
            && matches!(self.tabs.get(ix),Some(Tab::Doc(doc)) if doc.version==version && doc.editor.read(cx).value()==doc.text)
        {
            self.write_ready(ix, job.reason, w, cx);
            return;
        }
        if let Reason::Extension(id) = job.reason {
            self.reply(id, false, Value::Null);
        }
        self.message(
            "error",
            format!(
                "Could not save {}. {}",
                name(&path),
                error.as_deref().unwrap_or("Document changed during save.")
            ),
            cx,
        );
    }
}
