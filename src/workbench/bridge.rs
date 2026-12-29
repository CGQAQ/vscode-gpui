use super::*;
use crate::proxies::sign_in;
use host::Event;

impl Workbench {
    pub(super) fn send(&self, value: Value) {
        if let Some(host) = &self.host {
            host.send(self.runs.numbered(value));
        }
    }

    pub(super) fn reply(&self, request: u64, ok: bool, value: Value) {
        self.send(json!({"type":"result","requestId":request,"ok":ok,"value":value}));
    }

    pub(super) fn execute(&self, id: &str) {
        self.send(json!({"type":"command","id":id,"args":[]}));
    }

    pub(super) fn can_restart_host(&mut self, cx: &mut Context<Self>) -> bool {
        // Where the folder is elsewhere, trust decides for each extension.
        (self.is_off_disk() || self.require_trust(cx)) && self.host_is_idle(cx)
    }

    pub(super) fn host_is_idle(&mut self, cx: &mut Context<Self>) -> bool {
        let hindrance = self.hindrance();
        if let Some((level, text)) = hindrance {
            self.message(level, text, cx);
        }
        hindrance.is_none()
    }

    /// What would get lost if the extensions restarted now.
    pub(super) fn hindrance(&self) -> Option<(&'static str, &'static str)> {
        if self.gallery.pending_install.is_some() || self.gallery.turned_on.is_some() {
            return Some(("info", "Wait for the pending extension install to finish."));
        }
        if self.tasks.busy()
            || self.testing.running
            || self.testing.watching
            || self.debug.status != host::debug::Status::Idle
        {
            return Some((
                "warn",
                "Stop active tasks, tests and debugging before changing loaded extensions.",
            ));
        }
        if self.tabs.iter().any(|tab| {
            tab.binary()
                .is_some_and(|editor| editor.dirty && !editor.backed_up)
        }) {
            return Some((
                "error",
                "Wait for a custom editor backup or save your binary files before restarting extensions.",
            ));
        }
        if self
            .tabs
            .iter()
            .any(|tab| matches!(tab, Tab::Virtual(doc) if doc.dirty() || doc.saving()))
        {
            return Some((
                "warn",
                "Save or close edited provider files before restarting extensions.",
            ));
        }
        // Notebooks open again with what is in their files or beside them.
        if let Some(why) = self.notebooks_hold_host() {
            return Some(("warn", why));
        }
        None
    }

    /// The languages and other parts of the editor that work here.
    pub(super) fn builtin_languages(&self) -> host::BuiltinLanguages {
        let mut found = self.wanted_builtins();
        // Git runs where the folder is.
        found.git &= self.is_trusted();
        if !self.trust.trusted {
            found.typescript = false;
        }
        // Here, too, extensions only see the text.
        found.notebooks &= self.is_trusted();
        found
    }

    /// Those that the user has not turned off. In Restricted Mode the
    /// extension host leaves out some, and says so.
    fn wanted_builtins(&self) -> host::BuiltinLanguages {
        // The full smoke suite supplies its own deterministic providers.
        let smoke = cfg!(feature = "smoke")
            && std::env::args_os()
                .nth(1)
                .is_some_and(|arg| arg == "--smoke-test");
        // Those of Microsoft need the extensions that they test.
        let tests = smoke && std::env::var_os("CODE_GPUI_EXTENSION_TESTS").is_some();
        let enabled = |setting: &str, probe: &str| {
            !self.disable_extensions
                && (!smoke || tests || std::env::var_os(probe).is_some())
                && self.settings.get(setting, "") != false
        };
        let practice = |setting| enabled(setting, "CODE_GPUI_PLAYGROUND_PROBE");
        host::BuiltinLanguages {
            git: enabled("git.enabled", "CODE_GPUI_GIT_PROBE")
                || enabled("git.enabled", "CODE_GPUI_GIT_API_PROBE")
                || enabled("git.enabled", "CODE_GPUI_GIT_CARDS_PROBE")
                || enabled("git.enabled", "CODE_GPUI_PAGE_DIFFS_PROBE")
                || enabled("git.enabled", "CODE_GPUI_COMPARED_READING_PROBE")
                || enabled("git.enabled", "CODE_GPUI_REMOTE_FOLDERS_PROBE")
                || enabled("git.enabled", "CODE_GPUI_REMOTE_GIT_PROBE")
                || enabled("git.enabled", "CODE_GPUI_REMOTE_WORKSPACE_PROBE"),
            typescript: enabled("codeGPUI.typescript.enabled", "CODE_GPUI_TYPESCRIPT_PROBE")
                || enabled(
                    "codeGPUI.typescript.enabled",
                    "CODE_GPUI_TYPESCRIPT_SETTINGS_PROBE",
                )
                || enabled("codeGPUI.typescript.enabled", "CODE_GPUI_TEXTS_PROBE")
                || enabled(
                    "codeGPUI.typescript.enabled",
                    "CODE_GPUI_TYPESCRIPT_PROJECTS_PROBE",
                )
                || practice("codeGPUI.typescript.enabled")
                || enabled("codeGPUI.typescript.enabled", "CODE_GPUI_CELL_TEXTS_PROBE")
                || enabled("codeGPUI.typescript.enabled", "CODE_GPUI_SCENARIOS_PROBE")
                || enabled(
                    "codeGPUI.typescript.enabled",
                    "CODE_GPUI_COMPARISON_TEXTS_PROBE",
                )
                || enabled(
                    "codeGPUI.typescript.enabled",
                    "CODE_GPUI_WINDOW_TEXTS_PROBE",
                ),
            json: enabled("codeGPUI.json.enabled", "CODE_GPUI_JSON_PROBE")
                || practice("codeGPUI.json.enabled")
                || enabled("codeGPUI.json.enabled", "CODE_GPUI_TEXTS_PROBE")
                || enabled("codeGPUI.json.enabled", "CODE_GPUI_EXTENSION_EDITING_PROBE")
                || enabled("codeGPUI.json.enabled", "CODE_GPUI_JSON_SCHEMAS_PROBE")
                || enabled("codeGPUI.json.enabled", "CODE_GPUI_LAUNCHER_PROBE")
                || enabled(
                    "codeGPUI.json.enabled",
                    "CODE_GPUI_CONFIGURATION_FILES_PROBE",
                ),
            css: enabled("codeGPUI.css.enabled", "CODE_GPUI_CSS_PROBE")
                || practice("codeGPUI.css.enabled")
                || enabled("codeGPUI.css.enabled", "CODE_GPUI_EMMET_PROBE")
                || enabled("codeGPUI.css.enabled", "CODE_GPUI_EXTENSION_FILTERS_PROBE")
                || enabled("codeGPUI.css.enabled", "CODE_GPUI_SCENARIOS_PROBE"),
            emmet: enabled("codeGPUI.emmet.enabled", "CODE_GPUI_EMMET_PROBE")
                || practice("codeGPUI.emmet.enabled"),
            markdown: enabled("codeGPUI.markdown.enabled", "CODE_GPUI_MARKDOWN_PROBE")
                || enabled(
                    "codeGPUI.markdown.enabled",
                    "CODE_GPUI_MARKDOWN_PREVIEW_PROBE",
                )
                || enabled(
                    "codeGPUI.markdown.enabled",
                    "CODE_GPUI_MARKDOWN_EDITING_PROBE",
                )
                || enabled(
                    "codeGPUI.markdown.enabled",
                    "CODE_GPUI_MARKDOWN_EDITOR_PROBE",
                )
                || enabled(
                    "codeGPUI.markdown.enabled",
                    "CODE_GPUI_NOTEBOOK_PASTE_PROBE",
                )
                || enabled("codeGPUI.markdown.enabled", "CODE_GPUI_DIAGRAMS_PROBE")
                || enabled("codeGPUI.markdown.enabled", "CODE_GPUI_FORMULAS_PROBE")
                || enabled("codeGPUI.markdown.enabled", "CODE_GPUI_POLICIES_PROBE")
                || enabled("codeGPUI.markdown.enabled", "CODE_GPUI_SYSTEM_DRAG_PROBE"),
            html: enabled("codeGPUI.html.enabled", "CODE_GPUI_HTML_PROBE")
                || enabled("codeGPUI.html.enabled", "CODE_GPUI_HTML_EMBEDDED_PROBE")
                || practice("codeGPUI.html.enabled")
                || enabled("codeGPUI.html.enabled", "CODE_GPUI_EMMET_PROBE")
                || enabled("codeGPUI.html.enabled", "CODE_GPUI_LINKED_EDITING_PROBE")
                || enabled("codeGPUI.html.enabled", "CODE_GPUI_TEXTS_PROBE")
                || enabled("codeGPUI.html.enabled", "CODE_GPUI_CELL_TEXTS_PROBE"),
            notebooks: [
                "CODE_GPUI_JUPYTER_PROBE",
                "CODE_GPUI_AUTO_SAVES_PROBE",
                "CODE_GPUI_NOTEBOOK_COMPARE_PROBE",
                "CODE_GPUI_COMPARED_READING_PROBE",
                "CODE_GPUI_DIAGRAMS_PROBE",
                "CODE_GPUI_FORMULAS_PROBE",
                "CODE_GPUI_LANGUAGE_DETECTION_PROBE",
                "CODE_GPUI_MISSING_EXTENSIONS_PROBE",
                "CODE_GPUI_NOTEBOOK_EDITORS_PROBE",
                "CODE_GPUI_NOTEBOOK_FILES_PROBE",
                "CODE_GPUI_NOTEBOOK_FIND_PROBE",
                "CODE_GPUI_NOTEBOOK_FOLLOWS_PROBE",
                "CODE_GPUI_NOTEBOOK_FORMAT_PROBE",
                "CODE_GPUI_NOTEBOOK_LOOK_PROBE",
                "CODE_GPUI_NOTEBOOK_LAYOUT_PROBE",
                "CODE_GPUI_NOTEBOOK_OUTPUTS_PROBE",
                "CODE_GPUI_NOTEBOOK_CURSORS_PROBE",
                "CODE_GPUI_NOTEBOOK_UNDO_PROBE",
                "CODE_GPUI_NOTEBOOK_LONG_PROBE",
                "CODE_GPUI_NOTEBOOK_TALL_PROBE",
                "CODE_GPUI_NOTEBOOK_FOLDS_PROBE",
                "CODE_GPUI_NOTEBOOK_PEEK_PROBE",
                "CODE_GPUI_NOTEBOOK_DEBUG_PROBE",
                "CODE_GPUI_NOTEBOOK_COLORS_PROBE",
                "CODE_GPUI_NOTEBOOK_PASTE_PROBE",
                "CODE_GPUI_NOTEBOOK_TYPING_PROBE",
                "CODE_GPUI_NOTEBOOK_WINDOWS_PROBE",
                "CODE_GPUI_NOTEBOOK_OUTLINE_PROBE",
                "CODE_GPUI_CELL_LINKS_PROBE",
                "CODE_GPUI_REACH_BARS_PROBE",
                "CODE_GPUI_REACH_NOTEBOOK_PROBE",
                "CODE_GPUI_REMOTE_CHANGES_PROBE",
                "CODE_GPUI_REMOTE_NOTEBOOKS_PROBE",
                "CODE_GPUI_SEARCH_CELLS_PROBE",
            ]
            .iter()
            .any(|probe| enabled("codeGPUI.notebooks.enabled", probe)),
            bundled: self.bundled_extensions(),
        }
    }

    pub(super) fn has_script_tabs(&self) -> bool {
        let builtins = self.builtin_languages();
        if builtins.markdown
            && self.pending_webviews.iter().any(|draft| {
                draft.owner == "vscode.markdown-language-features"
                    && draft.view_type == "markdown.preview"
            })
        {
            return true;
        }
        let known = |doc: &Document| doc.key().is_some();
        if !self.disable_extensions
            && self.tabs.iter().filter_map(Tab::doc).any(known)
            && self.has_own_snippets()
        {
            return true;
        }
        if self.awaits_notebooks() || !self.disable_extensions && !self.awaited.is_empty() {
            return true;
        }
        self.tabs.iter().filter_map(Tab::doc).any(|doc| {
            if doc.key().is_none() {
                return false;
            }
            let language = doc.language();
            if builtins.emmet
                && (matches!(
                    language,
                    "html"
                        | "jade"
                        | "pug"
                        | "slim"
                        | "haml"
                        | "xml"
                        | "xsl"
                        | "css"
                        | "scss"
                        | "sass"
                        | "less"
                        | "stylus"
                        | "javascriptreact"
                        | "typescriptreact"
                        | "php"
                        | "handlebars"
                ) || self
                    .settings
                    .whole(doc.place(), "emmet.includeLanguages", language)
                    .get(language)
                    .is_some_and(Value::is_string))
            {
                return true;
            }
            if document::languages::needs_host(language) {
                return true;
            }
            match language {
                "javascript" | "javascriptreact" | "typescript" | "typescriptreact" => {
                    builtins.typescript
                }
                "json" | "jsonc" | "snippets" => builtins.json,
                "css" | "scss" | "less" => builtins.css,
                "html" => builtins.html,
                "markdown" => builtins.markdown,
                _ => false,
            }
        })
    }

    pub(super) fn start_script_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.host.is_none() && self.has_script_tabs() {
            self.start_host(window, cx);
        }
    }

    pub(super) fn start_host(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let started = self.start_verified_host(None, window, cx);
        if !started {
            self.awaited_in_vain(cx);
        }
        started
    }

    pub(super) fn start_verified_host(
        &mut self,
        trial: Option<&crate::installed::profiles::Snapshot>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Something new only runs where the user trusts the folder.
        let ready = match trial {
            Some(_) => self.can_restart_host(cx),
            None => self.can_turn_extensions(cx),
        };
        if !ready {
            return false;
        }
        let mut paths = Vec::new();
        let (disabled, copies) = if self.disable_extensions {
            (Default::default(), None)
        } else {
            paths.extend(self.extension_paths.iter().cloned());
            match self.workspace.project.profile().and_then(|workspace| {
                self.gallery
                    .profile
                    .launch(&workspace, &self.installed, trial)
            }) {
                Ok(launch) => launch,
                Err(e) => {
                    if self.gallery.profile.approved().is_some() {
                        self.gallery.review_profile = true;
                    }
                    self.message(
                        "error",
                        format!("Cannot load the extension profile. {e:#}"),
                        cx,
                    );
                    return false;
                }
            }
        };
        if let Some(files) = &copies {
            paths.extend(files.iter().map(|file| file.path().to_owned()));
        } else if !self.disable_extensions {
            paths.extend(self.installed.iter().cloned());
        }
        let first_far = self.add_far_extensions(&mut paths);
        self.developer.marks.forget(developer::startup::READY);
        self.developer.marks.forget(developer::startup::HOST);
        self.developer.marks.set(developer::startup::HOST);
        let mut off = disabled.clone();
        off.extend(self.developer.hidden().iter().cloned());
        off.extend(crate::cli::session().without.iter().cloned());
        let refused = self.refused_packages();
        off.extend(refused.keys().cloned());
        let metered = self.metered_for_host();
        let policies = self.policies_for_host();
        let mut builtins = self.wanted_builtins();
        // Notebooks stay text in Restricted Mode.
        builtins.notebooks &= self.is_trusted();
        let (host, events) = match Host::start(
            &self.workspace,
            &paths,
            &off,
            builtins,
            self.profiles.host_files(),
            host::Conditions {
                focused: window.is_window_active(),
                active: self.activity.active(),
                theme: self.chosen_theme(cx),
                plain: self.developer.is_plain(),
                metered,
                reader: self.reader_optimized(),
                policies,
                restricted: self.restricted_mode(&paths, first_far),
                window: self.app_links.own(),
            },
            self.channels.extension_logs().as_deref(),
        ) {
            Ok(pair) => pair,
            Err(err) => {
                self.message("error", format!("{err:#}"), cx);
                return false;
            }
        };
        self.host_task = None;
        self.clear_host(window, cx);
        self.gallery.disabled = disabled;
        self.gallery.turned_on = None;
        self.gallery.rules.refused = refused;
        self.host = Some(host);
        self.mount(false, window, cx);
        self.tell_policies();
        self.drop_owned(notices::model::Owner::Profile, cx);
        // Before anything that makes the host answer with its own list.
        if !self.debug.points.is_empty() {
            self.send(json!({"type":"debug","action":"sync","points":self.debug.points}));
        }
        self.refresh_launch();
        self.restart_scripts();
        if self.debug.is_inactive {
            self.send(json!({"type":"debug","action":"activate","value":false}));
        }
        if !self.debug.exception_settings.is_empty() {
            self.send(json!({"type":"debug","action":"restoreExceptions","settings":self.debug.exception_settings}));
        }
        if !self.debug.data.is_empty() {
            self.send(json!({"type":"debug","action":"restoreData","data":self.debug.data}));
        }
        if !self.debug.functions.is_empty() {
            self.send(json!({"type":"debug","action":"restoreFunctions","functions":self.debug.functions}));
        }
        for (ix, tab) in self.tabs.iter().enumerate() {
            if let Some(doc) = tab.own_text()
                && doc.key().is_some()
            {
                self.send(doc.snapshot(ix == self.active))
            }
        }
        self.reopen_windows(window, cx);
        // Extensions may read what they could not read at the start.
        if self.reads_notebooks() {
            self.recall_drafts(window, cx);
        }
        self.tell_drafts();
        self.ask_for_notebooks(cx);
        self.ask_for_all_cells();
        if self.session.is_some() && !self.disable_extensions && !self.pending_webviews.is_empty() {
            self.send(json!({"type":"restoreWebviews", "panels":self.pending_webviews}));
        }
        self.recover_custom(cx);
        self.sync_tabs();
        self.ask_for_address();
        self.tell_about_server();
        self.host_task = Some(cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = events.recv().await {
                let heard = Self::hear(&this, event, cx, |this, event, window, cx| {
                    if let Err(e) = this.handle(event, window, cx) {
                        this.message("error", e.to_string(), cx);
                    }
                    cx.notify();
                });
                if heard.is_err() {
                    break;
                }
            }
        }));
        true
    }

    pub(super) fn clear_host(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sticky.clear();
        self.forget_compared_texts();
        self.folder_changes.host_revision = 0;
        if self.session.is_some() {
            self.pending_webviews = self.webview_drafts();
        }
        self.disconnect_saves(cx);
        self.explorer.cancel_pending();
        self.timeline = timeline::Timeline::new(cx);
        self.variables.disconnect();
        self.outline.disconnect();
        self.crumbs.disconnect();
        self.host = None;
        self.end_tools();
        self.forget_offers(window, cx);
        self.end_searches();
        self.accounts.now = Default::default();
        self.git_api = Default::default();
        self.extension_paste = Default::default();
        self.testing = Default::default();
        self.clear_results(window, cx);
        self.drop_refactoring(window, cx);
        self.forget_test_filter();
        self.empty_views = Default::default();
        self.coverage.clear(cx);
        self.scm = Default::default();
        if matches!(self.picker, Some(Picker::Extension { .. })) {
            self.dismiss(window, cx);
        }
        self.refresh_file_icons(cx);
        self.cancel_completion(cx);
        self.completion.forget_host();
        self.refresh_inline(false, None, (false, None), window, cx);
        self.signatures = Default::default();
        self.reset_smart_select();
        self.refresh_layer(|l| &mut l.inlays, false, cx);
        self.refresh_colors(false, cx);
        self.refresh_layer(|l| &mut l.tokens, false, cx);
        self.read_with_grammars(false, cx);
        self.refresh_folding(false, cx);
        self.refresh_lenses(false, cx);
        self.refresh_document_links(cx);
        self.highlights.enabled = false;
        self.refresh_highlights(true, cx);
        self.linked_editing.enabled = false;
        self.relink_names(cx);
        self.dismiss_symbols(window, cx);
        self.reset_hierarchy(window, cx);
        self.last_tabs = None;
        self.held.clear();
        self.viewports.clear();
        self.more = Default::default();
        self.forget_host_progress();
        self.forget_host_notices();
        self.watch_progress(cx);
        self.gutters.clear(cx);
        self.decorations.clear(cx);
        self.file_decorations = Default::default();
        self.hide_hover(cx);
        self.code_actions = Default::default();
        self.forget_actions(window, cx);
        self.language = Default::default();
        self.disconnect_notebooks();
        self.end_all_edits();
        self.tasks.disconnected();
        self.drop_extension_terminals(window, cx);
        self.test_marks.forget();
        self.debug.reset();
        self.debug.languages = None;
        self.repl.reset(window, cx);
        self.sync_debug_markers(cx);
        self.extensions.clear();
        self.set_contributed_preferences(Vec::new(), cx);
        self.extension_runtime.clear();
        self.tools_lose_host();
        self.builtin_commands.clear();
        self.gallery.inactive.clear();
        self.gallery.builtins.clear();
        self.apply_languages(vec![], cx);
        self.comment_syntax.clear();
        self.bracket_pairs.clear();
        self.language_rules.set(Default::default());
        self.brackets.forget_rules();
        self.typing.set(Vec::new());
        self.contributions.set(None, cx);
        self.contributed_themes.clear();
        self.formatters = Default::default();
        self.refresh_color_themes(None, cx);
        self.problems.clear();
        self.quiet_problems.clear();
        self.problem_view.marks.clear();
        self.ports.receive(vec![]);
        self.ports.edit = None;
        self.refresh_problems();
        self.receive_comments(Default::default(), window, cx);
        self.comments.opened = false;
        self.leave_tab(Bottom::Comments);
        self.sync_diagnostics(cx);
        self.forget_pieces();
        let saved_views = self.snapshot_views();
        if matches!(self.picker, Some(Picker::ViewLocation(_))) {
            self.dismiss(window, cx);
        }
        if self.sidebar == Sidebar::Views {
            self.sidebar = Sidebar::Extensions;
        }
        self.views.clear();
        self.page_files = Default::default();
        self.insets = Default::default();
        let bar = std::mem::take(&mut self.secondary);
        self.secondary.width = bar.width;
        self.secondary.first = (bar.first).or(bar.before.map(|_| maximized::First::MAXIMIZED));
        self.sidebar_visible |= bar.before.is_some_and(|before| before.sidebar);
        self.bottom_visible |= bar.before.is_some_and(|before| before.bottom);
        self.restore_views(saved_views);
        self.trees.clear();
        self.tree_messages.clear();
        self.status.clear();
        self.language_status.clear();
        self.channels.host_stopped();
        self.frame.variables.clear();
        self.reset_multi_diffs();
        self.release_all_pages(window, cx);
        self.forget_asked();
        for i in (0..self.tabs.len()).rev() {
            if let Tab::Virtual(doc) = &self.tabs[i]
                && doc.dirty()
            {
                let text = doc.editor.read(cx).value();
                self.remove(i, window, cx);
                self.new_file(window, cx);
                self.tabs[self.active]
                    .editor()
                    .unwrap()
                    .update(cx, |s, cx| s.set_value(text, window, cx));
                self.changed(self.active, window, cx);
                self.message(
                    "warn",
                    "The provider disconnected. Your edits are in an untitled editor.",
                    cx,
                );
            } else if matches!(self.tabs[i], Tab::Custom(_)) {
                self.editor_ends(i, window, cx);
            } else if matches!(&self.tabs[i], Tab::Web(_))
                || matches!(&self.tabs[i], Tab::Virtual(doc) if doc.history.is_none() && doc.page.is_none())
                || matches!(&self.tabs[i], Tab::Diff(editor, _) if editor.git.is_none() && editor.history.is_none() && !editor.original.starts_with("code-gpui-"))
                || matches!(&self.tabs[i], Tab::Images(pair) if pair.origin.provided && pair.pages.is_none())
            {
                self.remove(i, window, cx);
            }
        }
    }

    fn handle(
        &mut self,
        event: Event,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        if self.refuses(&event) {
            return Ok(());
        }
        match event {
            Event::Authority(resolved) => self.authority_resolved(resolved),
            Event::AuthorityName { name } => {
                if let Some(authority) = self.authority() {
                    crate::remote::call(authority, &name);
                    self.title(window);
                }
            }
            Event::FolderNames { folders } => {
                crate::remote::provided::call(folders);
                self.title(window);
            }
            Event::MovedThere { path, new_path } => {
                self.history_moved_there(&[(&path, &new_path)], cx);
                self.remap_entry(&path, Some(&new_path), window, cx);
                self.workspace.refresh();
            }
            Event::GitThere(news) => self.hear_git_there(news, window, cx),
            Event::RequestTrust => self.ask_for_trust(window, cx),
            Event::BrowserTab(request) => self.handle_browser(request,window,cx),
            Event::BrowserTools { line, message } => self.use_tools(line, message),
            Event::ReviewComments(data) => self.receive_comments(*data, window, cx),
            Event::EditorInset(request) => self.handle_inset(*request, window, cx)?,
            Event::ReviewSubmitted {token} => self.review_submitted(token, window, cx),
            Event::ReviewPicture {id, data} => {
                self.comments.pictures.insert(id, data.into());
                cx.notify();
            }
            Event::FocusComments => self.show_bottom(Bottom::Comments, window, cx),
            Event::CommentCommand {id,file} => self.comment_command(&id,file,window,cx),
            Event::Diff(request) => self.open_diff(*request, window, cx),
            Event::ImageDiff(request) => self.open_image_diff(*request, window, cx),
            Event::CustomDiff(request) => self.open_custom_diff(*request, window, cx),
            Event::ComparedPage { id, side, whole, error } => {
                self.compared_failed(&id, (side, whole), error, window, cx)
            }
            Event::CompareAgain { id } => self.pages_again(&id, window, cx),
            Event::MultiDiff(request) => self.open_multi_diff(*request, window, cx),
            Event::MultiDiffText(texts) => self.multi_diff_text(*texts, cx),
            Event::MultiDiffFiles { source, files } => self.multi_diff_files(&source, files, cx),
            Event::MultiDiffChanged { uri } => self.multi_diff_changed(&uri, cx),
            Event::ReserveUntitled {number} => self.untitled = self.untitled.max(number),
            Event::VirtualDocument(event) => self.virtual_document(*event, window, cx),
            Event::VirtualLabels { labels } => self.virtual_labels(labels, window, cx),
            Event::Playground { texts } => self.pieces_known(texts, cx),
            Event::VirtualEncoding { request_id, uri, model, encoding } => {
                let draft = self.tabs.iter_mut().find_map(|tab| match tab {
                    Tab::Virtual(doc) if doc.uri == uri && doc.model == model => doc.draft.as_mut(),
                    _ => None,
                });
                let ok = draft.is_some();
                if let Some(draft) = draft {
                    draft.encoding = encoding;
                    cx.notify();
                }
                self.reply(request_id, ok, Value::Null);
            }
            Event::VirtualMove { request_id, uri, model, version, to, language_id, writable } => {
                let to = to.map(|label| (label, language_id, writable));
                let ok = self.virtual_move((&uri, model, version), to, window, cx);
                self.reply(request_id, ok, Value::Null);
            }
            Event::VirtualSaveRequest {request_id, uri, model, version} => {
                if let Some(i) = self.tabs.iter().position(|tab| matches!(tab, Tab::Virtual(doc)
                    if doc.uri == uri && doc.model == model && doc.version == version && doc.writable)) {
                    self.request_save(i, saving::Reason::Extension(request_id), window, cx);
                } else {
                    self.reply(request_id, false, Value::Null);
                }
            }
            Event::VirtualPrepared { request_id, uri, session, version } => {
                let doc = self.tabs.iter_mut().find_map(|tab| match tab {
                    Tab::Virtual(doc) if doc.uri == uri => Some(doc),
                    _ => None,
                });
                let ok = doc.is_some_and(|doc| doc.prepared(session, version, cx));
                self.reply(request_id, ok, Value::Null);
            }
            Event::VirtualWritten {uri, model, version, session, cancelled, error} => {
                if let Some(ix) = self.tabs.iter().position(|tab| matches!(tab, Tab::Virtual(doc)
                    if doc.uri == uri && doc.model == model && doc.pending_write(session,version))) {
                    match cancelled {
                        true => self.end_provider_wait(ix, false),
                        false => self.virtual_written(ix,error,window,cx),
                    }
                }
            }
            Event::VirtualSelection {uri, version, model, anchor, active_position, secondary} => {
                if let Some(doc) = self.virtual_editor(&uri) && doc.version == version && doc.model == model {
                    self.selection_input.command(&doc.editor);
                    super::multi_cursor::set(&doc.editor, (anchor,active_position), &secondary, cx);
                }
            }
            Event::Comparison { version, texts } => self.compared_texts(version, texts, cx),
            Event::DiffReveal { tab_id, modified, version, start, end, kind } => {
                if start <= end && kind <= 3 {
                    for group in 0..self.groups.len() {
                        if self.groups.hides(group) {
                            continue;
                        }
                        if let Some(tab @ Tab::Diff(editor, _)) = self.groups.selected(group).and_then(|ix| self.tabs.get(ix))
                            && editor.version == version && editor.modified == modified && tab.tab_id() == tab_id
                        {
                            editor.reveal(start, end, kind);
                            cx.notify();
                            break;
                        }
                    }
                }
            }
            Event::VirtualReveal {
                uri,
                start,
                end,
                kind,
            } => {
                if let Some(doc) = self.virtual_editor(&uri) {
                    Self::reveal_editor(&doc.editor, start, end, kind, cx);
                }
            }
            Event::ScmGutter {
                session,
                ranges,
                label,
                original,
                resource,
                menu,
            } => {
                let origin = (resource, menu);
                self.receive_scm_gutter(session, ranges, label, original, origin, cx);
            }
            Event::NavigateScmChange { previous } => self.navigate_scm_change(previous, cx),
            Event::MoreReveal { id, version, start, end, kind } => {
                if start <= end && kind <= 3 {
                    self.reveal_more(&id, version, (start, end), kind, cx);
                }
            }
            Event::MoreSelect { id, version, selections } => {
                self.select_more(&id, version, &selections, window, cx)
            }
            Event::Decorations { update } => {
                if let Some(update) = self.ready_more(update, window, cx) {
                    self.decorate(update, cx);
                }
            }
            Event::FileDecorationProviders { enabled } => {
                self.file_decorations.enable(enabled);
                self.watch_names(f32::from(window.viewport_size().height), cx);
            }
            Event::TimelineCommand { id, path } => self.timeline_command(&id, path, window, cx),
            Event::Timeline(page) => self.timeline.receive(*page),
            Event::TimelineMenus { id, menus } => self.timeline.receive_menus(id, menus),
            Event::TimelineText(text) => self.compare_with_row(*text, window, cx),
            Event::Ports { ports } => self.ports.receive(ports),
            Event::FoundThere { id, path, lines } => {
                self.told_there(id, distant::search::Told::Lines(path, lines));
            }
            Event::CellsThere { id, path, cells } => {
                self.told_there(id, distant::search::Told::Cells(path, cells));
            }
            Event::NamesThere { id, paths } => {
                self.told_there(id, distant::search::Told::Names(paths));
            }
            Event::SearchedThere {
                id,
                paths,
                limited,
                unable,
                notes,
                error,
            } => {
                notes.into_iter().for_each(|note| self.log(note));
                let end = distant::search::End {
                    open: paths,
                    limited,
                    unable,
                };
                let end = error.map_or(Ok(end), |error| Err(anyhow::anyhow!(error)));
                self.told_there(id, distant::search::Told::End(end));
            }
            Event::PortInput {
                request_id,
                kind,
                key,
                value,
            } => self.ask_port(request_id, &kind, key, value, window, cx),
            Event::DismissPortInput { request_id } => self.dismiss_port_edit(request_id, cx),
            Event::FileDecorations { version, entries } => self.file_decorations.receive(version, entries),
            Event::RevealRange {
                path,
                tab_id,
                start,
                end,
                kind,
            } => self.reveal_range(&path, tab_id.as_deref(), start, end, kind, cx),
            Event::MoveTab { request_id, tab_id, index, column, preserve_focus } => {
                let moved = self.move_tab(&tab_id, index, column, preserve_focus, window, cx);
                self.reply(request_id, moved, Value::Null);
            }
            Event::CloseTabs {
                request_id,
                ids,
                close_groups,
                preserve_focus,
            } => {
                let closed = self.close_group_tabs(&ids,&close_groups, preserve_focus, window, cx);
                self.reply(request_id, closed, json!(closed));
            }
            Event::PasteSupport(support) => self.extension_paste.support = support,
            Event::Clipboard {
                request_id,
                operation,
                text,
            } => self.clipboard_request(request_id, &operation, text, window, cx),
            Event::FileDialog(dialog) => self.file_dialog(dialog, window, cx),
            Event::ModalMessage(message) => self.modal_message(message, window, cx),
            Event::ProxySignIn { request_id, place, tries } => {
                self.answer_proxy(request_id, cx, move |_| {
                    let found = sign_in::for_extension(place, tries);
                    found.map_or(Value::Null, |found| {
                        json!({"username": found.user, "password": found.password})
                    })
                });
            }
            Event::ProxyAccount { request_id, place, password } => {
                self.answer_proxy(request_id, cx, move |choice| {
                    json!(sign_in::ticket(place, password, choice))
                });
            }
            Event::SystemProxy { request_id, url } => {
                let find = cx.background_executor().spawn(async move {
                    let url = url::Url::parse(&url);
                    url.map_or(proxies::DIRECT.into(), |url| proxies::of_system(&url))
                });
                cx.spawn(async move |app, cx| {
                    let found = json!(find.await);
                    let _ = app.update(cx, |app, _| app.reply(request_id, true, found));
                })
                .detach();
            }
            Event::WorkspaceFolders(edit) => self.edit_folders(edit, window, cx),
            Event::Power(request) => {
                if let Some(host) = self.host.as_mut() {
                    host.power.submit(request, &host.sender);
                }
            }
            Event::Progress(progress) => self.show_progress(progress, cx),
            Event::Announce { text } => self.speak(&text, cx),
            Event::Signal { name, asked } => self.host_signal(&name, asked, cx),
            Event::ScmValidation { handle, revision, text, cursor, validation } => {
                if let Some(entry) = self.scm.entries.get_mut(&handle)
                    && entry.model.input.revision == revision
                    && entry.matches_input(&text, cursor, cx)
                {
                    entry.model.input.validation = validation;
                }
            }
            Event::RowMenus { place, menus } => self.contributions.spots.set(place, menus),
            Event::RowMenu { id, items, says } => self.spot_reply(id, items, says, window, cx),
            Event::MessageAction { handle, running } => {
                self.contributions.spots.message_runs(handle, running);
            }
            Event::ScmMenus { handle, actions } => {
                if let Some(entry) = self.scm.entries.get_mut(&handle) {
                    entry.model.actions = actions;
                }
            }
            Event::Scm { handle, provider } => self.update_provider(handle, provider, window, cx),
            Event::Git { request_id, call } => self.git_api_call(request_id, call, window, cx),
            Event::GitRepositories { request_id } => self.git_repositories(request_id, cx),
            Event::GitRepositoryChanged { root } => {
                if self.git_root() == root.as_path() && self.git_task.is_none() {
                    self.refresh_git(cx);
                }
            }
            Event::Testing { snapshot } => self.testing = snapshot,
            Event::TestMarks { file, version, marks } => self.mark_tests(file, version, marks, cx),
            Event::TestResults { runs, removed } => self.update_results(runs, removed, window, cx),
            Event::TestCoverage { files, tests } => self.coverage_files(files, tests, cx),
            Event::TestCoverageFilter { in_editor } => self.pick_coverage_test(in_editor, window, cx),
            Event::TestCoverageDetails(details) => self.coverage_details(details, cx),
            Event::PeekTestError { request_id, test } => {
                let found = self.peek_first_error(&test, window, cx);
                self.reply(request_id, true, json!(found));
            }
            Event::RevealTest {
                id,
                open,
                focus,
                hidden,
            } => {
                if hidden && !self.has_filter_term(test_filter::HIDDEN) {
                    self.toggle_test_filter(test_filter::HIDDEN, window, cx);
                }
                self.reveal_test(id, open, focus, window, cx)
            }
            Event::Debug { update } => self.handle_debug(update, window, cx),
            Event::Tree { mut tree, show, preserve, reveal } => {
                let id = tree.id.clone();
                self.take_tree_message(&id, std::mem::take(&mut tree.message), cx);
                let ix = if let Some(ix) = self.trees.iter().position(|(t, _)| t.id == tree.id) {
                    tree.follow(&mut self.trees[ix].0);
                    self.trees[ix].0 = tree;
                    ix
                } else {
                    self.trees.push((tree, Default::default()));
                    self.trees.len() - 1
                };
                self.sift_tree(list_commands::List::Tree(ix));
                if show {
                    self.view_arrived(&id, preserve, window, cx);
                }
                let (tree, scroll) = &self.trees[ix];
                if let Some(handle) = reveal
                    && let Some(row) = tree.rows.iter().position(|r| r.handle == handle)
                {
                    scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                }
            }
            Event::TreeMenus { id, token, actions } => {
                if let Some((tree, _)) = self.trees.iter_mut().find(|(t, _)| t.id == id && t.token == token) {
                    tree.actions = actions;
                }
            }
            Event::DisposeTree { id } => {
                if let Some(ix) = self.trees.iter().position(|(tree, _)| tree.id == id) {
                    self.trees.remove(ix);
                    self.tree_messages.remove(&id);
                    self.forget_view(&id, window, cx);
                    self.sync_panels();
                }
            }
            Event::Secret {
                request_id,
                extension,
                operation,
            } => {
                #[cfg(feature = "smoke")]
                if std::env::args_os()
                    .nth(1)
                    .is_some_and(|arg| arg == "--smoke-test")
                    && std::env::var_os("CODE_GPUI_CLAUDE_VSIX").is_some()
                {
                    // Third-party UI smoke tests never read or update stored secrets.
                    self.reply(request_id, true, Value::Null);
                    return Ok(());
                }
                if let Some(host) = &self.host {
                    let sender = host.sender.clone();
                    cx.background_spawn(async move {
                        let result = host::secrets::perform(&extension, operation);
                        let _ = sender.send(json!({"type":"result","requestId":request_id,
                            "ok":result.is_ok(),"value":result.ok()}));
                    })
                    .detach();
                }
            }
            Event::ExtensionRequest { request_id, ask } => {
                self.extension_request(request_id, ask, window, cx)
            }
            Event::ExtensionUri {
                request_id,
                id,
                name,
                url,
            } => self.ask_extension_uri(request_id, &id, &name, &url, window, cx),
            Event::AppLink { url } => {
                if let Some(link) = app_links::Link::read(&url) {
                    self.open_link(link, window, cx);
                }
            }
            Event::OpenExternal {
                request_id,
                url,
                clicked,
            } => {
                #[cfg(feature = "smoke")]
                if services::smoke_test() && cx.try_global::<smoke::MessageProbe>().is_none() {
                    self.reply(request_id, false, json!(false));
                    return Ok(());
                }
                let Some(host) = &self.host else {
                    return Ok(());
                };
                let sender = host.sender.clone();
                let from = match clicked {
                    true => sites::From::Workspace,
                    false => sites::From::Extension,
                };
                let opening = self.visit(&url, from, window, cx);
                cx.spawn_in(window, async move |_, _| {
                    let opened = opening.await;
                    let _ = sender.send(
                        json!({"type":"result","requestId":request_id,"ok":opened,"value":opened}),
                    );
                })
                .detach();
            }
            Event::Accounts(now) => self.accounts.now = now,
            Event::Consent(consent) => {
                let request_id = consent.request_id;
                let Some(host) = &self.host else {
                    return Ok(());
                };
                let sender = host.sender.clone();
                let [question, details] = consent.text();
                let prompt = window.ask(
                    PromptLevel::Info,
                    &question,
                    Some(&details),
                    &["Cancel", "Allow"],
                    cx,
                );
                cx.spawn_in(window, async move |_, _| {
                    let _ = sender.send(json!({"type":"result","requestId":request_id,
                        "ok":matches!(prompt.await, Ok(1))}));
                })
                .detach();
            }
            Event::NotebookKernel { id, kernel } => {
                if let Some(index) = self.notebook_by_id(&id)
                    && let Tab::Notebook(book) = &mut self.tabs[index]
                {
                    book.kernel = kernel;
                    cx.notify();
                }
            }
            Event::NotebookVariables { repl, rows } => self.receive_variables(repl, rows, cx),
            Event::NotebookFiles { patterns } => self.notebook_files = patterns,
            Event::TerminalProfiles { profiles } => self.receive_offers(profiles, window, cx),
            Event::NotebookCompared(compared) => self.notebook_compared(*compared, cx),
            Event::NotebookEdits { request_id, edits } => {
                let selections = self.apply_notebook_edits(edits, window, cx);
                self.reply(request_id, selections.is_some(), json!(selections));
            }
            Event::EditGroup { group, op } => match op {
                host::EditGroup::Open => self.begin_edits(group),
                host::EditGroup::Part => self.go_on_with(group),
                host::EditGroup::Close => self.end_edits(group),
            },
            Event::CellTexts { request_id, edits } => {
                let ok = self.write_cells(edits, window, cx);
                self.reply(request_id, ok, Value::Null);
            }
            Event::TidyCells { request_id, id, revision, step, typing } => {
                let ok = self.tidy_cells(&id, revision, step, typing, window, cx);
                self.reply(request_id, ok, Value::Null);
            }
            Event::Notebook { event, request_id } => {
                let view = self.show_notebook(event, window, cx);
                if let Some(request_id) = request_id {
                    self.reply(request_id, view.is_some(), json!({"view":view}));
                }
            }
            Event::SelectProductIconTheme =>self.pick_icon_theme(file_icons::Kind::Product,window,cx),
            Event::Window(request) => self.window_request(request, window, cx),
            Event::SelectTheme => self.pick_theme(None, window, cx),
            Event::PreviewTheme { id } => self.keep_theme_preview(id, cx),
            Event::SearchExtensions { query } => self.search_for(query, window, cx),
            Event::Formatters(formatters) => self.formatters = formatters,
            Event::Themes { items, selected } => {
                self.contributed_themes = items;
                self.refresh_color_themes(selected.as_deref(), cx);
                self.send_color_theme(cx);
                if matches!(self.picker, Some(Picker::Themes)) {
                    self.filter(cx);
                }
            }
            Event::TabMenu { id, items } => self.tab_reply(id, &items, window, cx),
            Event::LineMenu { id, items } => self.line_reply(id, &items, window, cx),
            Event::ExplorerMenu { id, items } => self.explorer_reply(id, &items, window, cx),
            Event::PageMenu { id, items } => self.page_menu_reply(id, &items, window, cx),
            Event::Menus(menus) => {
                self.contributions.set(Some(menus), cx);
                if matches!(self.picker, Some(Picker::Commands)) {
                    self.filter(cx)
                }
            }
            Event::Mode {
                path,
                language_id,
                version,
            } => {
                if let Some(ix) = self.key_index(&path)
                    && self.text_at(&path).is_some_and(|doc| doc.version == version)
                {
                    self.in_text_at(&path, |app| app.set_mode(ix, language_id, false, cx));
                }
            }
            Event::LanguageComments { language_id, comments } => {
                if let Some(syntax) = comments {
                    self.comment_syntax.insert(language_id, syntax);
                } else {
                    self.comment_syntax.remove(&language_id);
                }
                self.brackets.forget_rules();
            }
            Event::EditorTypes { types, more } => {
                self.editor_types = types;
                if !more {
                    self.choose_early_editors(window, cx);
                }
                self.ask_for_all_pages(window, cx);
                cx.notify();
            }
            Event::TextHeld { path, version } => self.text_held(path, version),
            Event::TypingOverrides { ids } => {
                self.typing.set(ids);
                cx.notify();
            }
            Event::LanguageRules { language_id, rules } => {
                self.language_rules
                    .change(language_id, rules.map(|rules| *rules));
                self.brackets.forget_rules();
            }
            Event::LanguageBrackets { language_id, brackets } => {
                if let Some(pairs) = brackets {
                    self.bracket_pairs.insert(language_id, pairs);
                } else {
                    self.bracket_pairs.remove(&language_id);
                }
            }
            Event::TokenInfo(info) => self.receive_token_info(info, cx),
            Event::ConditionNames { names } => {
                self.contributions.asked.ask(names);
                cx.notify();
            }
            Event::ContextKeys { values } => self.receive_context_keys(values, cx),
            Event::TitleVariables { values } => {
                self.frame.variables = values;
                cx.notify();
            }
            Event::StoredKeys { items } => self.receive_stored_keys(items, cx),
            Event::StartupInfo { marks, extensions } => {
                self.receive_startup(marks, extensions, window, cx);
            }
            Event::RuntimeInfo { extensions } => self.receive_running(extensions),
            Event::HostProfile(news) => self.receive_host_profile(news, cx),
            Event::SystemInfo(info) => self.receive_system_info(info, cx),
            Event::HostInspector { address, error } => {
                self.receive_host_debugger(address, error, cx);
            }
            Event::HostStuck(news) => self.receive_stuck_host(news),
            Event::Pulse { id } => self.receive_pulse(id, cx),
            Event::ExtensionRuntime(runtime) => {
                self.extension_runtime.insert(runtime.id.to_ascii_lowercase(), runtime);
            }
            Event::MissingExtension { id, needs } => self.lacks_extension(&id, &needs, cx),
            Event::Ready {
                brackets,
                comments,
                rules,
                icons,
                extensions,
                builtins,
                builtin_commands,
                preferences,
                setting_defaults,
                default_sources,
                inactive,
                modes,
                locale,
                late,
            } => {
                if self.finish_install(Some((&extensions, &inactive)), window, cx) {
                    return Ok(());
                }
                self.finish_turning_on();
                if !late {
                    self.developer.marks.set(developer::startup::READY);
                }
                if let Some(host) = &mut self.host {
                    host.publish_roots(&extensions);
                }
                self.gallery.inactive = inactive;
                self.gallery.builtins = builtins;
                self.note_updated_extensions();
                self.refresh_file_icons(cx);
                self.register_icons(icons, cx);
                self.apply_languages(modes, cx);
                self.lookalikes.locale = locale;
                self.comment_syntax = comments;
                self.bracket_pairs = brackets;
                self.language_rules.set(rules);
                self.brackets.forget_rules();
                let count = extensions.len();
                if late {
                    self.log(format!("{count} extension(s) run now."));
                } else {
                    if self.side_visible(Sidebar::Git)
                        || self.inner_open(view_locations::Inner::Repositories)
                    {
                        self.send(json!({"type":"scm", "op":"open"}));
                    }
                    if self.side_visible(Sidebar::Testing) {
                        self.test_action("open", None, cx);
                    }
                    self.greet_shells(cx);
                    self.tell_usual_shell(true, cx);
                    self.log(format!("Extension host started with {count} extension(s)."));
                    self.tell_pieces();
                }
                self.extensions = extensions;
                self.open_waiting_links(cx);
                self.tools_get_host();
                self.builtin_commands = builtin_commands;
                for command in &mut self.builtin_commands {
                    if let Some(title) = locale::command(&command.title) {
                        command.english = Some(std::mem::replace(&mut command.title, title));
                    }
                }
                self.set_contributed_preferences(preferences,cx);
                self.default_sources = default_sources;
                if self.settings.defaults != setting_defaults {
                    self.settings.defaults = setting_defaults;
                    self.apply_settings(cx);
                }
                if matches!(self.picker, Some(Picker::Commands)) {
                    self.filter(cx)
                }
            }
            Event::ExtensionsRefused { reason } => self.extensions_refused(&reason, window, cx),
            Event::TestsEnded { code } => self.end_tests(Some(code), cx),
            Event::Stopped if self.develops() && crate::cli::session().develop.tests.is_some() => {
                self.end_tests(None, cx);
            }
            Event::Stopped => {
                if self.finish_install(None, window, cx) || self.restart_for_turned_on(window, cx) {
                    return Ok(());
                }
                let incomplete = self.tabs.iter().any(|t| t.binary().is_some_and(|e| e.dirty && !e.backed_up));
                self.clear_host(window, cx);
                self.awaited_in_vain(cx);
                self.message(
                    "error",
                    if incomplete { "The extension host stopped before all custom editor changes were backed up. Recent changes may be lost." }
                    else { "The extension host stopped. Restart extensions to recover backed-up custom editor changes." },
                    cx,
                );
            }
            Event::DebugOutside { request_id, run } => self.debug_outside(request_id, &run, cx),
            Event::ShellBusy { request_id, pid } => self.tell_whether_busy(request_id, pid, cx),
            Event::TaskConfirm { request_id, review } => {
                self.review_task(request_id, review, window, cx)
            }
            Event::Task { event } => self.task_event(event, window, cx),
            Event::Terminal { event } => {
                if let Some(event) = self.terminal_in_turn(event, window, cx) {
                    self.terminal_event(event, window, cx)?;
                }
            }
            Event::TerminalEnvironment { folders } => self.accept_terminal_environment(folders, cx),
            Event::Output { text } => self.log(text),
            Event::OutputChannel(event)=>self.channel_event(event,window,cx),
            Event::ChannelAppend{id,offset,text}=>self.append_output(id,offset,text),
            Event::Message { level, text, silent: true, .. } => self.list_message(&level, text, cx),
            Event::Message { request_id, level, text, source, .. } => {
                self.extension_message(request_id, &level, text, source.map(Into::into), cx)
            }
            Event::LanguageStatus {
                window,
                revision,
                items,
            } => {
                let window = window.unwrap_or(self.groups.front_window());
                self.language_status.replace(window, revision, items);
            }
            Event::Status(entry) => self.update_status(*entry),
            Event::Tip { request, text } => self.show_tip(request, text, cx),
            Event::Diagnostics { items } => {
                let (quiet, items) = (items.into_iter()).partition(|item| item.severity == "hint");
                self.quiet_problems = quiet;
                if self.problems != items {
                    self.problem_view.marks = problems::marks(&items);
                    self.problems = items;
                    self.refresh_problems();
                }
                self.sync_diagnostics(cx);
                self.resume_auto_saves(window, cx);
            }
            Event::Open {
                path, encoding,
                request_id,
                placement,
                any,
            } => {
                if self.waits_for(&path, encoding.is_some()) {
                    // The answer has to wait until the file is here.
                    let limit = match any {
                        true => self.bytes_to_open(&path),
                        false => self.most_bytes(&path),
                    };
                    let file = path.clone();
                    let again = Event::Open { path, encoding, request_id, placement, any };
                    self.loads_then(&file, limit, window, cx, move |app, w, cx| {
                        if let Err(error) = app.handle(again, w, cx) {
                            app.log(format!("{error:#}"));
                        }
                    });
                    return Ok(());
                }
                let opened = match encoding {
                    Some(id) => document::TextEncoding::parse(&id)
                        .filter(|format| self.open_encoded(&path, Some(format.encoding), placement, window, cx))
                        .and_then(|_| self.index(&workspace::canonicalize(&path).unwrap_or(path))),
                    None if any && self.index(&path).is_none() => {
                        self.open_file_as(&path, None, true, placement, window, cx)
                    }
                    None => self.open_text_view(&path, placement, window, cx),
                };
                let id = opened.and_then(|ix| self.tabs.get(ix))
                    .filter(|tab| matches!(tab, Tab::Doc(_) | Tab::Linked(_))).map(Tab::tab_id);
                self.reply(request_id, opened.is_some(), json!(id));
            }
            Event::Selection {path, tab_id, version, anchor, active_position, secondary} => {
                let twin = self.twin_text_at(&path, tab_id.as_deref());
                if let Some(editor) = &twin {
                    super::multi_cursor::set(editor, (anchor, active_position), &secondary, cx);
                }
                let view = self.text_view_index(&path, tab_id.as_deref()).filter(|_| twin.is_none());
                self.in_text_at(&path, |app| {
                    if let Some(ix) = view
                        && let Some(doc) = app.text_of(ix)
                        && version.is_none_or(|v|v == doc.version && doc.editor.read(cx).value() == doc.text) {
                        let editor = app.tabs[ix].text_editor().unwrap();
                        app.selection_input.command(editor);
                        super::multi_cursor::set(editor, (anchor,active_position), &secondary, cx);
                    }
                });
            }
            Event::EditorOptions {path,tab_id,version,options} => {
                if let Some(ix) = self.text_view_index(&path, tab_id.as_deref()).and_then(|ix| self.text_index(ix)) {
                    self.in_text_at(&path, |app| app.editor_options(ix,version,&options,cx));
                }
            }
            Event::Indentation {path,version,command,request_id} => {
                let current = self.tabs.get(self.active).and_then(Tab::text).is_some_and(|d| d.key() == Some(&path) && d.version == version);
                let ok = current && self.indent_command(&command,window,cx);
                self.reply(request_id,ok,Value::Null);
            }
            Event::EditorCommand { tab_id, args, auto_save, exclude_brackets, path, uri, model, version, command, request_id } => {
                let tab = self.tabs.get(self.active);
                let is_meant = match tab {
                    Some(Tab::Virtual(doc)) => uri.as_ref() == Some(&doc.uri) && Some(doc.model) == model,
                    tab => path.is_some() && tab.and_then(Tab::open_text).and_then(Document::key) == path.as_deref(),
                };
                let current = is_meant && tab.and_then(Tab::open_text).is_some_and(|doc| {
                    doc.version == version && doc.editor.read(cx).value() == doc.text
                });
                // The key of a cell is enough.
                let matched = tab_id.is_none_or(|id| tab.is_some_and(|tab| {
                    matches!(tab, Tab::Notebook(_)) || tab.tab_id() == id
                }));
                let ok = self.undo_with_focus(&command, window, cx)
                    || current && matched && if cursor_motion::handles(&command) {
                    self.move_cursor(&command, &args, true, window, cx)
                } else if command == "tab" {
                    self.editor_tab(window, cx)
                } else if self.editor_command(&command, &args, true, window, cx) {
                    true
                } else if super::line_commands::is_command(&command) {
                    self.line_command(&command, super::line_commands::Options { auto_save, exclude_brackets }, window, cx)
                } else {
                    self.multi_cursor(&command, window, cx)
                };
                if !self.answers_later(request_id) {
                    self.finish_command(&command, request_id, ok, window, cx);
                }
            }
            Event::SaveAsRequest { target, request_id } => {
                self.workspace_save_as(target, request_id, window, cx);
            }
            Event::SaveRequest { path, request_id } => {
                if let Some(ix) = self.key_index(&path) {
                    self.request_save(ix, saving::Reason::Extension(request_id), window, cx);
                } else {
                    self.reply(request_id, false, Value::Null);
                }
            }
            Event::PreparedSave {
                path,
                session,
                cancelled,
                error,
            } => self.prepared_save(&path, session, cancelled, error, window, cx),
            Event::SaveProgress { path, text } => self.save_told(&path, text, cx),
            Event::VirtualWriting { uri, session } => self.provider_writes(&uri, session, window, cx),
            Event::TidySave { request_id, path, session } => self.tidy_save(request_id, &path, session, window, cx),
            Event::GitOriginal { request_id, path } => self.git_original(request_id, path, cx),
            Event::Lookup(result) => self.lookup_result(result, window, cx),
            Event::HoverParts { id, hovers } => self.hover_answer(id, hovers, false, cx),
            Event::HoverChanged { key, hover } => self.hover_changed(key, hover, cx),
            Event::CodeActions(found) => self.code_actions_found(found, cx),
            Event::CodeActionList(list) => self.show_actions(list, window, cx),
            Event::EditorPlaces { names } => self.code_actions.places = names,
            Event::EditorFeatures { contexts } => self.set_editor_features(contexts, cx),
            Event::ShowLocations { request_id, shown } => {
                let ok = self.show_locations(shown, window, cx);
                self.reply(request_id, ok, Value::Null);
            }
            Event::FindReferences {
                request_id,
                path,
                position,
            } => {
                let ok = self.find_references(&path, position, window, cx);
                self.reply(request_id, ok, Value::Null);
            }
            Event::FileOperationReview {session} => self.explorer.review(session),
            Event::FileOperationReady {session,changes,error} => {
                self.finish_file_operation(session, changes, error, window, cx)?;
            }
            Event::MoveFile { request_id, path, new_path, group } => {
                self.move_for_extension(request_id, (&path, &new_path), group, window, cx);
            }
            Event::DiscardFile { request_id, path, trash, group } => {
                self.discard_for_extension(request_id, path, trash, group, window, cx);
            }
            Event::MadeFile { path, copied, group } => {
                self.made_by_extension(path, copied, group, window, cx);
            }
            Event::ResourceEdit { request_id, title, snapshots, operations, changes } => {
                let result = self.titled(title, |app| {
                    app.resource_edit(snapshots, operations, changes, window, cx)
                });
                self.reply(request_id, result.is_ok(), Value::Null);
                if let Err(error) = result {
                    self.message("warn", format!("Workspace edit failed. {error:#}"), cx);
                }
            }
            Event::RefactorPreview { request_id, files, edits } => {
                let model = refactor::Model::new(edits, files);
                self.preview_refactoring(request_id, model, window, cx);
            }
            Event::Refactored { paths } => self.close_refactored(&paths, window, cx),
            Event::WorkspaceEditSequence { request_id, target, steps } => {
                let ok = self.workspace_edit_sequence(target, steps, window, cx);
                self.reply(request_id, ok, Value::Null);
            }
            Event::WorkspaceEdit {
                request_id,
                title, changes, virtual_changes,
            } => {
                let ok = self.edit_everywhere(title, changes, virtual_changes, window, cx);
                self.reply(request_id, ok, Value::Null);
            }
            Event::ChangeEncoding { path, version, request_id } => {
                if self.tabs.get(self.active).and_then(Tab::doc).is_some_and(|d| d.key() == Some(&path) && d.version == version) {
                    self.choose_encoding(Some(request_id),window,cx);
                } else {
                    self.reply(request_id,false,Value::Null);
                }
            }
            Event::ChangeEol { path, uri, model, version, request_id } => {
                let current = match self.tabs.get(self.active) {
                    Some(Tab::Doc(doc)) => doc.key().is_some() && doc.key() == path.as_deref() && doc.version == version,
                    Some(Tab::Virtual(doc)) => uri.as_ref() == Some(&doc.uri) && Some(doc.model) == model && doc.version == version,
                    _ => false,
                };
                if current {
                    self.choose_eol(Some(request_id),window,cx);
                } else {
                    self.reply(request_id,false,Value::Null);
                }
            }
            Event::Edit {save_session,selection,spans,format,path,tab_id,version,text,crlf,tabstops,request_id} => {
                let change = host::Change {
                    tab_id,
                    tabstops:if save_session.is_some(){Vec::new()}else{tabstops},
                    selection,
                    path,
                    version: Some(version),
                    original: None,
                    encoding: Default::default(),
                    text,
                    crlf,
                    spans,
                    format,
                };
                let ok=if let Some(session)=save_session {
                    self.save_edit(session,change,window,cx)
                } else {
                    self.workspace_edit(vec![change],window,cx)
                };
                self.reply(request_id, ok, Value::Null);
            }
            Event::DismissPick { request_id } => {
                self.withdraw_question(request_id, cx);
                if matches!(self.picker, Some(Picker::Extension { request_id: id, .. }) if id == request_id)
                {
                    // The extension already cancelled this request. Do not send a second response.
                    self.picker = None;
                    self.clear_masked_input(window, cx);
                    self.focus_editor(window, cx);
                }
            }
            Event::Formulas {
                id,
                formulas,
                diagrams,
            } => self.receive_formulas(id, &formulas, diagrams, cx),
            Event::WordSegments { id, lines } => self.receive_words(id, lines, window, cx),
            Event::RenameSuggestions { session, revision, names } => {
                self.receive_rename_suggestions(session, revision, names, cx);
            }
            Event::CloseQuickInput { session } => {
                if self.live_input().is_some_and(|live| live.session == session) {
                    self.picker = None;
                    self.clear_masked_input(window, cx);
                    self.focus_editor(window, cx);
                    cx.notify();
                }
            }
            Event::Pick {
                request_id,
                title: Some(text),
                items: Some(items),
                notice: Some(notice),
                ..
            } => {
                if notice.shared && !windows::is_last(cx.entity_id(), cx) {
                    self.reply(request_id, false, Value::Null);
                    return Ok(());
                }
                let source = notice.source.map(Into::into);
                self.ask_in_corner(request_id, &notice.level, text, source, items, cx);
            }
            Event::Pick {
                request_id,
                title,
                placeholder,
                initial_value,
                items,
                can_pick_many,
                options,
                notice: _,
            } => {
                let picker = Picker::Extension {
                    checked: picker::checked_handles(can_pick_many, items.as_deref()),
                    request_id,
                    title,
                    placeholder,
                    items,
                    input: Box::new(quick_input::State::new(*options)),
                };
                self.open_extension_input(picker, initial_value, window, cx);
            }
            Event::TriggerSuggest { automatic } => {
                if automatic {
                    let id = "editor.action.triggerSuggest";
                    self.suggest_command(id, &json!({"auto":true}), window, cx);
                } else {
                    self.complete(window, cx);
                }
            }
            Event::RefreshInlineCompletions {
                enabled,
                only,
                follows,
                moved,
            } => self.refresh_inline(enabled, only, (follows, moved), window, cx),
            Event::InlineColors {
                session,
                index,
                lines,
            } => self.inline_colors((session, index), &lines, cx),
            Event::InlineAction { action } => self.inline_action(action, window, cx),
            Event::InlineCompletions {
                session,
                items,
                change,
                toolbar,
            } => self.inline_results(session, items, change, toolbar, window, cx),
            Event::DismissInlinePreview { session } => {
                self.dismiss_inline_preview(session, window, cx)
            }
            Event::InlineCompletionEdit { edit, remaining } => {
                let id = edit.request_id;
                let ok = self.apply_inline(edit, remaining, window, cx);
                self.reply(id, ok, Value::Null);
            }
            Event::SyntaxTokens{request_id,language,source,places:Some(places),..}=>self.token_kinds(request_id,language,source,places,cx),
            Event::SyntaxTokens{request_id,language,source,position,runs,..}=>self.syntax_tokens(request_id,language,source,position,runs,cx),
            Event::HighlightProviders { enabled } => {
                self.highlights.enabled = enabled;
                self.refresh_highlights(true, cx);
            }
            Event::LinkedEditingProviders { enabled } => {
                self.linked_editing.enabled = enabled;
                self.relink_names(cx);
            }
            Event::LinkedEditing(names) => self.receive_names(names, cx),
            Event::TriggerHighlight => self.request_highlights(None, cx),
            Event::NavigateHighlight { previous } => self.navigate_highlight(previous, cx),
            Event::DocumentHighlights {
                session,
                path,
                version,
                items,
                others,
            } => self.receive_highlights(session, &path, version, items, others,cx),
            Event::FoldingCommand { id, args } => self.fold_command(&id, &args, window, cx),
            Event::RefreshFolding { enabled } => {
                self.refresh_folding(enabled, cx);
                // Registration can arrive after layout, even in a background
                // window. Start the request without waiting for another frame.
                self.sync_folding(window, cx);
            }
            Event::FoldingRanges {
                session,
                path,
                version,
                items,
            } => self.receive_folding(session, &path, version, items, cx),
            Event::RefreshDocumentLinks => {
                self.refresh_document_links(cx);
                self.sync_document_links(cx);
            }
            Event::OpenDocumentLink => self.open_document_link(window, cx),
            Event::DefaultPaste {
                path,
                version,
                choices,
            } => self.default_paste(&path, version, choices, window, cx),
            Event::TransferChoices { path, drop } => self.show_choices(&path, drop, cx),
            Event::TransferWait { id, place } => self.show_wait(id, place, cx),
            Event::DocumentLinks {
                session,
                path,
                version,
                items,
            } => self.receive_document_links(session, &path, version, items, cx),
            Event::RefreshCodeLenses { enabled } => self.refresh_lenses(enabled, cx),
            Event::CodeLenses {
                session,
                path,
                version,
                items,
            } => self.receive_lenses(session, &path, version, items, cx),
            Event::RefreshSemanticTokens { enabled } => {
                self.refresh_layer(|l| &mut l.tokens, enabled, cx)
            }
            Event::SemanticTokens {
                session,
                path,
                version,
                legend,
                data,
            } => self.receive_layer(|l| &mut l.tokens, session, &path, version, (legend, data)),
            Event::RefreshUnpairedBrackets => self.read_with_grammars(true, cx),
            Event::UnpairedBrackets {
                session,
                path,
                version,
                items,
            } => self.receive_layer(|l| &mut l.brackets, session, &path, version, items),
            Event::RefreshDocumentColors { enabled } => self.refresh_colors(enabled, cx),
            Event::ColorPresentations { id, items, found } => {
                self.color_formats(id, items, found, window, cx)
            }
            Event::DocumentColors {
                session,
                path,
                version,
                items,
            } => {
                self.receive_layer(|l| &mut l.colors, session, &path, version, items);
            }
            Event::RefreshInlayHints { enabled } => {
                self.refresh_layer(|l| &mut l.inlays, enabled, cx)
            }
            Event::InlayHint { key, known } => self.hint_known(key, known, cx),
            Event::InlayHints {
                session,
                path,
                version,
                items,
            } => {
                self.receive_layer(|l| &mut l.inlays, session, &path, version, items);
            }
            Event::SmartSelect { shrink } => self.smart_select(shrink, cx),
            Event::SelectionRanges {
                session,
                path,
                version,
                items,
                others,
            } => {
                let items = [vec![items], others].concat();
                self.selection_ranges(session, &path, version, items, cx);
            }
            Event::Hierarchy(page) => self.update_hierarchy(*page, window, cx),
            Event::HierarchyClosed { session } => {
                if self
                    .hierarchy
                    .as_ref()
                    .is_some_and(|view| view.page.session == session)
                {
                    self.reset_hierarchy(window, cx);
                }
            }
            Event::HierarchyCommand { id } => self.hierarchy_command(&id, window, cx),
            Event::ReopenClosedEditor => self.reopen_closed(window, cx),
            Event::LayoutCommand { request_id, id, layout, args } => {
                let result = if id == centered::TOGGLE {
                    self.command(&Cmd(centered::TOGGLE), window, cx);
                    Ok(Value::Null)
                } else if linked::is_split(&id) {
                    self.split_editor(&id, window, cx);
                    Ok(Value::Null)
                } else if tab_moves::handles(&id) {
                    self.move_editor_command(&id, &args, window, cx);
                    Ok(Value::Null)
                } else if group_navigation::handles(&id) {
                    self.navigate_group(&id,window,cx);
                    Ok(Value::Null)
                } else if panel_position::handles(&id) {
                    self.position_panel(&id, cx);
                    Ok(Value::Null)
                } else if group_sizing::handles(&id) {
                    self.size_command(&id, window, cx);
                    Ok(Value::Null)
                } else if editor_layout::handles(&id) {
                    self.editor_layout_command(&id, &layout, window, cx)
                } else {
                    self.zen_command(&id, window, cx).map(|_| Value::Null)
                };
                match result {
                    Ok(value) => self.reply(request_id, true, value),
                    Err(e) => self.reply(request_id, false, json!(format!("{e:#}"))),
                }
            }
            Event::SearchResults { request_id } => self.give_results(request_id, cx),
            Event::RenderWhitespace { request_id, id } => match self.set_whitespace(&id, cx) {
                Ok(()) => self.reply(request_id,true,Value::Null),
                Err(e) => self.reply(request_id,false,json!(format!("{e:#}"))),
            },
            Event::SchemaParts { request_id, keys } => {
                let parts = self.schema_parts(&keys, window, cx);
                self.reply(request_id, true, parts);
            }
            Event::EditorZoom { id } => self.zoom_editor(&id, cx),
            Event::Outline { session, path, version, items, crumbs: true } => self.receive_crumbs(session, &path, version, items, cx),
            Event::Outline { session, path, version, items, .. } => self.receive_outline(session, &path, version, items, cx),
            Event::StickyOutline { session, path, version, ranges } => self.receive_sticky_outline(session, &path, version, ranges, cx),
            Event::NativeCommand { request_id, id, arg, text } if source_control::calls::handles(&id) => {
                self.git_call(request_id, id, &arg, text, window, cx);
            }
            Event::NativeCommand { request_id, id, .. } if self.guards_local_shell(&id) => {
                let text = "Extensions can't use a terminal of this computer in this window.";
                self.reply(request_id, false, json!(text));
            }
            Event::NativeCommand { request_id, id, arg, .. } => {
                let ok = self.native_command(&id, &arg, window, cx);
                self.finish_command(&id, request_id, ok, window, cx);
            }
            Event::CommandRan { run, error } => self.command_ran(run, error, window, cx),
            Event::EditorViewCommand { request_id, id } => {
                let result = if id == minimap::TOGGLE {
                    self.toggle_minimap(cx)
                } else if selecting::handles(&id) {
                    self.selecting_command(&id, window, cx)
                } else {
                    self.sticky_command(&id, window, cx)
                };
                match result {
                    Ok(()) => self.reply(request_id, true, Value::Null),
                    Err(error) => self.reply(request_id, false, json!(error.to_string())),
                }
            }
            Event::EditorPicker { id } => {
                self.editor_switch_command(&id, window, cx);
            }
            Event::ReviewShortcuts { request_id, rules } => self.review_shortcuts(request_id, &rules, cx),
            Event::ProfileExtensions { request_id } => self.name_own_extensions(request_id),
            Event::InstallExtensions { ids } => self.import_extensions(ids, window, cx),
            Event::RevealRelated { setting, key } => {
                // A provider can suggest a filter, never invoke an action.
                if key.is_empty() || key.len() > 256 || key.chars().any(char::is_control) {
                    return Ok(());
                }
                if setting {
                    self.show_preferences(window, cx);
                    if let Some(Tab::Settings(page)) = self.tabs.get(self.active) {
                        page.filter.update(cx, |input, cx| input.set_value(key, window, cx));
                    }
                } else {
                    self.show_commands_filtered(&key, window, cx);
                }
            }
            Event::QuickOpen {query} => {
                if query.is_empty() {
                    self.show_quick("", window, cx);
                } else {
                    self.show_quick_as_is(&query, window, cx);
                }
            }
            Event::ShowAllSymbols => self.show_quick("#", window, cx),
            Event::WorkspaceSymbols { session, items } => {
                if matches!(self.picker, Some(Picker::WorkspaceSymbols {
                    session: current, state: symbols::Search::Loading { .. }
                }) if session == current)
                {
                    self.picker = Some(Picker::WorkspaceSymbols {
                        session,
                        state: symbols::Search::Ready(items),
                    });
                    self.filter(cx);
                } else {
                    self.quick_symbols(session, items, cx);
                }
            }
            Event::WorkspaceSymbol { session, item } => {
                self.open_workspace_symbol(session, item, window, cx);
            }
            Event::CustomNavigation{id,enabled,version,selection}=>self.update_custom_navigation(&id,enabled,version,selection,window,cx),
            Event::GotoSymbol => self.show_quick("@", window, cx),
            Event::DocumentSymbols {
                id,
                session,
                path,
                version,
                items,
            } => {
                if let Some(id)=&id &&
                    !self.custom_outline_received(id,session,version,&path,&items,cx){
                    return Ok(());
                }
                if let Some(Picker::DocumentSymbols {
                    session: current,
                    panel,
                    book: None,
                    path: file,
                    version: requested,
                    items: results,
                }) = &mut self.picker
                    && *current == session
                    && *panel==id
                    && *file == path
                    && *requested == version
                {
                    *results = Some(items);
                    self.filter(cx);
                }
            }
            Event::TriggerSignature => self.request_signature(false, window, cx),
            Event::SignatureTriggers { open, retrigger } => {
                self.signatures.open = open;
                self.signatures.retrigger = retrigger;
            }
            Event::Signatures {
                session,
                path,
                version,
                help,
            } => {
                self.accept_signature(session, &path, version, help, window, cx);
            }
            Event::Completions(list) => self.suggestions(list, window, cx),
            Event::SnippetTransformed {session, values, error} => {
                self.finish_snippet_transform(session, values, error, window, cx);
            }
            Event::CompletionsChanged => self.completions_changed(window, cx),
            Event::CompletionDropped { session } => self.completion_dropped(session, window, cx),
            Event::CompletionDetails(details) => self.completion_details(details, cx),
            Event::CompletionCharacters { path, characters } => {
                self.completion_characters(path, characters);
            }
            Event::SnippetPrefixes { path, language_id, prefixes } => {
                self.snippet_prefixes(path, language_id, prefixes);
            }
            Event::CompletionEdit(edit) => {
                let id = edit.request_id;
                let ok = self.apply_completion(edit, window, cx);
                self.reply(id, ok, Value::Null);
            }
            Event::CloseCustom { id } => {
                if let Some(ix) = self.panel_index(&id) {
                    self.close(ix, window, cx);
                }
            }
            Event::CustomPlace { request_id, ids, placement } => {
                let there = self.page_in_place(&ids, &placement);
                self.reply(request_id, true, json!(there));
            }
            Event::MissingCustomBackup { request_id, draft } => {
                let mut result = Ok(false);
                if self.is_trusted()
                    && self.workspace.project.folder(&draft.path).is_some()
                    && self.extensions.iter().any(|ext| ext.id == draft.extension)
                    && let Some(store) = &self.session
                {
                    let schemes = &self.workspace.schemes;
                    result = schemes.during(|| store.remove_missing_custom(&draft));
                }
                self.reply(request_id, matches!(result, Ok(true)), Value::Null);
                if let Err(e) = result {
                    self.message("warn", format!("Could not clear missing custom editor backup. {e}"), cx);
                }
            }
            Event::NoEditor { error: Some(error), replaces: Some(id), .. } => {
                if !self.awaited_failed(&id, window, cx) {
                    self.copy_failed(&id, error, cx)
                }
            }
            Event::NoEditor { path, error: Some(error), .. } => {
                self.notebook_failed(&path, error, cx)
            }
            Event::NoEditor { path, view: Some(id), .. } => {
                let kind = media::Kind::named(&id).unwrap_or_default();
                self.show_as_media(&path, kind, window, cx);
            }
            Event::NoEditor { path, text, .. } => self.no_editor(&path, text, window, cx),
            Event::GuessedEncoding { path, encoding } => {
                self.encoding_guessed(path, encoding.as_deref(), window, cx);
            }
            Event::ReopenAs { path, notebook: true, view_type } => {
                self.show_as_notebook(&path, view_type, window, cx)
            }
            Event::ReopenAs { path, .. } => self.leave_notebook(&path, window, cx),
            Event::CustomBackup { request_id, id, revision, draft } => {
                let result = self.checkpoint_custom(&id, revision, *draft);
                let ok = matches!(result, Ok(true));
                self.reply(request_id, ok, if ok { Value::Null } else { json!("rejected") });
                if let Err(e) = result {
                    self.message("warn", format!("Could not back up custom editor. {e}"), cx);
                }
            }
            Event::CustomSavedAs { request_id, id, target_id, path, revision } => {
                let attached = id != target_id && self.panel_index(&target_id)
                    .and_then(|ix| self.tabs[ix].binary()).is_some_and(|editor| editor.path == path);
                if attached {
                    self.record_recent(recent::Entry::File(path.clone()), cx);
                    self.workspace.refresh();
                    self.refresh_git(cx);
                }
                let current = self.panel_index(&id).and_then(|ix| self.tabs[ix].binary())
                    .is_some_and(|editor| editor.revision == revision && editor.path != path);
                self.reply(request_id, attached && current, Value::Null);
            }
            Event::CustomState { id, revision, dirty, close, saved_as } => {
                if let Some(ix) = self.panel_index(&id)
                    && let Tab::Custom(editor) = &mut self.tabs[ix]
                {
                    if revision < editor.revision { return Ok(()); }
                    // The provider has already completed save, discard or undo.
                    // Failure to clean the recovery index cannot undo that.
                    let cleanup = if !dirty && editor.dirty && let Some(store) = &self.session {
                        let schemes = &self.workspace.schemes;
                        schemes.during(|| store.update_custom(&[&editor.path], None))
                    } else {
                        Ok(())
                    };
                    editor.dirty = dirty;
                    editor.revision = revision;
                    editor.backed_up = false;
                    if let Err(e) = cleanup {
                        self.message("warn", format!("Could not clear custom editor backup. {e}"), cx);
                    }
                    self.title(window);
                    if !dirty {
                        self.refresh_git(cx);
                        if close && self.groups.is_inner(ix) {
                            self.page_gone(ix, window, cx);
                        } else if close {
                            if let Some(target) = saved_as.as_deref().and_then(|id| self.panel_index(id))
                                && target != ix
                            {
                                // Keep the source tab's position, group and pin.
                                self.tabs.swap(ix, target);
                                self.discard_tab(target, window, cx);
                                self.activate(ix - usize::from(target < ix), window, cx);
                            } else {
                                self.remove(ix, window, cx);
                            }
                        }
                    }
                }
            }
            Event::SecondaryViews { views, primary, panel, declared, containers } => {
                self.publish_views([primary, views, panel], declared, containers, window, cx);
            }
            Event::Walkthroughs { items } => self.guides_arrived(items, window, cx),
            Event::WalkthroughProgress { event } => self.guide_event(&event, cx),
            Event::ViewsWelcome { items } => {
                self.empty_views = empty_view::Contents::new(items);
                cx.notify();
            }
            Event::ShowViews { id } => self.toggle_stack(&id, window, cx),
            Event::ViewCommand { view_id, op } => self.view_command(&view_id, &op, window, cx),
            Event::ViewProvided { view_id } => self.view_provided(&view_id),
            Event::ViewOpenFailed { view_id } => self.view_failed(view_id, cx),
            Event::SecondaryBar { visible } => {
                self.set_secondary(visible.unwrap_or(!self.secondary.visible), window, cx)
            }
            Event::PanelIcon { id, icon_id, icon, picture } => {
                if let Some(ix) = self.panel_index(&id) && let Some(pane) = self.tabs[ix].pane_mut() {
                    pane.icon = file_icons::PanelIcon::new(id, icon_id, icon, picture, cx);
                    cx.notify();
                }
            }
            Event::WebviewFile { request, data } => self.page_files.arrived(request, data),
            Event::ViewMetadata {
                id,
                title,
                description,
                badge,
            } => {
                // An inactive view can report new activity without being revealed.
                if let Some(view) = self.views.iter_mut().find(|v| v.id == id) {
                    view.title = title;
                    view.description = description;
                    view.badge = badge.filter(|b| b.value > 0);
                }
            }
            Event::WebviewRestored { id, from, disposed } => {
                if let Some(ix) = self.panel_index(&id)
                    && let Tab::Web(view) = &mut self.tabs[ix]
                {
                    view.restoring = false;
                } else if !disposed {
                    // Native creation failed. Keep the saved state for retry.
                    return Ok(());
                }
                self.pending_webviews.retain(|draft| draft.id != from);
            }
            Event::Panel {
                serializer,
                restored_from,
                placement,
                #[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
                secondary,
                custom,
                id,
                title,
                html,
                access,
                view_id,
                view_type,
                find,
                state,
            } => {
                let access = access.stored_in(browsers::pages());
                let tab = self.panel_index(&id);
                let side = self.views.iter().position(|v| v.id == id);
                let state = if let Some(ix) = tab {
                    self.tabs[ix].pane().and_then(|view| view.panel.state())
                } else if let Some(from) = &restored_from {
                    let Some(draft) = self.pending_webviews.iter().find(|draft| {
                        draft.id == *from
                            && Some(&draft.view_type) == view_type.as_ref()
                            && Some(&draft.owner) == serializer.as_ref()
                    }) else {
                        self.send(json!({"type":"dispose","id":id}));
                        return Ok(());
                    };
                    draft.state.clone()
                } else if let Some(ix) = side {
                    self.views[ix].panel.state()
                } else if let Some(tab) = custom.as_ref().and_then(|page| page.replaces.as_ref()) {
                    self.awaited.state(tab)
                } else {
                    state
                };
                let existing = if let Some(ix) = side {
                    Some(&mut self.views[ix])
                } else if let Some(ix) = tab {
                    self.tabs[ix].pane_mut()
                } else {
                    None
                };
                // Another permission or resource root needs a fresh webview.
                if let Some(view) = existing
                    && view.access == access
                {
                    view.title = title;
                    view.serializer = serializer;
                    if view.html != html {
                        view.replace_html(html)?;
                    }
                    self.title(window);
                } else {
                    let sender = self.host.as_ref().unwrap().sender.clone();
                    let handle = id.clone();
                    let panel = Panel::new_with_state(
                        window,
                        cx,
                        &html,
                        access.clone(),
                        state,
                        move |message, buffers| {
                            let _ = sender.send(
                                json!({"type":"webviewMessage","id":handle,"message":message,"buffers":buffers}),
                            );
                        },
                    )?;
                    Self::watch_panel_activity(&panel, cx);
                    Self::watch_page(&panel, id.clone(), window, cx);
                    Self::watch_page_files(&panel, id.clone(), cx);
                    #[cfg(target_os = "macos")]
                    if secondary || view_id.is_some() {
                        panel.reserve::<Cmd>();
                    }
                    let mut pane = WebPane {
                        _focus_subscription: None,
                        view_id: view_id.clone(),
                        serializer,
                        restoring: restored_from.is_some(),
                        view_type,
                        id,
                        title,
                        // The view survives a change of resource roots or permissions.
                        description: side.and_then(|ix| self.views[ix].description.take()),
                        badge: side.and_then(|ix| self.views[ix].badge.take()),
                        icon: tab.and_then(|ix| self.tabs[ix].pane_mut())
                            .map(|p|std::mem::take(&mut p.icon)).unwrap_or_default(),
                        panel,
                        access,
                        html,
                        searchable: find,
                        find: None,
                    };
                    pane.follow(cx.weak_entity(), window, cx);
                    pane.offer_find();
                    // The new page gets the keyboard if the old one had it.
                    let old = side.map(|ix| &self.views[ix]);
                    let old = old.or_else(|| self.tabs[tab?].pane());
                    let had = old.is_some_and(|pane| {
                        pane.panel.focus_handle(cx).is_focused(window)
                    });
                    let focus = pane.panel.focus_handle(cx);
                    if let Some(ix) = side {
                        self.views[ix] = pane;
                    } else if let Some(ix) = tab {
                        if matches!(self.tabs[ix], Tab::Custom(_)) {
                            super::custom::configure(&pane);
                        }
                        *self.tabs[ix].pane_mut().unwrap() = pane;
                        if ix == self.active && matches!(self.tabs[ix], Tab::Custom(_)) {
                            self.focus_editor(window, cx);
                        }
                    } else if let Some(custom) = custom {
                        self.attach_custom(pane, custom,placement, window, cx);
                    } else if view_id.is_some() {
                        let id = pane.view_id.clone().unwrap();
                        self.views.push(pane);
                        self.view_arrived(&id, placement.preserve_focus, window, cx);
                    } else {
                        self.tabs.push(Tab::Web(Box::new(pane)));
                        self.place_tab(self.tabs.len() - 1, placement, window, cx);
                    }
                    if had {
                        window.focus(&focus, cx);
                    }
                }
            }
            Event::PostMessage {
                id,
                message,
                buffers,
            } => {
                if let Some(view) = self.views.iter().find(|v| v.id == id) {
                    view.panel.post_message_with_buffers(&message, &buffers)?;
                } else if let Some(ix) = self.panel_index(&id)
                    && let Some(view) = self.tabs[ix].pane()
                {
                    view.panel.post_message_with_buffers(&message, &buffers)?;
                }
            }
            Event::Reveal { id, placement } => {
                if let Some(view) = self.views.iter().find(|v| v.id == id) {
                    let id = view.view_id.clone().unwrap_or_default();
                    self.view_arrived(&id, placement.preserve_focus, window, cx);
                } else if let Some(ix) = self.panel_index(&id) {
                    self.place_tab(ix, placement, window, cx);
                }
            }
            Event::Dispose { id, replaced } => {
                let view = self.views.iter().find(|v| v.id == id);
                if let Some(place) = view.map(|view| view.view_id.clone()) {
                    self.views.retain(|v| v.id != id);
                    if let Some(id) = &place {
                        self.forget_view(id, window, cx);
                    }
                    self.sync_panels();
                } else if let Some(ix) = self.panel_index(&id) {
                    if self.groups.is_inner(ix) {
                        // Without one side there is no comparison.
                        self.page_gone(ix, window, cx);
                        return Ok(());
                    }
                    let own = self.own_index(ix);
                    let others = (0..self.tabs.len())
                        .any(|other| other != ix && own.is_some() && self.own_index(other) == own);
                    if matches!(self.tabs[ix], Tab::Custom(_)) && (replaced || !others) {
                        self.detach_custom(ix, window, cx);
                    } else {
                        self.remove(ix, window, cx)
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn sync_panels(&self) {
        if self.view_locations.batching {
            return;
        }
        let id = self
            .tabs
            .get(self.active)
            .and_then(Tab::pane)
            .map(|view| &view.id);
        // One selected tab per group can be visible, but only the focused tab
        // is active. Hidden panels also retain their column when tabs move.
        let mut editors: Vec<_> = (0..self.groups.len())
            .map(|group| {
                self.groups
                    .selected(group)
                    .and_then(|ix| self.tabs.get(ix))
                    .and_then(Tab::pane)
                    .map(|view| &view.id)
            })
            .collect();
        let mut columns = BTreeMap::new();
        for group in 0..editors.len() {
            for &ix in self.groups.indices(group) {
                for part in std::iter::once(ix).chain(self.groups.inside(ix)) {
                    if let Some(view) = self.tabs.get(part).and_then(Tab::pane) {
                        columns.insert(&view.id, group);
                    }
                }
            }
        }
        // Both pages of a comparison are visible with its tab.
        for ix in (0..self.groups.len()).filter_map(|group| self.groups.selected(group)) {
            let pages = self.groups.inside(ix).filter_map(|ix| self.tabs[ix].pane());
            editors.extend(pages.map(|view| Some(&view.id)));
        }
        let [primary, secondary, panel] =
            view_locations::Side::ALL.map(|side| self.open_views(side));
        let pages = |views: &[String]| -> Vec<_> {
            (views.iter().filter_map(|id| self.view_page(id)))
                .map(|page| page.id.clone())
                .collect()
        };
        self.send(json!({
            "type":"panelFocus","id":id,"editors":editors,"columns":columns,
            "sidebar":pages(&primary),"tree":primary,
            "secondary":pages(&secondary),"secondaryTree":secondary,
            "below":pages(&panel),"belowTree":panel,
        }));
    }

    pub(super) fn panel_index(&self, key: &str) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| tab.pane().is_some_and(|view| view.id == key))
    }
}
