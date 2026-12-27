use super::*;
use crate::workbench::file_dialogs::{Ask, Kind};
use anyhow::{Context as _, Result, ensure};

/// What a save does with the file.
enum Disk {
    Write(document::Existing),
    /// It has the text already, and may have had another one before.
    Written(document::FileContents, Option<document::FileContents>),
}

impl Workbench {
    pub(super) fn active_path(&self) -> Option<&Path> {
        self.tabs.get(self.active)?.doc()?.path.as_deref()
    }
    pub(super) fn index(&self, path: &Path) -> Option<usize> {
        let shows = |tab: &Tab| {
            !matches!(tab, Tab::Unopened(_) | Tab::Image(_))
                && tab.followed().is_none()
                && tab.path() == Some(path)
        };
        // An extension can show the same file as something else than text.
        let text = |tab: &Tab| shows(tab) && tab.binary().is_none();
        let text = self.tabs.iter().position(text);
        // A page in a comparison does not stand for the file.
        let page = |&ix: &usize| shows(&self.tabs[ix]) && !self.groups.is_inner(ix);
        text.or_else(|| (0..self.tabs.len()).find(page))
    }
    // A late reply for a closed view must never target a different editor
    // that happens to have the same file open.
    pub(super) fn text_view_index(&self, path: &Path, tab_id: Option<&str>) -> Option<usize> {
        match tab_id {
            None => self.key_index(path),
            // The first editor of a notebook has the texts of its cells.
            Some(id) if id.starts_with("notebook:") => self.key_index(path),
            Some(id) => (0..self.tabs.len()).find(|&ix| {
                matches!(
                    self.tabs[ix],
                    Tab::Doc(_) | Tab::Linked(_) | Tab::Virtual(_) | Tab::Search(_)
                ) && self.tabs[ix].tab_id() == id
                    && self.text_of(ix).and_then(Document::key) == Some(path)
            }),
        }
    }
    pub(super) fn focus_editor(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_elsewhere(window, cx) {
            return;
        }
        if self.panel_maximized() && !self.groups.above_focused() {
            return self.focus_maximized(window, cx);
        }
        if self.secondary_maximized() {
            return window.focus(&self.parts.secondary, cx);
        }
        if let Some(Tab::Terminal(page)) = self.tabs.get(self.active)
            && let Some(terminal) = self.editor_terminal(page)
        {
            window.focus(&terminal.focus_handle(cx), cx);
            return;
        }
        if let Some(Tab::Settings(page)) = self.tabs.get(self.active) {
            window.focus(&page.focus_target(cx), cx);
            return;
        }
        if let Some(Tab::Shortcuts(page)) = self.tabs.get(self.active) {
            window.focus(&page.query.focus_handle(cx), cx);
            return;
        }
        if self.focus_tool(window, cx) || self.focus_playground(window, cx) {
            return;
        }
        if let Some(Tab::Search(page)) = self.tabs.get(self.active) {
            window.focus(&page.focus_target(cx), cx);
            return;
        }
        if let Some(Tab::Profiles(page)) = self.tabs.get(self.active) {
            window.focus(&page.focus, cx);
            return;
        }
        if let Some(Tab::Browser(page)) = self.tabs.get(self.active) {
            window.focus(&page.browser.focus_handle(cx), cx);
            return;
        }
        if let Some(Tab::Carousel(page)) = self.tabs.get(self.active) {
            let focus = page.carousel.focus_handle(cx);
            window.focus(&focus, cx);
            return;
        }
        if let Some(focus) = self.diff_viewer_focus() {
            window.focus(&focus, cx);
            return;
        }
        if let Some(Tab::Changes(page)) = self.tabs.get(self.active) {
            window.focus(&page.focus, cx);
            return;
        }
        let shown = match self.tabs.get(self.active) {
            Some(Tab::Image(page)) => Some(page.focus(cx)),
            Some(Tab::Images(pair)) => pair.sides.read(cx).focus(cx),
            _ => self.active_viewer(cx).map(|viewer| viewer.focus_handle(cx)),
        };
        if let Some(focus) = shown {
            window.focus(&focus, cx);
            return;
        }
        #[cfg(any(target_os = "macos", windows))]
        if let Some(pane) = self.tabs.get(self.active).and_then(Tab::pane) {
            window.focus(&pane.panel.focus_handle(cx), cx);
            return;
        }
        let editor = self.defaults_in_front(self.active);
        let own = self.tabs.get(self.active).and_then(Tab::editor);
        if let Some(editor) = editor.or(own) {
            window.focus(&editor.focus_handle(cx), cx)
        } else if let Some(Tab::Notebook(book)) = self.tabs.get(self.active) {
            book.focus(&self.focus, window, cx)
        } else if self.groups.above_focused() {
            window.focus(&self.modal.focus, cx)
        } else {
            window.focus(&self.focus, cx)
        }
    }
    pub(super) fn activate(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        debug_assert!(
            !self.groups.looking(),
            "an editor opens while a window is drawn"
        );
        if self.activate_elsewhere(ix, window, cx) {
            return;
        }
        self.walk = None;
        if !self.stays_above(ix) {
            self.reveal_editors();
        }
        self.dismiss_symbols(window, cx);
        self.reset_smart_select();
        self.cancel_inline(false, cx);
        self.cancel_completion(cx);
        self.dismiss_signature(cx);
        let ix = self.entrance(ix, window, cx);
        self.active = if ix == NO_EDITOR && self.groups.selected(self.groups.focused()).is_none() {
            NO_EDITOR
        } else {
            ix.min(self.tabs.len().saturating_sub(1))
        };
        self.promote_linked(self.active, window, cx);
        self.choose_side(self.active);
        self.keep_passing(self.active);
        if let Some(doc) = self.tabs.get_mut(self.active).and_then(Tab::doc_mut) {
            doc.preloaded = false;
        }
        self.choose_part(self.active, &mut None, window, cx);
        self.show_tab(self.active);
        self.active = self.coalesce_views(self.active, window, cx);
        self.groups.visited(self.active);
        self.sync_panels();
        self.request_custom_outline();
        let group = self.groups.focused();
        if let Some(local) = self
            .groups
            .indices(group)
            .iter()
            .position(|ix| *ix == self.front_index())
        {
            self.groups.reveal(group, local);
        }
        self.title(window);
        self.focus_editor(window, cx);
        if matches!(self.tabs.get(self.active), Some(Tab::Terminal(_))) {
            self.terminals.panel_focused = false;
        }
        self.sync_terminal_selection();
        if let Some(Tab::Unopened(page)) = self.tabs.get(self.active)
            && !matches!(page.why, unopened::Why::Missing { .. })
        {
            let path = page.path.clone();
            self.reveal_active(&path);
        }
        if let Some(Tab::Image(page)) = self.tabs.get(self.active) {
            let path = page.path.clone();
            self.reveal_active(&path);
        }
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        if let Some(path) = doc.and_then(|doc| doc.path.clone()) {
            self.reveal_active(&path);
        }
        self.tell_active();
        self.refresh_highlights(true, cx);
        self.relink_names(cx);
        self.sync_coverage(cx);
        self.quick_visit();
        self.note_place_later(cx);
        self.settle_modal(window, cx);
        cx.notify()
    }

    /// Extensions learn which text is the active one.
    pub(super) fn tell_active(&self) {
        let tab = self.tabs.get(self.active);
        let doc = tab
            .and_then(Tab::own_text)
            .filter(|doc| doc.key().is_some());
        let custom = matches!(tab, Some(Tab::Custom(_)));
        if let (Some(doc), Some(host)) = (doc, &self.host) {
            host.send(doc.snapshot(!custom));
        }
        if doc.is_none() || custom {
            self.send(json!({"type":"blur"}));
        }
    }

    pub(super) fn open_text(
        &mut self,
        path: &Path,
        placement: host::Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.open_text_view(path, placement, window, cx).is_some()
    }

    pub(super) fn open_text_view(
        &mut self,
        path: &Path,
        placement: host::Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        // The text takes the place of an extension's page in the same group.
        let pages: Vec<_> = (0..self.tabs.len())
            .filter(|&ix| matches!(&self.tabs[ix], Tab::Custom(page) if page.path == path))
            .collect();
        let group = (!pages.is_empty()).then(|| self.group_for(&placement));
        let there = pages.iter().copied().find(|&ix| {
            self.groups.group_of(ix) == group.flatten() && self.groups.group_of(ix).is_some()
        });
        if let Some(ix) = there {
            if self.tabs[ix].binary().is_some()
                && (self.tabs[ix].dirty() || document::read(path).is_err())
            {
                return None;
            }
            self.detach_custom(ix, window, cx);
        } else if self
            .index(path)
            .is_some_and(|ix| self.tabs[ix].binary().is_some())
        {
            let contents = self.read_file(path).ok()?;
            let ix = self.add_doc(Some(path.to_owned()), contents, window, cx);
            return Some(self.place_tab(ix, placement, window, cx));
        }
        self.open_file_as(path, None, false, placement, window, cx)
    }

    pub(super) fn open_file(
        &mut self,
        path: &Path,
        position: Option<Pos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.open_file_as(
            path,
            position,
            position.is_none(),
            host::Placement {
                preview: Some(false),
                ..Default::default()
            },
            window,
            cx,
        )
        .is_some()
    }

    pub(super) fn preview_file(
        &mut self,
        path: &Path,
        position: Option<Pos>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.open_file_as(
            path,
            position,
            position.is_none(),
            host::Placement {
                preview: Some(true),
                preserve_focus: true,
                ..Default::default()
            },
            window,
            cx,
        )
        .is_some()
    }

    pub(super) fn open_to_side(
        &mut self,
        path: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_file_as(
            path,
            None,
            true,
            host::Placement {
                column: Some(-2),
                preview: Some(false),
                ..Default::default()
            },
            window,
            cx,
        );
    }

    // Pending custom editor resolution has no text tab yet. Otherwise
    // return the exact tab opened, including unfocused split views.
    pub(super) fn open_file_as(
        &mut self,
        path: &Path,
        position: Option<Pos>,
        auto: bool,
        mut placement: host::Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        if let Some(host) = crate::unc::refused(path) {
            let file = path.to_owned();
            self.ask_about_host(path, host, window, cx, move |app, w, cx| {
                app.open_file_as(&file, position, auto, placement, w, cx);
            });
            return None;
        }
        if auto && let Some(ix) = self.waiting_page(path, &placement) {
            return Some(self.place_tab(ix, placement, window, cx));
        }
        if auto
            && crate::remote::is(path)
            && let Some(ix) = self.search_file_index(path)
        {
            return Some(self.place_tab(ix, placement, window, cx));
        }
        if self.loads_first(path, position, auto, &placement, window, cx) {
            return None;
        }
        let is_file = document::scheme(path).is_none();
        let path = workspace::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        let existing = self.notebook_index(&path).or_else(|| self.key_index(&path));
        if !is_file && existing.is_none() {
            self.open_address(&path, position, &placement);
            return None;
        }
        if auto
            && existing.is_none()
            && path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("code-search"))
        {
            let opened = match self.search_file_index(&path) {
                Some(ix) => Ok(ix),
                None => self.add_search_file(&path, window, cx),
            };
            match opened {
                Ok(ix) => {
                    if placement.preview == Some(false) {
                        self.record_recent(recent::Entry::File(path), cx);
                    }
                    return Some(self.place_tab(ix, placement, window, cx));
                }
                Err(e) => self.message("warn", format!("Opening as plain text. {e}"), cx),
            }
        }
        if auto
            && existing.is_none()
            && let Some(kind) = self.is_notebook_file(&path)
        {
            if placement.preview == Some(false) {
                self.record_recent(recent::Entry::File(path.clone()), cx);
            }
            return Some(self.open_as_notebook(path, Some(kind), placement, window, cx));
        }
        if auto
            && existing.is_none()
            && let Some(kind) = self.opens_as_media(&path)
        {
            return Some(self.open_media(path, kind, placement, window, cx));
        }
        let try_custom = auto && existing.is_none();
        if try_custom && let Some(why) = self.text_can_wait(&path) {
            return Some(self.ask_which_editor(path, why, placement, window, cx));
        }
        let ix = if let Some(ix) = existing {
            ix
        } else {
            let contents = if auto || position.is_some() {
                match self.read_file(&path) {
                    Ok(contents) => contents,
                    Err(why) => {
                        return Some(self.cannot_open(path, why, placement, auto, window, cx));
                    }
                }
            } else {
                // The caller needs the text, and a page can't give it.
                let fallback = self.settings.default_encoding(Some(&path)).encoding;
                match document::read_as(&path, None, fallback) {
                    Ok(contents) => contents,
                    Err(err) => {
                        self.message("error", format!("{} • {err}", name(&path)), cx);
                        return None;
                    }
                }
            };
            let ix = self.add_doc(Some(path.clone()), contents, window, cx);
            let ix = self.replace_unopened(&path, ix);
            self.guess_encoding(ix);
            ix
        };
        let mut view = ix;
        let mut added = false;
        let new = matches!(&self.tabs[ix], Tab::Doc(doc) if existing.is_none() || doc.preloaded);
        let opens = |tab: &Tab| match tab {
            Tab::Doc(_) | Tab::Custom(_) => tab.doc().is_some_and(|doc| !doc.preloaded),
            Tab::Notebook(book) => !book.is_interactive(),
            _ => false,
        };
        if existing.is_some()
            && (!placement.background || self.groups.is_inner(ix))
            && opens(&self.tabs[ix])
        {
            (view, added) = self.view_to_open(ix, &mut placement, window, cx);
        }
        if let Some(doc) = self.tabs[ix].doc_mut() {
            let fresh = existing.is_none() || doc.preloaded;
            doc.preloaded = fresh && placement.background;
            if self
                .settings
                .at(Some(&path), "workbench.editor.enablePreview", "")
                == false
            {
                placement.preview = Some(false);
            } else if placement.preview == Some(true)
                && (!(fresh || added) || placement.background || doc.dirty())
            {
                // A single click must never demote a tab that was already kept.
                placement.preview = None;
            }
        } else if existing.is_some() && !is_file && placement.preview == Some(true) {
            placement.preview = None;
        }
        // Record the effective placement. A single click opens a permanent
        // editor when previews are disabled in this workspace.
        if auto && is_file && position.is_none() && placement.preview == Some(false) {
            self.record_recent(recent::Entry::File(path.clone()), cx);
        }
        if let Some(book) = self.tabs[view].book_mut()
            && !is_file
        {
            book.enter_key(&path);
        }
        let shown = !placement.background;
        let ix = self.place_tab(view, placement, window, cx);
        if shown && (new || added) {
            self.recall_view(ix, added, cx);
            if let Some(group) = self.groups.group_of(ix)
                && let Some(place) = self.known_place(ix, group)
            {
                self.recall_place(ix, place, !is_file, window, cx);
            }
        }
        self.tell_cell();
        self.start_script_host(window, cx);
        let first = try_custom && self.opened_early(ix);
        if !first && (try_custom || (added && auto && is_file)) {
            self.ask_for_editor(&path, false, Some(ix));
        }
        if let Some(point) = position {
            self.set_selection(ix, point, point, cx);
        }
        Some(ix)
    }

    /// Choose the view of an open file, or add one to the group that the file
    /// opens in. The second value tells whether the view is new.
    pub(super) fn view_to_open(
        &mut self,
        ix: usize,
        placement: &mut host::Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (usize, bool) {
        let shown = |app: &Self, group: usize| {
            let mut tabs = app.groups.indices(group).iter().copied();
            tabs.find(|&slot| app.own_index(slot) == Some(ix))
        };
        let add = |app: &mut Self, w: &mut Window, cx: &mut Context<Self>| match &app.tabs[ix] {
            Tab::Notebook(_) => app.add_twin(ix, w, cx),
            _ => app.add_linked_view(ix, w, cx),
        };
        if self.asks_for_modal(placement) {
            let above = self.groups.above().and_then(|group| shown(self, group));
            placement.column = Some(modal::GROUP);
            return match above {
                Some(found) => (found, false),
                None => (add(self, window, cx), true),
            };
        }
        let chosen = placement.column.filter(|&col| col >= 0 || col == -2);
        let target = if let Some(column) = chosen {
            let down = self
                .settings
                .get("workbench.editor.openSideBySideDirection", "")
                == "down";
            self.groups.existing_column(column, down)
        } else if let Some(found) = shown(self, self.groups.focused()) {
            return (found, false);
        } else if placement.reveal || self.settings.get("workbench.editor.revealIfOpen", "") == true
        {
            let recent = self.groups.editor_order(editor_switch::Order::Recent);
            let mut recent = recent.into_iter();
            let found = recent.find(|&slot| self.own_index(slot) == Some(ix));
            match found {
                Some(found) => return (found, false),
                // It is only in a comparison.
                None if self.groups.is_inner(ix) => Some(self.open_group()),
                None => return (ix, false),
            }
        } else {
            Some(self.open_group())
        };
        if let Some(found) = target.and_then(|group| shown(self, group)) {
            return (found, false);
        }
        if chosen.is_some() {
            self.keep_preview(ix, cx);
        } else {
            placement.column = target.map(|group| group as i32);
        }
        (add(self, window, cx), true)
    }

    /// The language that the settings give to new files.
    fn new_file_language(&self) -> Option<String> {
        let id = match self.settings.get("files.defaultLanguage", "").as_str()? {
            "${activeEditorLanguage}" => self.tabs.get(self.active)?.text()?.language().to_owned(),
            id => id.into(),
        };
        let mut known = document::languages::list().into_iter();
        known.any(|language| language.id == id).then_some(id)
    }

    pub(super) fn new_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.new_file_at(Default::default(), window, cx);
    }

    /// A new file in some language, a new notebook, or a page of an extension
    /// for a new text.
    pub(super) fn new_file_with(&mut self, arg: &Value, w: &mut Window, cx: &mut Context<Self>) {
        let view = arg["viewType"].as_str();
        let view = view.and_then(|view| self.editor_types.iter().find(|kind| kind.id == view));
        let view = view.map(|kind| (kind.id.clone(), kind.notebook));
        if let Some((id, true)) = view {
            if self.require_trust_in_folder(cx) {
                self.send(json!({"type": "notebook", "op": "new", "viewType": id}));
            }
            return;
        }
        self.new_file(w, cx);
        let ids = document::languages::list();
        let mut ids = ids.into_iter().map(|language| language.id);
        if let Some(id) = ids.find(|id| arg["languageId"].as_str() == Some(id)) {
            self.set_mode(self.active, id, true, cx);
            self.start_script_host(w, cx);
        }
        if let Some((id, _)) = view
            && let Some(path) = self.text_key(self.active)
        {
            self.send(json!({"type": "openEditor", "path": path, "viewType": id}));
        }
    }

    pub(super) fn new_file_at(
        &mut self,
        placement: host::Placement,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let language = self.new_file_language();
        self.untitled += 1;
        let format = self.settings.default_encoding(None);
        let saved = document::FileContents::from_disk(
            if format.bom {
                "\u{feff}".into()
            } else {
                String::new()
            },
            format.encoding,
            None,
        );
        let ix = self.add_doc(None, saved, window, cx);
        if let Some(language) = language {
            self.set_mode(ix, language, false, cx);
        }
        self.place_tab(ix, placement, window, cx);
    }
    pub(super) fn add_doc(
        &mut self,
        path: Option<PathBuf>,
        mut saved: document::FileContents,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let lang = match &path {
            Some(path) => document::languages::detect(path, &saved.text),
            None => document::languages::PLAIN,
        };
        let title = path
            .as_deref()
            .map(name)
            .unwrap_or_else(|| format!("Untitled-{}", self.untitled));
        if !saved.text.contains('\n') {
            saved.crlf = self.settings.default_crlf(path.as_deref(), lang);
        }
        let kept = path
            .as_deref()
            .and_then(|path| self.take_undo(path, &saved, cx));
        if let Some((editor, _)) = &kept {
            editor.update(cx, |state, cx| {
                state.set_highlighter(document::highlighter(lang).to_owned(), cx);
            });
        }
        let (editor, eol_history) = kept.unwrap_or_else(|| {
            let editor = self.new_text_editor(saved.text.clone(), lang, window, cx);
            (editor, Default::default())
        });
        let mut doc = self.new_text(path, title, lang, saved, editor, window, cx);
        doc.usual = lang;
        doc.eol_history = eol_history;
        let path = doc.path.clone();
        // Reopening the same path must invalidate responses from its previous editor.
        self.version += 1;
        doc.version = self.version;
        self.tabs.push(Tab::Doc(Box::new(doc)));
        self.sync_diagnostics(cx);
        self.sync_debug_markers(cx);
        let ix = self.tabs.len() - 1;
        self.refresh_readonly(ix, cx);
        if let Some(path) = path {
            self.look_for_history(&path, cx);
        }
        ix
    }

    pub(super) fn new_text_editor(
        &self,
        text: SharedString,
        lang: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<EditorState> {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language(document::highlighter(lang))
                .indent_guides(false)
                .auto_close(false)
                .searchable(false)
                .default_value(text)
        });
        bound::born(&editor, window, cx);
        editor
    }

    /// Everything that a text needs in any tab: its options, the services of
    /// its language, and what follows typing and the cursor.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new_text(
        &mut self,
        path: Option<PathBuf>,
        title: String,
        lang: &str,
        saved: document::FileContents,
        editor: Entity<EditorState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Document {
        let text = saved.text.clone();
        let line_numbers = self.settings.line_numbers(path.as_deref(), lang);
        let cursor_style = self.settings.cursor_style(path.as_deref(), lang);
        let indent_defaults = self.settings.indentation(path.as_deref(), lang);
        let indent = indent_defaults.resolve(&text);
        let large = self.settings.is_large(path.as_deref(), lang, &text);
        editor.update(cx, |state, cx| {
            state.set_tab_size(indent.editor(), cx);
            if large {
                let plain = document::highlighter(document::languages::PLAIN);
                state.set_highlighter(plain, cx);
            }
        });
        self.attach_language(&editor, cx);
        self.attach_layers(&editor, cx);
        let icons = self.settings.has_icon_column(path.as_deref(), lang);
        let debug_lines = editor.update(cx, |state, cx| {
            state.create_line_decorations_collection(
                self.debug.markers(path.as_deref(), icons, cx),
                cx,
            )
        });
        // InputEditsEvent contains an ordered edit batch, including every
        // mirrored occurrence, before the ordinary Change event.
        let edits = cx.subscribe(
            &editor,
            |this, editor, event: &gpui_kit::component::input::InputEditsEvent, cx| {
                let known = tracked::parts_of(&editor, event, cx);
                this.note_edits(&editor, event, cx);
                this.in_text_of(&editor, |this| {
                    if let Some(doc) = this
                        .text_editor_index(&editor)
                        .and_then(|ix| this.tabs[ix].text_mut())
                        && let Some(snippet) = &mut doc.snippet
                        && !snippet.update(event, known.as_ref())
                    {
                        doc.snippet = None;
                    }
                });
            },
        );
        let typing = completions::Typing::attach(&editor, cx);
        let typed = typing.clone();
        let changes = cx.subscribe_here(
            &editor,
            window,
            move |this, editor, event: &InputEvent, window, cx| {
                this.in_text_of(editor, |this| {
                    this.text_event(editor, event, &typing, window, cx);
                });
            },
        );
        let selection = cx.observe_here(&editor, window, move |this, editor, window, cx| {
            auto_indent::pairs::check(&editor, cx);
            this.watch_selection(&editor, cx);
            this.in_text_of(&editor, |this| {
                this.cursor_event(&editor, &typed, window, cx);
            });
        });
        Document {
            view_id: editor.entity_id().as_u64(),
            address: path.is_none().then(|| texts::untitled_key(&title)),
            place: None,
            path,
            preloaded: false,
            title,
            editor,
            debug_lines,
            link_layer: None,
            occurrences: None,
            version: 1,
            indent,
            indent_defaults,
            line_numbers,
            default_line_numbers: line_numbers,
            cursor_style,
            default_cursor_style: cursor_style,
            wraps: large.then_some(false),
            output_encoding: None,
            unwritten: false,
            crlf: saved.crlf,
            eol_history: Default::default(),
            saved,
            large,
            disk_warning: false,
            readonly: None,
            mode: None,
            usual: document::languages::PLAIN,
            guessed: false,
            text,
            selection: Default::default(),
            secondary: Vec::new(),
            marks: Default::default(),
            edits: Default::default(),
            snippet: None,
            _subscriptions: vec![edits, changes, selection],
        }
    }

    /// The text of an editor changed, or its editor lost the focus.
    fn text_event(
        &mut self,
        editor: &Entity<EditorState>,
        event: &InputEvent,
        typing: &completions::Typing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.text_editor_index(editor) else {
            return;
        };
        match event {
            InputEvent::Change => {
                let old = typing
                    .before()
                    .or_else(|| self.tabs[ix].text().map(document::Before::document));
                self.changed(ix, window, cx);
                if self.follows_cell(ix, editor, window, cx) {
                    return;
                }
                let mut typed = typing.take();
                let new = self.tabs[ix].text().map(|doc| doc.text.clone());
                if let (Some((end, ch)), Some(old), Some(new)) = (&mut typed, old, new)
                    && self.after_typing(editor, &old, &new, *ch, window, cx)
                {
                    self.changed(ix, window, cx);
                    *end = editor.read(cx).cursor();
                }
                let line_break = self.take_line_break(editor);
                let end = typing.take_end().or(line_break.map(|_| '\n'));
                if self.is_active(ix) {
                    self.note_place(locations::Cause::Edit, cx);
                    self.refresh_signature(typed.map(|(_, ch)| ch), window, cx);
                    let cause = match end {
                        Some(_) => completions::Cause::Typed,
                        None if self.completion.erasing
                            && self.selection_input.source(editor) == "keyboard" =>
                        {
                            completions::Cause::Deleted
                        }
                        None => completions::Cause::Edit,
                    };
                    self.note_input(cause, end, window, cx);
                    if let Some((end, ch)) = typed {
                        self.typed(end, ch, window, cx);
                    } else if let Some(end) = line_break {
                        self.typed(end, '\n', window, cx);
                    } else if cause == completions::Cause::Deleted {
                        let version = self.tabs[ix].text().map(|doc| doc.version);
                        let at = editor.read(cx).cursor();
                        self.schedule_inline(at, version.unwrap_or_default(), window, cx);
                    }
                }
            }
            InputEvent::Blur => {
                if !view::popup_menu::is_open(window, cx) {
                    self.auto_save(ix, saving::Reason::Blur, window, cx);
                }
                self.cell_left(ix, editor, window, cx);
                if ix == self.active {
                    self.cancel_inline(false, cx);
                    self.cancel_completion(cx);
                    self.dismiss_signature(cx);
                }
            }
            _ => {}
        }
    }

    /// The cursors of an editor may have moved.
    fn cursor_event(
        &mut self,
        editor: &Entity<EditorState>,
        typing: &completions::Typing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = (0..self.groups.len())
            .filter_map(|group| self.groups.showing(group))
            .find(|&ix| {
                self.tabs
                    .get(ix)
                    .and_then(Tab::text)
                    .is_some_and(|d| d.editor == *editor)
            })
        else {
            return;
        };
        let Some(doc) = self.tabs.get_mut(ix).and_then(Tab::text_mut) else {
            return;
        };
        typing.keep(|| document::Before::document(doc));
        let source = self.selection_input.source(editor);
        if doc.snippet.is_some() {
            // The selection observer may run before that edit's range
            // updates. Compare only after the current batch has landed.
            let editor = editor.clone();
            cx.defer_here(window, move |app, _, cx| {
                app.in_text_of(&editor, |app| {
                    if let Some(doc) = app
                        .text_editor_index(&editor)
                        .and_then(|ix| app.tabs[ix].text_mut())
                        && let Some(snippet) = &doc.snippet
                        && !editor.read(cx).is_composing()
                        && !snippet.contains(&editor.read(cx).selections())
                    {
                        doc.snippet = None;
                    }
                });
            });
        }
        if !doc.capture_selections(cx) || self.cells_moved(ix, editor, source, window, cx) {
            return;
        }
        let Some(doc) = self.tabs[ix].text() else {
            return;
        };
        let (path, language) = (doc.place(), doc.language());
        let limit = self.settings.most_cursors(path, language);
        if doc.secondary.len() >= limit {
            self.limit_cursors(editor, limit, cx);
            return;
        }
        let next = doc.selection;
        self.cursor_goals.remove(&self.tabs[ix].tab_id());
        self.send_selection(ix);
        let cause = match source {
            "keyboard" => completions::Cause::Key,
            _ => completions::Cause::Other,
        };
        if self.is_active(ix) {
            self.note_place(locations::Cause::Move, cx);
            self.check_smart_select(next);
            self.refresh_highlights(false, cx);
            self.follow_names(cx);
            self.leave_inline(cx);
            self.note_input(cause, None, window, cx);
            self.refresh_signature(None, window, cx);
        }
        cx.notify();
    }

    /// Tell extensions where the cursors of this text are.
    pub(super) fn send_selection(&self, ix: usize) {
        let Some(doc) = self.tabs[ix].text().filter(|doc| doc.key().is_some()) else {
            return;
        };
        let source = self.selection_input.source(&doc.editor);
        self.send(match &self.tabs[ix] {
            Tab::Virtual(doc) => doc.selection_event(source),
            Tab::Notebook(_) => {
                let mut event = doc.selection_event(source);
                event["tabId"] = Value::Null;
                event
            }
            _ => doc.selection_event(source),
        });
    }

    pub(super) fn set_selection(&self, ix: usize, anchor: Pos, at: Pos, cx: &mut Context<Self>) {
        if self.reveal_custom(ix, (anchor, at), false, cx) {
            return;
        }
        if let Some(editor) = self.tabs.get(ix).and_then(Tab::text_editor) {
            editor.update(cx, |state, cx| {
                for position in [anchor, at] {
                    state.unfold_at(
                        lsp_types::Position::new(position.line as u32, position.character as u32),
                        cx,
                    );
                }
                let a = anchor.byte(state.text());
                let b = at.byte(state.text());
                state.set_selected_range_with_direction(a.min(b)..a.max(b), a > b, cx);
            });
            // The text component only scrolls what it has shown before.
            if editor.read(cx).line_height().is_none() {
                self.motion.show_cursor(editor);
            }
        }
    }

    pub(super) fn changed(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.changed_with_eol(ix, None, window, cx);
    }

    pub(super) fn changed_with_eol(
        &mut self,
        ix: usize,
        crlf: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(&self.tabs[ix], Tab::Virtual(doc) if !doc.writable) {
            return;
        }
        let Some(doc) = self.tabs[ix].text_mut() else {
            return;
        };
        let text = document::whole(doc.editor.read(cx).text());
        if doc.text == text {
            return;
        }
        let conversion = crlf.is_some_and(|value| value != doc.crlf);
        doc.crlf ^= doc.eol_history.text_changed(&doc.text, &text, conversion);
        let is_replayed = tracked::is_replayed(&doc.editor, cx);
        if self.active == ix {
            self.signals.edited(is_replayed);
        }
        doc.edits = tracked::take(&doc.editor, &doc.text, &text, cx);
        let spans = doc.edits.spans(&doc.text, &text);
        doc.marks.shift(&doc.edits);
        let edits = doc.edits.clone();
        let old = std::mem::replace(&mut doc.text, text);
        let editor = doc.editor.entity_id();
        self.colors_edited(editor, &edits);
        self.folds_edited(editor, &edits);
        self.move_points(ix, &old, &edits, cx);
        self.results_edited(ix, &edits);
        self.publish_change(ix, &spans, window, cx);
        self.decorations_edited(ix, &edits, cx);
        self.tests_edited(ix, &edits, cx);
        self.notes_edited(ix, &edits, cx);
        self.merge_edited(ix, is_replayed, cx);
        self.draft_changed(ix, window, cx);
        self.names_edited(ix, &old, &edits, is_replayed, window, cx);
        self.edited_line_ends(ix, is_replayed, window, cx);
        self.cells_edited(ix, &old, is_replayed, window, cx);
    }

    // EOL-only changes use the same versioning, save and invalidation path
    // without replacing the GPUI buffer or disturbing its cursor state.
    pub(super) fn publish_change(
        &mut self,
        ix: usize,
        spans: &[document::Span],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text_active = self.is_active(ix) && self.tabs[ix].pane().is_none();
        let Some(doc) = self.tabs[ix].text_mut() else {
            return;
        };
        doc.preloaded = false;
        if let Some(path) = &doc.path {
            self.coverage.invalidate(path, self.host.as_ref(), cx);
            let path = path.clone();
            self.search_edited(&path, cx);
        }
        let provider = matches!(self.tabs[ix], Tab::Virtual(_));
        let Some(doc) = self.tabs[ix].text_mut() else {
            return;
        };
        if let Some(key) = doc.key() {
            self.layers.cancel(key, self.host.as_ref());
        }
        let cell = match &mut self.tabs[ix] {
            Tab::Notebook(book) => book.text_event(),
            _ => None,
        };
        let Some(doc) = self.tabs[ix].text_mut() else {
            return;
        };
        if cell.is_some() {
            // The notebook counts the versions of its cells.
        } else if provider {
            doc.version += 1;
        } else {
            self.version += 1;
            doc.version = self.version;
        }
        let moved = doc.capture_selections(cx);
        doc.marks.edited();
        if let Some(event) = cell {
            self.send(event);
            self.settle_notebook(ix);
            if moved {
                self.send_selection(ix);
            }
        } else if let Tab::Virtual(doc) = &self.tabs[ix] {
            self.send(doc.change_event(spans, None));
            if moved {
                self.send_selection(ix);
            }
        } else if let Some(doc) = self.tabs[ix].own_text()
            && let Some(host) = &self.host
            && doc.key().is_some()
        {
            let mut event = doc.event(text_active);
            event["spans"] = json!(spans);
            if moved {
                event["selectionSource"] = self.selection_input.source(&doc.editor).into();
            }
            host.send_document(doc, event)
        }
        self.points_edited(cx);
        self.sync_linked(window, cx);
        self.keep_preview(ix, cx);
        self.text_changed(ix, window, cx);
        self.title(window);
        self.auto_save(ix, saving::Reason::Delay, window, cx);
        cx.notify();
    }

    /// What languages said about the text before a change no longer holds.
    pub(super) fn text_changed(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_active(ix) && self.tabs[ix].pane().is_none() {
            self.refresh_highlights(true, cx);
            self.reset_smart_select();
            self.dismiss_symbols(window, cx);
            self.cancel_inline(false, cx);
            self.inline.end_flow();
            // An open list looks at the new text itself.
            self.note_input(completions::Cause::Edit, None, window, cx);
        }
        self.sync_diagnostics(cx);
    }

    pub(super) fn editor_index(&self, editor: &Entity<EditorState>) -> Option<usize> {
        self.tabs
            .iter()
            .position(|tab| tab.doc().is_some_and(|d| d.editor == *editor))
    }

    pub(super) fn save(
        &mut self,
        ix: usize,
        destination: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.save_over(ix, destination, document::Existing::Unchanged, window, cx)
    }

    pub(super) fn save_over(
        &mut self,
        ix: usize,
        destination: Option<PathBuf>,
        existing: document::Existing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.save_with(ix, destination, Disk::Write(existing), window, cx)
    }

    /// Another program has written the text of this editor to its file.
    pub(super) fn saved_elsewhere(
        &mut self,
        ix: usize,
        saved: document::FileContents,
        replaced: Option<document::FileContents>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.save_with(ix, None, Disk::Written(saved, replaced), window, cx)
    }

    /// The same for a file of another name.
    pub(super) fn saved_as_there(
        &mut self,
        ix: usize,
        path: PathBuf,
        (saved, replaced): (document::FileContents, Option<document::FileContents>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let written = Disk::Written(saved, replaced);
        self.save_with(ix, Some(path), written, window, cx)
    }

    fn save_with(
        &mut self,
        ix: usize,
        destination: Option<PathBuf>,
        disk: Disk,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if matches!(self.tabs.get(ix), Some(Tab::Search(_))) {
            return self.save_search_file(ix, destination, window, cx);
        }
        if self.tabs[ix].binary().is_some() {
            if let Some(path) = destination {
                return self.save_binary_as(ix, path, false);
            }
            if let Some(target) = self.tabs[ix].save_target() {
                self.prompt_workspace_save(target, saving::Reason::Manual, window, cx);
                return Ok(());
            }
            self.binary_action(ix, "save", false);
            return Ok(());
        }
        if let Some(Tab::Notebook(book)) = self.tabs.get(ix) {
            if let Some(path) = destination {
                return self.save_notebook_as(ix, path, false);
            }
            if book.is_draft() {
                self.prompt_notebook_as(ix, false, window, cx);
                return Ok(());
            }
            return self.save_notebook(ix, false);
        }
        let ix = self.model_index(ix).context("No document selected")?;
        let doc = self.tabs[ix].doc().unwrap();
        let target = destination
            .as_deref()
            .or(doc.path.as_deref())
            .context("Use Save As for untitled files")?;
        let path =
            workspace::canonicalize(target).unwrap_or_else(|_| workspace::normalize(target.into()));
        let renamed = Some(&path) != doc.path.as_ref();
        ensure!(
            !renamed
                || (self.index(&path).is_none()
                    && self.notebook_index(&path).is_none()
                    && self.search_file_index(&path).is_none()),
            "The destination is open in another tab"
        );
        // Atomic replacement breaks hard links. Check the original before
        // saving and exclude both versions when it had other links.
        let is_far = crate::remote::is(&path);
        let record = renamed || is_far || local_history::single_file(&path);
        // Local History keeps the version that this save replaces.
        let mut replaced = None;
        let saved = match disk {
            Disk::Written(saved, old) => {
                replaced = old;
                saved
            }
            Disk::Write(existing) => {
                crate::remote::here(&path, "Saving in this way")?;
                // Saving restores a file that another program deleted.
                let missing = !renamed && !path.try_exists().unwrap_or(true);
                if missing && let Some(folder) = path.parent() {
                    std::fs::create_dir_all(folder)?;
                }
                let existing = if missing {
                    document::Existing::Nothing
                } else {
                    existing
                };
                if renamed || existing == document::Existing::Anything {
                    replaced = doc.saved.read_again(&path).ok();
                }
                let (text, crlf, format) = (&doc.text, doc.crlf, doc.format());
                if renamed {
                    document::save_as(&path, text, &doc.saved, crlf, format)?
                } else {
                    document::save_with_format(&path, text, &doc.saved, existing, crlf, format)?
                }
            }
        };
        let history = if record {
            let previous = replaced.as_ref().or((!renamed).then_some(&doc.saved));
            self.history_saved(&path, previous, &saved)
        } else {
            Ok(())
        };
        if let Some(old) = doc.path.clone() {
            if renamed {
                self.coverage.invalidate(&old, self.host.as_ref(), cx);
            }
            self.cancel_save(&old);
        }
        if let Err(err) = history {
            self.log(format!("Could not add local history entry. {err}"));
        }
        let mut pages = vec![];
        if renamed {
            if let Some(doc) = self.tabs[ix].doc() {
                self.git_merges.remove(&doc.editor.entity_id().as_u64());
            }
            self.record_recent(recent::Entry::File(path.clone()), cx);
            self.cancel_inline(false, cx);
            // The pages know the file by its old name.
            pages = (0..self.tabs.len())
                .filter(|&other| self.model_index(other) == Some(ix))
                .filter(|&other| matches!(self.tabs[other], Tab::Custom(_)))
                .collect();
            for &other in &pages {
                if other != ix {
                    self.page_to_text(other, window, cx);
                }
            }
            self.detach_custom(ix, window, cx);
        }
        let Some(doc) = self.tabs[ix].doc_mut() else {
            unreachable!()
        };
        if renamed {
            if let Some(host) = &self.host
                && let Some(old) = doc.key()
            {
                host.send(json!({"type":"close","path":old}));
            }
            doc.path = Some(path.clone());
            doc.address = None;
            let icons = self.settings.has_icon_column(Some(&path), doc.language());
            doc.debug_lines
                .set_provider(self.debug.markers(Some(&path), icons, cx), cx);
            doc.title = name(&path);
            doc.mode = None;
            doc.detect();
            doc.configure_editor(&self.settings, None, cx);
            let lang = doc.highlighter().to_owned();
            doc.editor.update(cx, |s, cx| s.set_highlighter(lang, cx));
        }
        doc.saved = saved;
        doc.unwritten = false;
        doc.output_encoding = None;
        doc.disk_warning = false;
        let editor = doc.editor.entity_id().as_u64();
        self.save_succeeded(editor, cx);
        if renamed {
            self.workspace.refresh();
            if self.active == ix {
                self.reveal_active(&path);
            }
        }
        self.refresh_readonly(ix, cx);
        let doc = self.tabs[ix].doc().unwrap();
        if let Some(host) = &self.host {
            if renamed {
                host.send(doc.snapshot(ix == self.active))
            }
            host.send(json!({"type":"save","path":path}))
        }
        // A page comes back if it is the usual editor for the new name.
        for page in pages {
            self.ask_for_editor(&path, false, Some(page));
        }
        // Title and host startup both publish tab snapshots synchronously.
        // Every view must already show the saved URI and clean state.
        self.sync_linked(window, cx);
        if renamed && self.host.is_none() {
            self.start_script_host(window, cx);
        }
        self.sync_debug_markers(cx);
        self.sync_diagnostics(cx);
        self.title(window);
        self.refresh_git(cx);
        cx.notify();
        Ok(())
    }
    pub(super) fn save_active(
        &mut self,
        save_as: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !save_as && self.active_merge().is_some() {
            return self.merge_command(source_control::merge::ACCEPT, window, cx);
        }
        if !save_as && self.active_conflict().is_some() {
            return self.explain_active_conflict(cx);
        }
        if let Some(Tab::Search(page)) = self.tabs.get(self.active) {
            if save_as || page.path().is_none() {
                self.prompt_search_file(self.active, window, cx);
            } else {
                self.request_save(self.active, saving::Reason::Manual, window, cx);
            }
            return;
        }
        if self.active_multi_diff().is_some() {
            if !save_as {
                self.save_multi_diff(window, cx);
            }
            return;
        }
        if let Some(Tab::Image(_)) = self.tabs.get(self.active) {
            if save_as {
                self.prompt_image_copy(window, cx);
            }
            return;
        }
        if let Some(Tab::Virtual(doc)) = self.tabs.get(self.active) {
            if save_as && doc.draft.is_none() {
                self.save_provider_copy(doc, window, cx);
            } else if doc.writable {
                self.request_save(self.active, saving::Reason::Manual, window, cx);
            }
            return;
        }
        let page = self.modified_page(self.active);
        if self.tabs.get(page).and_then(Tab::binary).is_some() {
            if save_as {
                self.prompt_binary_save_as(page, window, cx);
            } else if let Some(target) = self.tabs[page].save_target() {
                self.prompt_workspace_save(target, saving::Reason::Manual, window, cx);
            } else {
                self.binary_action(page, "save", false);
            }
            return;
        }
        if let Some(Tab::Notebook(book)) = self.tabs.get(self.active) {
            if save_as || book.is_draft() {
                self.prompt_notebook_as(self.active, false, window, cx);
            } else if let Err(e) = self.save_notebook(self.active, false) {
                self.message("error", e.to_string(), cx);
            }
            return;
        }
        // The other side of a comparison can have the focus.
        let ix = match self.tabs.len() {
            0 => return,
            _ => self.groups.text_tab(page),
        };
        let Some(doc) = (self.model_index(ix)).and_then(|ix| self.tabs[ix].doc()) else {
            return;
        };
        if save_as || doc.path.is_none() {
            self.prompt_save(ix, saving::Reason::Manual, window, cx);
        } else {
            self.request_save(ix, saving::Reason::Manual, window, cx);
        }
    }
    pub(super) fn prompt_save(
        &self,
        ix: usize,
        reason: saving::Reason,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.tabs.get(ix).and_then(Tab::doc) else {
            return;
        };
        let editor = doc.editor.clone();
        let folder = doc.path.as_deref().and_then(Path::parent);
        let folder = folder.map_or_else(|| self.file_folder(), Path::to_owned);
        let ask = Ask::new(Kind::Save, folder)
            .title("Save As")
            .name(&doc.title)
            .there();
        let prompt = self.ask_path(ask, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(path) = prompt.await {
                let _ = this.update_here(cx, |this, window, cx| {
                    if let Some(ix) = this.editor_index(&editor) {
                        if crate::remote::is(&path) {
                            this.save_as_there(ix, path, reason, window, cx);
                            return;
                        }
                        match this.save(ix, Some(path), window, cx) {
                            Err(e) => this.message("error", e.to_string(), cx),
                            Ok(()) if reason != saving::Reason::Raw => {
                                let close = reason == saving::Reason::Close;
                                this.finish_save_as(ix, close, window, cx);
                            }
                            Ok(()) => {}
                        }
                    }
                });
            }
        })
        .detach()
    }

    pub(super) fn prompt(
        &mut self,
        kind: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Where the folder is elsewhere, trust counts for each extension.
        let needs_trust = match kind {
            "load" | "vsix" | "install" => !self.is_off_disk(),
            _ => false,
        };
        if needs_trust && !self.require_trust(cx) {
            return;
        }
        if self.disable_extensions && matches!(kind, "load" | "vsix" | "install") {
            self.message(
                "info",
                "Reopen without --disable-extensions to load extensions.",
                cx,
            );
            return;
        }
        let files = matches!(
            kind,
            "open" | "openEncoding" | "openWorkspace" | "vsix" | "openNotebook" | "install"
        );
        let (title, folder) = match kind {
            "folder" => ("Open Folder", self.folder_folder()),
            "addFolder" | "setFolder" => ("Add Folder to Workspace", self.folder_folder()),
            "openWorkspace" => ("Open Workspace from File", self.workspace_folder()),
            "vsix" | "install" => ("Install from VSIX", self.file_folder()),
            "load" => ("Install Extension from Location", self.folder_folder()),
            _ => ("Open File", self.file_folder()),
        };
        let types = match kind {
            "openWorkspace" => vec!["code-workspace".into()],
            "vsix" | "install" => vec!["vsix".into()],
            _ => vec![],
        };
        let ask = Ask {
            many: matches!(
                kind,
                "open" | "folder" | "addFolder" | "setFolder" | "install"
            ),
            label: match kind {
                "addFolder" | "setFolder" => Some("Add".into()),
                "vsix" | "install" => Some("Install".into()),
                _ => None,
            },
            types,
            there: matches!(
                kind,
                "open" | "folder" | "addFolder" | "setFolder" | "openWorkspace" | "load"
            ),
            ..Ask::new(if files { Kind::File } else { Kind::Folder }, folder).title(title)
        };
        let pick = self.ask_paths(ask, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(paths) = pick.await else { return };
            if matches!(
                kind,
                "folder" | "openWorkspace" | "addFolder" | "setFolder"
            ) {
                let _ = this.update_here(cx, |this,window,cx| {
                    if matches!(kind, "folder" | "openWorkspace") {
                        let place = windows::Place::Usual;
                        return this.open_project(workspace::Project::open(paths), place, window, cx);
                    }
                    if this.workspace.project.window.is_none() {
                        return match kind {
                            "setFolder" => this.replace_folders(paths, window, cx),
                            _ => this.change_folders(None, paths, window, cx),
                        };
                    }
                    match workspace::Project::open(paths) {
                        Ok(project) => this.move_to(project, window, cx),
                        Err(error) => this.message("error", format!("{error:#}"), cx),
                    }
                });
                return;
            }
            if kind == "install" {
                let _ = this.update_here(cx, |this,window,cx| this.install_files(paths,window,cx));
                return;
            }
            if kind == "open" {
                let _ = this.update_here(cx, |this, window, cx| {
                    if windows::arrivals::apart(windows::arrivals::Source::Dialog, cx) {
                        return this.open_in_empty_window(paths, cx);
                    }
                    this.let_in(paths, window, cx, |this, paths, window, cx| {
                        for path in paths {
                            this.open_file(&path, None, window, cx);
                        }
                    });
                });
                return;
            }
            for path in paths {
                if kind == "load" && crate::remote::is(&path) {
                    let _ = this.update_here(cx, |this, w, cx| this.load_there(path, w, cx));
                    continue;
                }
                if matches!(kind,"load"|"vsix") {
                    let Ok(reply) = cx.update(|window,cx| {
                        window.ask(
                            PromptLevel::Warning,
                            &format!("Trust {} and this workspace?",name(&path)),
                            Some(concat!(
                                "Extensions run as your user and can execute code from this workspace. ",
                                "Loading restarts the extension host and closes its panels."
                            )),
                            &["Load Extension","Cancel"],cx)
                    }) else {return};
                    if !matches!(reply.await,Ok(0)){return}
                }
                let _=this.update_here(cx,|this,window,cx| match kind {
                    "openEncoding"=>this.pick(Picker::Encoding(encoding::Menu::open(path)),window,cx),
                    "openNotebook"=>this.open_notebook(&path,window,cx),
                    _=>{
                        let path=workspace::canonicalize(&path).unwrap_or(path);
                        let count = this.extension_paths.len();
                        if !this.extension_paths.contains(&path) { this.extension_paths.push(path); }
                        // It is new here, so it needs trust even if it says that it doesn't.
                        if !this.can_restart_host(cx) || !this.start_host(window,cx) {
                            this.extension_paths.truncate(count);
                        }
                        this.show_side(Sidebar::Extensions,window,cx);
                    }
                });
            }
        }).detach();
    }

    pub(super) fn remove(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let ix = self.groups.outer(ix);
        self.remember_closed(ix, cx);
        let above = self.groups.group_of(ix) == self.groups.above();
        let next = self.discard_tab(ix, window, cx);
        self.activate_next(next, window, cx);
        if !above {
            self.close_when_empty(window, cx);
        }
    }

    pub(super) fn discard_tab(
        &mut self,
        ix: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        let mut ix = ix;
        while let Some(inner) = self.groups.inner(ix) {
            self.discard_tab(inner, window, cx);
            ix -= usize::from(inner < ix);
        }
        self.keep_view(ix, cx);
        let owns = matches!(self.tabs[ix], Tab::Notebook(_)) || self.tabs[ix].doc().is_some();
        if owns && let Some(other) = self.sibling_view(ix) {
            self.promote_linked(other, window, cx);
        }
        if let Tab::Notebook(book) = &self.tabs[ix] {
            self.send(json!({"type":"notebook", "op":"close", "id":book.id}));
            book.forget();
            self.drop_draft(ix);
        }
        let tab = self.tabs.remove(ix);
        self.tell_gone(&tab);
        self.left_tab(&tab);
        if let Some(doc) = tab.doc() {
            self.git_merges.remove(&doc.editor.entity_id().as_u64());
            line_commands::trees::forget(&doc.text);
        }
        tab.release_preview_images(window, cx);
        if let Tab::Terminal(page) = &tab {
            self.discard_terminal_editor(page);
        }
        if let Some(view) = tab.pane() {
            self.send(json!({"type":"dispose","id":view.id}));
        }
        if let Some(d) = tab.doc()
            && let Some(path) = &d.path
        {
            self.cancel_save(path);
            if d.dirty() {
                self.search_edited(path, cx);
            }
        }
        for key in tab.texts().filter_map(Document::key) {
            self.layers.cancel(key, self.host.as_ref());
            // The host learns from the tabs that a provider text is gone, and
            // from the notebook that a cell is.
            if !matches!(tab, Tab::Virtual(_) | Tab::Notebook(_)) {
                self.send(json!({"type":"close","path":key}));
            }
        }
        match tab {
            Tab::Doc(doc) => self.keep_undo(*doc, window, cx),
            Tab::Notebook(book) => self.keep_notebook(*book, window, cx),
            _ => {}
        }
        self.groups.removed(ix)
    }
}
