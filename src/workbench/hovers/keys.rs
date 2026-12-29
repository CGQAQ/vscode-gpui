//! The commands that work on hovers, their keys, and what conditions of key
//! bindings can ask.
use super::*;
use gpui::{Keystroke, OperatingSystem, point, px};

pub const SHOW: &str = "editor.action.showHover";
const DEFINITION: &str = "editor.action.showDefinitionPreviewHover";
const HIDE: &str = "editor.action.hideHover";
const MORE: &str = "editor.action.increaseHoverVerbosityLevel";
const LESS: &str = "editor.action.decreaseHoverVerbosityLevel";
pub(super) const NO_WARNING: &str = "editor.action.hideLongLineWarningHover";

/// How far a key scrolls a hover to the side.
const SIDE: f32 = 30.;

/// The keys while a hover has the keyboard.
pub(in crate::workbench) fn keys(
    os: OperatingSystem,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mac = os == OperatingSystem::Mac;
    let pick = move |on_mac, other| if mac { on_mac } else { other };
    [
        ("editor.action.scrollUpHover", "up"),
        ("editor.action.scrollDownHover", "down"),
        ("editor.action.scrollLeftHover", "left"),
        ("editor.action.scrollRightHover", "right"),
        ("editor.action.pageUpHover", "pageup"),
        ("editor.action.pageUpHover", "alt-up"),
        ("editor.action.pageDownHover", "pagedown"),
        ("editor.action.pageDownHover", "alt-down"),
        ("editor.action.goToTopHover", "home"),
        ("editor.action.goToTopHover", pick("cmd-up", "ctrl-up")),
        ("editor.action.goToBottomHover", "end"),
        (
            "editor.action.goToBottomHover",
            pick("cmd-down", "ctrl-down"),
        ),
    ]
    .into_iter()
}

/// Commands that mean nothing without a hover.
pub(in crate::workbench) fn card_only(id: &str) -> bool {
    matches!(
        id,
        "editor.action.scrollUpHover"
            | "editor.action.scrollDownHover"
            | "editor.action.scrollLeftHover"
            | "editor.action.scrollRightHover"
            | "editor.action.pageUpHover"
            | "editor.action.pageDownHover"
            | "editor.action.goToTopHover"
            | "editor.action.goToBottomHover"
            | MORE
            | LESS
    )
}

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, SHOW | DEFINITION | HIDE | NO_WARNING) || card_only(id)
}

#[derive(Clone, Copy, Debug, Default)]
pub(in crate::workbench) struct Context {
    pub visible: bool,
    pub focused: bool,
}

impl Context {
    pub fn get(self, key: &str) -> Option<&'static str> {
        let yes = match key {
            "editorHoverVisible" => self.visible,
            "editorHoverFocused" => self.focused,
            // The hover is a part of its editor.
            "editorFocus" if self.focused => true,
            _ => return None,
        };
        Some(if yes { "true" } else { "false" })
    }

    /// Whether a command does something now.
    pub fn allows(self, id: &str) -> bool {
        match id {
            MORE | LESS => self.visible,
            _ if card_only(id) => self.focused,
            _ => true,
        }
    }
}

fn command(key: &Keystroke, os: OperatingSystem) -> Option<&'static str> {
    let pressed = |keys: &str| {
        Keystroke::parse_with_os(keys, os)
            .is_ok_and(|other| other.key == key.key && other.modifiers == key.modifiers)
    };
    keys(os).find(|(_, keys)| pressed(keys)).map(|(id, _)| id)
}

impl Workbench {
    pub(in crate::workbench) fn hover_context(&self, w: &Window, cx: &App) -> Context {
        Context {
            visible: self.hovers.card.is_some(),
            focused: self.hovers.has_keyboard(w, cx),
        }
    }

    /// Keys of a hover with the keyboard. Every other key hides a hover, unless
    /// it starts a chord or belongs to a command for hovers.
    pub(in crate::workbench) fn hover_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        let hovers = &self.hovers;
        if hovers.card.is_none() && hovers.asked.is_none() {
            return false;
        }
        if hovers.has_keyboard(w, cx) {
            if w.has_pending_keystrokes() {
                return false;
            }
            if key.key == "escape" && !key.modifiers.modified() {
                self.hide_hover(cx);
                return true;
            }
            // The list in the hover of a debugger has its own keys.
            if self.values_focused(debug::values::Pane::Hover, w) {
                return false;
            }
            let id = command(key, cx.platform_info().os);
            return id.is_some_and(|id| {
                !self.takes_key(id, key, w, cx) && self.hover_command(id, &Value::Null, w, cx)
            });
        }
        let held = [
            "shift", "control", "ctrl", "alt", "platform", "cmd", "function", "fn",
        ];
        if held.contains(&key.key.as_str()) || self.binding_focus(w, cx) != 0 {
            return false;
        }
        let kept = hovers.kept;
        cx.defer_here(w, move |app, w, cx| {
            let chord = w.has_pending_keystrokes() || app.contributions.has_pending();
            let read = app.accessible.reads_hover();
            if app.hovers.kept == kept && !chord && !read {
                app.hide_hover(cx);
            }
        });
        false
    }

    /// Runs a command for hovers. Tells whether it is one.
    pub(in crate::workbench) fn hover_command(
        &mut self,
        id: &str,
        args: &Value,
        w: &mut Window,
        cx: &mut gpui::Context<Self>,
    ) -> bool {
        if !handles(id) {
            return false;
        }
        // Like every command with a condition, it does nothing without it.
        if !self.hover_context(w, cx).allows(id) {
            return true;
        }
        match id {
            SHOW => self.show_hover(args, false, cx),
            DEFINITION => self.show_hover(args, true, cx),
            HIDE => self.hide_hover(cx),
            NO_WARNING => {
                let key = "editor.hover.showLongLineWarning";
                let here = self.settings.workspace.get(key).is_some();
                if let Err(error) = self.write_preference(here, key, json!(false), cx) {
                    self.message("error", format!("Could not save settings. {error:#}"), cx);
                }
            }
            MORE | LESS => {
                self.hovers.kept += 1;
                let index = args["index"].as_u64().map(|index| index as usize);
                let card = self.hovers.card.as_ref();
                if let Some(key) = card.and_then(|card| card.adjustable(index, id == MORE)) {
                    self.adjust_hover(key, id == MORE);
                }
                self.hovers.wants_focus |= args["focus"] == true;
            }
            _ => self.scroll_hover(id, cx),
        }
        true
    }

    fn scroll_hover(&mut self, id: &str, cx: &mut gpui::Context<Self>) {
        let Some(card) = &self.hovers.card else {
            return;
        };
        let line = card.editor.read(cx).line_height().unwrap_or(px(18.));
        let page = card.scroll.bounds().size.height;
        let mut at = card.scroll.offset();
        let end = card.scroll.max_offset();
        match id {
            "editor.action.scrollUpHover" => at.y += line,
            "editor.action.scrollDownHover" => at.y -= line,
            "editor.action.scrollLeftHover" => at.x += px(SIDE),
            "editor.action.scrollRightHover" => at.x -= px(SIDE),
            "editor.action.pageUpHover" => at.y += page,
            "editor.action.pageDownHover" => at.y -= page,
            "editor.action.goToTopHover" => at.y = px(0.),
            _ => at.y = -end.y,
        }
        let at = point(at.x.clamp(-end.x, px(0.)), at.y.clamp(-end.y, px(0.)));
        card.scroll.set_offset(at);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_scroll_only_a_hover_with_the_keyboard() {
        let press = |keys: &str, os| command(&Keystroke::parse_with_os(keys, os).unwrap(), os);
        let windows = OperatingSystem::Windows;
        assert_eq!(press("up", windows), Some("editor.action.scrollUpHover"));
        assert_eq!(
            press("alt-down", windows),
            Some("editor.action.pageDownHover")
        );
        assert_eq!(
            press("ctrl-up", windows),
            Some("editor.action.goToTopHover")
        );
        assert_eq!(
            press("cmd-up", OperatingSystem::Mac),
            Some("editor.action.goToTopHover")
        );
        assert_eq!(press("shift-up", windows), None);
        assert_eq!(press("a", windows), None);
        for (id, keys) in keys(windows) {
            assert!(card_only(id), "{id}");
            assert!(Keystroke::parse_with_os(keys, windows).is_ok(), "{keys}");
        }
    }

    #[test]
    fn conditions_follow_the_hover() {
        let hidden = Context::default();
        let visible = Context {
            visible: true,
            ..hidden
        };
        let focused = Context {
            focused: true,
            ..visible
        };
        assert_eq!(hidden.get("editorHoverVisible"), Some("false"));
        assert_eq!(visible.get("editorHoverVisible"), Some("true"));
        assert_eq!(visible.get("editorHoverFocused"), Some("false"));
        assert_eq!(visible.get("editorFocus"), None);
        assert_eq!(focused.get("editorFocus"), Some("true"));
        assert!(hidden.allows(SHOW) && hidden.allows(HIDE));
        assert!(!hidden.allows(MORE) && visible.allows(MORE));
        assert!(!visible.allows("editor.action.pageUpHover"));
        assert!(focused.allows("editor.action.pageUpHover"));
    }
}
