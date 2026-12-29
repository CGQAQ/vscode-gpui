//! One save per file at a time. Only edits carrying the current save session
//! can advance its version. Ordinary typing ends the work of the extensions,
//! and the file is written as it is then.
use super::*;
use settings::Settings;
use std::{collections::BTreeSet, sync::Arc};

const AUTO_SAVE: &str = "files.autoSave";
const OWN_FILES: &str = "files.autoSaveWorkspaceFilesOnly";
const NO_ERRORS: &str = "files.autoSaveWhenNoErrors";

pub(super) mod commands;
pub(super) mod conflict;
mod leaving;
mod pages;
pub(super) mod slow;
pub(super) mod there;
pub(super) mod tidy;
mod workspace_save;

#[derive(Default)]
pub(super) struct Saves {
    #[cfg(feature = "smoke")]
    pub(super) destinations: VecDeque<Option<PathBuf>>,
    next: u64,
    pending: BTreeMap<PathBuf, Pending>,
    /// Files that go to another computer. Each closes when its last one is there.
    there: BTreeMap<PathBuf, async_channel::Receiver<()>>,
    delays: BTreeMap<PathBuf, Task<()>>,
    /// Files that Auto Save skipped because of an error in them.
    waiting: BTreeMap<PathBuf, Reason>,
    /// The versions that Auto Save tried to write when a window was to go.
    tried: BTreeMap<PathBuf, u64>,
    applying: bool,
    /// Counts how often the settings were applied.
    settings: usize,
    /// Choices that the user made for files in this session.
    pub(super) readonly: BTreeMap<PathBuf, bool>,
    /// Files that Replace in Files opened only to change and save them.
    passing: BTreeSet<PathBuf>,
    /// The save in progress writes replaced matches.
    pub(super) replaced: bool,
    /// The settings of Auto Save that were applied last.
    modes: Option<[Value; 4]>,
    /// Editors with a message about a save, and whether their text was unsaved
    /// at that time.
    failed: BTreeMap<u64, bool>,
    pages: pages::Pages,
}

struct Pending {
    session: u64,
    version: u64,
    reason: Reason,
    /// What extensions still do. Nothing if the text is on its way already.
    slow: Option<slow::Slow>,
    /// Closes when the save has finished, whether or not it succeeded.
    _done: async_channel::Sender<()>,
    finished: async_channel::Receiver<()>,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Reason {
    Manual,
    Close,
    Extension(u64),
    /// Replace in Files has changed the document.
    Replaced,
    Delay,
    Blur,
    Window,
    /// Save without Formatting. Nothing may change the text on its way.
    Raw,
    /// Save As has written the file. Its language and folder can bring other
    /// settings and formatters.
    SavedAs {
        close: bool,
    },
}

impl Reason {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Delay => "afterDelay",
            Self::Blur => "focusChange",
            Self::Window => "windowChange",
            _ => "manual",
        }
    }
}

impl Reason {
    /// Whether the user is waiting for this save and can answer a question.
    fn asked(self) -> bool {
        matches!(
            self,
            Self::Manual | Self::Close | Self::Replaced | Self::Raw | Self::SavedAs { .. }
        )
    }
}

impl Saves {
    pub(super) fn hides_tabs(&self) -> bool {
        !self.passing.is_empty()
    }
}

impl Workbench {
    pub(super) fn reload_settings(&mut self, cx: &mut Context<Self>) {
        let defaults = std::mem::take(&mut self.settings).defaults;
        let mut faults = vec![];
        match self.user_files() {
            Ok(files) => {
                let project = &self.workspace.project;
                let found = Settings::read(&files, project, self.is_trusted());
                self.settings = found.settings;
                faults.extend(found.faults);
            }
            Err(error) => faults.push(error),
        }
        for error in faults {
            self.message("warn", format!("Some settings don't apply. {error:#}"), cx);
        }
        self.settings.defaults = defaults;
        self.apply_settings(cx);
    }

    pub(super) fn changing_files(&self) -> bool {
        !self.saves.pending.is_empty() || !self.saves.passing.is_empty() || self.saves.applying
    }

    pub(super) fn watch_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.watch_project_settings(cx);
        cx.observe_window_activation(window, |this, w, cx| {
            if !w.is_window_active() {
                this.save_when_left(cx);
            } else {
                this.refresh_file_permissions(cx);
            }
        })
        .detach();
    }

    /// Save when no window of this workbench has the keyboard any more. The
    /// next one says a moment later that it has it.
    pub(super) fn save_when_left(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1))
                .await;
            let _ = this.update_here(cx, |app, w, cx| {
                if app.is_in_use(w) {
                    return;
                }
                for ix in 0..app.tabs.len() {
                    app.auto_save(ix, Reason::Window, w, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn watch_project_settings(&mut self, cx: &mut Context<Self>) {
        let revision = (self.folder_changes.revision, self.profiles.revision);
        let project = self.workspace.project.clone();
        let own_file = project.file.clone().filter(|file| !crate::remote::is(file));
        let Ok(user) = self.user_files() else {
            return;
        };
        let mut files: Vec<_> = user.all().map(Path::to_owned).collect();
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
        self.renew_old_settings(&user);
        let mut stamps = stamps_of(&files);
        self.reload_settings(cx);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let Ok(Some((trusted, applied, Some(user), fixed))) =
                    this.read_with(cx, |app, _| {
                        let fixed = app.settings.policies.clone();
                        let applied = app.saves.settings;
                        (revision == (app.folder_changes.revision, app.profiles.revision))
                            .then(|| (app.is_trusted(), applied, app.user_files().ok(), fixed))
                    })
                else {
                    break;
                };
                let paths = files.clone();
                let folder = project.clone();
                let old = stamps.clone();
                let place = own_file
                    .as_ref()
                    .and_then(|file| paths.iter().position(|path| path == file));
                let (next, updated) = cx
                    .background_spawn(async move {
                        let next = stamps_of(&paths);
                        let same = Arc::ptr_eq(&policies::refresh(), &fixed) && next == old;
                        let updated = (!same).then(|| Settings::read(&user, &folder, trusted));
                        (next, updated)
                    })
                    .await;
                let is_named = place.is_some_and(|ix| next[ix] != stamps[ix]);
                let Ok(is_current) = this.update(cx, |app, cx| {
                    app.folder_changes.stale |= is_named;
                    // Somebody changed a setting while the files were read.
                    if applied != app.saves.settings {
                        return false;
                    }
                    match updated {
                        _ if revision != (app.folder_changes.revision, app.profiles.revision) => {}
                        Some(mut found) if app.is_trusted() == trusted => {
                            found.keep(&app.settings);
                            let defaults = std::mem::take(&mut app.settings.defaults);
                            app.settings = Settings {
                                defaults,
                                ..found.settings
                            };
                            for error in found.faults {
                                let text = format!("Some settings don't apply. {error:#}");
                                app.message("warn", text, cx);
                            }
                            app.apply_settings(cx);
                        }
                        _ => {}
                    }
                    true
                }) else {
                    break;
                };
                if is_current {
                    stamps = next;
                }
            }
        })
        .detach();
    }

    pub(super) fn apply_settings(&mut self, cx: &mut Context<Self>) {
        self.saves.settings += 1;
        self.follow_policies();
        self.send_settings(cx);
        // What comes next can already depend on them.
        self.send(json!({"type":"settingsWritten"}));
        self.follow_allowed(cx);
        if self.developer.is_plain() {
            self.settings.user = json!({});
        }
        self.history_changed();
        self.apply_git_settings(cx);
        self.apply_associations(cx);
        self.refresh_preferences(cx);
        self.brackets.forget_rules();
        self.refresh_blinking(cx);
        self.read_update_settings(cx);
        self.sync_debug_markers(cx);
        self.sync_diagnostics(cx);
        self.guides_check_settings(cx);
        let hidden = self.settings.update_excludes(&mut self.workspace);
        if self.settings.update_tree(&mut self.workspace) || hidden {
            self.workspace.refresh();
        }
        if hidden {
            self.quick_files = Default::default();
            if matches!(self.picker, Some(Picker::Files | Picker::CompareFile(_))) {
                self.filter(cx);
                self.index_quick_files(cx);
            }
            self.run_search(cx);
        }
        self.apply_search_settings(cx);
        self.refresh_problems();
        self.refresh_folder_tasks(cx);
        self.refresh_zen(cx);
        self.outline.configure();
        self.crumbs.configure();
        self.sift_trees();
        self.names = tab_names::Names::read(&self.settings);
        self.navigation.read(&self.settings);
        self.tab_focus.read(&self.settings);
        self.read_hint_delay();
        self.read_headings();
        crate::unc::configure(&self.settings.user);
        self.tell_trust_off(cx);
        self.tell_title_style(cx);
        let style = &self.settings.user[view::dialog::SETTING];
        view::dialog::sync(style == "custom", cx);
        self.tell_metered();
        self.tell_usual_shell(false, cx);
        // A workspace must not choose which program runs.
        let browser = self.settings.user.get(external::SETTING);
        external::set_browser(browser.and_then(Value::as_str).unwrap_or_default());
        self.reset_names(cx);
        self.frame.read(&self.settings);
        self.remember_activity_bar(cx);
        self.menu_bar.mode = view::menu_bar::Mode::read(&self.settings);
        self.groups.set_focus_recent(
            self.settings
                .get("workbench.editor.focusRecentEditorAfterClose", "")
                != false,
        );
        self.groups
            .set_close_empty(self.settings.get("workbench.editor.closeEmptyGroups", "") != false);
        self.groups.set_split_sizing(
            (self
                .settings
                .get("workbench.editor.splitSizing", "")
                .as_str())
            .unwrap_or("auto"),
        );
        self.groups.set_pinned_row(
            self.settings
                .get("workbench.editor.pinnedTabsOnSeparateRow", "")
                == true,
        );
        self.groups.set_open_position(
            self.settings
                .get("workbench.editor.openPositioning", "")
                .as_str()
                .unwrap_or("right"),
        );
        self.follow_limit(cx);
        self.refresh_color_themes(None, cx);
        self.refresh_file_icons(cx);
        self.configure_terminals(cx);
        self.configure_results(cx);
        for group in 0..self.groups.len() {
            if let Some(ix) = self.groups.preview(group)
                && self
                    .settings
                    .at(self.tabs[ix].file(), "workbench.editor.enablePreview", "")
                    == false
            {
                self.keep_preview(ix, cx);
            }
        }
        self.refresh_all_readonly(cx);
        self.refresh_merges(cx);
        self.sync_tabs();
        self.follow_auto_save(cx);
        for tab in &mut self.tabs {
            match tab {
                Tab::Doc(doc) => doc.configure_editor(&self.settings, self.host.as_ref(), cx),
                Tab::Virtual(doc) => doc.each_piece(|doc| {
                    doc.configure_editor(&self.settings, self.host.as_ref(), cx);
                }),
                Tab::Search(page) => {
                    let doc = &mut page.doc;
                    doc.configure_editor(&self.settings, self.host.as_ref(), cx);
                }
                Tab::Notebook(book) => {
                    book.configure_cells(&self.settings, self.host.as_ref(), cx);
                }
                _ => {}
            }
        }
        cx.notify();
    }

    pub(super) fn auto_mode(&self, path: Option<&Path>, language: &str) -> &str {
        let mode = self.settings.at(path, AUTO_SAVE, language);
        mode.as_str().unwrap_or("off")
    }

    /// Files that already have changes follow new settings at once.
    fn follow_auto_save(&mut self, cx: &mut Context<Self>) {
        let keys = [AUTO_SAVE, "files.autoSaveDelay", OWN_FILES, NO_ERRORS];
        let modes = keys.map(|key| self.settings.get(key, "").clone());
        let old = self.saves.modes.replace(modes);
        if old.is_none() || old == self.saves.modes {
            return;
        }
        self.saves.delays.clear();
        self.saves.pages.forget();
        let reason = match self.auto_mode(None, "") {
            "afterDelay" => Reason::Delay,
            "onFocusChange" => Reason::Blur,
            "onWindowChange" => Reason::Window,
            _ => return,
        };
        cx.spawn(async move |this, cx| {
            let _ = this.update_here(cx, |app, w, cx| {
                for ix in 0..app.tabs.len() {
                    app.save_with_new_settings(ix, reason, w, cx);
                }
            });
        })
        .detach();
    }

    /// The Auto Save mode of one file, which can depend on where the file is.
    fn auto_mode_of(&self, doc: &Document) -> &str {
        // Only the user makes new files.
        if doc.unwritten {
            return "off";
        }
        self.auto_mode_at(doc.path.as_deref(), doc.language())
    }

    pub(super) fn auto_mode_at(&self, path: Option<&Path>, language: &str) -> &str {
        let elsewhere = path.is_none_or(|p| self.workspace.project.folder(p).is_none());
        if elsewhere && self.auto_save_skips_other_files(path, language) {
            return "off";
        }
        self.auto_mode(path, language)
    }

    pub(super) fn auto_save_skips_other_files(&self, path: Option<&Path>, language: &str) -> bool {
        self.settings.at(path, OWN_FILES, language) == true
    }

    /// Auto Save can wait until a file has no errors.
    fn auto_save_waits(&self, doc: &Document) -> bool {
        self.waits_for_errors(doc.path.as_deref(), doc.language())
    }

    fn waits_for_errors(&self, path: Option<&Path>, language: &str) -> bool {
        self.settings.at(path, NO_ERRORS, language) == true
            && self
                .problems
                .iter()
                .any(|p| Some(p.path.as_path()) == path && p.severity == "error")
    }

    /// The last error in a file is gone, so save it for the original reason.
    pub(super) fn resume_auto_saves(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for (path, reason) in std::mem::take(&mut self.saves.waiting) {
            let Some(ix) = self.index(&path) else {
                continue;
            };
            let Some(doc) = self.tabs[ix].doc().filter(|doc| doc.dirty()) else {
                continue;
            };
            if self.auto_save_waits(doc) || doc.editor.read(cx).is_composing() {
                self.saves.waiting.insert(path, reason);
            } else if self.auto_mode_of(doc) != "off" && !self.conflicted(doc) {
                self.request_save(ix, reason, w, cx);
            }
        }
    }

    fn auto_save_delay(&self, doc: &Document) -> u64 {
        self.auto_save_delay_at(doc.path.as_deref(), doc.language())
    }

    pub(super) fn auto_save_delay_at(&self, path: Option<&Path>, language: &str) -> u64 {
        self.settings
            .at(path, "files.autoSaveDelay", language)
            .as_u64()
            .unwrap_or(1000)
            .min(i32::MAX as u64)
    }

    /// Auto Save writes this file so soon that nobody has to. An error could
    /// still come and stop it.
    pub(super) fn has_short_delay(&self, doc: &Document) -> bool {
        self.auto_mode_of(doc) == "afterDelay"
            && self.auto_save_delay(doc) <= 1000
            && self
                .settings
                .at(doc.path.as_deref(), NO_ERRORS, doc.language())
                != true
    }

    /// Auto Save writes this file as soon as the user leaves it. A question
    /// would already count as leaving, except on macOS.
    pub(super) fn saves_when_left(&self, ix: usize) -> bool {
        let left = |mode: &str, short: bool| match mode {
            "onFocusChange" => true,
            "onWindowChange" => cfg!(not(target_os = "macos")),
            "afterDelay" => short,
            _ => false,
        };
        if let Some((mode, short)) = self.page_mode(self.own_index(ix).unwrap_or(ix)) {
            return left(mode, short);
        }
        let Some(doc) = self.model_index(ix).and_then(|ix| self.tabs[ix].doc()) else {
            return false;
        };
        doc.path.is_some()
            && doc.readonly.is_none()
            && !self.conflicted(doc)
            && !self.auto_save_waits(doc)
            && self.merge_for(doc).is_none()
            && left(self.auto_mode_of(doc), self.has_short_delay(doc))
    }

    /// A timer saves this file in a moment.
    pub(super) fn saves_soon(&self, ix: usize) -> bool {
        if let Some((mode, short)) = self.page_mode(self.own_index(ix).unwrap_or(ix)) {
            return mode == "afterDelay" && short;
        }
        let doc = self.model_index(ix).and_then(|ix| self.tabs[ix].doc());
        doc.is_some_and(|doc| doc.path.is_some() && self.has_short_delay(doc))
    }

    /// A save of this file runs or waits for its timer.
    pub(super) fn save_comes(&self, ix: usize) -> bool {
        let path = self.tabs[ix].path();
        path.is_some_and(|path| {
            self.saves.pending.contains_key(path) || self.saves.delays.contains_key(path)
        })
    }

    /// Another program changed the file, and the settings do not allow
    /// replacing that version without asking.
    fn conflicted(&self, doc: &Document) -> bool {
        doc.disk_warning && !self.replaces_conflicts(doc)
    }

    fn replaces_conflicts(&self, doc: &Document) -> bool {
        let key = "files.saveConflictResolution";
        self.settings.at(doc.path.as_deref(), key, doc.language()) == "overwriteFileOnDisk"
    }

    pub(super) fn toggle_auto_save(&mut self, cx: &mut Context<Self>) {
        let mode = match self.auto_mode(None, "") {
            "off" => "afterDelay",
            _ => "off",
        };
        let workspace = self.settings.workspace.get(AUTO_SAVE).is_some();
        self.set_preference(workspace, AUTO_SAVE, json!(mode), cx);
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
        if matches!(self.tabs.get(ix), Some(Tab::Search(_))) {
            self.auto_save_search(ix, reason, w, cx);
            return;
        }
        // The cells of a notebook come here when the cursor leaves them.
        if reason != Reason::Blur && self.is_page(ix) {
            return self.auto_save_page(ix, reason, cx);
        }
        let Some(doc) = self.tabs.get(ix).and_then(Tab::doc) else {
            return;
        };
        let Some(path) = doc.path.clone() else { return };
        if self.saves.applying {
            return;
        }
        if reason == Reason::Delay {
            // Typing starts a new delay. A save that began when the user left
            // the editor still waits for the last error to go.
            let waiting = self.saves.waiting.remove(&path);
            let pending = self.saves.pending.get(&path);
            if pending.is_some_and(|job| job.slow.is_some() && job.reason != Reason::Delay) {
                // The user wants this file to be saved.
                let path = path.clone();
                cx.defer_here(w, move |app, w, cx| app.skip_save(&path, true, w, cx));
            } else {
                self.cancel_save(&path);
            }
            if let Some(left) = waiting.filter(|left| *left != Reason::Delay) {
                self.saves.waiting.insert(path.clone(), left);
            }
        }
        let doc = self.tabs[ix].doc().unwrap();
        if !doc.dirty()
            || doc.readonly.is_some()
            || self.conflicted(doc)
            || self.saves.pending.contains_key(&path)
        {
            return;
        }
        let version = doc.version;
        match (reason, self.auto_mode_of(doc)) {
            (Reason::Blur, "onFocusChange")
            | (Reason::Window, "onWindowChange" | "onFocusChange") => {
                if self.auto_save_waits(doc) {
                    self.saves.waiting.insert(path, reason);
                } else if !doc.editor.read(cx).is_composing() {
                    self.request_save(ix, reason, w, cx);
                }
            }
            (Reason::Delay, "afterDelay") => {
                let delay = self.auto_save_delay(doc);
                self.saves.delays.insert(
                    path.clone(),
                    cx.spawn_in(w, async move |this, cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(delay))
                            .await;
                        let _ = this.update_here(cx, |app, w, cx| {
                            if let Some(ix) = app.index(&path)
                                && let Some(ix) = app.model_index(ix)
                                && let Some(doc) = app.tabs[ix].doc()
                                && doc.version == version
                                && doc.dirty()
                                && doc.readonly.is_none()
                                && !app.conflicted(doc)
                                && !doc.editor.read(cx).is_composing()
                                && app.auto_mode_of(doc) == "afterDelay"
                            {
                                if app.auto_save_waits(doc) {
                                    app.saves.waiting.insert(path, Reason::Delay);
                                } else {
                                    app.request_save(ix, Reason::Delay, w, cx);
                                }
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
        self.cancel_save(old);
        self.auto_save(ix, Reason::Delay, w, cx);
    }

    pub(super) fn cancel_save(&mut self, path: &Path) {
        self.saves.delays.remove(path);
        self.saves.waiting.remove(path);
        if let Some(job) = self.stop_extensions(path)
            && let Reason::Extension(id) = job.reason
        {
            self.reply(id, false, Value::Null);
        }
    }

    /// Extensions can't change this save any more. Who waits for it goes on
    /// when the result is gone.
    fn stop_extensions(&mut self, path: &Path) -> Option<Pending> {
        let mut job = self.saves.pending.remove(path)?;
        self.send(json!({"type":"cancelSave","path":path,"session":job.session}));
        self.forget_slow(job.slow.take());
        Some(job)
    }

    /// Write a file without waiting for the extensions any longer. `tidy`
    /// still looks after its last lines.
    fn skip_save(&mut self, path: &Path, tidy: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(job) = self.stop_extensions(path) else {
            return;
        };
        let reason = job.reason;
        match self.index(path).and_then(|ix| self.model_index(ix)) {
            Some(ix) => {
                if tidy {
                    self.tidy(ix, tidy::Step::Ending, reason, w, cx);
                }
                self.write_ready(ix, reason, Some(job), w, cx);
            }
            None => {
                if let Reason::Extension(id) = reason {
                    self.reply(id, false, Value::Null);
                }
            }
        }
    }

    pub(super) fn disconnect_saves(&mut self, cx: &mut Context<Self>) {
        if !self.saves.pending.is_empty() {
            for job in std::mem::take(&mut self.saves.pending).into_values() {
                self.forget_slow(job.slow);
            }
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
        if self.groups.is_preview(ix) {
            self.keep_preview(ix, cx);
            self.sync_tabs();
            cx.notify();
        }
        if matches!(self.tabs.get(ix), Some(Tab::Virtual(_))) {
            self.save_virtual(ix, reason, w, cx);
            return;
        }
        // The new file of Save As has been written already.
        let readonly = self.tabs[ix].doc().and_then(|doc| doc.readonly);
        if let Some(cause) = readonly {
            match reason {
                Reason::Extension(id) => self.reply(id, false, Value::Null),
                Reason::SavedAs { close: true } => self.remove(ix, w, cx),
                _ if reason.asked() && self.tabs[ix].dirty() => {
                    self.message("info", cause.message(), cx)
                }
                _ => {}
            }
            return;
        }
        let file = self
            .tabs
            .get(ix)
            .and_then(Tab::doc)
            .and_then(|doc| doc.path.clone());
        if let Some(path) = &file {
            if let Reason::Extension(id) = reason
                && let Some(job) = self.saves.pending.get(path)
            {
                // Let the save in progress finish. It may already write
                // everything that this one would.
                let finished = job.finished.clone();
                let path = path.clone();
                cx.spawn_in(w, async move |this, cx| {
                    let _ = finished.recv().await;
                    let _ = this.update_here(cx, |app, w, cx| match app.index(&path) {
                        Some(ix) if app.tabs[ix].dirty() => app.request_save(ix, reason, w, cx),
                        ix => app.reply(id, ix.is_some(), Value::Null),
                    });
                })
                .detach();
                return;
            }
            self.cancel_save(path);
        }
        if reason != Reason::Raw {
            self.tidy(ix, tidy::Step::Whitespace, reason, w, cx);
        }
        if reason != Reason::Raw
            && self.host.is_some()
            && let Some(doc) = self.tabs.get(ix).and_then(Tab::doc)
            && let Some(path) = file
        {
            let (version, unsaved) = (doc.version, doc.dirty());
            let slow = self.watch_save(name(&path), unsaved, cx);
            self.saves.next += 1;
            let session = self.saves.next;
            self.send(json!({"type":"prepareSave","session":session,"path":path,"version":version,"reason":reason.name()}));
            let (done, finished) = async_channel::bounded(1);
            self.saves.pending.insert(
                path,
                Pending {
                    session,
                    version,
                    reason,
                    slow: Some(slow),
                    _done: done,
                    finished,
                },
            );
        } else {
            if reason != Reason::Raw {
                self.tidy(ix, tidy::Step::Ending, reason, w, cx);
            }
            self.write_ready(ix, reason, None, w, cx);
        }
    }

    /// Save As writes the file first. Then its new language and folder decide
    /// how to format it. The receiver closes when that has finished.
    pub(super) fn finish_save_as(
        &mut self,
        ix: usize,
        close: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> async_channel::Receiver<()> {
        self.save_and_tell(ix, Reason::SavedAs { close }, w, cx)
    }

    /// Save, and close the receiver when that has finished.
    pub(super) fn save_and_tell(
        &mut self,
        ix: usize,
        reason: Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> async_channel::Receiver<()> {
        let path = self.tabs[ix].doc().and_then(|doc| doc.path.clone());
        self.request_save(ix, reason, w, cx);
        path.and_then(|path| self.saves.pending.get(&path))
            .map_or_else(
                // Nothing to wait for. A closed channel answers at once.
                || async_channel::bounded(1).1,
                |job| job.finished.clone(),
            )
    }

    /// The host has formatted a document that it is preparing to save.
    pub(super) fn tidy_save(
        &mut self,
        request: u64,
        path: &Path,
        session: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let job = self.saves.pending.get(path);
        let job = job
            .filter(|job| job.session == session)
            .map(|job| (job.version, job.reason));
        let ix = self.index(path).and_then(|ix| self.model_index(ix));
        let Some(((version, reason), ix)) = job.zip(ix) else {
            return self.reply(request, false, Value::Null);
        };
        if self.tabs[ix].doc().is_none_or(|doc| doc.version != version) {
            return self.reply(request, false, Value::Null);
        }
        self.tidy(ix, tidy::Step::Ending, reason, w, cx);
        let version = self.tabs[ix].doc().map_or(version, |doc| doc.version);
        if let Some(job) = self.saves.pending.get_mut(path) {
            job.version = version;
        }
        self.reply(request, true, json!(version));
    }

    fn write_ready(
        &mut self,
        ix: usize,
        reason: Reason,
        job: Option<Pending>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.save_there(ix, reason, Default::default(), job, w, cx)
            || self.save_search_there(ix, reason, w, cx)
        {
            return;
        }
        let doc = self.tabs[ix].doc();
        let replaces = doc.is_some_and(|doc| self.replaces_conflicts(doc));
        // Save As has just written this text.
        let written = matches!(reason, Reason::SavedAs { .. }) && doc.is_some_and(|d| !d.dirty());
        self.saves.replaced = reason == Reason::Replaced;
        let mut result = if written {
            Ok(())
        } else {
            self.save(ix, None, w, cx)
        };
        let conflict = result
            .as_ref()
            .is_err_and(|err| err.is::<document::Conflict>());
        if conflict && replaces {
            result = self.save_over(ix, None, document::Existing::Anything, w, cx);
        }
        self.saves.replaced = false;
        self.wrote(ix, reason, result, w, cx);
    }

    pub(super) fn wrote(
        &mut self,
        ix: usize,
        reason: Reason,
        result: anyhow::Result<()>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Reason::Extension(id) = reason {
            self.reply(id, result.is_ok(), Value::Null);
        }
        if result.is_ok() {
            self.signal_asked(signals::Signal::Save, reason.name() == "manual", cx);
        }
        match (result, reason) {
            (Err(error), _) => {
                let raw = reason == Reason::Raw;
                self.save_failed(ix, &error, false, raw, cx);
            }
            (Ok(()), Reason::Close | Reason::SavedAs { close: true }) => self.remove(ix, w, cx),
            _ => {}
        }
    }

    fn save_replaced(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(ix) = self.notebook_by_id(id) else {
            return;
        };
        if let Err(error) = self.write_notebook(ix, Reason::Replaced, false) {
            self.message("warn", error.to_string(), cx);
        }
    }

    /// Replace in Files changes documents and saves them. The receivers close
    /// when that has finished. Files without a tab get one only for the way.
    pub(super) fn replace_edit(
        &mut self,
        changes: Vec<host::Change>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Vec<async_channel::Receiver<()>>> {
        let mut paths: Vec<_> = (changes.iter())
            .map(|change| {
                let file = self.text_file(&change.path);
                (file.to_owned(), self.index(file).is_none())
            })
            .collect();
        // Several cells of a notebook have changed.
        paths.dedup();
        self.saves.applying = true;
        let ok = self.joining(|app| app.workspace_edit(changes, w, cx));
        self.saves.applying = false;
        if !ok {
            return None;
        }
        let mut saves = vec![];
        for (path, new) in paths {
            if let Some(ix) = self.notebook_index(&path)
                && let Tab::Notebook(book) = &self.tabs[ix]
            {
                let id = book.id.clone();
                // The host hears of the changes at the end of this update.
                cx.defer_here(w, move |app, _, cx| app.save_replaced(&id, cx));
                continue;
            }
            let Some(ix) = self.index(&path) else {
                continue;
            };
            if new && let Some(doc) = self.tabs[ix].doc_mut() {
                doc.preloaded = true;
                self.saves.passing.insert(path.clone());
            }
            self.request_save(ix, Reason::Replaced, w, cx);
            let job = self.saves.pending.get(&path);
            saves.extend(job.map(|job| job.finished.clone()));
        }
        Some(saves)
    }

    /// Close the files that were only open for a replacement. Those that could
    /// not be saved stay open.
    pub(super) fn finish_replacements(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for path in std::mem::take(&mut self.saves.passing) {
            let Some(ix) = self.index(&path) else {
                continue;
            };
            if !self.tabs[ix].dirty() {
                self.active = self.discard_tab(ix, w, cx);
            } else if let Some(doc) = self.tabs[ix].doc_mut() {
                doc.preloaded = false;
            }
        }
        self.sync_tabs();
        cx.notify();
    }

    /// The user went to a file while it was only open for a replacement.
    pub(super) fn keep_passing(&mut self, ix: usize) {
        if self.saves.hides_tabs()
            && let Some(path) = self.tabs.get(ix).and_then(Tab::path)
        {
            self.saves.passing.remove(path);
        }
    }

    /// This tab closes again as soon as its file is saved.
    pub(super) fn passing(&self, ix: usize) -> bool {
        let passing = &self.saves.passing;
        !passing.is_empty()
            && (self.tabs.get(ix).and_then(Tab::path)).is_some_and(|path| passing.contains(path))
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

    /// The extensions have done their work. A mistake there does not keep the
    /// file from being written.
    pub(super) fn prepared_save(
        &mut self,
        path: &Path,
        session: u64,
        cancelled: bool,
        error: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let job = self.saves.pending.get(path);
        if job.is_none_or(|job| job.session != session) {
            return;
        }
        // Who waits for the save goes on when this is gone.
        let mut job = self.saves.pending.remove(path).unwrap();
        let reason = job.reason;
        self.forget_slow(job.slow.take());
        if let Some(error) = error {
            self.log(format!("Preparing the save of {}: {error}", name(path)));
        }
        let ix = self.index(path).filter(|_| !cancelled);
        let ix = ix.and_then(|ix| self.model_index(ix));
        let doc = ix.and_then(|ix| Some((ix, self.tabs[ix].doc()?)));
        if let Some((ix, doc)) = doc
            && doc.editor.read(cx).value() == doc.text
        {
            return self.write_ready(ix, reason, Some(job), w, cx);
        }
        if let Reason::Extension(id) = reason {
            self.reply(id, false, Value::Null);
        }
        if !cancelled {
            let text = format!(
                "Could not save {}. Document changed during save.",
                name(path)
            );
            self.message("error", text, cx);
        }
    }
}
