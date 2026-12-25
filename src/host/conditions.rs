//! What is left of a condition in `when` of an extension. The extension host
//! knows the rest, see `host/src/open-conditions.mjs`. The app writes the
//! conditions of its own menus in the same words.
use regex::{Regex, RegexBuilder};
use serde::Deserialize;
use std::borrow::Cow;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Condition {
    Is(String),
    Not(String),
    Equal(String, String),
    Unequal(String, String),
    Like(Pattern),
    Unlike(Pattern),
    Above(String, f64),
    AtLeast(String, f64),
    Below(String, f64),
    AtMost(String, f64),
    Among(String, Vec<String>),
    Outside(String, Vec<String>),
    All(Vec<Condition>),
    Any(Vec<Condition>),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(from = "(String, String, String)")]
pub struct Pattern {
    name: String,
    /// Nothing if it needs what this kind of pattern can't do.
    regex: Option<Regex>,
}

impl From<(String, String, String)> for Pattern {
    fn from((name, source, flags): (String, String, String)) -> Self {
        let regex = RegexBuilder::new(&source.replace("\\/", "/"))
            .case_insensitive(flags.contains('i'))
            .multi_line(flags.contains('m'))
            .dot_matches_new_line(flags.contains('s'))
            .build()
            .ok();
        Self { name, regex }
    }
}

impl Condition {
    /// Reads a condition as VS Code writes it, without `in`.
    pub fn parse(text: &str) -> Option<Self> {
        let mut rest = text;
        let all = Self::either(&mut rest)?;
        rest.trim().is_empty().then_some(all)
    }

    fn either(rest: &mut &str) -> Option<Self> {
        let mut parts = vec![Self::both(rest)?];
        while taken(rest, "||") {
            parts.push(Self::both(rest)?);
        }
        only(parts, Self::Any)
    }

    fn both(rest: &mut &str) -> Option<Self> {
        let mut parts = vec![Self::one(rest)?];
        while taken(rest, "&&") {
            parts.push(Self::one(rest)?);
        }
        only(parts, Self::All)
    }

    fn one(rest: &mut &str) -> Option<Self> {
        if taken(rest, "(") {
            let inner = Self::either(rest)?;
            return taken(rest, ")").then_some(inner);
        }
        if taken(rest, "!") {
            if taken(rest, "(") {
                let inner = Self::either(rest)?;
                return taken(rest, ")").then(|| inner.turned());
            }
            return Some(Self::Not(word(rest)?));
        }
        let name = word(rest)?;
        if taken(rest, "=~") {
            let text = rest.trim_start().strip_prefix('/')?;
            let mut before = ' ';
            let end = text.find(|letter| {
                let ends = letter == '/' && before != '\\';
                before = letter;
                ends
            })?;
            let after = &text[end + 1..];
            let flags = after.find(|letter: char| !letter.is_ascii_alphabetic());
            let (flags, after) = after.split_at(flags.unwrap_or(after.len()));
            *rest = after;
            let pattern = (name, text[..end].to_owned(), flags.to_owned());
            return Some(Self::Like(pattern.into()));
        }
        for (sign, make) in [
            ("==", Self::Equal as fn(String, String) -> Self),
            ("!=", Self::Unequal),
        ] {
            if taken(rest, sign) {
                return Some(make(name, word(rest)?));
            }
        }
        for (sign, make) in [
            (">=", Self::AtLeast as fn(String, f64) -> Self),
            ("<=", Self::AtMost),
            (">", Self::Above),
            ("<", Self::Below),
        ] {
            if taken(rest, sign) {
                return Some(make(name, word(rest)?.parse().ok()?));
            }
        }
        Some(Self::Is(name))
    }

    /// Holds where this one doesn't.
    fn turned(self) -> Self {
        let all = |parts: Vec<Self>| parts.into_iter().map(Self::turned).collect();
        match self {
            Self::Is(name) => Self::Not(name),
            Self::Not(name) => Self::Is(name),
            Self::Equal(name, wanted) => Self::Unequal(name, wanted),
            Self::Unequal(name, wanted) => Self::Equal(name, wanted),
            Self::Like(pattern) => Self::Unlike(pattern),
            Self::Unlike(pattern) => Self::Like(pattern),
            Self::Above(name, limit) => Self::AtMost(name, limit),
            Self::AtMost(name, limit) => Self::Above(name, limit),
            Self::AtLeast(name, limit) => Self::Below(name, limit),
            Self::Below(name, limit) => Self::AtLeast(name, limit),
            Self::Among(name, list) => Self::Outside(name, list),
            Self::Outside(name, list) => Self::Among(name, list),
            Self::All(parts) => Self::Any(all(parts)),
            Self::Any(parts) => Self::All(all(parts)),
        }
    }

    /// All names that it asks for.
    #[cfg(any(test, feature = "smoke"))]
    pub fn names(&self) -> Vec<&str> {
        match self {
            Self::All(parts) | Self::Any(parts) => parts.iter().flat_map(Self::names).collect(),
            Self::Like(pattern) | Self::Unlike(pattern) => vec![&pattern.name],
            Self::Is(name)
            | Self::Not(name)
            | Self::Equal(name, _)
            | Self::Unequal(name, _)
            | Self::Above(name, _)
            | Self::AtLeast(name, _)
            | Self::Below(name, _)
            | Self::AtMost(name, _)
            | Self::Among(name, _)
            | Self::Outside(name, _) => vec![name],
        }
    }

    /// `value` gives what a name stands for, and nothing if it is unknown.
    pub fn holds<'a>(&self, value: &impl Fn(&str) -> Option<Cow<'a, str>>) -> bool {
        let is = |name: &str| {
            value(name).is_some_and(|value| !matches!(value.as_ref(), "" | "false" | "0"))
        };
        let text = |name: &str| value(name).unwrap_or_default();
        let number = |name: &str| text(name).trim().parse().unwrap_or(f64::NAN);
        let like = |pattern: &Pattern| {
            let regex = pattern.regex.as_ref();
            regex.is_some_and(|regex| regex.is_match(&text(&pattern.name)))
        };
        let among = |name: &str, list: &[String]| list.iter().any(|item| *item == text(name));
        match self {
            Self::Is(name) => is(name),
            Self::Not(name) => !is(name),
            Self::Equal(name, wanted) => text(name) == wanted.as_str(),
            Self::Unequal(name, wanted) => text(name) != wanted.as_str(),
            Self::Like(pattern) => like(pattern),
            Self::Unlike(pattern) => !like(pattern),
            Self::Above(name, limit) => number(name) > *limit,
            Self::AtLeast(name, limit) => number(name) >= *limit,
            Self::Below(name, limit) => number(name) < *limit,
            Self::AtMost(name, limit) => number(name) <= *limit,
            Self::Among(name, list) => among(name, list),
            Self::Outside(name, list) => !among(name, list),
            Self::All(parts) => parts.iter().all(|part| part.holds(value)),
            Self::Any(parts) => parts.iter().any(|part| part.holds(value)),
        }
    }
}

fn only(mut parts: Vec<Condition>, join: fn(Vec<Condition>) -> Condition) -> Option<Condition> {
    match parts.len() {
        1 => parts.pop(),
        _ => Some(join(parts)),
    }
}

/// Goes on behind this sign, if it comes next.
fn taken(rest: &mut &str, sign: &str) -> bool {
    let after = rest.trim_start().strip_prefix(sign);
    if let Some(after) = after {
        *rest = after;
    }
    after.is_some()
}

/// A name, or a value with or without quotes.
fn word(rest: &mut &str) -> Option<String> {
    let text = rest.trim_start();
    if let Some(quoted) = text.strip_prefix('\'') {
        let (value, after) = quoted.split_once('\'')?;
        *rest = after;
        return Some(value.to_owned());
    }
    let ends = |letter: char| letter.is_whitespace() || "()!=<>&|".contains(letter);
    let (value, after) = text.split_at(text.find(ends).unwrap_or(text.len()));
    *rest = after;
    (!value.is_empty()).then(|| value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn holds(condition: Value) -> bool {
        let condition: Condition = serde_json::from_value(condition).unwrap();
        condition.holds(&|name| {
            let value = match name {
                "shown" => "true",
                "hidden" => "false",
                "count" => "3",
                "none" => "0",
                "view" => "scm.Main",
                _ => return None,
            };
            Some(value.into())
        })
    }

    #[test]
    fn names_have_the_values_of_the_window() {
        for yes in [
            json!({"is":"shown"}),
            json!({"not":"hidden"}),
            json!({"not":"unknown"}),
            json!({"not":"none"}),
            json!({"equal":["count","3"]}),
            json!({"unequal":["unknown","3"]}),
            json!({"like":["view","^SCM\\.","i"]}),
            json!({"unlike":["view","^SCM\\.",""]}),
            json!({"unlike":["view","(?<!a)b",""]}),
            json!({"above":["count",2]}),
            json!({"atMost":["count",3]}),
            json!({"among":["view",["a","scm.Main"]]}),
            json!({"outside":["unknown",["a"]]}),
            json!({"all":[{"is":"shown"},{"any":[{"is":"hidden"},{"is":"count"}]}]}),
        ] {
            assert!(holds(yes.clone()), "{yes}");
        }
        for no in [
            json!({"is":"unknown"}),
            json!({"is":"none"}),
            json!({"below":["unknown",4]}),
            json!({"atLeast":["count",4]}),
            json!({"like":["view","(?<!a)M",""]}),
            json!({"all":[{"is":"shown"},{"is":"hidden"}]}),
        ] {
            assert!(!holds(no.clone()), "{no}");
        }
    }

    #[test]
    fn texts_are_read_as_in_vs_code() {
        let holds = |text: &str| {
            let condition = Condition::parse(text).unwrap_or_else(|| panic!("{text}"));
            condition.holds(&|name| {
                let value = match name {
                    "shown" | "a.b-c" => "true",
                    "hidden" => "false",
                    "count" => "3",
                    "file" => "Page.HTML",
                    _ => return None,
                };
                Some(value.into())
            })
        };
        for yes in [
            "shown",
            "!hidden && a.b-c",
            "hidden || shown && count == 3",
            "(hidden || shown) && !unknown",
            "count != '4' && count > 2 && count<=3",
            "file =~ /\\.(?:html?|a\\/b)$/i && shown",
            "unknown == ''",
            "!(file =~ /css$/) && !(hidden || count > 3)",
            "!(shown && hidden)",
        ] {
            assert!(holds(yes), "{yes}");
        }
        for no in [
            "hidden",
            "shown && (hidden || unknown)",
            "file =~ /html$/ || hidden",
            "count >= 4",
            "!(file =~ /html$/i)",
            "!(hidden || shown)",
        ] {
            assert!(!holds(no), "{no}");
        }
        for broken in [
            "",
            "shown &&",
            "(shown",
            "!(shown",
            "shown hidden",
            "a =~ b",
            "a < b",
        ] {
            assert!(Condition::parse(broken).is_none(), "{broken}");
        }
        let both = Condition::parse("a && (b =~ /c/ || !d)").unwrap();
        assert_eq!(both.names(), ["a", "b", "d"]);
    }
}
