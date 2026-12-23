//! Give a replacement the upper and lower case of what it replaces.

fn upper(text: &str) -> bool {
    text.to_uppercase() == text
}

fn lower(text: &str) -> bool {
    text.to_lowercase() == text
}

fn first(text: &str, change: impl Fn(char) -> String) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => change(c) + chars.as_str(),
        None => String::new(),
    }
}

pub(super) fn preserve(found: &str, replacement: &str) -> String {
    let parts = |separator| {
        let both = found.contains(separator) && replacement.contains(separator);
        both && found.split(separator).count() == replacement.split(separator).count()
    };
    let join = |separator: char| {
        let pairs = found.split(separator).zip(replacement.split(separator));
        let parts: Vec<_> = pairs.map(|(found, part)| preserve(found, part)).collect();
        parts.join(&separator.to_string())
    };
    let Some(start) = found.chars().next() else {
        return replacement.to_owned();
    };
    match (parts('-'), parts('_')) {
        (true, false) => join('-'),
        (false, true) => join('_'),
        _ if upper(found) => replacement.to_uppercase(),
        _ if lower(found) => replacement.to_lowercase(),
        _ if start.is_uppercase() => first(replacement, |c| c.to_uppercase().collect()),
        _ if start.is_lowercase() => first(replacement, |c| c.to_lowercase().collect()),
        _ => replacement.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::preserve;

    // The examples come from the tests of Code OSS.
    #[test]
    fn replacements_follow_the_case_of_the_match() {
        for (found, replacement, expected) in [
            ("abc", "Hello", "hello"),
            ("ABC", "Hello", "HELLO"),
            ("Abc", "hello world", "Hello world"),
            ("aBC", "Hello World", "hello World"),
            ("Foo-Bar", "newfoo-newbar", "Newfoo-Newbar"),
            (
                "Foo-Bar-Abc",
                "newfoo-newbar-newabc",
                "Newfoo-Newbar-Newabc",
            ),
            ("Foo-Bar-abc", "newfoo-newbar", "Newfoo-newbar"),
            ("foo-Bar", "newfoo-newbar", "newfoo-Newbar"),
            ("foo-BAR", "newfoo-newbar", "newfoo-NEWBAR"),
            ("Foo_Bar", "newfoo_newbar", "Newfoo_Newbar"),
            ("Foo_Bar-Abc", "newfoo_newbar-abc", "Newfoo_newbar-abc"),
            ("foo_BAR", "newfoo_newbar", "newfoo_NEWBAR"),
            ("", "Any", "Any"),
            ("1", "Any", "ANY"),
        ] {
            assert_eq!(preserve(found, replacement), expected, "{found}");
        }
    }
}
