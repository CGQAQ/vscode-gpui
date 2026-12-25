//! A language's editing rules. Code OSS's own languages come with the app, so
//! they also work without an extension host. Extensions replace them by key.
use super::*;
use crate::pattern::Pattern;
use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::LazyLock};

static BUILTINS: LazyLock<BTreeMap<String, host::LanguageRules>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../host/src/language-rules.json"))
        .expect("valid built-in language rules")
});

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    None,
    Indent,
    Split,
    Outdent,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Action {
    pub kind: Kind,
    pub append: String,
    pub remove: usize,
}

impl Action {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            append: String::new(),
            remove: 0,
        }
    }
}

struct EnterRule {
    before: Pattern,
    after: Option<Pattern>,
    previous: Option<Pattern>,
    action: Action,
}

struct Indentation {
    increase: Pattern,
    decrease: Pattern,
    next: Option<Pattern>,
    ignore: Option<Pattern>,
}

#[derive(Default)]
pub(in crate::workbench) struct Rules {
    pub brackets: Vec<[String; 2]>,
    pub pairs: Vec<host::ClosingPair>,
    /// What may follow a new pair, if the language says so.
    pub before: Option<String>,
    pub surround: Vec<[String; 2]>,
    pub token: Option<regex::Regex>,
    word: Option<Pattern>,
    indentation: Option<Indentation>,
    enter: Vec<EnterRule>,
}

pub(in crate::workbench) fn pattern(source: &host::PatternSource) -> Option<Pattern> {
    match source {
        host::PatternSource::Plain(source) => Pattern::new(source, ""),
        host::PatternSource::Flags(source, flags) => Pattern::new(source, flags),
    }
}

/// Numbers, and everything between ordinary separators.
const WORD: &str = r#"(-?\d*\.\d\w*)|([^`~!@#$%^&*()\-=+\[{\]}\\|;:'",.<>/?\s]+)"#;

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// An extension's configuration in front of the one that comes with the app.
#[derive(Clone, Copy)]
struct Layers<'a>(
    Option<&'a host::LanguageRules>,
    Option<&'a host::LanguageRules>,
);

impl<'a> Layers<'a> {
    fn find<T>(self, key: impl Fn(&'a host::LanguageRules) -> Option<&'a T>) -> Option<&'a T> {
        self.0.and_then(&key).or_else(|| self.1.and_then(&key))
    }

    fn brackets(self) -> Vec<[String; 2]> {
        self.find(|r| r.brackets.as_ref())
            .cloned()
            .unwrap_or_else(|| {
                [["(", ")"], ["{", "}"], ["[", "]"]]
                    .map(|pair| pair.map(String::from))
                    .to_vec()
            })
    }

    fn pairs(self) -> Vec<host::ClosingPair> {
        let mut pairs = self.usual_pairs();
        pairs.extend(self.find(|r| r.doc.as_ref()).cloned());
        pairs
    }

    fn usual_pairs(self) -> Vec<host::ClosingPair> {
        if let Some(pairs) = self.find(|r| r.pairs.as_ref()) {
            return pairs.clone();
        }
        let pair = |open: &str, close: &str, not_in: &str| host::ClosingPair {
            open: open.into(),
            close: close.into(),
            not_in: not_in.into(),
            before: None,
        };
        if self.0.or(self.1).is_none() {
            // Nobody described this language, so expect ordinary brackets.
            return [("(", ")"), ("{", "}"), ("[", "]"), ("\"", "\""), ("'", "'")]
                .map(|(open, close)| pair(open, close, "string comment"))
                .to_vec();
        }
        self.brackets()
            .iter()
            .map(|[open, close]| pair(open, close, ""))
            .collect()
    }
}

impl Rules {
    fn new(layers: Layers) -> Self {
        let brackets = layers.brackets();
        let pairs = layers.pairs();
        let surround = layers
            .find(|r| r.surround.as_ref())
            .cloned()
            .unwrap_or_else(|| {
                pairs
                    .iter()
                    .map(|pair| [pair.open.clone(), pair.close.clone()])
                    .collect()
            });
        let indentation = layers.find(|r| r.indent.as_ref()).and_then(|source| {
            Some(Indentation {
                increase: pattern(&source.increase)?,
                decrease: pattern(&source.decrease)?,
                next: source.next.as_ref().and_then(pattern),
                ignore: source.ignore.as_ref().and_then(pattern),
            })
        });
        // A rule with a condition that cannot be checked must not always apply.
        let enter = layers
            .find(|r| r.enter.as_ref())
            .into_iter()
            .flatten()
            .filter_map(|rule| {
                let optional = |source: &Option<host::PatternSource>| match source {
                    Some(source) => pattern(source).map(Some),
                    None => Some(None),
                };
                Some(EnterRule {
                    before: pattern(&rule.before)?,
                    after: optional(&rule.after)?,
                    previous: optional(&rule.previous)?,
                    action: Action {
                        kind: match rule.action.as_str() {
                            "indent" => Kind::Indent,
                            "indentOutdent" => Kind::Split,
                            "outdent" => Kind::Outdent,
                            _ => Kind::None,
                        },
                        append: rule.append.clone().unwrap_or_default(),
                        remove: rule.remove,
                    },
                })
            })
            .collect();
        let word = layers.find(|r| r.word.as_ref()).and_then(pattern);
        let word = word.or_else(|| Pattern::new(WORD, ""));
        let mut tokens = brackets.iter().flatten().collect::<Vec<_>>();
        tokens.sort_by_key(|token| std::cmp::Reverse(token.len()));
        let tokens = tokens
            .into_iter()
            .map(|token| {
                let escaped = regex::escape(token);
                if token.chars().all(is_word) {
                    format!(r"\b{escaped}\b")
                } else {
                    escaped
                }
            })
            .collect::<Vec<_>>();
        Self {
            token: (!tokens.is_empty())
                .then(|| regex::Regex::new(&format!("(?i){}", tokens.join("|"))).ok())
                .flatten(),
            brackets,
            pairs,
            before: layers.find(|r| r.before.as_ref()).cloned(),
            surround,
            word,
            indentation,
            enter,
        }
    }

    /// The word that a column of a line touches, both in UTF-16 units.
    pub(in crate::workbench) fn word_at(&self, line: &str, column: usize) -> Option<Range<usize>> {
        self.word.as_ref()?.word_at(line, column)
    }

    /// Whether a text is nothing but one word.
    pub(in crate::workbench) fn is_word(&self, text: &str) -> bool {
        text.is_empty() || self.word.as_ref().is_none_or(|word| word.covers(text))
    }

    /// Every word of a line, in UTF-16 units.
    pub(in crate::workbench) fn words(&self, line: &str) -> Vec<Range<usize>> {
        self.word.as_ref().map_or(vec![], |word| word.words(line))
    }

    /// What goes after a selection when this character is typed over it.
    pub(in crate::workbench) fn closing_for(&self, typed: char) -> Option<&str> {
        let pair = self
            .surround
            .iter()
            .rfind(|[open, _]| open.strip_prefix(typed) == Some(""))?;
        Some(&pair[1])
    }

    pub(super) fn indents(&self) -> bool {
        self.indentation.is_some()
    }

    pub(super) fn increases(&self, line: &str) -> bool {
        self.indentation
            .as_ref()
            .is_some_and(|rules| rules.increase.test(line))
    }

    pub(super) fn decreases(&self, line: &str) -> bool {
        self.indentation
            .as_ref()
            .is_some_and(|rules| rules.decrease.test(line))
    }

    pub(super) fn indents_next(&self, line: &str) -> bool {
        self.indentation
            .as_ref()
            .and_then(|rules| rules.next.as_ref())
            .is_some_and(|pattern| pattern.test(line))
    }

    pub(super) fn ignores(&self, line: &str) -> bool {
        self.indentation
            .as_ref()
            .and_then(|rules| rules.ignore.as_ref())
            .is_some_and(|pattern| pattern.test(line))
    }

    /// What Enter does between two pieces of a line.
    pub(super) fn enter(
        &self,
        strategy: Strategy,
        previous: &str,
        before: &str,
        after: &str,
    ) -> Option<Action> {
        if strategy >= Strategy::Advanced
            && let Some(rule) = self.enter.iter().find(|rule| {
                let accepts =
                    |pattern: &Option<Pattern>, text| pattern.as_ref().is_none_or(|p| p.test(text));
                rule.before.test(before)
                    && accepts(&rule.after, after)
                    && accepts(&rule.previous, previous)
            })
        {
            return Some(rule.action.clone());
        }
        if strategy < Strategy::Brackets {
            return None;
        }
        let head = before.trim_end();
        let tail = after.trim_start();
        let opens = |open: &str| {
            head.strip_suffix(open)
                .is_some_and(|rest| !open.starts_with(is_word) || !rest.ends_with(is_word))
        };
        let closes = |close: &str| {
            tail.strip_prefix(close)
                .is_some_and(|rest| !close.ends_with(is_word) || !rest.starts_with(is_word))
        };
        if self
            .brackets
            .iter()
            .any(|[open, close]| opens(open) && closes(close))
        {
            Some(Action::new(Kind::Split))
        } else if self.brackets.iter().any(|[open, _]| opens(open)) {
            Some(Action::new(Kind::Indent))
        } else {
            None
        }
    }
}

#[derive(Default)]
pub(in crate::workbench) struct Languages {
    custom: BTreeMap<String, host::LanguageRules>,
    ready: RefCell<HashMap<String, Rc<Rules>>>,
}

impl Languages {
    pub(in crate::workbench) fn set(&mut self, custom: BTreeMap<String, host::LanguageRules>) {
        self.custom = custom;
        self.ready.take();
    }

    pub(in crate::workbench) fn change(
        &mut self,
        language: String,
        rules: Option<host::LanguageRules>,
    ) {
        self.ready.get_mut().remove(&language);
        match rules {
            Some(rules) => self.custom.insert(language, rules),
            None => self.custom.remove(&language),
        };
    }

    pub(in crate::workbench) fn names(&self) -> impl Iterator<Item = &str> {
        self.custom
            .keys()
            .chain(BUILTINS.keys())
            .map(String::as_str)
    }

    fn layers(&self, language: &str) -> Layers<'_> {
        Layers(self.custom.get(language), BUILTINS.get(language))
    }

    /// All brackets, and those with colors if somebody chose them.
    pub(in crate::workbench) fn brackets(
        &self,
        language: &str,
    ) -> (Vec<[String; 2]>, Option<Vec<[String; 2]>>) {
        let layers = self.layers(language);
        let colored = layers.find(|r| r.colored.as_ref()).cloned();
        (layers.brackets(), colored)
    }

    /// The pattern for the first line of a region.
    pub(in crate::workbench) fn region(&self, language: &str) -> Option<(String, String)> {
        match self.layers(language).find(|r| r.region.as_ref())?.clone() {
            host::PatternSource::Plain(source) => Some((source, String::new())),
            host::PatternSource::Flags(source, flags) => Some((source, flags)),
        }
    }

    /// How lines fold, without the comments of the language.
    pub(in crate::workbench) fn folding(&self, language: &str) -> folding::Rules {
        let layers = self.layers(language);
        let start = layers.find(|r| r.region.as_ref()).cloned();
        let end = layers.find(|r| r.region_end.as_ref()).cloned();
        folding::Rules {
            off_side: layers.find(|r| r.off_side.as_ref()) == Some(&true),
            region: start.zip(end).map(|(start, end)| [start, end]),
            comment: None,
        }
    }

    pub(in crate::workbench) fn get(&self, language: &str) -> Rc<Rules> {
        if let Some(rules) = self.ready.borrow().get(language) {
            return rules.clone();
        }
        let rules = Rc::new(Rules::new(self.layers(language)));
        self.ready
            .borrow_mut()
            .insert(language.to_owned(), rules.clone());
        rules
    }
}

/// The brackets of a language that Code OSS describes.
pub(in crate::workbench) fn brackets(language: &str) -> Option<&'static [[String; 2]]> {
    BUILTINS.get(language)?.brackets.as_deref()
}
