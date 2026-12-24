//! The banner below the title bar of a window in Restricted Mode, and the
//! keys that work while it has the keyboard.
use super::{bar::Run, *};

pub(in crate::workbench) const SETTING: &str = "security.workspace.trust.banner";
pub(in crate::workbench) const SHOW: &str = "workbench.action.focusBanner";
const ITSELF: &str = "workbench.banner.focusBanner";
const NEXT: &str = "workbench.banner.focusNextAction";
const PREVIOUS: &str = "workbench.banner.focusPreviousAction";
pub(in crate::workbench) const HELP_PAGE: &str = "https://aka.ms/vscode-workspace-trust";

pub(in crate::workbench) const KEYS: [(&str, &str); 5] = [
    (NEXT, "right"),
    (NEXT, "down"),
    (PREVIOUS, "left"),
    (PREVIOUS, "up"),
    (ITSELF, "escape"),
];

pub(in crate::workbench) fn handles(id: &str) -> bool {
    id == SHOW || KEYS.iter().any(|(own, _)| *own == id)
}

/// Whether the setting lets a banner show that the user closed before.
fn wanted(setting: Option<&str>, closed: Closed) -> bool {
    match setting {
        Some("never") => false,
        Some("always") => !closed.now,
        _ => !closed.now && !closed.before,
    }
}

/// When the user closed the banner of this workspace.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Closed {
    pub now: bool,
    pub before: bool,
}

impl Workbench {
    pub(in crate::workbench) fn banner_shown(&self) -> bool {
        let setting = self.settings.user.get(SETTING).and_then(Value::as_str);
        !self.trust.trusted && wanted(setting, self.trust.banner)
    }

    pub(in crate::workbench) fn banner_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.banner_shown() {
            return;
        }
        let bar = &mut self.parts.banner;
        let focused = bar.focus.is_focused(w);
        match id {
            NEXT => bar.step(Step::Next),
            PREVIOUS => bar.step(Step::Previous),
            // Once more leaves the banner.
            ITSELF if focused && !bar.selected() => {
                self.focus_editor(w, cx);
                return cx.notify();
            }
            _ => bar.at = None,
        }
        w.focus(&self.parts.banner.focus, cx);
        cx.notify();
    }

    pub(in crate::workbench) fn banner_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stroke = &event.keystroke;
        if !self.parts.banner.focus.is_focused(w) || stroke.modifiers.modified() {
            return;
        }
        let key = stroke.key.as_str();
        if matches!(key, "enter" | "space") {
            cx.stop_propagation();
            if let Some(run) = self.parts.banner.action() {
                self.press(run, w, cx);
            }
        } else if let Some((id, _)) = KEYS.iter().find(|(_, keys)| *keys == key)
            && !self.takes_key(id, stroke, w, cx)
        {
            cx.stop_propagation();
            self.banner_command(id, w, cx);
        }
    }

    /// The links of the banner and its button, from left to right.
    pub(in crate::workbench) fn banner_items() -> [(&'static str, &'static str, Option<Run>); 3] {
        [
            (
                "banner-manage",
                "Manage",
                run(|app, w, cx| app.manage_trust(w, cx)),
            ),
            (
                "banner-help",
                "Learn More",
                run(|_, _, cx| crate::external::open(HELP_PAGE, cx)),
            ),
            (
                "banner-close",
                "Close Banner",
                run(|app, w, cx| {
                    app.trust.close_banner();
                    app.leave_banner(w, cx);
                }),
            ),
        ]
    }

    /// The keyboard must not stay in a banner that is gone.
    pub(in crate::workbench) fn leave_banner(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.parts.banner.at = None;
        if self.parts.banner.focus.is_focused(w) && !self.banner_shown() {
            self.focus_editor(w, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_banner_comes_back_only_if_the_setting_says_so() {
        let [new, now, before] = [(false, false), (true, true), (false, true)]
            .map(|(now, before)| Closed { now, before });
        for (setting, shown) in [
            (None, [true, false, false]),
            (Some("untilDismissed"), [true, false, false]),
            (Some("always"), [true, false, true]),
            (Some("never"), [false; 3]),
        ] {
            assert_eq!(
                [new, now, before].map(|closed| wanted(setting, closed)),
                shown
            );
        }
        assert!(KEYS.iter().all(|(id, _)| handles(id)) && handles(SHOW));
    }
}
