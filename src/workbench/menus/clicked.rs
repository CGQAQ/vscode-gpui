//! What conditions of menus ask about one editor or about the row of a list
//! that was clicked, and what the entries of these menus do.
use super::{
    items::{Fact, Items, flag},
    *,
};
use std::borrow::Cow;
use tabs::TabAction;

impl Workbench {
    /// The name of the kind of an editor. Dots are as in `user::normalized`.
    pub(in crate::workbench) fn kind_of(tab: Option<&Tab>, cx: &App) -> &'static str {
        match tab {
            Some(Tab::Doc(_)) => "workbench_dot_editors_dot_files_dot_textFileEditor",
            Some(Tab::Virtual(_)) => "workbench_dot_editors_dot_textResourceEditor",
            Some(Tab::Diff(diff, _)) if diff.cells.is_some() => {
                "workbench_dot_editor_dot_notebookTextDiffEditor"
            }
            Some(Tab::Diff(..)) => "workbench_dot_editors_dot_textDiffEditor",
            Some(Tab::Web(_) | Tab::Custom(_)) => "WebviewEditor",
            Some(Tab::Browser(_)) => "workbench_dot_editor_dot_browser",
            Some(tab @ Tab::Image(_)) if tab.player(cx).is_some() => "WebviewEditor",
            Some(Tab::Image(_)) => "workbench_dot_editor_dot_imagePreview",
            Some(Tab::Images(_)) => "workbench_dot_editors_dot_binaryResourceDiffEditor",
            Some(Tab::Changes(_)) => "multiDiffEditor",
            Some(Tab::Carousel(_)) => "workbench_dot_editor_dot_imageCarousel",
            Some(Tab::Settings(_)) => "workbench_dot_editor_dot_settings2",
            Some(Tab::Shortcuts(_)) => "workbench_dot_editor_dot_keybindings",
            Some(Tab::Extension(_)) => "workbench_dot_editor_dot_extension",
            Some(Tab::Search(_)) => "workbench_dot_editor_dot_searchEditor",
            Some(Tab::Profiles(_)) => "workbench_dot_editor_dot_userDataProfiles",
            Some(Tab::Terminal(_)) => "terminalEditor",
            _ => "",
        }
    }

    /// The same for an editor of this window. A merge is a document that has
    /// more than its text on the screen.
    pub(super) fn shown_kind(&self, tab: Option<&Tab>, cx: &App) -> &'static str {
        let merge = tab.and_then(|tab| self.merge_for(tab.doc()?));
        match merge.and_then(|merge| merge.addresses()) {
            Some(_) => "mergeEditor",
            None => Self::kind_of(tab, cx),
        }
    }

    fn scheme_of(&self, ix: usize) -> Cow<'static, str> {
        let tab = &self.tabs[ix];
        let untitled = |ix: usize| self.tabs[ix].doc().is_some_and(|doc| doc.path.is_none());
        match tab {
            _ if tab.file().is_some() => "file".into(),
            Tab::Virtual(doc) => {
                let scheme = doc.uri.split_once(':').map_or("", |(scheme, _)| scheme);
                scheme.to_owned().into()
            }
            Tab::Search(_) => "search-editor".into(),
            Tab::Terminal(_) => "vscode-terminal".into(),
            Tab::Browser(_) => "vscode-browser".into(),
            _ if self.model_index(ix).is_some_and(untitled) => "untitled".into(),
            _ => "".into(),
        }
    }

    /// What `resource…` names say about a file.
    fn file_facts(path: &Path, scheme: Cow<'static, str>) -> [Fact; 4] {
        let extension = path.extension().map(|name| name.to_string_lossy());
        let extension = extension.map_or(String::new(), |name| format!(".{name}"));
        [
            ("resourceSet", flag(!scheme.is_empty())),
            ("resourceExtname", extension.into()),
            (
                "isFileSystemResource",
                flag(scheme == "file" || crate::remote::is(path)),
            ),
            ("resourceScheme", scheme),
        ]
    }

    /// The same names for the active editor and for one that was clicked.
    pub(in crate::workbench) fn editor_facts(&self, ix: usize, cx: &App) -> Vec<Fact> {
        let Some(tab) = self.tabs.get(ix) else {
            return vec![];
        };
        let outer = self.groups.outer(ix);
        let group = self.groups.group_of(outer).unwrap_or_default();
        let strip = self.groups.indices(group);
        let slot = strip.iter().position(|other| *other == outer);
        let path = tab.file();
        let title = path.unwrap_or(Path::new(tab.title()));
        let kind = self
            .shown_kind(Some(&self.tabs[outer]), cx)
            .replace("_dot_", ".");
        let down = "workbench.editor.openSideBySideDirection";
        let writes = matches!(tab, Tab::Virtual(doc) if doc.writable);
        // A tab beside the chosen ones counts alone.
        let chosen = self.together(outer);
        let files = chosen.iter().all(|ix| self.can_compare(*ix));
        let mut facts: Vec<Fact> = vec![
            ("activeEditor", kind.clone().into()),
            ("editorTitleContextEditorId", kind.into()),
            ("groupEditorsCount", strip.len().to_string().into()),
            ("activeEditorIsFirstInGroup", flag(slot == Some(0))),
            (
                "activeEditorIsLastInGroup",
                flag(slot.is_some_and(|slot| slot + 1 == strip.len())),
            ),
            ("activeEditorIsPinned", flag(self.groups.is_pinned(outer))),
            (
                "activeEditorIsNotPreview",
                flag(!self.groups.is_preview(outer)),
            ),
            ("activeEditorIsDirty", flag(self.has_changes(ix))),
            (
                "activeEditorAvailableEditorIds",
                match path.is_some() && self.host.is_some() || self.has_compared_editors(ix) {
                    true => "default".into(),
                    false => "".into(),
                },
            ),
            (
                "splitEditorsVertically",
                flag(self.settings.get(down, "") == "down"),
            ),
            ("multipleEditorsSelectedInGroup", flag(chosen.len() > 1)),
            ("twoEditorsSelectedInGroup", flag(chosen.len() == 2)),
            (
                "SelectedEditorsInGroupFileOrUntitledResourceContextKey",
                flag(files),
            ),
        ];
        facts.extend(Self::file_facts(title, self.scheme_of(ix)));
        if writes {
            facts.push(("isFileSystemResource", flag(true)));
        }
        facts.extend(self.halves_facts(ix).map(|(name, on)| (name, flag(on))));
        facts
    }

    /// The menu of a tab. `entries` come from extensions.
    pub(super) fn tab_menu(
        &self,
        ix: usize,
        entries: &[MenuEntry],
        w: &Window,
        cx: &App,
    ) -> NativeMenu {
        let id = self.tabs[ix].tab_id();
        let facts = self.facts(3, w, cx).with(self.editor_facts(ix, cx));
        let crumbs = ix == self.active;
        let facts = match crumbs {
            true => facts,
            false => facts.with([("breadcrumbsPossible", flag(false))]),
        };
        let mut items = Items::of("EditorTitleContext", &facts, &|command| {
            self.tab_runs(&id, ix, command)
        });
        if self.window_of_tab(ix) != groups::MAIN {
            let back = TabAction::Window(id.clone(), auxiliary::RETURN);
            let title = translated("Return Editor to Main Window");
            items.push(("7_new_window", 5.), title, Box::new(back), true);
        }
        items.contribute(entries, 1, &extension(&id, false));
        items.build()
    }

    /// What an entry of a menu does with the editor that was clicked.
    fn tab_runs(
        &self,
        id: &str,
        ix: usize,
        command: &'static str,
    ) -> Option<Box<dyn gpui::Action>> {
        use file_commands as file;
        let name = id.to_owned();
        let splits = || self.tabs[ix].book().is_some() || self.model_index(ix).is_some();
        let to_panel = command == terminals::editor::TO_PANEL;
        if let Some(does) = command.strip_prefix("workbench.action.terminal.")
            && let Some(term) = self.tab_terminal(ix).filter(|_| !to_panel)
        {
            return Some(Box::new(terminals::list::ListAction(term, does)));
        }
        Some(Box::new(match command {
            "close" => TabAction::Close(name),
            closing::OTHERS | closing::RIGHT | closing::SAVED | closing::GROUP => {
                TabAction::CloseMany(name, command)
            }
            file::COPY_PATH
            | file::COPY_RELATIVE
            | file::REVEAL
            | file::SHOW
            | file::TO_SIDE
            | file::COMPARE
            | file::COMPARE_BOTH
            | file::SELECT => TabAction::File(name, command),
            "openWith" if self.has_compared_editors(ix) => TabAction::Run(name, "openWith"),
            "openWith" => TabAction::File(name, file::OPEN_WITH),
            "group.keep" => TabAction::Keep(name),
            "group.pin" => TabAction::Pin(name, true),
            "group.unpin" => TabAction::Pin(name, false),
            auxiliary::COPY if !self.can_duplicate(ix) => return None,
            auxiliary::MOVE | auxiliary::COPY => TabAction::Window(name, command),
            "split"
            | "split.down"
            | "workbench.action.splitEditorUp"
            | "workbench.action.splitEditorLeft"
            | "workbench.action.splitEditorRight" => {
                if !splits() {
                    return None;
                }
                TabAction::Split(name, command)
            }
            terminals::editor::TO_PANEL => TabAction::MoveTerminalToPanel(name),
            _ => TabAction::Run(name, command),
        }))
    }

    /// The menu of one editor in Open Editors.
    pub(super) fn open_editor_menu(
        &self,
        ix: usize,
        entries: &[MenuEntry],
        w: &Window,
        cx: &App,
    ) -> NativeMenu {
        let id = self.tabs[ix].tab_id();
        let facts = self.facts(3, w, cx).with(self.editor_facts(ix, cx));
        let facts = facts.with([
            // The rows of this list are chosen apart from the tabs.
            ("multipleEditorsSelectedInGroup", flag(false)),
            ("twoEditorsSelectedInGroup", flag(false)),
            ("groupFocusedInOpenEditors", flag(false)),
            (
                "dirtyEditorFocusedInOpenEditors",
                flag(self.has_changes(ix)),
            ),
            (
                "readonlyEditorFocusedInOpenEditors",
                flag(self.tabs[ix].file().is_none() && !self.can_compare(ix)),
            ),
            ("listDoubleSelection", flag(false)),
        ]);
        let mut items = Items::of("OpenEditorsContext", &facts, &|command| {
            self.tab_runs(&id, ix, command)
        });
        items.contribute(entries, 1, &extension(&id, true));
        items.build()
    }

    /// The menu of several rows, or of a whole group.
    pub(in crate::workbench) fn open_editors_items(
        &self,
        editors: &[usize],
        group: Option<u64>,
        w: &Window,
        cx: &App,
    ) -> NativeMenu {
        let first = editors.first().filter(|_| group.is_none());
        let facts = first.map_or(vec![], |ix| self.editor_facts(*ix, cx));
        let facts = self.facts(3, w, cx).with(facts).with([
            ("groupFocusedInOpenEditors", flag(group.is_some())),
            (
                "dirtyEditorFocusedInOpenEditors",
                flag(editors.iter().any(|ix| self.has_changes(*ix))),
            ),
            ("readonlyEditorFocusedInOpenEditors", flag(false)),
            ("listDoubleSelection", flag(editors.len() == 2)),
            (
                "openEditorsSelectedFileOrUntitled",
                flag(editors.iter().all(|ix| self.can_compare(*ix))),
            ),
        ]);
        Items::of("OpenEditorsContext", &facts, &|command| match group {
            Some(group) => match command {
                saving::commands::GROUP | closing::SAVED | closing::GROUP => {
                    Some(Box::new(open_editors::GroupAction(group, command)))
                }
                _ => None,
            },
            None => Some(Box::new(Cmd(command))),
        })
        .build()
    }
}

/// An entry of an extension for one editor.
fn extension(
    id: &str,
    list: bool,
) -> impl Fn(&MenuEntry, &str) -> (String, Box<dyn gpui::Action>) + use<> {
    let id = id.to_owned();
    move |item, command| {
        let action = TabAction::Extension(id.clone(), command.into(), list);
        (item.title.clone(), Box::new(action))
    }
}

impl Workbench {
    /// What the menu of the explorer asks about a row.
    pub(super) fn row_facts(&self, path: &Path, folder: bool, cx: &App) -> Vec<Fact> {
        let chosen = self.explorer.selection.targets(&self.workspace, false);
        let trash = self.settings.get("files.enableTrash", "") != false;
        let copied = self.explorer.clipboard.is_some() || self.outside_files(cx).is_some();
        let mut facts: Vec<Fact> = vec![
            ("explorerResourceIsFolder", flag(folder)),
            (
                "explorerResourceIsRoot",
                flag(self.workspace.project.is_root(path)),
            ),
            (
                "explorerResourceReadonly",
                flag(self.readonly_reason(path).is_some()),
            ),
            ("explorerResourceMoveableToTrash", flag(trash)),
            (
                "explorerResourceAvailableEditorIds",
                match folder || self.host.is_none() {
                    true => "".into(),
                    false => "default".into(),
                },
            ),
            ("listDoubleSelection", flag(chosen.len() == 2)),
            ("fileCopied", flag(copied)),
        ];
        let scheme = match crate::remote::is(path) {
            true => crate::remote::provided::scheme(path).unwrap_or(crate::remote::SCHEME),
            false => "file",
        };
        facts.extend(Self::file_facts(path, scheme.to_owned().into()));
        facts
    }
}
