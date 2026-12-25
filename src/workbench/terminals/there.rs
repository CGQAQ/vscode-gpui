//! Terminals that extensions open in a window with a folder of another
//! computer. Their programs run there, with the variables of that computer.
use super::*;
use crate::{
    host::terminals::{Action, Launch, TerminalEvent},
    remote::{self, shells::Program},
    terminal::Past,
    workbench::distant::shells::folder_from,
};
use anyhow::{Context as _, Result, ensure};

/// What extensions wanted before the shells over there were known, in turn.
#[derive(Default)]
pub(in crate::workbench) struct Later(Vec<TerminalEvent>);

/// The folder that an extension names: an address, or a path over there.
fn folder(root: &Path, cwd: &Path) -> Result<PathBuf> {
    let text = cwd.to_string_lossy();
    if text.is_empty() {
        return Ok(root.to_owned());
    }
    let found = remote::parse(&text).or_else(|| folder_from(root, &text));
    let same = |path: &PathBuf| remote::authority(path) == remote::authority(root);
    found.filter(same).context("Folder unavailable.")
}

/// The variables of a profile, and on top of them those of the extension.
fn joined(profile: &Value, own: Value) -> Value {
    let mut all = profile.as_object().cloned().unwrap_or_default();
    all.extend(own.as_object().cloned().unwrap_or_default());
    all.into()
}

impl Workbench {
    /// Keep what an extension does with terminals until the other computer has
    /// told its shells. Nothing comes back if it has to wait.
    pub(in crate::workbench) fn terminal_in_turn(
        &mut self,
        event: TerminalEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<TerminalEvent> {
        let starts = matches!(&event.action, Action::Open { config } if !config.custom);
        let later = &mut self.terminals.later.0;
        if !later.is_empty() {
            later.push(event);
            return None;
        }
        if !starts || !self.waits_for_shells() {
            return Some(event);
        }
        self.terminals.later.0.push(event);
        if !self.shells_first(w, cx, Self::terminals_now) {
            self.terminals_now(w, cx);
        }
        None
    }

    /// The shells are known, or nobody will tell them any more. Then each
    /// extension hears that its terminal has ended.
    pub(in crate::workbench) fn terminals_now(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for event in std::mem::take(&mut self.terminals.later.0) {
            if let Err(error) = self.terminal_event(event, w, cx) {
                self.message("error", format!("{error:#}"), cx);
            }
        }
    }

    pub(super) fn launch_there(
        &self,
        config: &mut Launch,
        past: Option<Past>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Entity<Terminal>> {
        ensure!(self.is_trusted(), "You don't trust this folder.");
        let root = self.workspace.project.shell_folder(0);
        let root = root.context("Folder unavailable.")?;
        let start = folder(&root.path, &config.cwd)?;
        config.cwd.clone_from(&start);
        let env = json!(config.env);
        let shell = match &config.shell {
            Some(path) => Program {
                name: None,
                path: Some(path.to_string_lossy().into_owned()),
                // Programs of Windows can split their line themselves.
                args: match &config.args[..] {
                    [line] if config.line => json!(line),
                    args => json!(args),
                },
                env,
            },
            None => {
                let (_, face, usual) = self.resolve_there(&root.path, None)?;
                config.icon = config.icon.take().or(face.icon);
                config.color = config.color.take().or(face.color);
                let env = joined(&usual.env, env);
                Program { env, ..usual }
            }
        };
        let mut start = self.start_there(&root, Some(&start), shell)?;
        let order = &mut start.order;
        order.secret = config.secret.clone().unwrap_or_default();
        order.scripts &= !config.task;
        if config.strict {
            order.only_own();
        }
        start.message = config.message.clone();
        (start.again, start.task) = (false, config.task);
        let terminal = Terminal::open_there(&start, past, w, cx);
        terminal.read(cx).enable_data_events(config.data_events);
        Ok(terminal)
    }

    /// The program runs now. Only then the other computer tells its number.
    pub(super) fn terminal_began(&mut self, id: Id, cx: &gpui::App) {
        match id {
            Id::Shell(_) => return self.introduce_shell(id, cx),
            Id::Debug(id) => return self.debugged_began(id, cx),
            Id::Extension(_) => {}
        }
        let Some(pane) = self.terminals.panes.get(&id) else {
            return;
        };
        let term = pane.terminal.read(cx);
        let data = json!({
            "pid": term.number(), "shell": term.shell().name(),
            "integrated": term.secret().is_some(),
        });
        self.tell_terminal(id, "pid", data);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_extension_names_a_folder_over_there() {
        let root = remote::path("test+box", "/work").unwrap();
        let there =
            |cwd: &str| Some(remote::there(&folder(&root, Path::new(cwd)).ok()?)?.to_owned());
        assert_eq!(there("").as_deref(), Some("/work"));
        assert_eq!(there("sub").as_deref(), Some("/work/sub"));
        assert_eq!(there("/tmp").as_deref(), Some("/tmp"));
        assert_eq!(
            there("vscode-remote://test%2Bbox/a%20b").as_deref(),
            Some("/a b")
        );
        assert_eq!(there("vscode-remote://test%2Bother/tmp"), None);
    }

    #[test]
    fn the_variables_of_an_extension_win() {
        let profile = json!({"A": "1", "B": "1"});
        let all = joined(&profile, json!({"B": null, "C": "2"}));
        assert_eq!(all, json!({"A": "1", "B": null, "C": "2"}));
        assert_eq!(joined(&Value::Null, json!({})), json!({}));
    }
}
