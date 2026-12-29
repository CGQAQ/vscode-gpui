//! Who gets a key while a page has the keyboard. The page sees most of them
//! first, and the workbench has those that it didn't use. WebKit does that by
//! itself on macOS.
use gpui::{App, FocusHandle, Keystroke, WeakFocusHandle, Window};
use serde_json::Value;
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    time::Duration,
};

/// A page that says nothing for so long has not used the key.
pub(super) const PATIENCE: Duration = Duration::from_millis(200);

/// Tells from beside the page whether its scripts used a key.
const WATCH: &str = include_str!("keys.js");

/// The script calls `tell` with the number of the key, whether the event came
/// to its end, and whether the page prevented what the key does.
pub(super) fn watch(tell: &str) -> String {
    format!("{}({tell});\n", WATCH.trim_end())
}

pub(super) fn is_used(told: &Value, tab: bool) -> bool {
    told["came"] != true || tab && told["prevented"] == true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    /// It is for the page alone.
    Page,
    /// The page has it first.
    Offered,
    /// The page doesn't see it.
    Workbench,
}

/// What differs from page to page.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Kept {
    /// The page is an editor, and the workbench knows its changes.
    pub history: bool,
    /// The find widget of the page shows.
    pub finds: bool,
    /// It is a page of the web.
    pub tab: bool,
    /// Nothing in it could use a key.
    pub still: bool,
}

/// F1 to F24, whatever is held with them.
pub(super) fn number_of_function(key: &str) -> Option<u32> {
    let number = key.strip_prefix('f')?.parse().ok()?;
    (1..=24).contains(&number).then_some(number)
}

impl Kept {
    /// Pages edit text with these, whatever they mean elsewhere.
    fn edits(self, key: &Keystroke) -> bool {
        let held = key.modifiers;
        // AltGr writes signs.
        if held.control && held.alt && key.key_char.is_some() {
            return true;
        }
        if !held.control || held.alt || held.platform {
            return false;
        }
        match key.key.as_str() {
            "a" | "c" | "x" => !held.shift,
            "v" => true,
            "z" => !self.history,
            "y" => !self.history && !held.shift,
            "insert" | "backspace" | "delete" => true,
            "left" | "right" | "up" | "down" | "home" | "end" => true,
            _ => false,
        }
    }

    /// No page can keep these for itself, or nobody could leave it with the
    /// keyboard.
    fn leads_out(self, key: &Keystroke) -> bool {
        let held = key.modifiers;
        let name = key.key.as_str();
        if name == "f1" {
            return !held.modified();
        }
        let control = held.control && !held.alt && !held.platform;
        control
            && match name {
                "tab" => true,
                "w" => !held.shift,
                "p" => held.shift,
                "t" => held.shift || self.tab,
                _ => false,
            }
    }

    /// `chord` is that the keys before this one began a shortcut.
    pub fn way(self, key: &Keystroke, chord: bool) -> Way {
        let held = key.modifiers;
        let name = key.key.as_str();
        if chord || self.leads_out(key) {
            return Way::Workbench;
        }
        let escapes = name == "escape" && !held.modified();
        let commands = held.control || held.alt || held.platform;
        // Shift+F10 is for the menu of the page.
        let menu = name == "f10" && held.shift && !commands;
        let names = escapes || number_of_function(name).is_some() && !menu;
        if !commands && !names || self.edits(key) {
            return Way::Page;
        }
        let history = self.history && held.control && !held.alt && matches!(name, "z" | "y");
        if history || escapes && self.finds || self.still {
            return Way::Workbench;
        }
        Way::Offered
    }
}

type Ask = fn(&Window, &App) -> bool;

thread_local! {
    /// Pages that get their keys from the window.
    static PAGES: RefCell<Vec<(WeakFocusHandle, Weak<Cell<Kept>>)>> = const { RefCell::new(vec![]) };
    /// A page has left the key that comes now.
    static LEFT: Cell<bool> = const { Cell::new(false) };
    /// A shortcut had begun when the workbench saw the key.
    static BEGUN: Cell<bool> = const { Cell::new(false) };
    static CHORD: Cell<Ask> = const { Cell::new(|window, _| window.has_pending_keystrokes()) };
}

#[cfg(feature = "smoke")]
thread_local! {
    /// Most checks press a key only to get somewhere. The app and a drawn page
    /// get it at the same time then.
    pub static AT_ONCE: Cell<bool> = const { Cell::new(true) };
}

/// Whether nobody waits for what a page says about a key.
pub(super) fn is_at_once() -> bool {
    #[cfg(feature = "smoke")]
    return AT_ONCE.get();
    #[cfg(not(feature = "smoke"))]
    false
}

/// The workbench has shortcuts that GPUI doesn't know. `ask` tells whether one
/// has begun.
#[allow(dead_code)] // The standalone example has none.
pub fn follow_chords(ask: Ask) {
    CHORD.set(ask);
}

pub(super) fn in_chord(window: &Window, cx: &App) -> bool {
    CHORD.get()(window, cx)
}

/// The same for a page, which sees the key after the workbench. The shortcut
/// can be over by then.
#[cfg_attr(not(drawn_pages), allow(dead_code))]
pub(super) fn was_in_chord(window: &Window, cx: &App) -> bool {
    BEGUN.take() || in_chord(window, cx)
}

/// A page has a place in the window that gets its keys.
#[cfg_attr(not(drawn_pages), allow(dead_code))]
pub(super) fn place(focus: &FocusHandle, kept: &Rc<Cell<Kept>>) {
    PAGES.with_borrow_mut(|pages| {
        pages.retain(|(_, kept)| kept.strong_count() > 0);
        pages.push((focus.downgrade(), Rc::downgrade(kept)));
    });
}

/// Whether a page has to see this key before anyone runs something for it. It
/// comes again if the page doesn't use it.
#[allow(dead_code)] // The standalone example has no other keys.
pub fn page_comes_first(key: &Keystroke, window: &Window, cx: &App) -> bool {
    if LEFT.get() {
        return false;
    }
    let chord = in_chord(window, cx);
    BEGUN.set(chord);
    if is_at_once() {
        return false;
    }
    let Some(focus) = window.focused(cx) else {
        return false;
    };
    let kept = PAGES.with_borrow(|pages| {
        let page = pages.iter().find(|(place, _)| *place == focus)?;
        Some(page.1.upgrade()?.get())
    });
    kept.is_some_and(|kept| kept.way(key, chord) == Way::Offered)
}

/// Whether this key comes from a page that didn't use it.
#[cfg_attr(not(drawn_pages), allow(dead_code))]
pub(super) fn is_left() -> bool {
    LEFT.get()
}

/// Give the workbench a key that a page didn't use, or must not have.
pub(super) fn pass(key: Keystroke, window: &mut Window, cx: &mut App) {
    LEFT.set(true);
    window.dispatch_keystroke(key, cx);
    LEFT.set(false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    fn way(kept: Kept, key: &'static str) -> Way {
        kept.way(&Keystroke::parse(key).unwrap(), false)
    }

    #[test]
    fn pages_keep_the_keys_that_edit_text() {
        let page = Kept::default();
        let editor = Kept {
            history: true,
            ..page
        };
        for key in ["ctrl-c", "ctrl-v", "ctrl-shift-v", "ctrl-left", "ctrl-a"] {
            assert_eq!((way(page, key), way(editor, key)), (Way::Page, Way::Page));
        }
        for key in ["ctrl-z", "ctrl-shift-z", "ctrl-y"] {
            let ways = (way(page, key), way(editor, key));
            assert_eq!(ways, (Way::Page, Way::Workbench), "{key}");
        }
        for key in [
            "a",
            "shift-a",
            "enter",
            "tab",
            "left",
            "delete",
            "shift-f10",
        ] {
            assert_eq!(way(page, key), Way::Page, "{key}");
        }
        let mut sign = Keystroke::parse("ctrl-alt-q").unwrap();
        assert_eq!(page.way(&sign, false), Way::Offered);
        sign.key_char = Some("@".into());
        assert_eq!(page.way(&sign, false), Way::Page);
    }

    #[test]
    fn a_page_uses_a_key_if_it_says_so() {
        use serde_json::json;
        for (came, prevented, extension, tab) in [
            (true, false, false, false),
            (true, true, false, true),
            (false, false, true, true),
        ] {
            let told = json!({"came": came, "prevented": prevented});
            assert_eq!(
                (is_used(&told, false), is_used(&told, true)),
                (extension, tab)
            );
        }
    }

    #[test]
    fn pages_see_other_shortcuts_first() {
        let page = Kept::default();
        for key in [
            "ctrl-k",
            "ctrl-s",
            "ctrl-shift-c",
            "alt-left",
            "ctrl-alt-c",
            "f5",
            "shift-f5",
            "ctrl-f10",
            "escape",
            "ctrl-enter",
            "ctrl-p",
            "ctrl-t",
        ] {
            assert_eq!(way(page, key), Way::Offered, "{key}");
        }
        for key in [
            "ctrl-w",
            "ctrl-tab",
            "ctrl-shift-tab",
            "ctrl-shift-t",
            "ctrl-shift-p",
            "f1",
        ] {
            assert_eq!(way(page, key), Way::Workbench, "{key}");
        }
        let tab = Kept { tab: true, ..page };
        assert_eq!(way(tab, "ctrl-t"), Way::Workbench);
        let finds = Kept {
            finds: true,
            ..page
        };
        assert_eq!(way(finds, "escape"), Way::Workbench);
        let still = Kept {
            still: true,
            ..page
        };
        assert_eq!(way(still, "ctrl-f"), Way::Workbench);
        assert_eq!(way(still, "ctrl-c"), Way::Page);
        // The rest of a shortcut goes where it began.
        let next = Keystroke::parse("s").unwrap();
        assert_eq!(page.way(&next, true), Way::Workbench);
    }
}
