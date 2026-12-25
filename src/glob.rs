//! Patterns for paths, with the rules that VS Code has for its settings.
use regex::{Regex, RegexBuilder, RegexSet, RegexSetBuilder};

/// Longer patterns match nothing.
const MOST: usize = 8192;
const SLASH: &str = r"[/\\]";
const OTHER: &str = r"[^/\\]";

/// The parts between a character, unless it is in braces or brackets.
pub fn split(text: &str, at: char) -> Vec<&str> {
    let mut parts = vec![];
    let (mut braces, mut brackets, mut start) = (false, false, 0);
    for (ix, c) in text.char_indices() {
        match c {
            _ if c == at && !braces && !brackets => {
                parts.push(&text[start..ix]);
                start = ix + c.len_utf8();
            }
            '{' | '}' => braces = c == '{',
            '[' | ']' => brackets = c == '[',
            _ => {}
        }
    }
    if start < text.len() {
        parts.push(&text[start..]);
    }
    parts
}

/// Whether all brackets have an end. Without it, a pattern has only what is
/// before them.
pub fn is_closed(text: &str) -> bool {
    let (mut brackets, mut braces) = (false, false);
    for c in text.chars() {
        match c {
            '[' | ']' => brackets = c == '[',
            '{' | '}' if !brackets => braces = c == '{',
            _ => {}
        }
    }
    !brackets && !braces
}

/// A part of a path without a slash.
fn name(text: &str, result: &mut String) -> Option<()> {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' => {
                while chars.next_if_eq(&'*').is_some() {}
                result.push_str(OTHER);
                result.push_str("*?");
            }
            '?' => result.push_str(OTHER),
            '{' => {
                let mut inside = String::new();
                loop {
                    match chars.next() {
                        Some('}') => break,
                        Some(c) => inside.push(c),
                        // What isn't closed doesn't count.
                        None => return Some(()),
                    }
                }
                let choices = split(&inside, ',');
                let choices: Option<Vec<_>> = choices.into_iter().map(source).collect();
                result.push_str(&format!("(?:{})", choices?.join("|")));
            }
            '[' => {
                let mut inside = String::new();
                loop {
                    match chars.next() {
                        Some(']') if !inside.is_empty() => break,
                        Some('-') => inside.push('-'),
                        Some('^' | '!') if inside.is_empty() => inside.push('^'),
                        Some('/') => {}
                        Some(c) => inside.push_str(&regex::escape(c.encode_utf8(&mut [0; 4]))),
                        None => return Some(()),
                    }
                }
                // Without a letter, everything is another one.
                result.push_str(&match &*inside {
                    "^" => r"[\s\S]".to_owned(),
                    inside => format!("[{inside}]"),
                });
            }
            '}' => {}
            // Nothing is in an empty pair of brackets.
            ']' => result.push_str(r"[^\s\S]"),
            c => result.push_str(&regex::escape(c.encode_utf8(&mut [0; 4]))),
        }
        if result.len() > MOST {
            return None;
        }
    }
    Some(())
}

fn source(pattern: &str) -> Option<String> {
    let parts = split(pattern, '/');
    if parts.iter().all(|part| *part == "**") {
        return Some(if parts.is_empty() { "" } else { ".*" }.into());
    }
    let mut result = String::new();
    let last = parts.len() - 1;
    for (ix, part) in parts.iter().enumerate() {
        if *part != "**" {
            name(part, &mut result)?;
            // The stars at the end bring their own slash.
            if ix < last && (parts[ix + 1] != "**" || ix + 1 < last) {
                result.push_str(SLASH);
            }
        } else if ix == 0 || parts[ix - 1] != "**" {
            result.push_str(&format!("(?:{SLASH}|{OTHER}+{SLASH}"));
            if ix == last {
                result.push_str(&format!("|{SLASH}{OTHER}+"));
            }
            result.push_str(")*?");
        }
    }
    (result.len() <= MOST).then_some(result)
}

fn regex(pattern: &str, ignore_case: bool) -> Option<Regex> {
    let pattern = Some(pattern.trim()).filter(|text| !text.is_empty() && text.len() <= MOST);
    let source = source(pattern?)?;
    let mut regex = RegexBuilder::new(&format!("^(?:{source})$"));
    regex
        .dot_matches_new_line(true)
        .case_insensitive(ignore_case);
    regex.build().ok()
}

/// A pattern that makes no sense matches nothing.
pub struct Glob(Option<Regex>);

impl Glob {
    pub fn new(pattern: &str, ignore_case: bool) -> Self {
        Self(regex(pattern, ignore_case))
    }

    /// Slashes in both directions separate folders.
    pub fn is_match(&self, path: &str) -> bool {
        self.0.as_ref().is_some_and(|regex| regex.is_match(path))
    }

    pub fn is_valid(&self) -> bool {
        self.0.is_some()
    }
}

/// Several patterns that are compared at once.
pub struct Globs(RegexSet);

impl Globs {
    pub fn new(patterns: impl IntoIterator<Item = Glob>, ignore_case: bool) -> Self {
        let sources = patterns.into_iter().filter_map(|glob| glob.0);
        let sources: Vec<_> = sources.map(|regex| regex.as_str().to_owned()).collect();
        let mut set = RegexSetBuilder::new(sources);
        set.dot_matches_new_line(true).case_insensitive(ignore_case);
        Self(set.build().unwrap_or_else(|_| RegexSet::empty()))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn is_match(&self, path: &str) -> bool {
        self.0.is_match(path)
    }

    /// The places of the patterns that match.
    pub fn matches(&self, path: &str) -> impl Iterator<Item = usize> {
        self.0.matches(path).into_iter()
    }
}
