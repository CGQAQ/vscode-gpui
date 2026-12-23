//! Letters typed into a list go to the row whose name starts with them.
use gpui::KeyDownEvent;
use std::time::{Duration, Instant};

/// Letters typed one after another within this time belong together.
const TOGETHER: Duration = Duration::from_millis(800);

#[derive(Default)]
pub(super) struct TypeAhead(Option<(String, Instant)>);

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
        let (typed, at) = self.0.as_ref()?;
        (at.elapsed() < TOGETHER).then_some(typed)
    }

    /// A space belongs to a name only after another letter.
    pub fn started(&self) -> bool {
        self.recent().is_some()
    }

    /// The row to go to, or `None` for a key that is not a letter.
    pub fn go(
        &mut self,
        event: &KeyDownEvent,
        names: &[String],
        current: Option<usize>,
    ) -> Option<Option<usize>> {
        let mods = event.keystroke.modifiers;
        let letters = event.keystroke.key_char.as_deref()?;
        if letters.chars().any(char::is_control) || mods.control || mods.platform || mods.alt {
            return None;
        }
        let typed = format!("{}{letters}", self.recent().unwrap_or_default());
        let row = find(names, current, &typed);
        self.0 = Some((typed, Instant::now()));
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
        assert_eq!(typed.go(&press("m"), &names, None), Some(Some(0)));
        assert_eq!(typed.go(&press("a"), &names, Some(0)), Some(Some(0)));
        assert_eq!(typed.go(&press("p"), &names, Some(0)), Some(Some(1)));
        assert!(typed.started());
        assert_eq!(typed.go(&press("\n"), &names, Some(0)), None);
        let mut copy = press("c");
        copy.keystroke.modifiers.control = true;
        assert_eq!(typed.go(&copy, &names, Some(0)), None);
    }
}
