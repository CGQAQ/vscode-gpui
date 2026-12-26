//! A terminal of this computer in a window whose folder isn't here. It only
//! opens when somebody runs the command for it. Extensions don't hear of it, as
//! they could type into it.
use super::*;

pub(in crate::workbench) const NEW: &str = "workbench.action.terminal.newLocal";

const REMOTE: &str = "This shell is running on your \x1b[3mlocal\x1b[23m machine, NOT on the connected remote machine";
const VIRTUAL: &str =
    "This shell is open to a \x1b[3mlocal\x1b[23m folder, NOT to the virtual folder";

fn reaches(id: &str) -> bool {
    let Some(name) = id.strip_prefix("workbench.action.terminal.") else {
        return false;
    };
    name.starts_with("send")
        || name.starts_with("run")
        || name.starts_with("paste")
        || name.starts_with("copy")
        || name.starts_with("accept")
        || matches!(name, "goToRecentDirectory" | "quickFix")
}

fn home() -> Result<PathBuf> {
    std::env::home_dir().context("There is no home folder.")
}

impl Workbench {
    pub(in crate::workbench) fn is_local_shell(&self, id: Id) -> bool {
        self.terminals.local.contains(&id)
    }

    /// Whether an extension asks for something that would type into such a
    /// shell or read what it has printed.
    pub(in crate::workbench) fn guards_local_shell(&self, id: &str) -> bool {
        let shell = self.current_terminal_id();
        reaches(id) && shell.is_some_and(|shell| self.is_local_shell(shell))
    }

    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn shell_detail(&self) -> &str {
        let id = self.current_terminal_id().expect("a terminal");
        &self.terminals.panes[&id].face.label.detail
    }

    pub(in crate::workbench::terminals) fn new_local_shell(
        &mut self,
        place: Destination,
        start: Option<&Path>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from = start.map(Path::to_owned);
        let panel = matches!(place, Destination::Panel(_));
        let there = move |app: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            app.new_local_shell(place, from.as_deref(), w, cx);
        };
        if self.in_main(panel, w, cx, there) {
            return;
        }
        let opened = match self.is_off_disk() {
            true => self.open_local_shell(start, w, cx).map(|shell| {
                let id = Id::Shell(shell.terminal.entity_id().as_u64());
                self.terminals.local.insert(id);
                self.adopt_shell(shell, w, cx);
                self.show_shell(id, place, w, cx);
            }),
            false => home().and_then(|home| {
                let index = self.active_shell_folder();
                self.launch_shell(index, place, None, Some(&home), w, cx)
            }),
        };
        if let Err(error) = opened {
            self.message("error", format!("Could not start terminal. {error}"), cx);
        }
    }

    fn local_shells(&self) -> Result<Catalog> {
        match self.authority() {
            // The settings can be about the shells over there.
            Some(_) => Ok(Catalog::restricted()),
            None => Catalog::of(self, self.uses_own_shells()),
        }
    }

    fn open_local_shell(
        &self,
        start: Option<&Path>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Shell> {
        let root = home()?;
        let start = start.unwrap_or(&root);
        super::super::start::check(start)?;
        let shells = self.local_shells()?;
        let choice = shells.selected()?;
        let (face, mut command) = (shells.face(&choice)?, shells.command(&choice)?);
        let added = self.contribute(&root, &mut command);
        let note = match self.is_virtual() {
            true => VIRTUAL,
            false => REMOTE,
        };
        let past = Some(Past::note(note));
        let scripts = self.shell_scripts();
        let terminal = Terminal::open(start, command, scripts.as_ref(), past, w, cx)
            .context("The shell could not be started.")?;
        Ok(Shell {
            terminal,
            face,
            choice,
            root,
            added,
        })
    }

    pub(super) fn restart_local_shell(&mut self, id: Id, cx: &mut Context<Self>) -> Result<()> {
        let Some(pane) = self.terminals.panes.get(&id) else {
            return Ok(());
        };
        let shells = self.local_shells()?;
        let choice = match pane.choice.clone() {
            Some(choice) => choice,
            None => shells.selected()?,
        };
        let mut command = shells.command(&choice)?;
        self.contribute(&pane.folder, &mut command);
        let scripts = self.shell_scripts();
        let term = pane.terminal.clone();
        term.update(cx, |term, cx| term.restart(command, scripts.as_ref(), cx))
            .context("Could not restart shell.")
    }
}
