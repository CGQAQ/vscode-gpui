//! The text of a message. Extensions can write links into it.
use regex::Regex;
use std::{ops::Range, sync::LazyLock};

/// Longer texts are cut.
const MOST: usize = 1000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Text {
    /// As it was given, which is what a copy of it has.
    pub raw: String,
    pub shown: String,
    /// Where the links are, and where they go.
    pub links: Vec<(Range<usize>, String)>,
}

fn one_line(raw: &str) -> String {
    let mut text: String = raw.chars().take(MOST).collect();
    if text.len() < raw.len() {
        text.push_str("...");
    }
    text.replace("\r\n", " ")
        .replace(['\r', '\n'], " ")
        .trim()
        .to_owned()
}

impl Text {
    pub fn plain(raw: impl Into<String>) -> Self {
        let raw = raw.into();
        Self {
            shown: one_line(&raw),
            raw,
            links: vec![],
        }
    }

    /// Reads `[label](target "title")`.
    pub fn linked(raw: impl Into<String>) -> Self {
        static LINK: LazyLock<Regex> = LazyLock::new(|| {
            let target = r"(?:https?://|command:|file:)[^)\s]+";
            let title = r#"(?: "[^"]+"| '[^']+')?"#;
            Regex::new(&format!(r"(?i)\[([^\]]+)\]\(({target}){title}\)")).unwrap()
        });
        let raw = raw.into();
        let text = one_line(&raw);
        let (mut shown, mut links, mut end) = (String::new(), vec![], 0);
        for found in LINK.captures_iter(&text) {
            let whole = found.get(0).unwrap();
            shown.push_str(&text[end..whole.start()]);
            let start = shown.len();
            shown.push_str(&found[1]);
            links.push((start..shown.len(), found[2].to_owned()));
            end = whole.end();
        }
        shown.push_str(&text[end..]);
        Self { raw, shown, links }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_of_extensions_leave_their_labels() {
        let text = Text::linked(
            "See [the docs](https://example.org/a \"Docs\") or\n[run it](command:a.b?%5B1%5D). [x](ftp://a)",
        );
        assert_eq!(text.shown, "See the docs or run it. [x](ftp://a)");
        let links: Vec<_> = (text.links.iter())
            .map(|(range, link)| (&text.shown[range.clone()], link.as_str()))
            .collect();
        assert_eq!(
            links,
            [
                ("the docs", "https://example.org/a"),
                ("run it", "command:a.b?%5B1%5D")
            ]
        );
        assert!(text.raw.contains('\n'));
    }

    #[test]
    fn messages_of_the_editor_stay_as_they_are() {
        let text = Text::plain("Could not open [a](https://b).\r\nTry again.");
        assert_eq!(text.shown, "Could not open [a](https://b). Try again.");
        assert!(text.links.is_empty());
    }

    #[test]
    fn long_messages_are_cut_but_copied_whole() {
        let raw = "ä".repeat(1200);
        let text = Text::plain(raw.clone());
        assert_eq!(text.shown.chars().count(), 1003);
        assert!(text.shown.ends_with("ä..."));
        assert_eq!(text.raw, raw);
    }
}
