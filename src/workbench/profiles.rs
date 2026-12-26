//! Named sets of settings and keyboard shortcuts. Every window has one of them,
//! and every folder keeps the one it was last open with.
mod extensions;
mod files;
mod lists;
mod model;
pub(super) mod page;
pub(super) mod share;
mod template;
mod transfer;

use super::*;
use anyhow::{Context as _, Result, ensure};
pub(super) use extensions::Rows;
pub(crate) use extensions::named_set;
pub(super) use files::{EVERYWHERE, Files, is_application};
use gpui::App;
pub(super) use lists::Menu;
pub(super) use model::{Part, Profile};
use model::{Registry, Temporary};
use recent::Entry;
use std::{fs, rc::Rc};
pub(super) use template::Look;

pub(super) const MANAGE: &str = "workbench.profiles.actions.manageProfiles";
pub(super) const NEW_WINDOW: &str = "workbench.profiles.actions.newWindowWithProfile";
pub(super) const SWITCH: &str = "workbench.profiles.actions.switchProfile";
pub(super) const CREATE: &str = "workbench.profiles.actions.createProfile";
pub(super) const SAVE_AS: &str = "workbench.profiles.actions.createFromCurrentProfile";
pub(super) const DELETE: &str = "workbench.profiles.actions.deleteProfile";
pub(super) const TEMPORARY: &str = "workbench.profiles.actions.createTemporaryProfile";
pub(super) const CLEAN_UP: &str = "workbench.profiles.actions.cleanupProfiles";
pub(super) const RESET: &str = "workbench.profiles.actions.resetWorkspaces";
pub(super) const HELP: &str = "workbench.profiles.actions.help";
pub(super) const EXPORT: &str = PROFILE_EXPORT;
pub(super) const IMPORT: &str = PROFILE_IMPORT;
/// These carry single values from one profile to another.
pub(super) const EXPORT_SOME: &str = "codeGPUI.profiles.exportPreferences";
pub(super) const IMPORT_SOME: &str = "codeGPUI.profiles.importPreferences";
pub(super) const NEW_WINDOWS: &str = "window.newWindowProfile";

const IDS: [&str; 14] = [
    MANAGE,
    NEW_WINDOW,
    SWITCH,
    CREATE,
    SAVE_AS,
    DELETE,
    TEMPORARY,
    CLEAN_UP,
    RESET,
    HELP,
    EXPORT,
    IMPORT,
    EXPORT_SOME,
    IMPORT_SOME,
];

pub(super) fn handles(id: &str) -> bool {
    IDS.contains(&id)
}

/// The profile that a new window wants.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Ask {
    /// The one of its folder, or the one that new windows get.
    #[default]
    Usual,
    /// Created if there is none with this name.
    Named(String),
    Id(String),
    Temporary,
}

/// A profile in use. A temporary one lives as long as a window holds it.
#[derive(Clone, Default)]
pub(super) struct Held {
    profile: Profile,
    _life: Option<Rc<()>>,
}

impl From<Profile> for Held {
    fn from(profile: Profile) -> Self {
        Self {
            profile,
            _life: None,
        }
    }
}

impl From<&Temporary> for Held {
    fn from(temporary: &Temporary) -> Self {
        Self {
            profile: temporary.profile.clone(),
            _life: Some(temporary.life.clone()),
        }
    }
}

/// The temporary profiles of this process.
#[derive(Default)]
struct Live(Vec<Temporary>);

impl gpui::Global for Live {}

fn temporary(cx: &mut App) -> Result<Held> {
    let data = settings::profile()?;
    let live = &mut cx.default_global::<Live>().0;
    let made = Temporary::new(&data, live)?;
    let held = Held::from(&made);
    live.push(made);
    Ok(held)
}

/// Delete the temporary profiles that no window has any more.
pub(super) fn tidy(cx: &mut App) {
    if !cx.has_global::<Live>() {
        return;
    }
    let Ok(data) = settings::profile() else {
        return;
    };
    let live = &mut cx.global_mut::<Live>().0;
    let unused = live.extract_if(.., |made| Rc::strong_count(&made.life) == 1);
    for made in unused.collect::<Vec<_>>() {
        if let Err(error) = made.discard(&data) {
            eprintln!("Could not delete a temporary profile. {error:#}");
        }
    }
}

/// The profile for windows whose folder has none.
fn usual(registry: &Registry, last: Option<Held>, cx: &App) -> Held {
    let wanted = windows::preferences(cx)[NEW_WINDOWS]
        .as_str()
        .and_then(|name| registry.named(name));
    wanted.map(Held::from).or(last).unwrap_or_default()
}

/// What a window knows about profiles.
#[derive(Default)]
pub(super) struct Current {
    held: Held,
    /// Changes when the window reads other files.
    pub revision: usize,
    registry: Registry,
    /// How often this window has changed the list.
    edits: usize,
    stamp: Option<document::Stamp>,
    problem: Option<String>,
}

impl Current {
    pub fn start(project: &workspace::Project, ask: Ask, cx: &mut App) -> Self {
        let mut this = Self::default();
        if let Err(error) = this.find(project, ask, cx) {
            this.problem = Some(format!("Could not use the profile. {error:#}"));
        }
        this
    }

    fn find(&mut self, project: &workspace::Project, ask: Ask, cx: &mut App) -> Result<()> {
        let data = settings::profile()?;
        self.stamp = document::Stamp::read(&model::list(&data));
        self.registry = model::load(&data)?;
        let folder = Entry::project(project);
        let own = folder.as_ref().and_then(|entry| self.registry.of(entry));
        let last = windows::last_profile(cx);
        self.held = match own {
            Some(profile) => profile.into(),
            None => usual(&self.registry, last, cx),
        };
        match ask {
            Ask::Usual => {}
            Ask::Temporary => self.held = temporary(cx)?,
            Ask::Id(id) => {
                let live = cx.try_global::<Live>().into_iter().flat_map(|live| &live.0);
                let mut live = live.filter(|made| made.profile.id == id);
                let known = self.registry.get(&id).map(Held::from);
                if let Some(held) = known.or_else(|| live.next().map(Held::from)) {
                    self.held = held;
                }
            }
            Ask::Named(name) => {
                let profile = match self.registry.named(name.trim()) {
                    Some(profile) => profile,
                    None => {
                        let profile = Profile::new(&name, None, Default::default());
                        fs::create_dir_all(profile.state(&data))?;
                        self.edit(|registry| registry.add(profile.clone()))?;
                        profile
                    }
                };
                self.held = profile.into();
            }
        }
        self.associate(folder)
    }

    /// Change the list on disk and take it over.
    fn edit<T>(&mut self, change: impl FnOnce(&mut Registry) -> Result<T>) -> Result<T> {
        let (result, registry) = model::edit(&settings::profile()?, |registry| {
            let result = change(registry)?;
            Ok((result, registry.clone()))
        })?;
        self.registry = registry;
        self.edits += 1;
        Ok(result)
    }

    /// The folder has the profile of the window from now on.
    fn associate(&mut self, folder: Option<Entry>) -> Result<()> {
        let id = self.held.profile.id.clone();
        match folder {
            Some(folder)
                if !self.held.profile.temporary
                    && self.registry.of(&folder).is_none_or(|old| old.id != id) =>
            {
                self.edit(|registry| {
                    registry.associate(folder, &id);
                    Ok(())
                })
            }
            _ => Ok(()),
        }
    }

    pub fn held(&self) -> Held {
        self.held.clone()
    }

    pub fn id(&self) -> &str {
        &self.held.profile.id
    }

    /// For a window without a folder, to have the same profile next time.
    pub fn lasting(&self) -> Option<String> {
        let profile = &self.held.profile;
        (!profile.temporary && !profile.is_default()).then(|| profile.id.clone())
    }

    pub fn temporary(&self) -> bool {
        self.held.profile.temporary
    }

    pub fn several(&self) -> bool {
        self.registry.all().len() > 1
    }

    /// The folders and workspaces that use a profile, by path.
    pub fn folders(&self, id: &str) -> Vec<Entry> {
        let mut folders: Vec<_> = self.registry.folders(id).cloned().collect();
        folders.sort_by_cached_key(|folder| folder.paths().first().cloned());
        folders
    }

    /// Whether the window has files of its own profile for this.
    pub fn has_own(&self, part: Part) -> bool {
        let profile = &self.held.profile;
        !profile.is_default() && !profile.shared.has(part)
    }

    /// The files for the extension host, unless they are the usual ones, and
    /// the folder for what extensions store.
    pub fn host_files(&self) -> [Option<PathBuf>; 5] {
        let profile = &self.held.profile;
        if profile.is_default() {
            return Default::default();
        }
        let [settings, keys, snippets, tasks] =
            [Part::Settings, Part::Keys, Part::Snippets, Part::Tasks]
                .map(|part| self.file(part).ok());
        let state = settings::profile().ok().map(|data| profile.state(&data));
        [settings, keys, snippets, tasks, state]
    }

    /// Where this profile keeps what only it has.
    pub fn folder(&self) -> Result<PathBuf> {
        Ok(self.held.profile.folder(&settings::profile()?))
    }

    /// The name and the icon for the activity bar, except for Default.
    pub fn mark(&self) -> Option<(&str, Option<&str>)> {
        let profile = &self.held.profile;
        (!profile.is_default()).then_some((&profile.name, profile.icon.as_deref()))
    }

    pub fn file(&self, part: Part) -> Result<PathBuf> {
        Ok(self.held.profile.file(&settings::profile()?, part))
    }
}

impl Workbench {
    pub(super) fn user_files(&self) -> Result<Files> {
        let own = self.profiles.file(Part::Settings)?;
        let there = self.settings_of_computer().cloned();
        if !self.profiles.has_own(Part::Settings) {
            return Ok(Files {
                own,
                there,
                ..Default::default()
            });
        }
        let everywhere = self.preferences.iter().filter(|p| p.scope == "application");
        Ok(Files {
            own,
            shared: Some(settings::profile()?.join(Part::Settings.file())),
            application: everywhere.map(|p| p.key.clone()).collect(),
            there,
        })
    }

    /// The file for one setting of the user.
    pub(super) fn user_file(&self, key: &str) -> Result<PathBuf> {
        let files = self.user_files()?;
        let path = files.of(key, &self.settings.user[EVERYWHERE]);
        ensure!(
            !path.is_symlink(),
            "Cannot write settings through a symbolic link"
        );
        fs::create_dir_all(path.parent().context("Missing settings folder")?)?;
        Ok(path.to_owned())
    }

    /// One of the files with settings of the user has these now.
    pub(super) fn saved_user(&mut self, written: Value) -> Result<()> {
        let files = self.user_files()?;
        self.settings.user = if files.shared.is_some() {
            files.load()?
        } else {
            written
        };
        Ok(())
    }

    /// Whether each profile can decide about a setting for itself.
    pub(super) fn setting_per_profile(&self, item: &host::Preference) -> bool {
        self.profiles.has_own(Part::Settings)
            && item.scope != "application"
            && !is_application(&item.key)
    }

    pub(super) fn applies_everywhere(&self, key: &str) -> bool {
        let keys = self.settings.user[EVERYWHERE].as_array();
        keys.is_some_and(|keys| keys.iter().any(|name| name == key))
    }

    /// Let the default profile decide about a setting, or each one for itself.
    /// The setting keeps its value.
    pub(super) fn apply_everywhere(
        &mut self,
        key: &str,
        on: bool,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let value = self.settings.user.get(key).cloned();
        let keys = self.settings.user[EVERYWHERE].as_array();
        let mut keys = keys.cloned().unwrap_or_default();
        keys.retain(|name| name != key);
        if on {
            keys.push(key.into());
        }
        self.write_preference(false, EVERYWHERE, keys.into(), cx)?;
        match value {
            Some(value) => self.write_preference(false, key, value, cx),
            None => Ok(()),
        }
    }

    /// Follow changes that other windows and processes make.
    pub(super) fn watch_profiles(&mut self, w: &Window, cx: &mut Context<Self>) {
        if let Some(problem) = self.profiles.problem.take() {
            self.message("warn", problem, cx);
        }
        let Ok(data) = settings::profile() else {
            return;
        };
        let mut stamp = self.profiles.stamp;
        cx.spawn_in(w, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                let Ok(edits) = this.read_with(cx, |app, _| app.profiles.edits) else {
                    break;
                };
                let (data, old) = (data.clone(), stamp);
                let (next, found) = cx
                    .background_spawn(async move {
                        let next = document::Stamp::read(&model::list(&data));
                        let found = (next != old).then(|| model::load(&data));
                        (next, found)
                    })
                    .await;
                let updated = this.update_here(cx, |app, w, cx| {
                    // This window has a newer list by now. Look again.
                    if app.profiles.edits != edits {
                        return false;
                    }
                    match found {
                        Some(Ok(registry)) => app.follow_profiles(registry, w, cx),
                        Some(Err(e)) => {
                            app.message("warn", format!("Profiles unchanged. {e:#}"), cx)
                        }
                        None => {}
                    }
                    true
                });
                match updated {
                    Ok(true) => stamp = next,
                    Ok(false) => {}
                    Err(_) => break,
                }
            }
        })
        .detach();
    }

    /// The list of profiles is another one now.
    fn follow_profiles(&mut self, registry: Registry, w: &mut Window, cx: &mut Context<Self>) {
        if registry == self.profiles.registry {
            return;
        }
        self.profiles.registry = registry;
        self.settle_profile(w, cx);
    }

    /// Enter the profile that the list has for this window.
    fn settle_profile(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.refresh_profile_page(w, cx);
        if self.profiles.temporary() {
            return;
        }
        let registry = &self.profiles.registry;
        let wanted = match Entry::project(&self.workspace.project) {
            Some(folder) => registry.of(&folder),
            None => registry.get(self.profiles.id()),
        };
        let held = wanted
            .map(Held::from)
            .unwrap_or_else(|| usual(registry, None, cx));
        self.switch_profile(held, w, cx);
    }

    fn edit_profiles<T>(
        &mut self,
        change: impl FnOnce(&mut Registry) -> Result<T>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<T> {
        let before = self.profiles.registry.clone();
        let result = self.profiles.edit(change)?;
        // The setting names a profile, so it follows a new name.
        if let Some(name) = windows::preferences(cx)[NEW_WINDOWS].as_str()
            && let Some(old) = before.named(name)
        {
            let new = self.profiles.registry.get(&old.id);
            if new.as_ref().is_none_or(|new| new.name != name) {
                let value = new.map_or(Value::Null, |new| json!(new.name));
                self.set_preference(false, NEW_WINDOWS, value, cx);
            }
        }
        self.settle_profile(w, cx);
        Ok(result)
    }

    /// Use another profile in this window. The extensions restart, and they
    /// can have a reason not to.
    fn switch_profile(&mut self, held: Held, w: &mut Window, cx: &mut Context<Self>) {
        let old = &self.profiles.held.profile;
        let reads = (&old.id, old.shared) != (&held.profile.id, held.profile.shared);
        let exists = old.temporary || self.profiles.registry.get(&old.id).is_some();
        let others = self.other_extensions(&held.profile);
        let runs = reads && self.host.is_some();
        let restarts = runs && self.can_turn_extensions(cx);
        if runs && !restarts && exists {
            return self.keep_association(cx);
        }
        self.profiles.held = held.clone();
        windows::keep_profile(w.window_handle(), held, cx);
        self.keep_association(cx);
        if others {
            self.change_extensions(w, cx);
        } else {
            self.name_extensions();
        }
        if reads {
            self.profiles.revision += 1;
            self.forget_setting_drafts(cx);
            self.watch_project_settings(cx);
            let keys = self.profiles.file(Part::Keys);
            self.contributions
                .follow_keys(keys, self.profiles.revision, w, cx);
            self.refresh_shortcuts(cx);
            let starts = others && self.host.is_none();
            if restarts || starts && !self.installed.is_empty() {
                self.start_host(w, cx);
            }
            cx.defer(tidy);
        }
        self.refresh_profile_page(w, cx);
        cx.notify();
    }

    fn keep_association(&mut self, cx: &mut Context<Self>) {
        let folder = Entry::project(&self.workspace.project);
        if let Err(error) = self.profiles.associate(folder) {
            let text = format!("Could not remember the profile of this folder. {error:#}");
            self.message("warn", text, cx);
        }
    }

    /// Every profile, with the temporary ones of this process.
    fn all_profiles(&self, cx: &App) -> Vec<Held> {
        let live = cx.try_global::<Live>().into_iter().flat_map(|live| &live.0);
        let stored = self.profiles.registry.all().into_iter().map(Held::from);
        stored.chain(live.map(Held::from)).collect()
    }

    /// IDs and names, with a mark at the profile of this window.
    pub(super) fn profile_names(&self, cx: &App) -> Vec<(String, String, bool)> {
        let current = self.profiles.id();
        let row = |held: Held| {
            let Profile { id, name, .. } = held.profile;
            let on = id == current;
            (id, name, on)
        };
        self.all_profiles(cx).into_iter().map(row).collect()
    }

    pub(super) fn enter_profile(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let mut all = self.all_profiles(cx).into_iter();
        if let Some(held) = all.find(|held| held.profile.id == id) {
            self.switch_profile(held, w, cx);
        }
    }

    /// Create a profile. `sources` are the profiles that it copies from.
    fn create_profile(
        &mut self,
        profile: Profile,
        sources: &[(Part, Profile)],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let shared = profile.shared;
        if let Some(problem) = (self.profiles.registry).problem(&profile.name, shared, None) {
            anyhow::bail!(problem);
        }
        let data = settings::profile()?;
        let application = self.preferences.iter().filter(|p| p.scope == "application");
        let application = application.map(|p| p.key.clone()).collect();
        fs::create_dir_all(profile.state(&data))?;
        let result = (|| {
            for (part, source) in sources {
                let from = source.file(&data, *part);
                // The extensions are there already.
                if *part == Part::Extensions || shared.has(*part) || !from.try_exists()? {
                    continue;
                }
                let to = profile.file(&data, *part);
                if *part == Part::Snippets {
                    snippet_files::copy(&from, &to)?;
                    continue;
                }
                let mut text = document::read(&from)?.text.to_string();
                if *part == Part::Settings {
                    text = files::copied(&text, &application)
                        .with_context(|| format!("Cannot copy {}", from.display()))?;
                }
                fs::write(to, text)?;
            }
            self.edit_profiles(|registry| registry.add(profile.clone()), w, cx)
        })();
        if result.is_err() {
            model::discard(&data, &profile.id)?;
        }
        result
    }

    fn delete_profiles(
        &mut self,
        ids: &[String],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let remove = |registry: &mut Registry| ids.iter().try_for_each(|id| registry.remove(id));
        self.edit_profiles(remove, w, cx)?;
        let data = settings::profile()?;
        ids.iter().try_for_each(|id| model::discard(&data, id))
    }

    fn profile_failed<T>(&mut self, result: Result<T>, cx: &mut Context<Self>) -> Option<T> {
        result
            .map_err(|error| self.message("error", format!("{error:#}"), cx))
            .ok()
    }

    pub(super) fn window_with_profile(&self, ask: Ask, cx: &mut Context<Self>) {
        let launch = Launch::empty(self.disable_extensions);
        cx.defer(move |cx| windows::open(launch, ask, None, None, cx));
    }

    /// Whether the command palette has nothing to offer for a command.
    pub(super) fn hides_profile_command(&self, id: &str) -> bool {
        matches!(id, NEW_WINDOW | DELETE) && !self.profiles.several()
    }

    pub(super) fn profiles_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        match id {
            MANAGE => self.show_profiles(None, w, cx),
            CREATE => self.new_profile(page::Origin::Nothing, w, cx),
            EXPORT => {
                let current = self.profiles.id().to_owned();
                self.show_profiles(Some(current), w, cx);
                self.profile_action(page::Act::Export, w, cx);
            }
            IMPORT => self.import_profile(w, cx),
            EXPORT_SOME | IMPORT_SOME => {
                // The extension host reads the values that it knows.
                if self.require_trust_in_folder(cx)
                    && (self.host.is_some() || self.start_host(w, cx))
                {
                    self.execute(if id == EXPORT_SOME { EXPORT } else { IMPORT });
                }
            }
            SAVE_AS => {
                let current = self.profiles.held.profile.clone();
                self.new_profile(page::Origin::Profile(current), w, cx);
            }
            SWITCH | NEW_WINDOW | DELETE => {
                let menu = match id {
                    SWITCH => Menu::switch(self.all_profiles(cx), self.profiles.id()),
                    NEW_WINDOW if self.profiles.several() => Menu::window(self.all_profiles(cx)),
                    DELETE if self.profiles.several() => {
                        Menu::delete(self.profiles.registry.all(), self.profiles.id())
                    }
                    _ => return self.message("info", "There is only one profile.", cx),
                };
                self.pick(Picker::Profiles(Box::new(menu)), w, cx);
            }
            TEMPORARY => self.window_with_profile(Ask::Temporary, cx),
            CLEAN_UP => {
                let result = settings::profile().and_then(|data| model::clean_up(&data));
                self.profile_failed(result, cx);
            }
            RESET => {
                let reset = |registry: &mut Registry| {
                    registry.reset();
                    Ok(())
                };
                let result = self.edit_profiles(reset, w, cx);
                self.profile_failed(result, cx);
            }
            HELP => external::open("https://aka.ms/vscode-profiles-help", cx),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_in_the_palette_list() {
        for id in IDS {
            let row = COMMANDS.iter().find(|row| row.0 == id);
            assert!(row.is_some_and(|row| row.1.contains(": ")), "{id}");
        }
    }
}
