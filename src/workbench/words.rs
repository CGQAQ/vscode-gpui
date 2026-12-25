//! Words that fit names, as in the searches of Code - OSS.

fn is_sign(letter: char) -> bool {
    letter.is_whitespace() || "()[]{}<>`'\"-/;:,.?!".contains(letter)
}

/// The text in lowercase and without accents, if it stays as long as it was.
pub(super) fn base(text: &str) -> String {
    let size = |text: &str| text.encode_utf16().count();
    let plain = icu_normalizer::DecomposingNormalizerBorrowed::new_nfd().normalize(text);
    let plain = plain.replace(|c| ('\u{300}'..='\u{36f}').contains(&c), "");
    let same = size(&plain) == size(text);
    let text = if same { plain.as_str() } else { text };
    text.to_lowercase()
}

/// Whether a word is somewhere in the name, from the start of one of its
/// words. Without `whole` it can go on at the start of any later word, so that
/// "gp" fits "git: pull". Both come from `base`.
pub(super) fn begins(word: &str, name: &str, whole: bool) -> bool {
    let name: Vec<_> = name.chars().collect();
    let same = |a: char, b: char| a == b || is_sign(a) && is_sign(b);
    let starts = |at: usize| at == 0 || is_sign(name[at]) || is_sign(name[at - 1]);
    // The places where the letters so far can end.
    let mut ends = vec![false; name.len() + 1];
    for (nth, letter) in word.chars().enumerate() {
        let mut next = vec![false; name.len() + 1];
        let mut jumps = nth == 0;
        for at in 0..name.len() {
            jumps |= !whole && ends[at];
            next[at + 1] = same(letter, name[at]) && (ends[at] || jumps && starts(at));
        }
        ends = next;
        if !ends.contains(&true) {
            return false;
        }
    }
    ends.contains(&true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_do_not_count() {
        for (text, wanted) in [
            ("Préféré", "prefere"),
            ("ÀB", "ab"),
            ("e\u{301}É", "e\u{301}é"),
        ] {
            assert_eq!(base(text), wanted, "{text}");
        }
    }

    #[test]
    fn a_word_begins_where_a_word_of_the_name_does() {
        let name = "git: pull (rebase)";
        for (word, whole, found) in [
            ("pul", true, true),
            ("ull", true, false),
            ("gp", true, false),
            ("gp", false, true),
            ("g:pr", false, true),
            ("gpl", false, false),
            ("", true, false),
        ] {
            assert_eq!(begins(word, name, whole), found, "{word}");
        }
    }
}
