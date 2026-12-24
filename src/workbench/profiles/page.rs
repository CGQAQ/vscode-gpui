//! The editor that manages profiles.
use super::{
    share::{Export, Piece},
    template::Template,
    *,
};

/// The icons that a profile can have. Without one it shows the settings gear.
pub(in crate::workbench) const ICONS: &[(&str, char)] = &[
    ("vm", '\u{ea7a}'),
    ("server", '\u{eb50}'),
    ("record-keys", '\u{ea65}'),
    ("device-mobile", '\u{eadb}'),
    ("watch", '\u{eb7c}'),
    ("vr", '\u{ec18}'),
    ("piano", '\u{ec1a}'),
    ("ruby", '\u{eb48}'),
    ("code", '\u{eac4}'),
    ("coffee", '\u{ec15}'),
    ("snake", '\u{ec16}'),
    ("project", '\u{eb30}'),
    ("window", '\u{eb7f}'),
    ("library", '\u{eb9c}'),
    ("extensions", '\u{eae6}'),
    ("terminal", '\u{ea85}'),
    ("terminal-debian", '\u{ebc5}'),
    ("terminal-linux", '\u{ebc6}'),
    ("terminal-ubuntu", '\u{ebc9}'),
    ("beaker", '\u{ea79}'),
    ("package", '\u{eb29}'),
    ("cloud", '\u{ebaa}'),
    ("book", '\u{eaa4}'),
    ("globe", '\u{eb01}'),
    ("database", '\u{eace}'),
    ("notebook", '\u{ebaf}'),
    ("robot", '\u{ec20}'),
    ("game", '\u{ec17}'),
    ("chip", '\u{ec19}'),
    ("music", '\u{ec1b}'),
    ("remote-explorer", '\u{eb39}'),
    ("github", '\u{ea84}'),
    ("azure", '\u{ebd8}'),
    ("vscode", '\u{ec29}'),
    ("copilot", '\u{ec1e}'),
    ("gift", '\u{eaf9}'),
    ("send", '\u{ec0f}'),
    ("bookmark", '\u{eaa5}'),
    ("briefcase", '\u{eaac}'),
    ("megaphone", '\u{eb1e}'),
    ("comment", '\u{ea6b}'),
    ("telescope", '\u{eb68}'),
    ("credit-card", '\u{eac9}'),
    ("map", '\u{ec05}'),
    ("device-camera-video", '\u{ead9}'),
    ("unmute", '\u{eb75}'),
    ("law", '\u{eb12}'),
    ("graph-line", '\u{ebe2}'),
    ("heart", '\u{eb05}'),
    ("home", '\u{eb06}'),
    ("inbox", '\u{eb09}'),
    ("mortar-board", '\u{eb21}'),
    ("rocket", '\u{eb44}'),
    ("magnet", '\u{ebae}'),
    ("lock", '\u{ea75}'),
    ("milestone", '\u{eb20}'),
    ("tag", '\u{ea66}'),
    ("pulse", '\u{eb31}'),
    ("radio-tower", '\u{eb34}'),
    ("smiley", '\u{eb54}'),
    ("zap", '\u{ea86}'),
    ("squirrel", '\u{eb58}'),
    ("symbol-color", '\u{eb5c}'),
    ("mail", '\u{eb1c}'),
    ("key", '\u{eb11}'),
    ("pie-chart", '\u{ebe4}'),
    ("organization", '\u{ea7e}'),
    ("preview", '\u{eb2f}'),
    ("wand", '\u{ebcf}'),
    ("star-empty", '\u{ea6a}'),
    ("lightbulb", '\u{ea61}'),
    ("symbol-ruler", '\u{ea96}'),
    ("dashboard", '\u{eacd}'),
    ("calendar", '\u{eab0}'),
    ("shield", '\u{eb53}'),
    ("verified", '\u{eb77}'),
    ("debug", '\u{ead8}'),
    ("flame", '\u{eaf2}'),
    ("compass", '\u{ebd5}'),
    ("paintcan", '\u{eb2a}'),
    ("archive", '\u{ea98}'),
    ("mic", '\u{ec12}'),
    ("jersey", '\u{eb0e}'),
];
pub(in crate::workbench) const GEAR: char = '\u{eb51}';

pub(in crate::workbench) fn glyph(icon: Option<&str>) -> &'static [u8] {
    let found = ICONS.iter().find(|row| Some(row.0) == icon);
    icons::drawn(found.map_or(GEAR, |row| row.1))
}

/// Where a part of a profile comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Source {
    Default,
    /// Files of its own, which are empty in a new profile.
    Own,
    Copy,
}

/// What a new profile copies from.
#[derive(Clone, Default)]
pub(in crate::workbench) enum Origin {
    #[default]
    Nothing,
    Profile(Profile),
    /// An exported profile.
    File(Rc<Template>),
}

impl Origin {
    pub fn is_file(&self) -> bool {
        matches!(self, Self::File(_))
    }

    /// The name and the icon that a copy starts with.
    fn look(&self) -> Option<(&str, Option<&String>)> {
        match self {
            Self::Nothing => None,
            Self::Profile(profile) => Some((&profile.name, profile.icon.as_ref())),
            Self::File(file) => Some((&file.name, file.icon.as_ref())),
        }
    }

    pub fn name(&self) -> Option<&str> {
        self.look().map(|look| look.0)
    }

    /// Whether there is something to copy.
    pub fn has(&self, part: Part) -> bool {
        match self {
            Self::Nothing => false,
            Self::Profile(_) => true,
            Self::File(file) => file.has(part),
        }
    }
}

#[derive(Clone)]
pub(in crate::workbench) enum Act {
    /// Nothing means the profile that isn't created yet.
    Show(Option<String>),
    New,
    Create,
    Cancel,
    Icons,
    Icon(Option<&'static str>),
    Use,
    NewWindows,
    Take(Part, Source),
    From(Origin),
    /// Take the places of views from the file, too.
    Look(bool),
    Open(Part),
    /// Show one of its extensions.
    Extension(String),
    Duplicate,
    /// Show what a file with this profile can have.
    Export,
    /// Put a part into the file or leave it out.
    Pick(Piece),
    Save,
    /// Export single values.
    SaveSome,
    /// Leave the profile without a file.
    Back,
    Import,
    LookUp,
    ForgetWanted,
    Delete,
    Window,
    AddFolder,
    OpenFolder(Entry),
    MoveFolder(Entry),
    ForgetFolder(Entry),
}

/// A profile that isn't created yet.
pub(in crate::workbench) struct Draft {
    pub name: String,
    pub icon: Option<String>,
    pub from: Origin,
    /// The file that it started with, to go back to.
    pub file: Option<Rc<Template>>,
    /// Whether the window takes the places of views from the file.
    pub look: bool,
    /// For `Part::ALL`.
    pub sources: [Source; model::PARTS],
    suggested: String,
    /// The profile that gets copies of extensions now.
    copying: Option<String>,
}

impl Draft {
    pub(super) fn new(from: Origin, registry: &Registry) -> Self {
        let name = match &from {
            Origin::Profile(profile) => format!("{} (Copy)", profile.name),
            Origin::File(file) => file.name.clone(),
            Origin::Nothing => {
                let all = registry.all();
                let numbers = all.iter().filter_map(|profile| {
                    let (_, rest) = profile.name.split_once("Untitled ")?;
                    let end = rest.find(|c: char| !c.is_ascii_digit());
                    rest[..end.unwrap_or(rest.len())].parse::<u64>().ok()
                });
                format!("Untitled {}", numbers.max().unwrap_or(0).saturating_add(1))
            }
        };
        Self {
            suggested: name.clone(),
            name,
            icon: from.look().and_then(|look| look.1.cloned()),
            sources: Part::ALL.map(|part| match from.has(part) {
                true => Source::Copy,
                false => Source::Own,
            }),
            file: match &from {
                Origin::File(file) => Some(file.clone()),
                _ => None,
            },
            look: false,
            from,
            copying: None,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.copying.is_some()
    }

    /// Copy from another profile, but keep what the user has changed.
    fn copy_from(&mut self, from: Origin, registry: &Registry) {
        let old = std::mem::replace(self, Self::new(from, registry));
        if old.name != old.suggested {
            self.name = old.name;
        }
        if old.icon.as_ref() != old.from.look().and_then(|look| look.1) {
            self.icon = old.icon;
        }
        self.file = old.file;
    }

    pub fn source(&self, part: Part) -> Source {
        self.sources[part as usize]
    }

    pub(super) fn shared(&self) -> model::Shared {
        let mut shared = model::Shared::default();
        for part in Part::ALL {
            shared.set(part, self.source(part) == Source::Default);
        }
        shared
    }
}

pub(in crate::workbench) struct Page {
    pub focus: FocusHandle,
    pub name: Entity<InputState>,
    /// The profile that is shown, unless it is the draft.
    pub chosen: Option<String>,
    pub draft: Option<Draft>,
    pub export: Option<Export>,
    pub picks_icon: bool,
    pub problem: Option<String>,
    pub extensions: extensions::Rows,
    save: Option<Task<()>>,
    _changes: gpui::Subscription,
}

impl Page {
    fn new(w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let name = cx.new(|cx| InputState::new(w, cx).placeholder("Profile Name"));
        let changes = cx.subscribe_here(&name, w, |app, _, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Change) {
                app.profile_name_typed(w, cx);
            }
        });
        Self {
            focus: cx.focus_handle().tab_stop(true),
            name,
            chosen: None,
            draft: None,
            export: None,
            picks_icon: false,
            problem: None,
            extensions: Default::default(),
            save: None,
            _changes: changes,
        }
    }

    pub fn typing(&self, w: &Window, cx: &App) -> bool {
        self.name.focus_handle(cx).is_focused(w)
    }

    fn typed(&self, cx: &App) -> String {
        self.name.read(cx).value().trim().to_owned()
    }
}

impl Workbench {
    pub(super) fn profile_page(&mut self) -> Option<&mut Page> {
        self.tabs.iter_mut().find_map(|tab| match tab {
            Tab::Profiles(page) => Some(&mut **page),
            _ => None,
        })
    }

    pub(super) fn shown_profile(&mut self) -> Option<Profile> {
        let id = self.profile_page()?.chosen.clone()?;
        self.profiles.registry.get(&id)
    }

    pub(in crate::workbench) fn show_profiles(
        &mut self,
        chosen: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self
            .tabs
            .iter()
            .position(|tab| matches!(tab, Tab::Profiles(_)));
        let ix = open.unwrap_or_else(|| {
            let page = Page::new(w, cx);
            self.tabs.push(Tab::Profiles(Box::new(page)));
            self.tabs.len() - 1
        });
        self.activate(ix, w, cx);
        if chosen.is_some() || open.is_none() {
            let id = chosen.unwrap_or_else(|| self.profiles.id().into());
            self.show_profile(Some(id), w, cx);
        }
        self.focus_editor(w, cx);
    }

    /// Show one profile in the page, or the one that isn't created yet.
    pub(super) fn show_profile(
        &mut self,
        id: Option<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stored = id.and_then(|id| self.profiles.registry.get(&id));
        let Some(page) = self.profile_page() else {
            return;
        };
        let profile = match &page.draft {
            Some(_) if stored.is_none() => None,
            _ => Some(stored.unwrap_or_default()),
        };
        let name = match (&profile, &page.draft) {
            (Some(profile), _) => profile.name.clone(),
            (None, draft) => draft.as_ref().map(|d| d.name.clone()).unwrap_or_default(),
        };
        page.save = None;
        page.export = None;
        page.picks_icon = false;
        page.chosen = profile.map(|profile| profile.id);
        (page.name.clone()).update(cx, |input, cx| input.set_value(name, w, cx));
        self.check_profile(cx);
        self.load_profile_rows(w, cx);
    }

    /// Say what is wrong with the profile in the page.
    fn check_profile(&mut self, cx: &mut Context<Self>) {
        let registry = self.profiles.registry.clone();
        let Some(page) = self.profile_page() else {
            return;
        };
        let name = page.typed(cx);
        page.problem = match (&page.chosen, &page.draft) {
            (Some(id), _) => registry
                .get(id)
                .filter(|profile| !profile.is_default())
                .and_then(|profile| registry.problem(&name, profile.shared, Some(id))),
            (None, Some(draft)) => {
                // A file can replace a profile with the same name.
                let old = registry.named(&name).filter(|_| draft.from.is_file());
                let old = old.as_ref().map(|profile| profile.id.as_str());
                registry.problem(&name, draft.shared(), old)
            }
            _ => None,
        };
        cx.notify();
    }

    fn profile_name_typed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let stored = self.shown_profile();
        let Some(page) = self.profile_page() else {
            return;
        };
        let name = page.typed(cx);
        page.save = None;
        if let Some(profile) = stored {
            if !profile.is_default() && profile.name != name {
                let task = cx.spawn_in(w, async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(500))
                        .await;
                    let _ = this.update_here(cx, |app, w, cx| app.save_profile_name(w, cx));
                });
                if let Some(page) = self.profile_page() {
                    page.save = Some(task);
                }
            }
        } else if let Some(draft) = &mut page.draft {
            draft.name = name;
        }
        self.check_profile(cx);
    }

    /// Changes of a profile are saved shortly after typing.
    fn save_profile_name(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(page) = self.profile_page().filter(|page| page.save.is_some()) else {
            return;
        };
        page.save = None;
        let name = page.typed(cx);
        if page.problem.is_none()
            && let Some(profile) = self.shown_profile()
        {
            self.change_profile(Profile { name, ..profile }, w, cx);
        }
    }

    fn change_profile(&mut self, profile: Profile, w: &mut Window, cx: &mut Context<Self>) {
        let result = self.edit_profiles(|registry| registry.change(profile), w, cx);
        self.profile_failed(result, cx);
        self.check_profile(cx);
    }

    /// The list of profiles or the profile of the window has changed.
    pub(super) fn refresh_profile_page(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let stored = self.shown_profile();
        let Some(page) = self.profile_page() else {
            return;
        };
        match (&page.chosen, stored) {
            (Some(_), Some(profile)) => {
                if page.save.is_none() && page.typed(cx) != profile.name {
                    return self.show_profile(Some(profile.id), w, cx);
                }
            }
            (Some(_), None) => {
                let current = self.profiles.id().to_owned();
                return self.show_profile(Some(current), w, cx);
            }
            _ => {}
        }
        self.check_profile(cx);
        self.load_profile_rows(w, cx);
    }

    pub(super) fn new_profile(&mut self, from: Origin, w: &mut Window, cx: &mut Context<Self>) {
        self.show_profiles(None, w, cx);
        self.save_profile_name(w, cx);
        if self.profile_page().is_none_or(|page| page.draft.is_none()) {
            return self.start_draft(from, w, cx);
        }
        let answer = w.ask(
            PromptLevel::Info,
            "A new profile is already being created. Do you want to discard it and create a new one?",
            None,
            &["Discard & Create", "Cancel"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update_here(cx, |app, w, cx| app.start_draft(from, w, cx));
            }
        })
        .detach();
    }

    fn start_draft(&mut self, from: Origin, w: &mut Window, cx: &mut Context<Self>) {
        let draft = Draft::new(from, &self.profiles.registry);
        let Some(page) = self.profile_page() else {
            return;
        };
        page.draft = Some(draft);
        let name = page.name.clone();
        self.show_profile(None, w, cx);
        w.focus(&name.focus_handle(cx), cx);
    }

    fn finish_draft(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.profile_page().and_then(|page| page.draft.as_ref()) else {
            return;
        };
        if draft.from.is_file() {
            return self.finish_import(w, cx);
        }
        let profile = Profile::new(&draft.name, draft.icon.clone(), draft.shared());
        let copies = Part::ALL
            .into_iter()
            .filter(|&part| draft.source(part) == Source::Copy);
        let sources: Vec<_> = copies
            .filter_map(|part| match &draft.from {
                Origin::Profile(from) => Some((part, from.clone())),
                _ => None,
            })
            .collect();
        if draft.is_busy() {
            return;
        }
        let from = sources.iter().find(|(part, _)| *part == Part::Extensions);
        let copies = match from.cloned() {
            Some((_, from)) => {
                let copies = self.copies(&from, &profile);
                let Some(copies) = self.profile_failed(copies, cx) else {
                    return;
                };
                copies
            }
            None => None,
        };
        let Some(copies) = copies else {
            return self.add_profile(profile, &sources, w, cx);
        };
        let wrong = (self.profiles.registry).problem(&profile.name, profile.shared, None);
        if wrong.is_some() {
            return;
        }
        // Packages can be large, so the profile comes when they are there.
        if let Some(draft) = self.profile_page().and_then(|page| page.draft.as_mut()) {
            draft.copying = Some(profile.id.clone());
        }
        cx.notify();
        let copied = cx.background_spawn(async move { copies.run() });
        cx.spawn_in(w, async move |this, cx| {
            let copied = copied.await.context("Could not copy the extensions");
            let _ = this.update_here(cx, |app, w, cx| {
                let draft = app.profile_page().and_then(|page| page.draft.as_mut());
                let mut draft = draft.filter(|draft| draft.copying.as_ref() == Some(&profile.id));
                if let Some(draft) = &mut draft {
                    draft.copying = None;
                }
                let wanted = draft.is_some();
                let worked = app.profile_failed(copied, cx).is_some();
                if worked && wanted {
                    return app.add_profile(profile, &sources, w, cx);
                }
                let left = settings::profile().and_then(|data| model::discard(&data, &profile.id));
                app.profile_failed(left, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn add_profile(
        &mut self,
        profile: Profile,
        sources: &[(Part, Profile)],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = profile.id.clone();
        let result = self.create_profile(profile, sources, w, cx);
        if self.profile_failed(result, cx).is_some() {
            if let Some(page) = self.profile_page() {
                page.draft = None;
            }
            self.show_profile(Some(id), w, cx);
        }
    }

    pub(in crate::workbench) fn profile_action(
        &mut self,
        act: Act,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.save_profile_name(w, cx);
        let stored = self.shown_profile();
        let registry = self.profiles.registry.clone();
        let Some(page) = self.profile_page() else {
            return;
        };
        let busy = page.draft.as_ref().is_some_and(Draft::is_busy);
        if busy && stored.is_none() && !matches!(act, Act::Show(_) | Act::New | Act::Cancel) {
            return;
        }
        match (act, stored) {
            (Act::Show(id), _) => {
                self.show_profile(id, w, cx);
                self.focus_editor(w, cx);
            }
            (Act::New, _) => self.new_profile(Origin::Nothing, w, cx),
            (Act::Import, _) => self.import_profile(w, cx),
            (Act::Create, None) => self.finish_draft(w, cx),
            (Act::Cancel, None) => {
                page.draft = None;
                let current = self.profiles.id().to_owned();
                self.show_profile(Some(current), w, cx);
            }
            (Act::Icons, _) => page.picks_icon = !page.picks_icon,
            (Act::Icon(icon), stored) => {
                page.picks_icon = false;
                let icon = icon.map(str::to_owned);
                match stored {
                    Some(profile) => self.change_profile(Profile { icon, ..profile }, w, cx),
                    None => {
                        if let Some(draft) = &mut page.draft {
                            draft.icon = icon;
                        }
                    }
                }
            }
            (Act::Take(part, source), None) => {
                if let Some(draft) = &mut page.draft {
                    draft.sources[part as usize] = source;
                }
                self.check_profile(cx);
            }
            (Act::Take(part, source), Some(mut profile)) => {
                profile.shared.set(part, source == Source::Default);
                self.change_profile(profile, w, cx);
            }
            (Act::From(from), None) => {
                if let Some(draft) = &mut page.draft {
                    draft.copy_from(from, &registry);
                }
                self.show_profile(None, w, cx);
            }
            (Act::Look(on), None) => {
                if let Some(draft) = &mut page.draft {
                    draft.look = on;
                }
            }
            (Act::Use, Some(profile)) => {
                let used = self.profiles.id() == profile.id;
                let next = if used { Profile::default() } else { profile };
                self.switch_profile(next.into(), w, cx);
            }
            (Act::NewWindows, Some(profile)) => {
                let used = self.new_window_profile() == Some(&profile.name);
                let value = if used {
                    Value::Null
                } else {
                    json!(profile.name)
                };
                self.set_preference(false, NEW_WINDOWS, value, cx);
            }
            (Act::Open(Part::Extensions), Some(_)) => {
                self.show_side(Sidebar::Extensions, w, cx);
            }
            (Act::Extension(id), _) => self.show_profile_extension(&id, w, cx),
            (Act::Open(part), Some(profile)) => {
                let file = settings::profile().map(|data| profile.file(&data, part));
                let Some(file) = self.profile_failed(file, cx) else {
                    return;
                };
                if part == Part::Snippets {
                    self.choose_snippet_file(&file, w, cx);
                } else {
                    let result = self.open_or_create(&file, w, cx);
                    self.profile_failed(result, cx);
                }
            }
            (Act::Duplicate, Some(profile)) => self.new_profile(Origin::Profile(profile), w, cx),
            (Act::Export, Some(profile)) => self.start_export(profile, w, cx),
            (Act::Pick(piece), Some(_)) => {
                let rows = page.export.iter_mut().flat_map(|export| &mut export.rows);
                for row in rows.filter(|row| row.piece == piece) {
                    row.on = !row.on;
                }
            }
            (Act::Save, Some(_)) => self.finish_export(w, cx),
            (Act::SaveSome, Some(_)) => self.command(&Cmd(EXPORT_SOME), w, cx),
            (Act::Back, Some(profile)) => self.show_profile(Some(profile.id), w, cx),
            (Act::LookUp, Some(_)) => self.look_up_wanted(w, cx),
            (Act::ForgetWanted, Some(_)) => self.forget_wanted(w, cx),
            (Act::Window, Some(profile)) => self.window_with_profile(Ask::Id(profile.id), cx),
            (Act::Delete, Some(profile)) => self.ask_to_delete_profile(profile, w, cx),
            (Act::AddFolder, Some(profile)) => self.add_profile_folders(profile.id, w, cx),
            (Act::OpenFolder(folder), _) => {
                let project = workspace::Project::open(folder.paths().to_vec());
                self.open_project(project, windows::Place::New, w, cx);
            }
            (Act::MoveFolder(folder), Some(profile)) => {
                let menu = Menu::folder(registry.all(), &profile.id, folder);
                self.pick(Picker::Profiles(Box::new(menu)), w, cx);
            }
            (Act::ForgetFolder(folder), _) => {
                let forget = |registry: &mut Registry| {
                    registry.forget(&folder);
                    Ok(())
                };
                let result = self.edit_profiles(forget, w, cx);
                self.profile_failed(result, cx);
            }
            _ => {}
        }
        cx.notify();
    }

    /// The name of the profile that new windows get.
    pub(in crate::workbench) fn new_window_profile(&self) -> Option<&str> {
        self.settings.user[NEW_WINDOWS].as_str()
    }

    fn ask_to_delete_profile(&mut self, profile: Profile, w: &mut Window, cx: &mut Context<Self>) {
        let question = format!(
            "Are you sure you want to delete the profile '{}'?",
            profile.name
        );
        let answer = w.ask(
            PromptLevel::Info,
            &question,
            None,
            &["Delete", "Cancel"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update_here(cx, |app, w, cx| {
                    let result = app.delete_profiles(&[profile.id], w, cx);
                    app.profile_failed(result, cx);
                });
            }
        })
        .detach();
    }

    fn add_profile_folders(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: false,
            directories: true,
            multiple: true,
            prompt: Some("Add Folder".into()),
        });
        cx.spawn_in(w, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update_here(cx, |app, w, cx| app.add_folders(&id, paths, w, cx));
        })
        .detach();
    }

    pub(in crate::workbench) fn add_folders(
        &mut self,
        id: &str,
        paths: Vec<PathBuf>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let associate = |registry: &mut Registry| {
            for path in paths {
                registry.associate(Entry::Folder(workspace::canonicalize(&path)?), id);
            }
            Ok(())
        };
        let result = self.edit_profiles(associate, w, cx);
        self.profile_failed(result, cx);
    }

    pub(in crate::workbench) fn profile_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let step = match event.keystroke.key.as_str() {
            "up" => -1,
            "down" => 1,
            _ => return,
        };
        let mut rows: Vec<_> = self.sorted_profiles().into_iter().map(Some).collect();
        let Some(page) = self.profile_page().filter(|page| page.focus.is_focused(w)) else {
            return;
        };
        if page.draft.is_some() {
            rows.push(None);
        }
        let ids = rows.into_iter().map(|row| row.map(|p| p.id));
        let ids: Vec<_> = ids.collect();
        let at = ids.iter().position(|id| *id == page.chosen).unwrap_or(0);
        if let Some(id) = at.checked_add_signed(step).and_then(|at| ids.get(at)) {
            self.profile_action(Act::Show(id.clone()), w, cx);
        }
        cx.stop_propagation();
    }

    /// The default profile and then the others by name.
    pub(in crate::workbench) fn sorted_profiles(&self) -> Vec<Profile> {
        let mut all = self.profiles.registry.all();
        all[1..].sort_by_key(|profile| profile.name.to_lowercase());
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_can_be_drawn() {
        for (name, glyph) in ICONS.iter().chain(&[("gear", GEAR)]) {
            assert!(icons::codicon(*glyph).is_some(), "{name}");
        }
        assert_eq!(glyph(Some("no such icon")), glyph(None));
        assert_ne!(glyph(Some("rocket")), glyph(None));
    }

    #[test]
    fn a_draft_has_the_names_of_vs_code() -> Result<()> {
        let mut registry = Registry::default();
        let nothing = || Origin::Nothing;
        assert_eq!(Draft::new(nothing(), &registry).name, "Untitled 1");
        let icon = Some("rocket".to_owned());
        let first = Profile::new("Untitled 3", icon.clone(), Default::default());
        registry.add(first.clone())?;
        let mut draft = Draft::new(nothing(), &registry);
        assert_eq!(draft.name, "Untitled 4");
        assert_eq!(draft.sources, [Source::Own; model::PARTS]);
        draft.sources[Part::Keys as usize] = Source::Default;
        assert!(draft.shared().has(Part::Keys) && !draft.shared().has(Part::Settings));

        draft.copy_from(Origin::Profile(first.clone()), &registry);
        assert_eq!(draft.name, "Untitled 3 (Copy)");
        assert_eq!(draft.icon, icon);
        assert_eq!(draft.sources, [Source::Copy; model::PARTS]);
        // What the user has typed stays.
        draft.name = "Mine".into();
        draft.copy_from(nothing(), &registry);
        assert_eq!((draft.name.as_str(), draft.icon), ("Mine", None));
        Ok(())
    }
}
