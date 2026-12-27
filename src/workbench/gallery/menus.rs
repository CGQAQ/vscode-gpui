//! The menus of the Extensions view: of an extension, of the filter button
//! and of the "…" button. The table has their entries as VS Code has them.
use super::{
    manage::{DISABLE_ALL, ENABLE_ALL, ExtensionAction, FOLDER, Step, copies},
    query::CATEGORIES,
    *,
};
use crate::workbench::locale::translated;
use crate::workbench::menus::{
    MenuSpot,
    items::{Fact, Row, flag},
    rows::{RowMenu, commands_in},
};

const MENU: &str = "ExtensionContext";
const FILTER: &str = "extensionsFilterSubMenu";
const TITLE: &str = "ViewContainerTitle";
const CATEGORY: &str = "extensions.actions.searchByCategory.";
const ACCOUNTS: &str = "workbench.extensions.action.manageAccountPreferences";

/// VS Code puts its own entries between the groups of an installed extension:
/// first themes, then Enable, Disable, updates and versions.
const ENABLE: &str = "_u1";
const DISABLE: &str = "_u2";
const VERSIONS: &str = "_u4";
const GROUPS: [(&str, &str); 2] = [("0_update", "_u3"), ("0_install", VERSIONS)];

/// Entries that wait while something is installed.
const BUSY: [&str; 5] = [
    releases::TO_PREVIEW,
    releases::TO_RELEASE,
    releases::ANOTHER,
    by_id::UNSIGNED,
    everywhere::TOGGLE,
];

fn category(id: &str) -> Option<&'static str> {
    let name = id.strip_prefix(CATEGORY)?;
    CATEGORIES.into_iter().find(|own| *own == name)
}

/// Entries of the table that no list of commands has.
#[cfg(test)]
pub(in crate::workbench) fn handles(id: &str) -> bool {
    category(id).is_some() || commands_in(MENU).any(|(own, _)| own == id && step(own).is_some())
}

/// What a command of the table does with an extension.
fn step(id: &'static str) -> Option<Step> {
    Some(match id {
        ACCOUNTS => Step::Accounts,
        by_id::UNSIGNED | everywhere::TOGGLE => Step::Named(id),
        id if copies(id) => Step::Copy(id),
        id if recommend::takes_argument(id) => Step::Recommend(id),
        id if releases::handles(id) => Step::Version(id),
        _ => return None,
    })
}

impl Workbench {
    /// The menu of an extension in the view, or on its page.
    pub(in crate::workbench) fn extension_menu(
        &mut self,
        id: &str,
        page: bool,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let choices = self.update_choices(id).into_iter();
        let on = choices.filter(|(.., on, _)| *on).map(|(id, ..)| id);
        let facts = self.extension_facts(id, page);
        let here = commands_in(MENU).map(|(command, _)| command);
        let here: Vec<_> = here.filter(|own| self.offers_for(own, id)).collect();
        let own = id.to_owned();
        let busy = self.gallery.installing.is_some();
        let mut menu = RowMenu::new(MENU)
            .on(on)
            .off(BUSY.into_iter().filter(|_| busy))
            .act(move |command| {
                let step = step(command).filter(|_| here.contains(&command))?;
                Some(Box::new(ExtensionAction(step, own.clone())))
            });
        if !page {
            menu = menu.more(self.pack_row(id));
            if self.has_extension(id) {
                menu = menu.more(self.manage_rows(id)).regroup(&GROUPS);
            }
        }
        let known = facts
            .iter()
            .filter(|(name, _)| !name.starts_with("config."));
        let known = known.map(|(name, value)| match &**value {
            "true" => ((*name).to_owned(), json!(true)),
            "false" => ((*name).to_owned(), json!(false)),
            text => ((*name).to_owned(), json!(text)),
        });
        let target = self.extension_target(id, known.collect());
        let spot = MenuSpot::new("extension/context", Some(0), target);
        self.ask_and_show(id, menu.with(facts), spot, position, w, cx);
    }

    /// Whether it is on this computer, or on the one that has the folder.
    pub(in crate::workbench) fn has_extension(&self, id: &str) -> bool {
        self.is_anywhere(id) || self.is_loaded(id) || self.is_builtin(id)
    }

    /// Whether the app can do this with the extension.
    fn offers_for(&self, command: &'static str, id: &str) -> bool {
        match step(command) {
            Some(Step::Copy(what)) => self.text_about(what, id).is_some(),
            Some(Step::Recommend(_)) => self.is_trusted() && !self.disable_extensions,
            Some(Step::Named(everywhere::TOGGLE)) => self.can_be_everywhere(id),
            Some(Step::Version(command)) => self.release_available(command, id),
            Some(_) => true,
            None => false,
        }
    }

    /// What the conditions of the table and of extensions ask about it.
    fn extension_facts(&self, id: &str, page: bool) -> Vec<Fact> {
        let listing = self.listing(id);
        let builtin = self.is_builtin(id);
        let busy =
            (self.gallery.installing.as_deref()).is_some_and(|it| it.eq_ignore_ascii_case(id));
        let status = match self.has_extension(id) {
            true => "installed",
            false if busy => "installing",
            false => "uninstalled",
        };
        let follows = self.gallery.channels.previews(id);
        let shows = self.page_with_preview(id);
        let previews = follows
            || self.has_previews(id)
            || shows == Some(true)
            || (shows.is_some() && self.page_knows_previews());
        let candidate = crate::installed::allowed::Candidate {
            pre_release: true,
            ..crate::installed::allowed::Candidate::any(id)
        };
        let policy = crate::installed::policy::current();
        let mut clients = self.accounts.now.clients.iter();
        let mut facts = vec![
            ("extensionStatus", status.into()),
            self.auto_update_fact(),
            (
                "isExtensionEnabled",
                flag(status == "installed" && self.disabled_reason(id).is_none()),
            ),
        ];
        facts.extend(self.recommend_facts(id));
        let languages = [page::LANGUAGE, page::NO_LANGUAGE].map(|own| self.page_available(own, id));
        let flags = [
            ("inExtensionEditor", page),
            ("isBuiltinExtension", builtin),
            // Only the registry can have other versions of it.
            (
                "isGalleryExtension",
                !builtin && self.release_available(releases::ANOTHER, id),
            ),
            ("extensionHasGalleryLink", self.extension_link(id).is_some()),
            ("isExtensionAllowed", self.refusal(id).is_none()),
            (
                "isPreReleaseExtensionAllowed",
                policy.allowed.refusal(candidate).is_none(),
            ),
            ("extensionDisallowInstall", false),
            ("extensionHasReleaseVersion", true),
            ("extensionHasPreReleaseVersion", previews),
            ("galleryExtensionHasPreReleaseVersion", previews),
            (
                "galleryExtensionIsPreReleaseVersion",
                listing.is_some_and(|item| item.pre_release),
            ),
            ("showPreReleaseVersion", shows == Some(true)),
            ("installedExtensionIsOptedToPreRelease", follows),
            ("isExtensionPinned", self.gallery.channels.pinned(id)),
            (
                "extensionIsUnsigned",
                listing.is_some_and(|item| item.unsigned),
            ),
            ("extensionIsPrivate", false),
            ("isApplicationScopedExtension", self.is_everywhere(id)),
            ("isDefaultApplicationScopedExtension", false),
            ("isWorkspaceScopedExtension", false),
            (
                "extensionHasAccountPreferences",
                clients.any(|it| it.eq_ignore_ascii_case(id)),
            ),
            ("canSetLanguage", languages.contains(&true)),
            ("isActiveLanguagePackExtension", languages[1]),
        ];
        facts.extend(flags.map(|(name, on)| (name, flag(on))));
        let has = [
            ("extensionHasConfiguration", page::SETTINGS),
            ("extensionHasKeybindings", page::KEYS),
            ("extensionHasColorThemes", page::COLORS),
            ("extensionHasFileIconThemes", page::ICONS),
            ("extensionHasProductIconThemes", page::PRODUCT_ICONS),
        ];
        facts.extend(has.map(|(name, own)| (name, flag(self.page_available(own, id)))));
        facts
    }

    /// The setting has other values, too. The conditions only know these two.
    fn auto_update_fact(&self) -> Fact {
        let on = if self.auto_updates_on() { "on" } else { "off" };
        ("config.extensions.autoUpdate", on.into())
    }

    /// VS Code only has a button for this language.
    fn pack_row(&self, id: &str) -> Option<Row> {
        let pack = page::LANGUAGE;
        self.page_available(pack, id).then(|| Row {
            place: ("0_install", 0.),
            title: translated("Set Display Language"),
            action: Box::new(ExtensionAction(Step::Version(pack), id.to_owned())),
            enabled: true,
            checked: false,
        })
    }

    /// What VS Code puts between the entries of the table.
    fn manage_rows(&self, id: &str) -> Vec<Row> {
        let free = self.gallery.installing.is_none();
        let row = |place, title: SharedString, step, enabled: bool| Row {
            place,
            title,
            action: Box::new(ExtensionAction(step, id.to_owned())),
            enabled: enabled && free,
            checked: false,
        };
        let named = self.gallery.profile.name().is_some();
        let [enable, disable] = match named {
            true => ["Enable", "Disable"],
            false => ["Enable (Workspace)", "Disable (Workspace)"],
        };
        let (here, there) = (self.is_installed(id), self.far_version(id).is_some());
        let turns = here || self.is_bundled(id) || self.turns_there(id);
        let off = self.explicitly_disabled(id);
        let versions = there || (here && self.release_available(releases::ANOTHER, id));
        let (uninstall, step) = match here || !there {
            true if self.is_everywhere(id) => ("Uninstall (All Profiles)", Step::Uninstall),
            true => ("Uninstall", Step::Uninstall),
            false => ("Uninstall", Step::UninstallThere),
        };
        let mut rows = vec![
            row((ENABLE, 0.), translated(enable), Step::Toggle, turns && off),
            row(
                (DISABLE, 0.),
                translated(disable),
                Step::Toggle,
                turns && !off,
            ),
            row(
                (VERSIONS, 10.),
                translated("Install Specific Version…"),
                Step::Versions,
                versions && self.refusal(id).is_none(),
            ),
            row((VERSIONS, 11.), translated(uninstall), step, here || there),
        ];
        if here && there {
            let title = format!("Uninstall from {}", self.far_place());
            rows.push(row(
                (VERSIONS, 13.),
                title.into(),
                Step::UninstallThere,
                true,
            ));
        }
        if let Some((title, _)) = self.other_side(id).filter(|_| here || there) {
            rows.push(row((VERSIONS, 12.), title.into(), Step::OtherSide, true));
        }
        rows
    }

    /// The menu of the filter button.
    pub(in crate::workbench) fn filter_menu(
        &mut self,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menu = RowMenu::new(FILTER).act(|id| {
            Some(match category(id) {
                Some(name) => Box::new(commands::SearchCategory(name)),
                None => Box::new(Cmd(id)),
            })
        });
        let menu = self.menu_of(menu, None, w, cx);
        self.open_menu_at("extensions-filter", menu, position, w, cx);
    }

    /// The menu of the "…" button above the view.
    pub(in crate::workbench) fn extensions_menu(
        &mut self,
        bar: &toolbars::Bar,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let busy = self.gallery.installing.is_some();
        let checking = self.gallery.updates.checking;
        let wait = [
            (updates::CHECK, checking),
            (installs::UPDATE_ALL, busy),
            (ENABLE_ALL, busy),
            (DISABLE_ALL, busy),
            ("workbench.extensions.action.installVSIX", busy),
        ];
        let extra = [
            (("4_load", 1.), "Load from VSIX…", "vsix"),
            (("4_load", 2.), "Load Extension Directory…", "load"),
            (
                ("5_folders", 1.),
                "Switch Extension Profile…",
                installs::PROFILES,
            ),
            (("5_folders", 2.), "Open Extensions Folder", FOLDER),
        ];
        let rows = extra.map(|(place, title, id)| Row {
            place,
            title: title.into(),
            action: Box::new(Cmd(id)),
            enabled: true,
            checked: false,
        });
        let menu = RowMenu::new(TITLE)
            .with([
                ("viewContainer", "workbench.view.extensions".into()),
                self.auto_update_fact(),
            ])
            .off(wait.into_iter().filter(|(_, wait)| *wait).map(|(id, _)| id))
            .more(rows);
        let mut items = self.items_with(menu, None, w, cx);
        items.leave_out("navigation");
        let views = self.shelf_choices(NativeMenu::new());
        let above = bar.above().submenu("Views", views).separator();
        self.open_menu_at("extensions", items.after(above), position, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::menus::items::{Facts, Items};

    #[test]
    fn every_command_of_the_menu_does_something() {
        for (id, _) in commands_in(MENU) {
            assert!(step(id).is_some(), "{id}");
        }
        let all: Vec<_> = commands_in("extensionsCategoryFilterSubMenu").collect();
        assert_eq!(all.len(), CATEGORIES.len());
        for ((id, entry), name) in all.into_iter().zip(CATEGORIES) {
            assert_eq!((category(id), entry.title), (Some(name), name));
        }
        assert_eq!(category("extensions.actions.searchByCategory.None"), None);
    }

    /// The titles for an extension with these facts.
    fn titles(status: &'static str, on: &[&'static str]) -> Vec<String> {
        let facts = Facts::default()
            .with([
                ("extensionStatus", status.into()),
                ("workbenchState", "folder".into()),
                ("config.extensions.autoUpdate", "on".into()),
            ])
            .with(on.iter().map(|name| (*name, flag(true))));
        let mut items = Items::of(MENU, &facts, &|id| Some(Box::new(Cmd(id))));
        items.regroup(&GROUPS);
        items.titles()
    }

    #[test]
    fn the_menu_depends_on_the_extension() {
        let copy = ["Copy", "Copy Extension ID"];
        let own = titles(
            "installed",
            &["isExtensionAllowed", "extensionHasColorThemes"],
        );
        assert_eq!(own[..2], ["Set Color Theme", "Auto Update"]);
        assert!(own.contains(&"Apply Extension to all Profiles".to_owned()));
        let builtin = titles("installed", &["isBuiltinExtension"]);
        assert_eq!(builtin, copy);
        let known = titles("uninstalled", &["isGalleryExtension", "isExtensionAllowed"]);
        assert_eq!(known[0], "Install Specific Version…");
        assert_eq!(
            known[1..3],
            copy,
            "nothing about an installation that isn't there"
        );
        assert_eq!(known.last().unwrap(), "Download Specific Version VSIX…");
        let page = titles(
            "installed",
            &["inExtensionEditor", "extensionHasColorThemes"],
        );
        assert_eq!(page[1..3], copy);
        assert_eq!(page[0], "Auto Update All (From Publisher)");
    }
}
