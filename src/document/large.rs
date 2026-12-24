//! Texts that are too long for what reads all of a text again and again.

/// No text editor opens more than this. Extensions hear about all other texts.
pub const MOST: usize = 50 * 1024 * 1024;
const CHARACTERS: usize = 20 * 1024 * 1024;
const LINES: usize = 300_000;

/// The same limits as in VS Code.
pub fn is_large(text: &str) -> bool {
    let long = text.len() > CHARACTERS && super::units(text) > CHARACTERS;
    long || super::Lines::new(text).start(LINES).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_characters_or_lines_make_a_text_large() {
        assert!(!is_large(&"\n".repeat(LINES - 1)));
        assert!(is_large(&"\n".repeat(LINES)));
        assert!(!is_large(&"x".repeat(CHARACTERS)));
        assert!(is_large(&"x".repeat(CHARACTERS + 1)));
        // Letters count, not bytes.
        assert!(!is_large(&"é".repeat(CHARACTERS)));
    }
}
