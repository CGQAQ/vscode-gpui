//! Native profiles launch private PTYs. An extension-contributed provider
//! still goes through its Code OSS activation and registration lifecycle.
use super::label::Face;
use super::*;
use crate::host::terminals::Offer;
use crate::terminal::{Past, integration};
use anyhow::{Context as _, Result, ensure};
pub(in crate::workbench) use menu::Menu;
use model::Catalog;
pub(super) use model::Selection;
pub(in crate::workbench) use model::key;
use portable_pty::CommandBuilder;

#[cfg(feature = "smoke")]
#[path = "../smoke/profile_list.rs"]
pub(in crate::workbench) mod list_probe;
pub(in crate::workbench) mod local;
mod menu;
mod model;
#[cfg(feature = "smoke")]
pub(in crate::workbench) mod probe;

pub(in crate::workbench) const SELECT: &str = "workbench.action.terminal.selectDefaultShell";
pub(super) const SYSTEM: &str = "System Default";

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = host::Preference> {
    [
        (
            "defaultProfile",
            "Default Profile",
            "Choose a shell for new private terminals. Existing sessions are unchanged.",
            "terminal-profile",
        ),
        (
            "profiles",
            "Profiles",
            "Define shell paths, arguments and environment variables in user settings.",
            "json",
        ),
        (
            "env",
            "Environment",
            "User environment for private terminals. A null value removes a variable.",
            "json",
        ),
        (
            "automationProfile",
            "Automation Profile",
            "The shell for tasks and for programs of a debugger, with a path, args and env. Without one, they use the shell of new terminals.",
            "json",
        ),
    ]
    .into_iter()
    .map(|(group, title, help, kind)| host::Preference {
        key: key(group),
        scope: "machine".into(),
        title: format!("Terminal · {title}"),
        help: help.into(),
        kind: kind.into(),
        default: if group == "env" {
            json!({})
        } else {
            Value::Null
        },
        ..Default::default()
    })
}

/// A shell that belongs to no window.
pub(super) struct Shell {
    pub terminal: Entity<Terminal>,
    pub face: Face,
    pub choice: Selection,
    /// The workspace folder with the say about it.
    pub root: PathBuf,
    pub added: environment::Added,
}

impl Workbench {
    pub(in crate::workbench) fn choose_shell_profile(
        &mut self,
        default: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let again = move |app: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            app.choose_shell_profile(default, w, cx);
        };
        if self.shells_first(w, cx, again) {
            return;
        }
        match Menu::new(self, default) {
            Ok(menu) => self.pick(Picker::TerminalProfile(Box::new(menu)), w, cx),
            Err(e) => self.message("error", format!("Cannot load terminal profiles. {e}"), cx),
        }
    }

    fn shell_catalog(&mut self, root: &Path, cx: &mut Context<Self>) -> Result<Catalog> {
        ensure!(
            !self.folder_changes.pending
                && (self.workspace.project.is_root(root)
                    || self.workspace.project.is_empty() && self.workspace.root == root)
                && root.is_dir()
                && workspace::canonicalize(root)? == root,
            "Terminal folder unavailable."
        );
        if self.trust.trusted {
            ensure!(self.require_trust(cx), "Workspace trust changed.");
        } else if !self.own_shells_anyway() {
            return Ok(Catalog::restricted());
        }
        Catalog::load(self)
    }

    pub(super) fn resolve_shell(
        &mut self,
        root: &Path,
        choice: Option<Selection>,
        cx: &mut Context<Self>,
    ) -> Result<(Selection, Face, CommandBuilder)> {
        let catalog = self.shell_catalog(root, cx)?;
        let selected = match choice {
            Some(selection) => selection,
            None => catalog.selected()?,
        };
        let command = catalog.command(&selected)?;
        let face = catalog.face(&selected)?;
        Ok((selected, face, command))
    }

    /// The same for a shell of another computer.
    pub(super) fn resolve_there(
        &self,
        root: &Path,
        choice: Option<Selection>,
    ) -> Result<(Selection, Face, crate::remote::shells::Program)> {
        let is_known = self.workspace.project.is_root(root) || self.workspace.root == root;
        ensure!(
            is_known && !self.folder_changes.pending,
            "Terminal folder unavailable."
        );
        let catalog = Catalog::of(self, self.uses_own_shells())?;
        let selected = match choice {
            Some(selection) => selection,
            None => catalog.selected()?,
        };
        let program = catalog.program(&selected)?;
        let face = catalog.face(&selected)?;
        Ok((selected, face, program))
    }

    /// The usual profile for a terminal of an extension, whose variables join
    /// those that the extension asks for.
    pub(super) fn shell_for_extension(
        &mut self,
        root: &Path,
        env: &mut BTreeMap<String, Option<String>>,
        cx: &mut Context<Self>,
    ) -> Result<(Face, CommandBuilder)> {
        let catalog = self.shell_catalog(root, cx)?;
        let choice = catalog.selected()?;
        let shell = (catalog.face(&choice)?, catalog.command(&choice)?);
        catalog.add_env(&choice, env)?;
        Ok(shell)
    }

    pub(super) fn usual_variables(
        &mut self,
        root: &Path,
        env: &mut BTreeMap<String, Option<String>>,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        self.shell_catalog(root, cx)?.add_usual_env(env);
        Ok(())
    }

    /// Extensions can ask for the program of new terminals. Without a profile
    /// it is that of the system, which the host knows by itself.
    pub(in crate::workbench) fn tell_usual_shell(&mut self, greet: bool, cx: &mut Context<Self>) {
        if self.authority().is_some() {
            return self.tell_shell_there(greet);
        }
        let own = self.uses_own_shells();
        let groups = ["defaultProfile", "profiles", "env", "automationProfile"].map(key);
        let keys =
            (groups.iter().map(String::as_str)).chain(["terminal.integrated.useWslProfiles"]);
        let user: Value = keys
            .filter_map(|key| Some((key.to_owned(), self.settings.user.get(key)?.clone())))
            .filter(|_| own)
            .collect();
        let named = user[key("defaultProfile")].is_string();
        let automation = user[key("automationProfile")].clone();
        // The host doesn't look for PowerShell. On a Mac, shells log in.
        let is_special = cfg!(any(windows, target_os = "macos"));
        let greets = greet && (named || automation.is_object() || is_special);
        if std::mem::replace(&mut self.terminals.usual, user.clone()) == user && !greets {
            return;
        }
        let project = self.workspace.project.clone();
        let look = cx.background_spawn(async move {
            let command = Catalog::of_system(&user, &project).and_then(|catalog| {
                let choice = catalog.selected()?;
                let mut definition = catalog.definition(&choice)?;
                let env = definition["env"].take();
                Ok((choice.name.clone(), catalog.command(&choice)?, env))
            });
            let mut event = json!({"type": "defaultShell", "automation": automation});
            if let Ok((name, command, env)) = command
                && !command.is_default_prog()
            {
                let mut words = (command.get_argv().iter()).map(|word| word.to_string_lossy());
                if let Some(name) = name {
                    event["name"] = json!(name);
                }
                event["path"] = json!(words.next());
                event["args"] = words.map(|word| json!(word)).collect();
                event["env"] = env;
            }
            event
        });
        self.terminals.telling_usual = Some(cx.spawn(async move |app, cx| {
            let event = look.await;
            let _ = app.update(cx, |app, _| app.send(event));
        }));
    }

    fn tell_shell_there(&mut self, greet: bool) {
        let shell = Catalog::of(self, self.uses_own_shells()).and_then(|catalog| {
            let choice = catalog.selected()?;
            let mut definition = catalog.definition(&choice)?;
            Ok((catalog.program(&choice)?, definition["env"].take()))
        });
        let Ok((shell, env)) = shell else { return };
        let automation = &self.settings.user[self.shell_setting("automationProfile").as_str()];
        let mut event = json!({
            "type": "defaultShell", "path": shell.path, "args": shell.args, "env": env,
            "automation": automation,
        });
        if let Some(name) = shell.name {
            event["name"] = name.into();
        }
        if greet || self.terminals.usual != event {
            self.terminals.usual = event.clone();
            self.send(event);
        }
    }

    /// A new shell by the name of its profile.
    pub(super) fn create_shell_named(
        &mut self,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_profile(Some(name), self.usual_place(), None, w, cx);
    }

    /// The profile of a shortcut, which can be one of an extension.
    pub(in crate::workbench) fn create_shell_with(
        &mut self,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = match arg["location"].as_str() {
            Some("editor") => Destination::Editor(None),
            Some("view") => Destination::Panel(None),
            _ => self.usual_place(),
        };
        let name = arg["profileName"].as_str();
        let is_own = self
            .all_shells()
            .iter()
            .any(|(own, ..)| own.as_deref() == name);
        // The host has asked its extensions before.
        let offers = self.terminals.offers.iter();
        let offer = offers.filter(|_| self.offers_extension_shells());
        let offer = offer
            .clone()
            .find(|offer| Some(offer.label.as_str()) == name);
        if let Some(offer) = offer.filter(|_| !is_own).cloned() {
            self.start_offer(&offer, place, None, None, w, cx);
        } else if is_own || arg["sought"] == true || !self.offers_extension_shells() {
            self.start_profile(name, place, None, w, cx);
        } else if self.host.is_some() || self.start_host(w, cx) {
            let id = "workbench.action.terminal.newWithProfile";
            self.send(json!({"type": "command", "id": id, "args": [arg]}));
        }
    }

    /// The same in some place. Beside another terminal, the shell starts in
    /// the folder that splits start in.
    pub(super) fn start_profile(
        &mut self,
        name: Option<&str>,
        place: Destination,
        parent: Option<Id>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The main window owns all shells, wherever they appear.
        let own = name.map(str::to_owned);
        let panel = matches!(place, Destination::Panel(_));
        let there = move |app: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            app.start_profile(own.as_deref(), place, parent, w, cx);
        };
        if self.in_main(panel, w, cx, there.clone()) || self.shells_first(w, cx, there) {
            return;
        }
        let start = parent.and_then(|parent| self.split_start(parent, cx));
        let (folder, start) = start.unwrap_or_else(|| (self.active_shell_folder(), None));
        let started = self.profile_named(name).and_then(|choice| {
            let name = name.unwrap_or(SYSTEM);
            let choice =
                choice.with_context(|| format!("There is no profile with the name {name}."))?;
            self.launch_shell(folder, place, Some(choice), start.as_deref(), w, cx)
        });
        if let Err(error) = started {
            self.message("error", format!("Could not start terminal. {error}"), cx);
        }
    }

    /// The names of the profiles for a menu, and whether new terminals use one
    /// of them. Shells that nobody asked for are only in the list.
    pub(super) fn shell_offers(&self) -> Vec<(Option<String>, bool)> {
        let offers = self.all_shells().into_iter();
        let offers = offers.filter(|(_, usual, is_extra)| *usual || !is_extra);
        offers.map(|(name, usual, _)| (name, usual)).collect()
    }

    fn all_shells(&self) -> Vec<(Option<String>, bool, bool)> {
        let catalog = match Catalog::of(self, self.uses_own_shells()) {
            Ok(catalog) => catalog,
            // It starts as soon as they are known.
            Err(_) if self.authority().is_some() => return vec![(None, true, false)],
            Err(_) => Catalog::restricted(),
        };
        let is_offered = self.usual_offer().is_some();
        let offers = catalog.choices().map(|choice| {
            let usual = !is_offered && choice.name.as_deref() == catalog.usual();
            let is_extra = catalog.is_extra(&choice);
            (choice.name, usual, is_extra)
        });
        offers.collect()
    }

    pub(super) fn offers_extension_shells(&self) -> bool {
        self.trust.trusted && !self.disable_extensions
    }

    /// The terminal of an extension that the user has chosen for new ones.
    pub(super) fn usual_offer(&self) -> Option<Offer> {
        let usual = self.chosen_profile()?;
        let mut offers = self.terminals.offers.iter();
        offers.find(|offer| offer.label == usual).cloned()
    }

    fn chosen_profile(&self) -> Option<&str> {
        let key = self.shell_setting("defaultProfile");
        let usual = self.settings.user.get(&key)?.as_str();
        usual.filter(|_| self.offers_extension_shells())
    }

    /// Whether a new terminal has to wait, because only an extension can know
    /// the chosen profile.
    pub(super) fn awaits_offers(&self) -> bool {
        !self.terminals.knows_offers
            && self.host.is_some()
            && self.chosen_profile().is_some_and(|name| {
                let own = self.all_shells();
                !own.iter().any(|(own, ..)| own.as_deref() == Some(name))
            })
    }

    pub(in crate::workbench) fn receive_offers(
        &mut self,
        offers: Vec<Offer>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.terminals.offers = offers;
        self.terminals.knows_offers = true;
        self.start_waiting_shells(w, cx);
    }

    /// Without extensions, those that wait get the usual shell.
    pub(in crate::workbench) fn forget_offers(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.terminals.offers.clear();
        self.terminals.knows_offers = false;
        self.start_waiting_shells(w, cx);
    }

    fn start_waiting_shells(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for start in std::mem::take(&mut self.terminals.waiting) {
            start(self, w, cx);
        }
    }

    /// Start a terminal of an extension, which can have a folder of its own.
    /// Without an index the extension host asks for one.
    pub(super) fn start_offer(
        &mut self,
        offer: &Offer,
        place: Destination,
        index: Option<usize>,
        start: Option<&Path>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust(cx) || self.host.is_none() && !self.start_host(w, cx) {
            return;
        }
        let number = |id: Id| {
            let (Id::Shell(number) | Id::Extension(number)) = id;
            json!({"id": number, "own": matches!(id, Id::Shell(_))})
        };
        let (location, beside) = match place {
            Destination::Panel(beside) => ("view", beside.map(number)),
            Destination::Editor(Some(-2)) => ("beside", None),
            Destination::Editor(_) | Destination::Window => ("editor", None),
        };
        let folder = index.and_then(|index| self.workspace.project.folders.get(index));
        let arg = json!({
            "id": offer.id, "extension": offer.owner, "location": location, "beside": beside,
            "folder": folder.map(|folder| crate::address::of(&folder.path)),
            "cwd": start.map(crate::address::of),
        });
        let id = "workbench.action.terminal.newWithProfile";
        self.send(json!({"type": "command", "id": id, "args": [arg]}));
    }

    /// The profiles of the person also count in Restricted Mode, where the
    /// settings of the folder don't.
    pub(in crate::workbench) fn own_shells_anyway(&self) -> bool {
        !self.trust.trusted && self.terminal_setting("allowInUntrustedWorkspace") == true
    }

    /// What makes a shell tell about its prompts, unless a setting is off.
    pub(super) fn shell_scripts(&self) -> Option<integration::Scripts> {
        let get = |name: &str| self.terminal_setting(&format!("shellIntegration.{name}"));
        let on = get("enabled") != false;
        let dir = on.then(integration::scripts).flatten()?;
        let reports = get("environmentReporting") == true;
        Some(integration::Scripts { dir, reports })
    }

    pub(super) fn launch_shell(
        &mut self,
        index: usize,
        destination: Destination,
        choice: Option<Selection>,
        start: Option<&Path>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let shell = self.open_shell(index, choice, start, None, window, cx)?;
        let id = self.adopt_shell(shell, window, cx);
        self.show_shell(id, destination, window, cx);
        Ok(())
    }

    /// Start a shell that no one sees yet. It can begin below older text.
    pub(super) fn open_shell(
        &mut self,
        index: usize,
        choice: Option<Selection>,
        start: Option<&Path>,
        past: Option<Past>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Shell> {
        let folder = self
            .workspace
            .project
            .shell_folder(index)
            .context("Folder unavailable.")?;
        if crate::remote::authority(&folder.path).is_some() {
            let (choice, face, program) = self.resolve_there(&folder.path, choice)?;
            return Ok(Shell {
                terminal: self.open_terminal_there(&folder, start, program, past, window, cx)?,
                face,
                choice,
                added: self.added(&folder.path),
                root: folder.path,
            });
        }
        // The settings may name another folder to start in, which is here.
        crate::remote::here(&folder.path, "A terminal")?;
        let (choice, face, mut command) = self.resolve_shell(&folder.path, choice, cx)?;
        for (name, value) in self.git_env_of_terminal(window, cx) {
            command.env(name, value);
        }
        let added = self.contribute(&folder.path, &mut command);
        let start = match start {
            Some(start) => start.to_owned(),
            None => self.usual_start(&folder.path, cx),
        };
        super::start::check(&start)?;
        let scripts = self.shell_scripts();
        let terminal = Terminal::open(&start, command, scripts.as_ref(), past, window, cx)
            .context("The shell could not be started.")?;
        Ok(Shell {
            terminal,
            face,
            choice,
            root: folder.path,
            added,
        })
    }

    /// Make a shell one of the terminals of this window.
    pub(super) fn adopt_shell(
        &mut self,
        shell: Shell,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Id {
        let Shell {
            terminal,
            face,
            choice,
            root,
            added,
        } = shell;
        self.configure_terminal(&terminal, cx);
        let id = Id::Shell(terminal.entity_id().as_u64());
        // All of them end when another window takes the shell.
        let bonds = [
            cx.subscribe_here(
                &terminal,
                window,
                move |app, _, _: &crate::terminal::Restart, w, cx| {
                    if let Err(e) = app.restart_shell(id, w, cx) {
                        app.message("error", format!("Terminal restart cancelled. {e}"), cx);
                    }
                },
            ),
            self.serve_shell(id, &terminal, cx),
            self.tell_events(id, &terminal, cx),
        ];
        let focus = self.track_terminal_focus(id, &terminal, window, cx);
        self.keep_terminal(
            id,
            Pane {
                _focus: bonds.into_iter().fold(focus, gpui::Subscription::join),
                panel_only: false,
                face,
                terminal,
                folder: root,
                choice: Some(choice),
                fixes: None,
                bell: None,
                task: None,
                added,
                told: Default::default(),
                hidden: None,
            },
            cx,
        );
        self.introduce_shell(id, cx);
        id
    }

    fn restart_shell(&mut self, id: Id, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        if self.is_local_shell(id) {
            return self.restart_local_shell(id, cx);
        }
        let again = move |app: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            if let Err(e) = app.restart_shell(id, w, cx) {
                app.message("error", format!("Terminal restart cancelled. {e}"), cx);
            }
        };
        if self.shells_first(w, cx, again) {
            return Ok(());
        }
        if self.authority().is_some() {
            let Some(pane) = self.terminals.panes.get(&id) else {
                return Ok(());
            };
            let (_, _, program) = self.resolve_there(&pane.folder, pane.choice.clone())?;
            self.restart_terminal_there(&pane.terminal, &pane.folder, program, cx)?;
            let added = self.added(&pane.folder);
            if let Some(pane) = self.terminals.panes.get_mut(&id) {
                pane.added = added;
            }
            self.introduce_shell(id, cx);
            return Ok(());
        }
        let env = self.git_env_of_terminal(w, cx);
        let Some(pane) = self.terminals.panes.get(&id) else {
            return Ok(());
        };
        let (term, root) = (pane.terminal.clone(), pane.folder.clone());
        let (_, _, mut command) = self.resolve_shell(&root, pane.choice.clone(), cx)?;
        for (name, value) in env {
            command.env(name, value);
        }
        let added = self.contribute(&root, &mut command);
        let scripts = self.shell_scripts();
        term.update(cx, |term, cx| term.restart(command, scripts.as_ref(), cx))
            .context("Could not restart shell.")?;
        if let Some(pane) = self.terminals.panes.get_mut(&id) {
            pane.added = added;
        }
        self.introduce_shell(id, cx);
        Ok(())
    }

    pub(super) fn show_shell(
        &mut self,
        id: Id,
        destination: Destination,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match destination {
            Destination::Panel(parent) => {
                self.terminals.layout.open(id, parent);
                self.terminals.layout.selected = Some(id);
                self.show_bottom(Bottom::Terminal, window, cx);
            }
            Destination::Editor(column) => self.open_terminal_editor(
                id,
                host::Placement {
                    column,
                    preview: Some(false),
                    ..Default::default()
                },
                window,
                cx,
            ),
            Destination::Window => self.terminal_to_new_window(id, true, window, cx),
        }
    }

    /// The profile with this name, as the settings have it now.
    pub(super) fn profile_named(&self, name: Option<&str>) -> Result<Option<Selection>> {
        let catalog = Catalog::of(self, self.uses_own_shells())?;
        let mut choices = catalog.choices();
        Ok(choices.find(|choice| choice.name.as_deref() == name))
    }
}
