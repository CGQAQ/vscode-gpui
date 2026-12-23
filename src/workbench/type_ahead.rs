//! Letters typed into a list go to the row whose name starts with them.
use gpui::KeyDownEvent;
use std::time::{Duration, Instant};

/// Letters typed one after another within this time belong together.
const TOGETHER: Duration = Duration::from_millis(800);

#[derive(Default)]
pub(super) struct TypeAhead {
    typed: Option<(String, Instant)>,
    /// The next letter counts even if letters usually do not.
    armed: bool,
}

fn find(names: &[String], current: Option<usize>, letters: &str) -> Option<usize> {
    let letters = letters.to_lowercase();
    let single = letters.chars().nth(1).is_none();
    // A single letter goes on. More letters may still fit the same row.
    let start = current.map_or(0, |ix| ix + usize::from(single));
    (0..names.len())
        .map(|offset| (start + offset) % names.len())
        .find(|ix| {
            let name = names[*ix].to_lowercase();
            name.starts_with(&letters) || !single && name.contains(&letters)
        })
}

impl TypeAhead {
    fn recent(&self) -> Option<&str> {
        let (typed, at) = self.typed.as_ref()?;
        (at.elapsed() < TOGETHER).then_some(typed)
    }

    pub fn arm(&mut self) {
        self.armed = true;
        self.typed = None;
    }

    /// A space belongs to a name only after another letter.
    pub fn started(&self) -> bool {
        self.recent().is_some()
    }

    /// The row to go to, or `None` for a key that is not a letter. Without
    /// `freely`, letters wait for a command.
    pub fn go(
        &mut self,
        event: &KeyDownEvent,
        names: &[String],
        current: Option<usize>,
        freely: bool,
    ) -> Option<Option<usize>> {
        let mods = event.keystroke.modifiers;
        let letters = event.keystroke.key_char.as_deref()?;
        if letters.chars().any(char::is_control) || mods.control || mods.platform || mods.alt {
            return None;
        }
        if !freely && !self.armed && !self.started() {
            return None;
        }
        self.armed = false;
        let typed = format!("{}{letters}", self.recent().unwrap_or_default());
        let row = find(names, current, &typed);
        self.typed = Some((typed, Instant::now()));
        Some(row)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_go_to_the_next_fitting_row() {
        let names = ["src/main", "sample.txt", "Same.txt", "main.rs"].map(String::from);
        assert_eq!(find(&names, None, "s"), Some(0));
        assert_eq!(find(&names, Some(0), "s"), Some(1));
        assert_eq!(find(&names, Some(2), "s"), Some(0));
        assert_eq!(find(&names, Some(1), "sam"), Some(1));
        assert_eq!(find(&names, Some(1), "same"), Some(2));
        assert_eq!(find(&names, None, "ma"), Some(0));
        assert_eq!(find(&names, None, "x"), None);
        assert_eq!(find(&[], None, "x"), None);
    }

    #[test]
    fn letters_typed_in_a_row_belong_together() {
        let names = ["main", "map", "my list"].map(String::from);
        let press = |letter: &str| KeyDownEvent {
            keystroke: gpui::Keystroke {
                key: letter.into(),
                key_char: Some(letter.into()),
                ..Default::default()
            },
            is_held: false,
            prefer_character_input: false,
        };
        let mut typed = TypeAhead::default();
        assert!(!typed.started());
        let mut go = |event, at, freely| typed.go(&event, &names, at, freely);
        assert_eq!(go(press("m"), None, true), Some(Some(0)));
        assert_eq!(go(press("a"), Some(0), true), Some(Some(0)));
        assert_eq!(go(press("p"), Some(0), true), Some(Some(1)));
        assert_eq!(go(press("\n"), Some(0), true), None);
        let mut copy = press("c");
        copy.keystroke.modifiers.control = true;
        assert_eq!(go(copy, Some(0), true), None);
        assert!(typed.started());
        // Letters wait for the command, and then belong together again.
        let mut typed = TypeAhead::default();
        assert_eq!(typed.go(&press("m"), &names, None, false), None);
        typed.arm();
        assert_eq!(typed.go(&press("m"), &names, None, false), Some(Some(0)));
        assert_eq!(typed.go(&press("y"), &names, None, false), Some(Some(2)));
    }
}
