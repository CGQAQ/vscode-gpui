//! Keys of pages in tabs, such as Keyboard Shortcuts. Each one has the
//! condition that VS Code gives it, which decides when the key is pressed.
use super::*;
use gpui::{App, KeyBinding, KeyBindingContextPredicate, Keystroke, OperatingSystem};
use menus::{shortcuts, user::Keys};

/// Around a page with such keys.
pub(super) const CONTEXT: &str = "PageKeys";

/// A key was pressed on a page.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(super) struct PageKey(&'static str);

pub(super) struct Entry {
    pub id: &'static str,
    key: &'static str,
    /// The key on macOS, if it is another one.
    mac: Option<&'static str>,
    pub when: &'static str,
}

impl Entry {
    pub const fn new(id: &'static str, key: &'static str, when: &'static str) -> Self {
        Self {
            id,
            key,
            mac: None,
            when,
        }
    }

    pub const fn on_mac(mut self, key: &'static str) -> Self {
        self.mac = Some(key);
        self
    }

    pub fn key(&self, os: OperatingSystem) -> &'static str {
        match self.mac {
            Some(key) if os == OperatingSystem::Mac => key,
            _ => self.key,
        }
    }
}

/// The first one that applies runs.
pub(super) fn all() -> impl Iterator<Item = &'static Entry> {
    shortcuts::KEYS
        .iter()
        .chain(settings::keys::KEYS)
        .chain(text_history::KEYS)
        .chain(view_parts::KEYS)
}

pub fn bind(cx: &mut App) {
    let os = cx.platform_info().os;
    let mut seen = std::collections::HashSet::new();
    for key in all().map(|entry| entry.key(os)) {
        if !seen.insert(key) {
            continue;
        }
        let strokes = menus::user::native_keys(key, os);
        // The keys of a text field win over those of the elements around it.
        for place in [CONTEXT.to_owned(), format!("{CONTEXT} > Input")] {
            let context = KeyBindingContextPredicate::parse(&place).unwrap();
            let action = Box::new(PageKey(key));
            let binding = KeyBinding::load(&strokes, action, Some(context.into()), false, None, cx);
            cx.bind_keys([binding.unwrap()]);
        }
    }
}

impl Workbench {
    fn command_of(
        &self,
        fits: impl Fn(&str) -> bool,
        w: &Window,
        cx: &App,
    ) -> Option<&'static str> {
        let os = cx.platform_info().os;
        let now = Keys::new(self, self.binding_focus(w, cx), w, cx);
        all()
            .map(|entry| (entry, entry.key(os)))
            .find(|(entry, key)| {
                fits(key) && now.allows(entry.when) && !self.is_removed(entry.id, key, w, cx)
            })
            .map(|(entry, _)| entry.id)
    }

    /// The key of a command, as menus write it.
    pub(super) fn page_label(&self, id: &str, cx: &App) -> String {
        let os = cx.platform_info().os;
        let key = all().find(|entry| entry.id == id);
        self.palette_shortcut(id, key.map_or("", |entry| entry.key(os)), cx)
    }

    pub(super) fn page_key(&mut self, pressed: &PageKey, w: &mut Window, cx: &mut Context<Self>) {
        match self.command_of(|key| key == pressed.0, w, cx) {
            Some(id) => self.command(&Cmd(id), w, cx),
            None => cx.propagate(),
        }
    }

    /// The one of these commands that a key runs now.
    pub(super) fn pressed_entry(
        &self,
        keys: &'static [Entry],
        key: &Keystroke,
        w: &Window,
        cx: &App,
    ) -> Option<&'static str> {
        let os = cx.platform_info().os;
        let is = |entry: &&Entry| {
            let wanted = menus::user::native_keys(entry.key(os), os);
            Keystroke::parse_with_os(&wanted, os)
                .is_ok_and(|wanted| wanted.key == key.key && wanted.modifiers == key.modifiers)
        };
        let mut found = keys.iter().filter(is).peekable();
        found.peek()?;
        let now = Keys::new(self, self.binding_focus(w, cx), w, cx);
        found
            .find(|entry| {
                now.allows(entry.when) && !self.is_removed(entry.id, entry.key(os), w, cx)
            })
            .map(|entry| entry.id)
    }

    /// The end of a chord that begins like one of an extension.
    pub(super) fn page_chord(
        &mut self,
        fits: impl Fn(&str) -> bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let on_page = matches!(
            self.tabs.get(self.active),
            Some(Tab::Shortcuts(_) | Tab::Settings(_))
        );
        let found = on_page.then(|| self.command_of(fits, w, cx)).flatten();
        if let Some(id) = found {
            self.command(&Cmd(id), w, cx);
        }
        found.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_and_condition_can_be_read() {
        for entry in all() {
            assert!(
                COMMANDS.iter().any(|(id, _, _)| *id == entry.id),
                "{}",
                entry.id
            );
            assert!(Keys::reads(entry.when), "{}", entry.when);
            for os in [OperatingSystem::Mac, OperatingSystem::Windows] {
                let strokes = menus::user::native_keys(entry.key(os), os);
                for key in strokes.split(' ') {
                    assert!(gpui::Keystroke::parse_with_os(key, os).is_ok(), "{key}");
                }
            }
        }
    }
}
