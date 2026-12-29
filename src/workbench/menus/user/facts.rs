//! What only conditions of extensions ask for, and the answers that the
//! extension host gets for its menus.
use super::*;
use parts::Part;
use std::collections::BTreeMap;

pub(super) use super::super::items::Fact;

/// Names in conditions of menus and views that the host can't decide.
#[derive(Default)]
pub(in crate::workbench) struct Asked {
    names: Vec<String>,
    /// The host also has to hear that none of them has a value.
    sent: Option<BTreeMap<String, String>>,
    /// The conditions of the user's own shortcuts that the host has.
    rules: Vec<String>,
}

impl Asked {
    pub fn ask(&mut self, names: Vec<String>) {
        (self.names, self.sent) = (names, None);
    }
}

/// What is the same all the time.
const FIXED: [(&str, &str); 13] = [
    ("emptyWorkspaceSupport", "true"),
    ("enterMultiRootWorkspaceSupport", "true"),
    ("openFolderWorkspaceSupport", "true"),
    ("isWorkspaceTrustEnabled", "true"),
    ("productQualityType", "stable"),
    ("isWeb", "false"),
    ("isIOS", "false"),
    ("isMobile", "false"),
    ("isEmbeddedDiffEditor", "false"),
    ("isInEmbeddedEditor", "false"),
    ("editorSimpleInput", "false"),
    ("temporaryWorkspace", "false"),
    ("inlineEditIsVisible", "false"),
];

impl Workbench {
    /// Whether the keyboard is in a field that is no editor.
    pub(in crate::workbench) fn is_typing(&self, w: &Window, cx: &App) -> bool {
        self.picker.is_some()
            || self.console_focused(w, cx)
            || bound::has_drawn(w) && w.context_stack().iter().any(|part| part.contains("Input"))
    }

    pub(super) fn condition_facts(&self, w: &Window, cx: &App) -> Vec<Fact> {
        let tab = self.tabs.get(self.active);
        let doc = tab.and_then(Tab::text);
        let state = tab.and_then(Tab::editor).map(|editor| editor.read(cx));
        let snippet = doc.and_then(|doc| doc.snippet.as_ref());
        let hint = self.signatures.visible.as_ref();
        let problem = doc.is_some_and(|doc| {
            let at = doc.current_selection(cx).1;
            doc.key()
                .is_some_and(|path| problems::problem_at(&self.problems, path, at).is_some())
        });
        let strip = self.groups.indices(self.groups.focused()).len();
        let cut = self.explorer.clipboard.as_ref();
        let chosen = self.explorer.selection.cursor.as_ref();
        let frame = (self.debug.frames.iter()).find(|frame| Some(frame.id) == self.debug.selected);
        let paused = self.debug.status == host::debug::Status::Paused;
        let path = tab.and_then(Tab::file);
        let shown = |part| self.part_visible(part);
        let page = |yes: fn(&Tab) -> bool| tab.is_some_and(yes);
        let flags = [
            ("isMacNative", cfg!(target_os = "macos")),
            ("isDevelopment", self.develops()),
            ("isAuxiliaryWindow", self.number_of(w).is_some()),
            (
                "editorTabsVisible",
                matches!(
                    self.settings.get("workbench.editor.showTabs", ""),
                    Value::Null
                ) || self.settings.get("workbench.editor.showTabs", "") == "multiple",
            ),
            ("isFullscreen", w.is_fullscreen()),
            ("titleBarVisible", !w.is_fullscreen()),
            ("dirtyWorkingCopies", self.tabs.iter().any(Tab::dirty)),
            ("canReopenClosedEditor", self.can_reopen()),
            ("activeEditorCanRevert", path.is_some()),
            (
                "resourceSet",
                self.text_key(self.active).is_some() || self.menu_uri().is_some(),
            ),
            (
                "editorAreaFocus",
                self.focused_part(w, cx) == Some(Part::Editor),
            ),
            ("isComposing", state.is_some_and(|s| s.is_composing())),
            (
                "foldingEnabled",
                doc.is_none_or(|doc| self.settings.folds(doc)),
            ),
            ("inlineSuggestionVisible", self.inline.shown()),
            ("parameterHintsVisible", hint.is_some()),
            (
                "parameterHintsMultipleSignatures",
                hint.is_some_and(|hint| hint.help.signatures.len() > 1),
            ),
            ("hasNextTabstop", snippet.is_some_and(|s| !s.is_final())),
            ("hasPrevTabstop", snippet.is_some_and(|s| !s.is_first())),
            (
                "inSnippetChoice",
                snippet.is_some_and(|s| s.choices().is_some()),
            ),
            ("editorSelectionHasDiagnostics", problem),
            ("markersNavigationVisible", self.problem_view.is_walking()),
            ("hasWordHighlights", self.highlights.is_shown()),
            (
                "stickyScrollVisible",
                self.sticky
                    .panes
                    .iter()
                    .any(|pane| !pane.frame.borrow().rows.is_empty()),
            ),
            (
                "explorerViewletVisible",
                shown(Part::Primary) && self.sidebar == Sidebar::Explorer,
            ),
            (
                "explorerResourceCut",
                chosen.is_some_and(|path| cut.is_some_and(|cut| cut.cut(path))),
            ),
            ("fileCopied", cut.is_some()),
            (
                "explorerResourceMoveableToTrash",
                chosen.is_some() && self.settings.get("files.enableTrash", "") != false,
            ),
            (
                "inSettingsEditor",
                page(|tab| matches!(tab, Tab::Settings(_))),
            ),
            (
                "inKeybindings",
                page(|tab| matches!(tab, Tab::Shortcuts(_))),
            ),
            (
                "inSettingsSearch",
                matches!(tab, Some(Tab::Settings(page)) if page.input_focused(w, cx)),
            ),
            (
                "inKeybindingsSearch",
                matches!(tab, Some(Tab::Shortcuts(page)) if page.query.focus_handle(cx).is_focused(w)),
            ),
            (
                "debuggersAvailable",
                (self.debug.languages.as_ref()).is_some_and(|languages| !languages.is_empty()),
            ),
            ("hasDebugged", self.debug.last_launch.is_some()),
            ("callStackItemStopped", paused && frame.is_some()),
            ("restartFrameSupported", self.debug.supports_restart),
            ("jumpToCursorSupported", self.debug.supports_jump),
            ("breakWhenValueChangesSupported", self.debug.supports_data),
            ("testing.isRunning", self.testing.running),
            ("testing.hasRunnableTests", self.testing.can_run),
            ("testing.hasDebuggableTests", self.testing.can_debug),
            ("testing.hasCoverableTests", self.testing.can_cover),
            ("testing.canGoToRelatedCode", self.testing.relates_code),
            ("testing.canGoToRelatedTest", self.testing.relates_tests),
            ("testing.activeEditorHasTests", self.has_tests_here()),
            (
                "workspaceHasVirtualContent",
                self.workspace.project.has_provided(),
            ),
            (
                "commentEditorFocused",
                self.comments.focused_input(w, cx).is_some(),
            ),
        ];
        let scheme = crate::remote::provided::scheme(&self.workspace.root);
        let texts = [
            ("groupEditorsCount", strip.to_string()),
            ("currentProfile", self.profiles.id().to_owned()),
            (
                "activeOutputChannel",
                self.channels.selected.clone().unwrap_or_default(),
            ),
            ("scmActiveRepositoryBranchName", self.git.branch.clone()),
            ("remoteName", self.remote_name().to_owned()),
            ("remoteConnectionState", self.connection_word().to_owned()),
            ("virtualWorkspace", scheme.unwrap_or_default().to_owned()),
        ];
        (FIXED.iter())
            .map(|(name, value)| (*name, Cow::Borrowed(*value)))
            .chain(flags.map(|(name, on)| (name, if on { "true" } else { "false" }.into())))
            .chain(texts.map(|(name, text)| (name, text.into())))
            .chain(self.view_facts(w, cx))
            .chain(self.page_facts(cx))
            .chain(self.rest_facts(w, cx))
            .chain(self.window_facts())
            .chain(self.git_state_facts(cx))
            .chain(self.editor_facts(self.active, cx))
            .collect()
    }

    /// Tells the host what its menus and views ask for, if that changed.
    pub(in crate::workbench) fn sync_conditions(&mut self, w: &Window, cx: &mut Context<Self>) {
        if self.host.is_none() || self.contributions.state.is_none() {
            return;
        }
        let rules: Vec<_> = self
            .contributions
            .user
            .conditions()
            .map(str::to_owned)
            .collect();
        if rules != self.contributions.asked.rules {
            self.send(json!({"type":"userConditions","rules":rules}));
            self.contributions.asked.rules = rules;
        }
        if self.contributions.asked.names.is_empty() {
            return;
        }
        let keys = Keys::new(self, self.binding_focus(w, cx), w, cx);
        let asked = &self.contributions.asked;
        let values: BTreeMap<_, _> = (asked.names.iter())
            .filter_map(|name| Some((name.clone(), keys.value(name)?.into_owned())))
            .collect();
        if asked.sent.as_ref() != Some(&values) {
            self.send(json!({"type":"conditions","values":values}));
            self.contributions.asked.sent = Some(values);
        }
    }
}
