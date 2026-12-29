//! The menu beside the button for new terminals: another place, or another
//! profile, for the next one.
use super::*;
use crate::workbench::menus::rows::RowMenu;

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
    /// One of an extension.
    Offered {
        id: String,
        owner: String,
        editor: bool,
        split: bool,
    },
}

/// These stand above the other profiles.
fn is_agent(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("copilot") || name.contains("claude")
}

/// The extensions of agents have their terminals there as well.
fn is_of_agent(offer: &host::terminals::Offer) -> bool {
    let owner = offer.owner.to_lowercase();
    owner == "github.copilot-chat" || owner == "anthropic.claude-code" || is_agent(&offer.label)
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
    pub(in crate::workbench) fn new_terminal_menu(
        &self,
        editor: bool,
        w: &Window,
        cx: &gpui::App,
    ) -> NativeMenu {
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
        let own = self.shell_offers().into_iter().map(|(name, usual)| {
            let title = title(name.as_deref().unwrap_or(profiles::SYSTEM), usual);
            let start = |split| NewShell::Of {
                profile: name.clone(),
                editor,
                split,
            };
            let is_agent = name.as_deref().is_some_and(is_agent);
            (is_agent, title, [start(false), start(true)])
        });
        let usual = self.usual_offer();
        let offers = self.terminals.offers.iter();
        let offers = offers.filter(|_| self.offers_extension_shells());
        let offers = offers.map(|offer| {
            let is_usual = usual.as_ref().is_some_and(|usual| usual.id == offer.id);
            let start = |split| NewShell::Offered {
                id: offer.id.clone(),
                owner: offer.owner.clone(),
                editor,
                split,
            };
            let title = title(&offer.label, is_usual);
            (is_of_agent(offer), title, [start(false), start(true)])
        });
        let (agents, others): (Vec<_>, Vec<_>) =
            own.chain(offers).partition(|(is_agent, ..)| *is_agent);
        let parted = !agents.is_empty() && !others.is_empty();
        let count = agents.len();
        for (ix, (_, title, [start, split])) in agents.into_iter().chain(others).enumerate() {
            if parted && ix == count {
                menu = menu.separator();
            }
            menu = menu.menu(title.clone(), Box::new(start));
            splits = splits.menu(title, Box::new(split));
        }
        let menu = menu.submenu("Split Terminal with Profile", splits);
        let more = RowMenu::new("TerminalNewDropdownContext");
        self.row_items(more, w, cx).after(menu)
    }

    pub(in crate::workbench) fn start_offered(
        &mut self,
        action: &NewShell,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (NewShell::Of { editor, split, .. } | NewShell::Offered { editor, split, .. }) = action;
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
        match action {
            NewShell::Of { profile, .. } => {
                self.start_profile(profile.as_deref(), place, parent, w, cx);
            }
            NewShell::Offered { id, owner, .. } => {
                let offers = self.terminals.offers.iter();
                let same =
                    |offer: &&host::terminals::Offer| offer.id == *id && offer.owner == *owner;
                if let Some(offer) = offers.clone().find(same).cloned() {
                    self.start_offer(&offer, place, None, None, w, cx);
                }
            }
        }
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
        let mut offer = host::terminals::Offer {
            id: "chat".into(),
            label: "New Session".into(),
            owner: "Anthropic.claude-code".into(),
            icon: None,
            color: None,
        };
        assert!(is_of_agent(&offer));
        offer.owner = "test.tools".into();
        assert!(!is_of_agent(&offer));
    }
}
