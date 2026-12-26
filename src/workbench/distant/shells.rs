//! Terminals of a window whose programs run on the other computer. Only that
//! computer knows its shells, so the first terminal waits for the answer.
//! Until then nothing starts, and never a shell of this computer.
use super::*;
use crate::{
    remote::shells::{Order, Shells},
    terminal::{Past, far::Start, integration},
    workbench::terminals::sessions::there::Group,
};
use anyhow::{Context as _, Result, ensure};
use gpui::App;
use std::io::ErrorKind;

type Act = Box<dyn FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>)>;

#[derive(Default)]
pub(in crate::workbench) struct Known {
    shells: Option<Shells>,
    /// The connection that has told them, and the settings that they follow.
    about: Option<(u64, Value)>,
    question: Option<Task<()>>,
    asks: bool,
    /// What wants to start a shell.
    waiting: Vec<Act>,
}

/// The setting for a system, such as `terminal.integrated.profiles.linux`.
fn setting(group: &str, system: &str) -> String {
    format!("terminal.integrated.{group}.{system}")
}

/// A folder that somebody has typed, seen from another one.
pub(in crate::workbench) fn folder_from(root: &Path, text: &str) -> Option<PathBuf> {
    let Some(authority) = remote::authority(root) else {
        return Some(root.join(text));
    };
    if remote::is(Path::new(text)) {
        return Some(text.into());
    }
    remote::shells::folder(authority, text)
        .or_else(|| remote::path(authority, &format!("{}/{text}", remote::there(root)?)))
}

impl Workbench {
    /// Whether the shells of the user count, and not only the usual one.
    pub(in crate::workbench) fn uses_own_shells(&self) -> bool {
        self.is_trusted() || self.own_shells_anyway()
    }

    /// The name of a setting about shells on the computer of this window.
    pub(in crate::workbench) fn shell_setting(&self, group: &str) -> String {
        match &self.distant.shells.shells {
            Some(shells) if self.authority().is_some() => setting(group, &shells.system),
            _ => terminals::profiles::key(group),
        }
    }

    pub(in crate::workbench) fn shells_there(&self) -> Result<&Shells> {
        let shells = self.distant.shells.shells.as_ref();
        shells.with_context(|| {
            let place = remote::place(self.authority().unwrap_or_default());
            format!("The shells of {place} are not known yet.")
        })
    }

    /// Those that say which shells there are. Nobody knows the system before.
    fn settings_of_shells(&self) -> Value {
        let own = self.uses_own_shells();
        let groups = ["profiles", "defaultProfile"].map(|group| setting(group, ""));
        let files = [Some(&self.settings.user), self.settings.there.as_ref()];
        let keys = files.into_iter().flatten().filter_map(Value::as_object);
        keys.flat_map(|file| file.keys())
            .filter(|key| own && groups.iter().any(|group| key.starts_with(group)))
            .filter_map(|key| Some((key.clone(), self.settings.own_there(key)?)))
            .collect()
    }

    /// Ask for the shells, once for each connection and after a change of the
    /// settings.
    pub(super) fn ask_for_shells(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(link) = &self.distant.link else {
            return;
        };
        let settings = self.settings_of_shells();
        let about = Some((self.distant.links, settings.clone()));
        let same = self.distant.shells.about == about;
        // Somebody can trust the folder later.
        let again = self.awaits_shells() && !self.distant.shells.asks;
        if self.distant.reach() != Reach::Here || same && !again {
            return;
        }
        let groups = self.asks_for_groups().then(|| {
            let owner = self.owner_of_shells();
            link.ask("layout", &self.workspace.root, owner, None)
        });
        self.distant.shells.about = about;
        self.distant.shells.asks = true;
        let question = json!({"settings": settings});
        let answer = link.ask("shells", &self.workspace.root, question, None);
        self.distant.shells.question = Some(cx.spawn_in(w, async move |this, cx| {
            let answer = match answer.recv().await {
                Ok(answer) => answer,
                Err(_) => return,
            };
            let shells = match answer {
                // The next connection brings the answer.
                Err(error) if error.kind() == ErrorKind::NotConnected => return,
                Ok(answer) => serde_json::from_value(answer.value).map_err(Into::into),
                Err(error) => Err(error.into()),
            };
            let groups = match groups {
                Some(groups) => groups.recv().await,
                None => Ok(Err(ErrorKind::NotFound.into())),
            };
            let groups = match groups {
                Ok(Ok(answer)) => serde_json::from_value(answer.value).unwrap_or_default(),
                Ok(Err(error)) if error.kind() == ErrorKind::NotConnected => return,
                _ => vec![],
            };
            let _ = this.update_here(cx, |app, w, cx| app.hear_shells(shells, groups, w, cx));
        }));
    }

    fn hear_shells(
        &mut self,
        shells: Result<Shells>,
        groups: Vec<Group>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let known = &mut self.distant.shells;
        let waiting = std::mem::take(&mut known.waiting);
        known.asks = false;
        match shells {
            Ok(shells) => {
                known.shells = Some(shells);
                self.tell_usual_shell(false, cx);
                self.recall_shells_there(groups, w, cx);
                self.restore_with_shells(w, cx);
                for act in waiting {
                    act(self, w, cx);
                }
            }
            Err(error) => {
                known.about = None;
                self.restore_with_shells(w, cx);
                self.terminals_now(w, cx);
                let text = format!("Could not ask for the shells there. {error:#}");
                match waiting.is_empty() {
                    true => self.log(text),
                    false => self.message("error", text, cx),
                }
            }
        }
        cx.notify();
    }

    /// Whether something has to wait until the shells of the other computer
    /// are known. Then it runs again.
    pub(in crate::workbench) fn shells_first(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> bool {
        if self.authority().is_none() {
            return false;
        }
        if self.distant.reach() == Reach::Lost {
            self.message("error", self.unconnected(), cx);
            return true;
        }
        self.ask_for_shells(w, cx);
        let known = &mut self.distant.shells;
        // While the connection comes back, the old answer is good enough.
        let waits = known.asks || known.shells.is_none();
        if waits {
            known.waiting.push(Box::new(act));
        }
        waits
    }

    /// Whether a program of an extension has to wait until they are known.
    pub(in crate::workbench) fn waits_for_shells(&self) -> bool {
        self.authority().is_some()
            && self.distant.shells.shells.is_none()
            && self.distant.reach() != Reach::Lost
    }

    /// Nothing starts by itself long after somebody wanted it.
    pub(super) fn drop_waiting_shells(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.distant.shells.waiting.clear();
        for term in self.terminals.all() {
            term.read(cx).give_up();
        }
        self.terminals_now(w, cx);
    }

    /// The way to the other computer, while it is open.
    pub(in crate::workbench) fn connection(&self) -> Option<Arc<remote::link::Link>> {
        let here = self.distant.reach() == Reach::Here;
        self.distant.link.clone().filter(|_| here)
    }

    pub(in crate::workbench) fn unconnected(&self) -> String {
        let place = remote::place(self.authority().unwrap_or_default());
        format!("This window isn't connected to {place}.")
    }

    /// Whether a program can start where the folder is. The window says why
    /// it can't.
    pub(in crate::workbench) fn can_start_there(&mut self, cx: &mut Context<Self>) -> bool {
        if self.authority().is_some() && self.distant.reach() == Reach::Lost {
            self.message("error", self.unconnected(), cx);
            return false;
        }
        self.require_trust_there(cx)
    }

    /// Everything about starting a program over there, except the program.
    pub(in crate::workbench) fn start_there(
        &self,
        root: &workspace::Folder,
        start: Option<&Path>,
        shell: remote::shells::Program,
    ) -> Result<Start> {
        ensure!(self.distant.reach() != Reach::Lost, self.unconnected());
        let link = self
            .distant
            .link
            .clone()
            .with_context(|| self.unconnected())?;
        let shells = self.shells_there()?;
        let mut settings = json!({
            "terminal.integrated.cwd":
                self.settings.at(Some(&root.path), "terminal.integrated.cwd", ""),
            "terminal.integrated.detectLocale": self.terminal_setting("detectLocale"),
        });
        let env = setting("env", &shells.system);
        if self.uses_own_shells()
            && let Some(value) = self.settings.own_there(&env)
        {
            settings[env] = value;
        }
        let on = |name: &str| self.terminal_setting(&format!("shellIntegration.{name}"));
        let folder = |path: &Path| remote::there(path).context("Folder unavailable.");
        let order = Order {
            root: folder(&root.path)?,
            name: root.name.clone(),
            window: self.workspace.project.window.clone(),
            keeps: false,
            kept: None,
            anywhere: false,
            start: start.map(folder).transpose()?,
            shell,
            inherit: self.terminal_setting("inheritEnv") != false,
            settings,
            scripts: *on("enabled") != false,
            reports: *on("environmentReporting") == true,
            secret: integration::secret().unwrap_or_default(),
            changes: self.added_there(&root.path),
        };
        Ok(Start {
            link,
            order,
            folder: start.unwrap_or(&root.path).to_owned(),
            windows: shells.system == "windows",
            home: self.distant.home.clone(),
            message: None,
            again: true,
            task: false,
            found: false,
        })
    }

    pub(in crate::workbench) fn open_terminal_there(
        &self,
        root: &workspace::Folder,
        start: Option<&Path>,
        shell: remote::shells::Program,
        past: Option<Past>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Entity<Terminal>> {
        let mut start = self.start_there(root, start, shell)?;
        start.order.keeps = self.persists_shells();
        Ok(Terminal::open_there(&start, past, w, cx))
    }

    pub(in crate::workbench) fn restart_terminal_there(
        &self,
        term: &Entity<Terminal>,
        root: &Path,
        shell: remote::shells::Program,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let project = &self.workspace.project;
        let own = project.folder(root).cloned();
        let own = own.or_else(|| project.shell_folder(0));
        let root = own.filter(|own| own.path == *root);
        let root = root.context("Folder unavailable.")?;
        let first = term.read(cx).first_folder().map(Path::to_owned);
        let first = first.filter(|first| *first != root.path);
        let mut start = self.start_there(&root, first.as_deref(), shell)?;
        start.order.keeps = self.persists_shells();
        term.update(cx, |term, cx| term.restart_there(&start, cx));
        Ok(())
    }

    /// The terminals go on over the connection that is there now.
    pub(super) fn attach_terminals(&self, cx: &App) {
        let link = self.distant.link.iter();
        if let Some(link) = &self.distant.link {
            remote::shells::end_closed(link);
        }
        for (link, term) in link.flat_map(|link| self.terminals.all().map(move |term| (link, term)))
        {
            term.read(cx).attach(link);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_folder_stays_on_its_computer() {
        let root = remote::path("ssh-remote+box", "/work").unwrap();
        let there = |text| remote::there(&folder_from(&root, text).unwrap()).unwrap();
        assert_eq!(there("sub/one"), "/work/sub/one");
        assert_eq!(there("../other"), "/other");
        assert_eq!(there("/tmp"), "/tmp");
        assert_eq!(there(r"C:\tmp"), "/c:/tmp");
        assert_eq!(there(root.join("a").to_str().unwrap()), "/work/a");
        let here = std::env::temp_dir();
        assert_eq!(folder_from(&here, "a"), Some(here.join("a")));
    }
}
