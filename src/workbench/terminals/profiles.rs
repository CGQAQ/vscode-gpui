//! Native profiles launch private PTYs. An extension-contributed provider
//! still goes through its Code OSS activation and registration lifecycle.
use super::label::Face;
use super::*;
use anyhow::{Context as _, Result, ensure};
pub(in crate::workbench) use model::key;
use model::{Catalog, Selection};
use portable_pty::CommandBuilder;

mod model;
#[cfg(feature = "smoke")]
pub(in crate::workbench) mod probe;

pub(in crate::workbench) const SELECT: &str = "workbench.action.terminal.selectDefaultShell";
const EXTENSIONS: &str = "Extension Profiles…";
const SYSTEM: &str = "System Default";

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
            "The shell for tasks, with a path, args and env. Without one it is Windows PowerShell on Windows and your usual shell elsewhere.",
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
        ..Default::default()
    })
}

enum Target {
    Open(Selection),
    Folder(usize, Selection),
    Providers,
    SetDefault,
    Configure,
}

struct Row {
    label: String,
    detail: String,
    target: Target,
}

pub(in crate::workbench) struct Menu {
    project: workspace::Project,
    trusted: bool,
    default: Option<String>,
    choosing_default: bool,
    current: Option<usize>,
    rows: Vec<Row>,
}

impl Menu {
    fn new(app: &Workbench, choosing_default: bool) -> Result<Self> {
        let trusted = app.trust.trusted;
        let own = trusted || choosing_default || app.own_shells_anyway();
        let catalog = if own {
            Catalog::load(app)?
        } else {
            Catalog::restricted()
        };
        let mut current = None;
        let mut rows = vec![];
        for choice in catalog.choices() {
            let mut detail: String = if !own {
                "Restricted Mode".into()
            } else if choice.name.is_some() {
                "Local shell".into()
            } else {
                "Operating system shell".into()
            };
            if choice.name == catalog.default {
                current = Some(rows.len());
                detail.push_str(" · Default");
            }
            rows.push(Row {
                label: choice.name.as_deref().unwrap_or(SYSTEM).to_owned(),
                detail,
                target: Target::Open(choice),
            });
        }
        if !choosing_default {
            if trusted && !app.disable_extensions {
                rows.push(Row {
                    label: EXTENSIONS.into(),
                    detail: "Choose an extension terminal provider".into(),
                    target: Target::Providers,
                });
            }
            rows.push(Row {
                label: "Select Default Profile…".into(),
                detail: "User settings".into(),
                target: Target::SetDefault,
            });
        }
        let mut detail = key("profiles");
        if catalog.skipped > 0 {
            detail.push_str(&format!(" · {} unavailable", catalog.skipped));
        }
        rows.push(Row {
            label: "Configure Terminal Profiles (JSON)…".into(),
            detail,
            target: Target::Configure,
        });
        Ok(Menu {
            project: app.workspace.project.clone(),
            trusted,
            default: catalog.default,
            choosing_default,
            current,
            rows,
        })
    }

    pub fn current(&self) -> Option<usize> {
        self.current
    }
    pub fn prompt(&self) -> &str {
        if self.choosing_default {
            "Select Default Terminal Profile"
        } else if matches!(
            self.rows.first().map(|row| &row.target),
            Some(Target::Folder(..))
        ) {
            "Select the working directory for the new terminal"
        } else {
            "Select a terminal profile"
        }
    }
    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        for (index, row) in self.rows.iter().enumerate() {
            add(index, &row.label, &row.detail);
        }
    }

    pub fn submit(
        self,
        item: Option<usize>,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        let Some(index) = item else {
            return;
        };
        if let Err(e) = self.run(index, app, w, cx) {
            app.message("error", format!("Terminal profile unavailable. {e}"), cx);
        }
    }

    fn run(
        mut self,
        index: usize,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) -> Result<()> {
        ensure!(
            app.workspace.project == self.project
                && self.trusted == app.trust.trusted
                && !app.folder_changes.pending,
            "Workspace changed. Select the profile again."
        );
        ensure!(index < self.rows.len(), "Profile not found.");
        match self.rows.swap_remove(index).target {
            Target::Providers => {
                if app.require_trust(cx) && (app.host.is_some() || app.start_host(w, cx)) {
                    app.execute("workbench.action.terminal.newWithProfile");
                }
            }
            Target::SetDefault => app.choose_shell_profile(true, w, cx),
            Target::Configure => app.open_preference_file("settings.user", w, cx),
            Target::Open(choice) if self.choosing_default => {
                let catalog = Catalog::load(app)?;
                ensure!(
                    self.default == catalog.default,
                    "Default profile changed. Select it again."
                );
                catalog.validate(&choice)?;
                ensure!(!app.changing_files(), "Wait for settings to finish saving.");
                app.write_preference(false, &key("defaultProfile"), json!(choice.name), cx)?;
                app.message(
                    "info",
                    format!(
                        "New terminals will use {}.",
                        choice.name.as_deref().unwrap_or(SYSTEM)
                    ),
                    cx,
                );
            }
            Target::Open(choice) if self.project.folders.len() > 1 => {
                self.rows = shell_folders(&self.project, app.active_path())
                    .into_iter()
                    .map(|i| {
                        let folder = &self.project.folders[i];
                        Row {
                            label: folder.name.clone(),
                            detail: folder.path.display().to_string(),
                            target: Target::Folder(i, choice.clone()),
                        }
                    })
                    .collect();
                self.current = None;
                app.pick(Picker::TerminalProfile(Box::new(self)), w, cx);
            }
            Target::Open(choice) => {
                app.launch_shell(0, app.usual_place(), Some(choice), None, w, cx)?
            }
            Target::Folder(folder, choice) => {
                app.launch_shell(folder, app.usual_place(), Some(choice), None, w, cx)?
            }
        }
        Ok(())
    }
}

impl Workbench {
    pub(in crate::workbench) fn choose_shell_profile(
        &mut self,
        default: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match Menu::new(self, default) {
            Ok(menu) => self.pick(Picker::TerminalProfile(Box::new(menu)), w, cx),
            Err(e) => self.message("error", format!("Cannot load terminal profiles. {e}"), cx),
        }
    }

    fn resolve_shell(
        &mut self,
        root: &Path,
        choice: Option<Selection>,
        cx: &mut Context<Self>,
    ) -> Result<(Selection, Face, CommandBuilder)> {
        ensure!(
            !self.folder_changes.pending
                && (self.workspace.project.is_root(root)
                    || self.workspace.project.is_empty() && self.workspace.root == root)
                && root.is_dir()
                && workspace::canonicalize(root)? == root,
            "Terminal folder unavailable."
        );
        let catalog = if self.trust.trusted {
            ensure!(self.require_trust(cx), "Workspace trust changed.");
            Catalog::load(self)?
        } else if self.own_shells_anyway() {
            Catalog::load(self)?
        } else {
            Catalog::restricted()
        };
        let selected = match choice {
            Some(selection) => selection,
            None => catalog.selected()?,
        };
        let command = catalog.command(&selected)?;
        let face = catalog.face(&selected)?;
        Ok((selected, face, command))
    }

    /// A new shell by the name of its profile.
    pub(super) fn create_shell_named(
        &mut self,
        name: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let own = self.trust.trusted || self.own_shells_anyway();
        let catalog = match own {
            true => Catalog::load(self),
            false => Ok(Catalog::restricted()),
        };
        let started = catalog.and_then(|catalog| {
            let mut choices = catalog.choices();
            let choice = choices.find(|choice| choice.name.as_deref() == Some(name));
            let choice =
                choice.with_context(|| format!("There is no profile with the name {name}."))?;
            let (folder, place) = (self.active_shell_folder(), self.usual_place());
            self.launch_shell(folder, place, Some(choice), None, w, cx)
        });
        if let Err(error) = started {
            self.message("error", format!("Could not start terminal. {error}"), cx);
        }
    }

    /// The profiles of the person also count in Restricted Mode, where the
    /// settings of the folder don't.
    fn own_shells_anyway(&self) -> bool {
        !self.trust.trusted && self.terminal_setting("allowInUntrustedWorkspace") == true
    }

    /// What makes a shell tell about its prompts, unless a setting is off.
    fn shell_scripts(&self) -> Option<PathBuf> {
        let on = self.terminal_setting("shellIntegration.enabled") != false;
        on.then(crate::terminal::integration::scripts).flatten()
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
        let folder = self
            .workspace
            .project
            .shell_folder(index)
            .context("Folder unavailable.")?;
        let (selected, face, mut command) = self.resolve_shell(&folder.path, choice, cx)?;
        for (name, value) in self.git_env_of_terminal(window, cx) {
            command.env(name, value);
        }
        let added = self.contribute(&folder.path, &mut command);
        let start = match start {
            Some(start) => start.to_owned(),
            None => self.usual_start(&folder.path, cx),
        };
        super::start::check(&start)?;
        let terminal = Terminal::open(&start, command, self.shell_scripts().as_deref(), window, cx)
            .context("The shell could not be started.")?;
        self.configure_terminal(&terminal, cx);
        let id = Id::Shell(terminal.entity_id().as_u64());
        let root = folder.path.clone();
        cx.subscribe_in(
            &terminal,
            window,
            move |app, term, _: &crate::terminal::Restart, w, cx| {
                let env = app.git_env_of_terminal(w, cx);
                if !app.terminals.panes.contains_key(&id) {
                    return;
                }
                let result = app
                    .resolve_shell(&root, Some(selected.clone()), cx)
                    .and_then(|(_, _, mut command)| {
                        for (name, value) in env {
                            command.env(name, value);
                        }
                        let added = app.contribute(&root, &mut command);
                        let scripts = app.shell_scripts();
                        term.update(cx, |term, cx| term.restart(command, scripts.as_deref(), cx))
                            .context("Could not restart shell.")?;
                        if let Some(pane) = app.terminals.panes.get_mut(&id) {
                            pane.added = added;
                        }
                        Ok(())
                    });
                if let Err(e) = result {
                    app.message("error", format!("Terminal restart cancelled. {e}"), cx);
                }
            },
        )
        .detach();
        self.serve_shell(id, &terminal, cx);
        let _focus = self.track_terminal_focus(id, &terminal, window, cx);
        self.keep_terminal(
            id,
            Pane {
                _focus,
                panel_only: false,
                face,
                terminal,
                folder: folder.path,
                fixes: None,
                bell: None,
                added,
            },
            cx,
        );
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
        }
        Ok(())
    }
}
