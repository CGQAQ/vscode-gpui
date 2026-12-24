//! What is left of a condition in `when` of an extension. The extension host
//! knows the rest, see `host/src/open-conditions.mjs`.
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
}
