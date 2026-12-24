//! Finds out whether an editor has another text than a copy of it, without
//! reading a long text again for each frame.
use super::*;
use gpui_kit::component::input::Rope;

/// What could have happened to the text of an editor without a report of the
/// edits. Any news from the editor can mean that, also when it only scrolls.
#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd)]
pub(super) enum Doubt {
    #[default]
    None,
    /// The editor could have got a whole new text.
    Whole,
    /// An input method could have changed a few letters.
    Any,
}

impl Doubt {
    /// Call this for each news of an editor.
    pub fn note(&mut self, editor: &EditorState) {
        let now = match editor.is_composing() {
            true => Self::Any,
            false => Self::Whole,
        };
        if *self < now {
            *self = now;
        }
    }

    /// Whether the text of an editor differs from this copy, which has all
    /// reported edits.
    pub fn is_right(self, text: &Rope, copy: &Rope) -> bool {
        match self {
            Self::None => false,
            // No part of a new text is at the same place in memory, because
            // the copy still has the old one.
            Self::Whole if text.len() == copy.len() => {
                let start = |text: &Rope| text.chunks().next().map(str::as_ptr);
                start(text) != start(copy) && !document::same_text(text, copy)
            }
            Self::Whole => true,
            Self::Any => !document::same_text(text, copy),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::component::input::RopeExt as _;

    #[test]
    fn a_new_text_and_composed_letters_are_found() {
        let copy = Rope::from("a line of text\n".repeat(2000));
        for doubt in [Doubt::None, Doubt::Whole, Doubt::Any] {
            assert!(!doubt.is_right(&copy.clone(), &copy));
        }
        // The same length, and another line at the end.
        let line = copy.len() - 15;
        let mut next = copy.clone();
        next.replace(line..copy.len(), "a line of code\n");
        assert!(Doubt::Any.is_right(&next, &copy));
        let next = Rope::from(next.to_string());
        assert!(Doubt::Whole.is_right(&next, &copy) && Doubt::Any.is_right(&next, &copy));
        // The same text once more.
        let next = Rope::from(copy.to_string());
        assert!(!Doubt::Whole.is_right(&next, &copy));
        assert!(Doubt::Whole.is_right(&Rope::from("short"), &copy));
        assert!(!Doubt::Whole.is_right(&Rope::new(), &Rope::new()));
    }
}
