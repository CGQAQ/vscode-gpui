//! The menu beside the button for new terminals: another place, or another
//! profile, for the next one.
use super::*;

#[cfg(feature = "smoke")]
#[path = "../smoke/terminal_menus.rs"]
pub(in crate::workbench) mod probe;

/// Start a shell with a profile.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) enum NewShell {
    /// The profile of the system has no name.
    Of {
        profile: Option<String>,
        editor: bool,
        split: bool,
    },
    /// One of an extension, which asks for the profile.
    FromExtension,
}

/// These stand above the other profiles.
fn is_agent(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("copilot") || name.contains("claude")
}

fn title(name: &str, usual: bool) -> String {
    let name: String = name.chars().filter(|ch| !ch.is_control()).collect();
    match usual {
        true => format!("{name} (Default)"),
        false => name,
    }
}

impl Workbench {
    /// `editor` tells whether the button is above an editor.
    pub(in crate::workbench) fn new_terminal_menu(&self, editor: bool) -> NativeMenu {
        let run = |id| Box::new(Cmd(id));
        let split = match editor {
            true => "workbench.action.terminal.split",
            false => "terminalSplitPanel",
        };
        let mut menu = NativeMenu::new()
            .menu("New Terminal", run("terminalNew"))
            .menu("New Terminal Window", run(auxiliary::NEW_TERMINAL))
            .menu("Split Terminal", run(split))
            .separator();
        let mut splits = NativeMenu::new();
        let (agents, others): (Vec<_>, Vec<_>) = (self.shell_offers().into_iter())
            .partition(|(name, _)| name.as_deref().is_some_and(is_agent));
        let parted = !agents.is_empty() && !others.is_empty();
        let count = agents.len();
        for (ix, (name, usual)) in agents.into_iter().chain(others).enumerate() {
            if parted && ix == count {
                menu = menu.separator();
            }
            let title = title(name.as_deref().unwrap_or(profiles::SYSTEM), usual);
            let start = |split| {
                Box::new(NewShell::Of {
                    profile: name.clone(),
                    editor,
                    split,
                })
            };
            menu = menu.menu(title.clone(), start(false));
            splits = splits.menu(title, start(true));
        }
        if self.offers_extension_shells() {
            menu = menu.menu(profiles::EXTENSIONS, Box::new(NewShell::FromExtension));
        }
        menu.submenu("Split Terminal with Profile", splits)
            .separator()
            .menu(
                "Configure Terminal Settings",
                run("workbench.action.terminal.openSettings"),
            )
            .menu("Select Default Profile", run(profiles::SELECT))
            .separator()
            .menu("Run Task...", run("runTask"))
            .menu("Configure Tasks...", run(tasks::CONFIGURE))
    }

    pub(in crate::workbench) fn start_offered(
        &mut self,
        action: &NewShell,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let NewShell::Of {
            profile,
            editor,
            split,
        } = action
        else {
            return self.choose_extension_shell(w, cx);
        };
        let parent = match editor {
            true => self.active_terminal_editor(),
            false => self.terminals.layout.selected,
        };
        let parent = parent.filter(|_| *split);
        let place = match (editor, split) {
            (true, true) => Destination::Editor(Some(-2)),
            (true, false) => Destination::Editor(Some(-1)),
            (false, _) => Destination::Panel(parent),
        };
        self.start_profile(profile.as_deref(), place, parent, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_stay_on_one_line_and_tell_the_usual_one() {
        assert_eq!(title("Git\nBash", false), "GitBash");
        assert_eq!(title("zsh", true), "zsh (Default)");
        assert!(is_agent("GitHub Copilot CLI") && is_agent("claude") && !is_agent("pwsh"));
    }
}
