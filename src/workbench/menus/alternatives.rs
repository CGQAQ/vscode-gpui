//! Buttons of extensions can have a second command. It runs while Alt is
//! held, or Shift when the pointer is on the button.
use super::*;
use gpui::{Modifiers, ModifiersChangedEvent};

const ALT: &str = if cfg!(target_os = "macos") {
    "⌥"
} else {
    "Alt"
};

impl MenuEntry {
    /// The second command, if it can run.
    pub(in crate::workbench) fn other(&self, mask: u32) -> Option<&MenuEntry> {
        self.alt.as_deref().filter(|alt| alt.enabled & mask != 0)
    }

    /// The text for the button. It names both commands.
    pub(in crate::workbench) fn hint(&self, mask: u32, shortcut: Option<&str>) -> String {
        let mut text = self.title.clone();
        if let Some(shortcut) = shortcut {
            text += &format!(" ({shortcut})");
        }
        if let Some(other) = self.other(mask) {
            text += &format!("\n[{ALT}] {}", other.title);
        }
        text
    }

    /// The entry with the icon that the button has now.
    pub(in crate::workbench) fn shown(&self, held: bool, mask: u32) -> &MenuEntry {
        self.other(mask)
            .filter(|other| held && other.icon.is_some())
            .unwrap_or(self)
    }
}

/// The two commands of a button. The first one is missing if it can't run.
#[derive(Clone)]
pub(in crate::workbench) struct Choice<T>(Option<T>, Option<T>);

impl<T> Choice<T> {
    pub fn new(item: &MenuEntry, mask: u32, command: impl Fn(&str) -> T) -> Self {
        let id = |item: &MenuEntry| item.id.as_deref().map(&command);
        let own = (item.enabled & mask != 0).then(|| id(item)).flatten();
        Self(own, item.other(mask).and_then(id))
    }

    pub fn only(command: Option<T>) -> Self {
        Self(command, None)
    }

    /// Whether a click runs something now.
    pub fn enabled(&self, held: bool) -> bool {
        self.0.is_some() || held && self.1.is_some()
    }

    /// What a click runs.
    pub fn pick(&self, held: Modifiers) -> Option<&T> {
        let Self(own, other) = self;
        let other = other.as_ref().filter(|_| held.alt || held.shift);
        other.or(own.as_ref())
    }
}

impl Workbench {
    /// Whether buttons show their second command.
    pub(in crate::workbench) fn alt_held(&self) -> bool {
        self.contributions.alt_held
    }

    pub(in crate::workbench) fn modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.hover_alt(event.modifiers.alt, cx);
        if self.contributions.alt_held != event.modifiers.alt {
            self.contributions.alt_held = event.modifiers.alt;
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(alt: u32) -> MenuEntry {
        serde_json::from_value(json!({
            "id":"side","title":"To the Side","icon":"\u{ea6d}","visible":1,"enabled":1,"group":"navigation",
            "alt":{"id":"here","title":"Here","visible":1,"enabled":alt,"group":""}
        }))
        .unwrap()
    }

    #[test]
    fn alt_and_shift_choose_the_second_command() {
        let pick = |entry: &MenuEntry, held| {
            let choice = Choice::new(entry, 1, str::to_owned);
            choice.pick(held).cloned()
        };
        let both = entry(1);
        assert_eq!(pick(&both, Modifiers::none()).unwrap(), "side");
        assert_eq!(pick(&both, Modifiers::alt()).unwrap(), "here");
        assert_eq!(pick(&both, Modifiers::shift()).unwrap(), "here");
        assert!(both.hint(1, Some("F1")).ends_with("] Here"));
        // It has no icon of its own.
        assert_eq!(both.shown(true, 1).title, "To the Side");
        let one = entry(2);
        assert_eq!(pick(&one, Modifiers::alt()).unwrap(), "side");
        assert_eq!(one.hint(1, Some("F1")), "To the Side (F1)");
        let mut other = entry(1);
        other.enabled = 0;
        let choice = Choice::new(&other, 1, str::to_owned);
        assert!(choice.enabled(true) && !choice.enabled(false));
        assert_eq!(pick(&other, Modifiers::none()), None);
        assert_eq!(pick(&other, Modifiers::alt()).unwrap(), "here");
    }
}
