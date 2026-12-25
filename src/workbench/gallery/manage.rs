//! Commands that change installed extensions or copy something about them,
//! and the menu of their rows.
use super::*;
use crate::{document::Stamp, workbench::menus::MenuSpot};

pub(in crate::workbench) const ENABLE_ALL: &str = "workbench.extensions.action.enableAll";
pub(in crate::workbench) const ENABLE_HERE: &str = "workbench.extensions.action.enableAllWorkspace";
pub(in crate::workbench) const DISABLE_ALL: &str = "workbench.extensions.action.disableAll";
pub(in crate::workbench) const DISABLE_HERE: &str =
    "workbench.extensions.action.disableAllWorkspace";
pub(in crate::workbench) const VERSION: &str =
    "workbench.extensions.action.install.specificVersion";
pub(in crate::workbench) const FOLDER: &str = "workbench.extensions.action.openExtensionsFolder";
pub(in crate::workbench) const RESTART: &str = "workbench.action.restartExtensionHost";
/// Installs the files that are selected in Explorer or that an extension names.
pub(in crate::workbench) const FILES: &str = "workbench.extensions.command.installFromVSIX";
const COPY: &str = "workbench.extensions.action.copyExtension";
const COPY_ID: &str = "workbench.extensions.action.copyExtensionId";
const COPY_LINK: &str = "workbench.extensions.action.copyLink";

const LISTED: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Step {
    Install,
    Toggle,
    Versions,
    Uninstall,
    /// These are about the computer that has the folder.
    OtherSide,
    UninstallThere,
    Copy(&'static str),
    /// A command about versions and updates.
    Version(&'static str),
    Recommend(&'static str),
    /// Any other command about one extension.
    Named(&'static str),
    /// These are about a shelf of the view.
    ToggleView,
    MoveUp,
    MoveDown,
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct ExtensionAction(Step, String);

impl ExtensionAction {
    pub fn view(step: Step, shelf: shelves::Shelf) -> Self {
        Self(step, shelf.id().to_owned())
    }
}

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(
        id,
        ENABLE_ALL
            | ENABLE_HERE
            | DISABLE_ALL
            | DISABLE_HERE
            | VERSION
            | FOLDER
            | RESTART
            | FILES
            | auto::ENABLE
            | auto::DISABLE
            | needs::INSTALL
            | trust::PUBLISHERS
            | trust::LINKS
    ) || releases::handles(id)
}

pub(in crate::workbench) fn takes_argument(id: &str) -> bool {
    matches!(id, FILES | COPY | COPY_ID | COPY_LINK) || releases::handles(id)
}

/// IDs below a question, without letting a long list hide its buttons.
pub(in crate::workbench) fn listed(ids: &[String]) -> String {
    let mut text = ids[..ids.len().min(LISTED)].join("\n");
    if ids.len() > LISTED {
        text += &format!("\nand {} more", ids.len() - LISTED);
    }
    text
}

fn count(ids: &[String]) -> String {
    match ids {
        [id] => id.clone(),
        _ => format!("{} extensions", ids.len()),
    }
}

/// The files among the values that an extension passes along.
fn files(arg: &Value) -> Vec<PathBuf> {
    match arg.as_array() {
        Some(list) => list.iter().filter_map(file_commands::named).collect(),
        None => file_commands::named(arg).into_iter().collect(),
    }
}

impl Workbench {
    pub(in crate::workbench) fn manage_extensions(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            ENABLE_HERE | DISABLE_HERE if self.gallery.profile.name().is_some() => {
                let scope = self.gallery.profile.scope();
                let text = format!("Other workspaces share {scope}. Change it for all of them.");
                self.message("info", text, cx);
            }
            ENABLE_ALL | ENABLE_HERE => self.request_all(true, w, cx),
            DISABLE_ALL | DISABLE_HERE => self.request_all(false, w, cx),
            VERSION => self.choose_installed(w, cx),
            FOLDER => self.show_extensions_folder(cx),
            RESTART if self.gallery.auto.is_ready() => self.apply_updates(w, cx),
            RESTART => {
                self.start_host(w, cx);
            }
            auto::ENABLE | auto::DISABLE => self.set_auto_updates(id == auto::ENABLE, w, cx),
            needs::INSTALL => self.install_missing(w, cx),
            trust::PUBLISHERS | trust::LINKS => self.manage_approvals(id, w, cx),
            FILES => {
                let chosen = self.explorer.selection.targets(&self.workspace, false);
                self.install_files(chosen.into_iter().filter(|p| is_vsix(p)).collect(), w, cx);
            }
            id if releases::handles(id) => {
                if let Some(extension) = self.current_extension() {
                    self.release_command(id, &extension, w, cx);
                }
            }
            _ => {}
        }
    }

    /// Commands with an extension or files. False if they name nothing.
    pub(super) fn manage_request(
        &mut self,
        id: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if id == FILES {
            let files = files(arg);
            if files.is_empty() {
                return false;
            }
            self.install_files(files, w, cx);
            return true;
        }
        let Some(extension) = arg.as_str().filter(|id| registry::split(id).is_some()) else {
            return false;
        };
        if releases::handles(id) {
            return self.release_command(id, extension, w, cx);
        }
        self.copy_extension(id, extension, cx)
    }

    /// Ask once before all installed extensions start or stop loading.
    fn request_all(&mut self, enabled: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.disable_extensions
            || self.gallery.installing.is_some()
            || !self.can_turn_extensions(cx)
        {
            return;
        }
        let state = if enabled { "enabled" } else { "disabled" };
        let mut ids = vec![];
        let mut files = vec![];
        for path in &self.installed {
            let id = path.file_stem().unwrap_or_default().to_string_lossy();
            if self.explicitly_disabled(&id) == enabled {
                files.push((path.clone(), Stamp::read(path)));
                ids.push(id.into_owned());
            }
        }
        if ids.is_empty() {
            let text = format!("All installed extensions are already {state}.");
            return self.message("info", text, cx);
        }
        let action = if enabled { "Enable" } else { "Disable" };
        let title = format!(
            "{action} {} for {}?",
            count(&ids),
            self.gallery.profile.scope()
        );
        let text = if enabled {
            "These extensions can run as your user."
        } else {
            "The packages and their settings stay installed."
        };
        let detail = format!(
            "{text} The extension host will restart and close its panels and terminals.\n\n{}",
            listed(&ids)
        );
        let revision = self.folder_changes.revision;
        let profile = self.gallery.profile.clone();
        let buttons = ["Cancel", action];
        let prompt = w.ask(PromptLevel::Warning, &title, Some(&detail), &buttons, cx);
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(prompt.await, Ok(1)) {
                return;
            }
            let _ = this.update_here(cx, |app, w, cx| {
                if app.folder_changes.revision != revision || app.gallery.profile != profile {
                    return;
                }
                if let Err(error) = app.set_extensions_enabled(&files, enabled, w, cx) {
                    let text = format!("Could not change the extensions. {error:#}");
                    app.message("error", text, cx);
                }
            });
        })
        .detach();
    }

    fn choose_installed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let mut items: Vec<_> = (self.installed.iter())
            .filter_map(|path| {
                let id = path.file_stem()?.to_str()?;
                let name = self.local_info(id).map_or(id, |ext| &ext.name);
                (!self.explicitly_disabled(id)).then(|| (id.to_owned(), name.to_owned()))
            })
            .collect();
        if items.is_empty() {
            return self.message("info", "No enabled extensions are installed.", cx);
        }
        items.sort_by_key(|(_, name)| name.to_lowercase());
        self.pick(Picker::Installed(items), w, cx);
    }

    /// Open the page of an extension and its list of versions.
    pub(in crate::workbench) fn versions_of(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.listing(id).cloned() {
            Some(item) if !self.is_anywhere(id) => self.preview_listing(item, w, cx),
            _ => self.preview_local(id, w, cx),
        }
        if let Some(Tab::Extension(page)) = self.tabs.get(self.active) {
            let (listing, local) = (page.listing.clone(), page.local);
            self.extension_versions(listing, local, w, cx);
        }
    }

    fn show_extensions_folder(&mut self, cx: &mut Context<Self>) {
        let folder = (self.workspace.project.profile())
            .and_then(|workspace| self.gallery.profile.checked_dir(&workspace));
        match folder {
            Ok(folder) => {
                let first = self.installed.first().cloned();
                self.reveal_in_system(first.unwrap_or(folder), cx);
            }
            Err(error) => {
                let text = format!("Cannot open the extensions folder. {error:#}");
                self.message("error", text, cx);
            }
        }
    }

    /// The page of an extension that Open VSX listed in this window.
    fn extension_link(&self, id: &str) -> Option<String> {
        let known = self.listing(id).is_some() || self.newer_version(id).is_some();
        let (publisher, name) = registry::split(id)?;
        known.then(|| format!("https://open-vsx.org/extension/{publisher}/{name}"))
    }

    fn copy_extension(&mut self, what: &str, id: &str, cx: &mut Context<Self>) -> bool {
        let link = self.extension_link(id);
        let text = match what {
            COPY_ID => Some(id.to_owned()),
            COPY_LINK => link,
            _ => {
                let local = self.local_info(id);
                let listing = self.listing(id);
                let known = match (local, listing) {
                    (Some(ext), _) => Some((&ext.name, &ext.description, &ext.version)),
                    (None, Some(item)) => {
                        Some((&item.display_name, &item.description, &item.version))
                    }
                    _ => None,
                };
                known.map(|(name, description, version)| {
                    let publisher = id.split_once('.').map_or(id, |parts| parts.0);
                    let link = link.map(|link| format!("\nOpen VSX Link: {link}"));
                    format!(
                        "Name: {name}\nId: {id}\nDescription: {description}\nVersion: {version}\nPublisher: {publisher}{}",
                        link.unwrap_or_default()
                    )
                })
            }
        };
        let Some(text) = text else {
            return false;
        };
        clipboard::put(gpui::ClipboardItem::new_string(text), cx);
        true
    }

    /// The context menu of a row in the Extensions view.
    pub(in crate::workbench) fn extension_menu(
        &mut self,
        id: &str,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let action = |step| Box::new(ExtensionAction(step, id.to_owned()));
        let busy = self.gallery.installing.is_some();
        let listed = self.listing(id).is_some();
        let mut menu = NativeMenu::new();
        if self.is_installed(id) {
            let toggle = match self.explicitly_disabled(id) {
                true => "Enable",
                false => "Disable",
            };
            for (command, title, checked, usable) in self.update_choices(id) {
                let action = action(Step::Version(command));
                menu = match usable {
                    true => menu.menu_with_check(title, checked, action),
                    false => menu.menu_with_disabled(title, true, action),
                };
            }
            menu = menu
                .separator()
                .menu_with_disabled(toggle, busy, action(Step::Toggle));
            for (command, title) in [
                (releases::TO_PREVIEW, "Switch to Pre-Release Version"),
                (releases::TO_RELEASE, "Switch to Release Version"),
            ] {
                if self.release_available(command, id) {
                    menu = menu.menu_with_disabled(title, busy, action(Step::Version(command)));
                }
            }
            menu = menu
                .menu_with_disabled("Install Specific Version…", busy, action(Step::Versions))
                .menu_with_disabled(
                    match self.is_everywhere(id) {
                        true => "Uninstall (All Profiles)",
                        false => "Uninstall",
                    },
                    busy,
                    action(Step::Uninstall),
                );
            if let Some((title, _)) = self.other_side(id) {
                menu = menu.menu_with_disabled(title, busy, action(Step::OtherSide));
            }
            if self.far_version(id).is_some() {
                let title = format!("Uninstall from {}", self.far_place());
                menu = menu.menu_with_disabled(title, busy, action(Step::UninstallThere));
            }
            menu = menu.separator();
        } else if self.far_version(id).is_some() {
            if let Some((title, _)) = self.other_side(id) {
                menu = menu.menu_with_disabled(title, busy, action(Step::OtherSide));
            }
            menu = menu
                .menu_with_disabled("Install Specific Version…", busy, action(Step::Versions))
                .menu_with_disabled("Uninstall", busy, action(Step::UninstallThere))
                .separator();
        } else if self.is_bundled(id) {
            let toggle = match self.explicitly_disabled(id) {
                true => "Enable",
                false => "Disable",
            };
            menu = menu
                .menu_with_disabled(toggle, busy, action(Step::Toggle))
                .separator();
        } else if listed && !self.is_loaded(id) {
            // As in VS Code, this asks before it downloads.
            let install = match self.listing(id).is_some_and(|item| item.unsigned) {
                true => Step::Named(by_id::UNSIGNED),
                false => Step::Install,
            };
            menu = menu
                .menu_with_disabled("Install", busy, action(install))
                .menu_with_disabled("Install Specific Version…", busy, action(Step::Versions))
                .separator();
        }
        for (command, title) in [
            (releases::DOWNLOAD, "Download VSIX…"),
            (releases::DOWNLOAD_PREVIEW, "Download Pre-Release VSIX…"),
            (releases::DOWNLOAD_OTHER, "Download Specific Version VSIX…"),
        ] {
            if self.release_available(command, id) {
                menu = menu.menu(title, action(Step::Version(command)));
            }
        }
        if self.release_available(releases::DOWNLOAD, id) {
            menu = menu.separator();
        }
        let own = page::MENU.iter();
        let own = own.filter(|(command, _)| self.release_available(command, id));
        let own: Vec<_> = own.copied().collect();
        for (command, title) in &own {
            menu = menu.menu(*title, action(Step::Version(command)));
        }
        let everywhere = self.can_be_everywhere(id);
        if everywhere {
            let act = action(Step::Named(everywhere::TOGGLE));
            menu = match busy {
                true => menu.menu_with_disabled(everywhere::TITLE, true, act),
                false => menu.menu_with_check(everywhere::TITLE, self.is_everywhere(id), act),
            };
        }
        if !own.is_empty() || everywhere {
            menu = menu.separator();
        }
        if listed || self.local_info(id).is_some() {
            menu = menu.menu("Copy", action(Step::Copy(COPY)));
        }
        menu = menu.menu("Copy Extension ID", action(Step::Copy(COPY_ID)));
        if self.extension_link(id).is_some() {
            menu = menu.menu("Copy Link", action(Step::Copy(COPY_LINK)));
        }
        if self
            .accounts
            .now
            .clients
            .iter()
            .any(|client| client.eq_ignore_ascii_case(id))
        {
            let step = accounts::Step::Preferences(Some(id.to_owned()));
            let act = Box::new(accounts::AccountAction(step));
            menu = menu.separator().menu("Account Preferences", act);
        }
        let advice = self.recommend_actions(id);
        if !advice.is_empty() {
            menu = menu.separator();
        }
        for (command, title) in advice {
            menu = menu.menu(title, action(Step::Recommend(command)));
        }
        let spot = MenuSpot::new("extension/context", Some(0), self.extension_target(id));
        self.ask_and_show(id, menu, spot, position, w, cx);
    }

    /// What conditions of other extensions can ask about this one.
    fn extension_target(&self, id: &str) -> Value {
        let (local, listing) = (self.local_info(id), self.listing(id));
        let installed = self.is_installed(id) || self.is_loaded(id) || self.is_builtin(id);
        let busy =
            (self.gallery.installing.as_deref()).is_some_and(|it| it.eq_ignore_ascii_case(id));
        let status = match installed {
            true => "installed",
            false if busy => "installing",
            false => "uninstalled",
        };
        let mut clients = self.accounts.now.clients.iter();
        let version = (local.map(|ext| &ext.version)).or(listing.map(|item| &item.version));
        json!({
            "id":local.map_or(id, |ext| &ext.id), "version":version, "link":self.extension_link(id),
            "contributes":local.map(|ext| &ext.contributes[..]).unwrap_or_default(),
            "known":{
                "extensionStatus":status, "isBuiltinExtension":self.is_builtin(id),
                "isGalleryExtension":self.extension_link(id).is_some(),
                "isExtensionEnabled":installed && self.disabled_reason(id).is_none(),
                "isApplicationScopedExtension":self.is_everywhere(id),
                "isExtensionPinned":self.gallery.channels.pinned(id),
                "installedExtensionIsOptedToPreRelease":self.gallery.channels.previews(id),
                "galleryExtensionIsPreReleaseVersion":listing.is_some_and(|item| item.pre_release),
                "isExtensionRecommended":self.recommended_because(id).is_some(),
                "extensionHasAccountPreferences":clients.any(|it| it.eq_ignore_ascii_case(id)),
            }
        })
    }

    pub(in crate::workbench) fn extension_row_action(
        &mut self,
        ExtensionAction(step, id): &ExtensionAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match step {
            Step::Install => {
                if let Some(item) = self.listing(id).cloned() {
                    self.install_listing(item, w, cx);
                }
            }
            Step::Toggle => self.request_enablement(id, w, cx),
            Step::Versions => self.versions_of(id, w, cx),
            Step::Uninstall => {
                if let Some(path) = self.installed_package(id).cloned() {
                    self.uninstall_vsix(path, w, cx);
                }
            }
            Step::OtherSide => {
                if let Some((_, aim)) = self.other_side(id) {
                    self.install_on(id, aim, w, cx);
                }
            }
            Step::UninstallThere => self.uninstall_there(id, None, w, cx),
            Step::Copy(what) => {
                self.copy_extension(what, id, cx);
            }
            Step::Version(command) => {
                self.release_command(command, id, w, cx);
            }
            Step::Recommend(command) => {
                self.recommend_request(command, id, w, cx);
            }
            Step::Named(command) => {
                self.named_request(command, id, w, cx);
            }
            Step::ToggleView | Step::MoveUp | Step::MoveDown => self.shelf_action(*step, id, cx),
        }
    }
}

pub(in crate::workbench) fn is_vsix(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("vsix"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lists_name_the_first_extensions_and_count_the_rest() {
        let ids: Vec<_> = (0..23).map(|n| format!("a.b{n}")).collect();
        assert_eq!(count(&ids[..1]), "a.b0");
        assert_eq!(count(&ids), "23 extensions");
        assert_eq!(listed(&ids[..2]), "a.b0\na.b1");
        let text = listed(&ids);
        assert!(text.ends_with("a.b19\nand 3 more"), "{text}");
    }

    #[test]
    fn extensions_name_one_file_or_several() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("One.VSIX");
        std::fs::write(&path, "")?;
        assert!(is_vsix(&path) && !is_vsix(Path::new("vsix")));
        let uri = json!({"scheme":"file", "fsPath":path});
        let web = json!({"scheme":"https", "fsPath":path});
        assert_eq!(files(&uri).len(), 1);
        assert_eq!(files(&json!([uri, web, uri])).len(), 2);
        assert!(files(&web).is_empty() && files(&Value::Null).is_empty());
        Ok(())
    }
}
