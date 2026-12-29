//! What a window with a folder of another computer says in place of the views
//! that would use this one.
use super::*;
use crate::remote;

/// Where a window is, at the left end of its status bar.
pub(super) struct PlaceNote {
    pub text: String,
    /// The extension host has the one for a folder of an extension.
    pub tip: Option<String>,
    pub busy: bool,
    pub lost: bool,
}

/// How long a name can be there.
const LONGEST: usize = 40;

fn shortened(name: &str) -> String {
    match name.chars().count() > LONGEST {
        true => name.chars().take(LONGEST).chain(['…']).collect(),
        false => name.into(),
    }
}

impl Workbench {
    pub(super) fn place_note(&self) -> Option<PlaceNote> {
        use distant::Reach;
        let Some(authority) = self.authority() else {
            let name = remote::provided::host(&self.workspace.root)?;
            return Some(PlaceNote {
                text: shortened(&name),
                tip: None,
                busy: false,
                lost: false,
            });
        };
        let name = remote::place(authority);
        let short = shortened(&name);
        let reach = self.distant.reach();
        let (text, tip) = match reach {
            Reach::Opening => (
                say("Opening Remote...").into(),
                say("Opening Remote...").into(),
            ),
            Reach::Here => (short, format!("Editing on {name}")),
            Reach::Again => (
                phrase(&format!("Reconnecting to {short}...")).into_owned(),
                String::new(),
            ),
            Reach::Lost => (
                phrase(&format!("Disconnected from {short}")).into_owned(),
                String::new(),
            ),
        };
        Some(PlaceNote {
            tip: Some(if tip.is_empty() { text.clone() } else { tip }),
            text,
            busy: matches!(reach, Reach::Opening | Reach::Again),
            lost: reach == Reach::Lost,
        })
    }

    /// Explorer, as long as nothing of the folder has come.
    pub(super) fn way_note(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.is_virtual() {
            return self.fault_note();
        }
        let reach = self.distant.reach();
        let note = self.place_note()?;
        if reach == distant::Reach::Here || !self.workspace.rows().is_empty() {
            return None;
        }
        let retry = (reach == distant::Reach::Lost)
            .then(|| button(distant::menu::RETRY, "Retry", cx).w_full());
        Some(
            col()
                .mx(px(14.))
                .my(px(8.))
                .gap(px(10.))
                .text_size(px(12.))
                .child(note.text)
                .children(retry),
        )
    }

    /// Why nobody can read the only folder, as the extension says it.
    fn fault_note(&self) -> Option<Div> {
        if self.workspace.project.multi() || !self.workspace.rows().is_empty() {
            return None;
        }
        let fault = remote::known::fault(&self.workspace.root)?;
        Some(col().mx(px(14.)).my(px(8.)).text_size(px(12.)).child(fault))
    }

    /// The title of a view that has to wait for a later version.
    pub(super) fn waits_there(&self, side: Sidebar) -> Option<&'static str> {
        if !self.is_off_disk() {
            return None;
        }
        Some(match side {
            _ if !self.is_virtual() => return None,
            // Extensions can have changes of their own there.
            Sidebar::Git if self.scm.entries.is_empty() => "SOURCE CONTROL",
            _ => return None,
        })
    }

    /// The same for a tab of the panel.
    pub(in crate::workbench) fn tab_waits_there(&self, tab: Bottom) -> bool {
        let runs = match tab {
            // There can be shells of this computer, and terminals of extensions.
            Bottom::Terminal => self.active_terminal().is_none(),
            Bottom::Ports => true,
            _ => false,
        };
        runs && self.is_virtual()
    }

    pub(super) fn not_there(&self, cx: &Context<Self>) -> Div {
        col()
            .flex_1()
            .min_h_0()
            .px(px(18.))
            .py(px(8.))
            .text_size(px(12.))
            .text_color(rgb(theme::palette(cx).dim))
            .child(say(self.not_yet()))
    }
}
