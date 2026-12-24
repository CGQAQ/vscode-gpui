//! What the pages about extensions say in Restricted Mode.
use super::*;
use crate::workbench::gallery::commands::UNSUPPORTED;

impl Workbench {
    /// How many extensions wait for trust, above the list of all.
    pub(super) fn restricted_extensions(&self, cx: &mut Context<Self>) -> Option<Div> {
        let count = self.count_restricted();
        if count == 0 {
            return None;
        }
        let verb = if count == 1 { "is" } else { "are" };
        let text = format!(
            "{} {verb} off in Restricted Mode.",
            roles::counted(count, "extension")
        );
        let name = "Show Them";
        let list = div()
            .id("restricted-extensions")
            .link(name, cx)
            .text_color(rgb(theme::palette(cx).link))
            .cursor_pointer()
            .child(name)
            .on_click(cx.listener(|app, _, w, cx| {
                app.command(&Cmd(UNSUPPORTED), w, cx);
            }));
        let panel = col()
            .mx(px(14.))
            .my(px(8.))
            .gap(px(10.))
            .text_size(px(12.))
            .child(roles::said(text))
            .child(row().child(self.reachable("restricted-extensions", list, cx)))
            .child(button(
                "workbench.trust.manage",
                "Manage Workspace Trust…",
                cx,
            ));
        Some(panel)
    }

    /// Why nobody can install or use an extension.
    pub(super) fn refusal_note(&self, id: &str, cx: &gpui::App) -> Option<Div> {
        let reason = self.refusal(id)?;
        Some(remark("warn", reason, cx).max_w(px(640.)))
    }

    /// Why an extension is off, next to its buttons. A sentence below them
    /// says more about the first one.
    pub(super) fn short_reason(&self, id: &str) -> Option<String> {
        match self.refusal(id) {
            Some(_) => Some("Not Allowed".to_owned()),
            None => self.disabled_reason(id),
        }
    }

    /// Why an extension is off here, or what it can't do.
    pub(super) fn restriction_note(&self, id: &str, cx: &gpui::App) -> Option<Div> {
        let limits = self.restricted_limits(id)?;
        let level = if limits.off.is_some() { "warn" } else { "info" };
        Some(remark(level, limits.about(), cx).max_w(px(640.)))
    }
}
