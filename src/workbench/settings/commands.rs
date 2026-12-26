//! The commands that open settings of one place, language or kind.
use super::*;
use collection::Command;
use distant::settings::{FILE as THERE_FILE, PAGE as THERE};

const USER: &str = "workbench.action.openGlobalSettings";
pub(super) const WORKSPACE: &str = "workbench.action.openWorkspaceSettings";
const FOLDER: &str = "workbench.action.openFolderSettings";
const FOLDER_FILE: &str = "workbench.action.openFolderSettingsFile";
pub(super) const APPLICATION_FILE: &str = "workbench.action.openApplicationSettingsJson";
const ACCESSIBILITY: &str = "workbench.action.openAccessibilitySettings";
const DEFAULTS: &str = "workbench.action.openRawDefaultSettings";
const DEFAULT_KEYS: &str = "workbench.action.openDefaultKeybindingsFile";
const LANGUAGE: &str = "workbench.action.configureLanguageBasedSettings";
const EDIT_ITEM: &str = "workbench.action.editListItem";
const REMOVE_ITEM: &str = "workbench.action.removeListItem";
const RESET_ITEM: &str = "workbench.action.resetListItem";

const IDS: [&str; 14] = [
    USER,
    THERE,
    THERE_FILE,
    WORKSPACE,
    FOLDER,
    FOLDER_FILE,
    APPLICATION_FILE,
    ACCESSIBILITY,
    DEFAULTS,
    DEFAULT_KEYS,
    LANGUAGE,
    EDIT_ITEM,
    REMOVE_ITEM,
    RESET_ITEM,
];

/// Whether a command is about the page or something on it.
pub(in crate::workbench) fn about_page(id: &str) -> bool {
    [EDIT_ITEM, REMOVE_ITEM, RESET_ITEM].contains(&id) || keys::handles(id)
}

const NO_FOLDER: &str = "Open a folder or workspace first to create workspace or folder settings.";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    IDS.contains(&id) || keys::handles(id) || filtered::query(id).is_some()
}

/// The lists of folders and languages.
pub(in crate::workbench) enum Menu {
    Folder {
        json: bool,
        folders: Vec<(String, PathBuf)>,
    },
    Language(Vec<String>),
}

impl Menu {
    pub fn prompt(&self) -> &'static str {
        match self {
            Self::Folder { .. } => "Select workspace folder",
            Self::Language(_) => "Select Language",
        }
    }

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        match self {
            Self::Folder { folders, .. } => {
                for (i, (name, path)) in folders.iter().enumerate() {
                    let parent = path.parent().unwrap_or(path);
                    add(i, name, &workspace::full_label(parent));
                }
            }
            Self::Language(ids) => {
                for (i, id) in ids.iter().enumerate() {
                    add(i, &document::languages::title(id), &format!("({id})"));
                }
            }
        }
    }

    pub fn submit(
        self,
        item: Option<usize>,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        let Some(item) = item else { return };
        match self {
            Self::Folder { json, folders } => {
                if let Some((_, path)) = folders.get(item) {
                    app.show_folder_settings(path, json, w, cx);
                }
            }
            Self::Language(ids) => {
                if let Some(id) = ids.get(item) {
                    app.open_language_settings(id, w, cx);
                }
            }
        }
    }
}

impl Workbench {
    /// Whether the command palette has nothing to offer for a command.
    pub(in crate::workbench) fn hides_settings_command(&self, id: &str) -> bool {
        let project = &self.workspace.project;
        let empty = project.is_empty() && project.file.is_none();
        match id {
            WORKSPACE | ACCESSIBILITY | "settings.workspace" => empty,
            FOLDER | FOLDER_FILE => !project.multi(),
            THERE | THERE_FILE => project.authority().is_none(),
            // These are the user settings of the default profile.
            APPLICATION_FILE => !self.profiles.has_own(Part::Settings),
            EDIT_ITEM | REMOVE_ITEM | RESET_ITEM => true,
            menus::shortcuts::DEFINE => !self.can_define_shortcut(),
            _ => filtered::hidden(id) || self.hides_page_command(id),
        }
    }

    pub(in crate::workbench) fn settings_command(
        &mut self,
        id: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(query) = filtered::query(id) {
            return self.show_settings(Some(query), w, cx);
        }
        if keys::handles(id) {
            return self.settings_page_command(id, w, cx);
        }
        let query = arg.as_str().or_else(|| arg["query"].as_str());
        match id {
            USER => self.open_scope(Scope::User, query, w, cx),
            WORKSPACE => {
                let scopes = Scope::available(&self.workspace.project);
                if scopes.contains(&Scope::Workspace) {
                    self.open_scope(Scope::Workspace, query, w, cx);
                } else {
                    self.message("info", NO_FOLDER, cx);
                }
            }
            THERE | THERE_FILE if self.authority().is_none() => {}
            THERE if arg["jsonEditor"] != true => self.open_scope(Scope::There, query, w, cx),
            THERE | THERE_FILE => match self.open_scope_file(&Scope::There, w, cx) {
                Ok(()) => {}
                Err(error) => self.message("error", format!("{error:#}"), cx),
            },
            FOLDER | FOLDER_FILE => {
                let folders: Vec<_> = (self.workspace.project.folders.iter())
                    .map(|folder| (folder.name.clone(), folder.path.clone()))
                    .collect();
                if folders.is_empty() {
                    return self.message("info", NO_FOLDER, cx);
                }
                let json = id == FOLDER_FILE;
                let menu = Menu::Folder { json, folders };
                self.pick(Picker::Settings(Box::new(menu)), w, cx);
            }
            APPLICATION_FILE => self.open_preference_file(id, w, cx),
            ACCESSIBILITY => self.show_settings(Some("@tag:accessibility"), w, cx),
            DEFAULTS => self.show_default_settings(w, cx),
            DEFAULT_KEYS => self.show_default_keys(w, cx),
            LANGUAGE => {
                let languages = document::languages::list().into_iter();
                let ids = languages.map(|language| language.id).collect();
                self.pick(Picker::Settings(Box::new(Menu::Language(ids))), w, cx);
            }
            EDIT_ITEM | REMOVE_ITEM | RESET_ITEM => self.list_item_command(id, w, cx),
            _ => {}
        }
    }

    /// The settings of a folder. A window with one folder keeps them as the
    /// settings of the workspace.
    pub(in crate::workbench) fn show_folder_settings(
        &mut self,
        path: &Path,
        json: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = if self.workspace.project.multi() {
            Scope::Folder(path.to_owned())
        } else {
            Scope::Workspace
        };
        if !json {
            return self.open_scope(scope, None, w, cx);
        }
        if let Err(error) = self.open_scope_file(&scope, w, cx) {
            self.message(
                "error",
                format!("Could not open preferences. {error:#}"),
                cx,
            );
        }
    }

    pub(super) fn open_scope_file(
        &mut self,
        scope: &Scope,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let path = scope.file(self, "", cx)?;
        self.open_setting_file(&path, w, cx)
    }

    pub(super) fn show_scope(
        &mut self,
        scope: Scope,
        query: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show_settings(query, w, cx);
        let Some(Tab::Settings(page)) = self.tabs.get_mut(self.active) else {
            return;
        };
        if page.draft.is_some() && page.scope != scope {
            page.notice = "Save or cancel this setting first.".into();
            cx.notify();
            return;
        }
        if page.draft.is_none() {
            self.preference_action(Action::Scope(scope), w, cx);
            self.focus_editor(w, cx);
        }
    }

    /// Change the entry that is selected in the list or the object.
    fn list_item_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Settings(page)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(draft) = &page.draft else { return };
        let Some(list) = &draft.collection else {
            return;
        };
        let at = list.selected;
        let command = match id {
            EDIT_ITEM => Command::Edit(at),
            RESET_ITEM if !list.overrides(&draft.item, at) => {
                page.notice = "This item has its original value.".into();
                cx.notify();
                return;
            }
            _ => Command::Remove(at),
        };
        self.preference_action(Action::Member(command), w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_in_the_palette_list() {
        for id in IDS {
            let row = COMMANDS.iter().find(|row| row.0 == id);
            let (_, title, _) = row.unwrap_or_else(|| panic!("{id}"));
            assert!(title.starts_with("Preferences: "), "{title}");
        }
    }

    #[test]
    fn menus_name_folders_and_languages() {
        let rows = |menu: Menu| {
            let mut rows = vec![];
            menu.choices(|_, title, detail| rows.push(format!("{title} {detail}")));
            rows
        };
        let languages = Menu::Language(vec!["cpp".into(), "rust".into()]);
        assert_eq!(rows(languages), ["C++ (cpp)", "Rust (rust)"]);
        let folder = ("Backend".to_owned(), Path::new("work").join("api"));
        let folders = Menu::Folder {
            json: false,
            folders: vec![folder],
        };
        assert_eq!(rows(folders), ["Backend work"]);
    }
}
