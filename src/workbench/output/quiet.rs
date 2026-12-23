//! An extension can ask for its channel while Output is closed. The status bar
//! can offer it then instead of opening the panel.
use super::*;

const SETTING: &str = "workbench.view.showQuietly";

impl Workbench {
    /// An extension shows its channel.
    pub(super) fn reveal_output(
        &mut self,
        id: String,
        preserve: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.bottom_visible && self.bottom == Bottom::Output;
        let views = self.settings.get(SETTING, "");
        if open || views["workbench.panel.output"] != true {
            return self.choose_output(Some(id), preserve, w, cx);
        }
        if self.channels.listed(&id).is_some() {
            self.channels.quiet = Some(id);
            cx.notify();
        }
    }

    /// The channel that waits in the status bar, with its name.
    pub(in crate::workbench) fn quiet_output(&self) -> Option<(&String, &str)> {
        let id = self.channels.quiet.as_ref()?;
        Some((id, &self.channels.listed(id)?.label))
    }
}
