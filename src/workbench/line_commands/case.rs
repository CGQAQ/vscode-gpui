//! Match Code OSS linesOperations.ts, including the differing word
//! separators for single-line and multi-line camel case.
use super::{Op, Op::*};

pub(super) fn transform(text: &str, op: Op) -> String {
    match op {
        Upper => text.to_uppercase(),
        Lower => text.to_lowercase(),
        Title => title(text),
        Snake | Kebab => delimited(text, op == Kebab),
        Camel => camel(text),
        Pascal => pascal(text),
        _ => unreachable!(),
    }
}

fn title(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut boundary = true;
    let mut letter = false;
    for c in text.to_lowercase().chars() {
        if boundary {
            result.extend(c.to_uppercase());
        } else {
            result.push(c);
        }
        boundary = !(c.is_alphanumeric() || c == '\'' && letter);
        letter = c.is_alphabetic();
    }
    result
}

fn delimited(text: &str, kebab: bool) -> String {
    let mut result = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut prev = ' ';
    while let Some(c) = chars.next() {
        let next = chars.peek().copied().unwrap_or(' ');
        // Split at the end of an acronym, e.g. "HTTPServer" -> "http_server".
        if c.is_uppercase()
            && (prev.is_lowercase()
                || (prev.is_uppercase() || prev.is_numeric()) && next.is_lowercase())
        {
            result.push(if kebab { '-' } else { '_' });
        }
        result.push(
            if kebab && c == '_' && !prev.is_whitespace() && !next.is_whitespace() {
                '-'
            } else {
                c
            },
        );
        prev = c;
    }
    result.to_lowercase()
}

fn camel(text: &str) -> String {
    let single = !text.contains('\n');
    let mut result = String::with_capacity(text.len());
    let mut start = true;
    for (i, word) in text
        .split(|c: char| c == '-' || c == '_' || single && c.is_whitespace())
        .enumerate()
    {
        for (j, line) in word.split('\n').enumerate() {
            if j > 0 {
                result.push('\n');
                start = true;
            }
            let mut chars = line.chars();
            let Some(c) = chars.next() else {
                continue;
            };
            if i > 0 && j == 0 {
                result.extend(c.to_uppercase());
            } else if start
                && c.is_uppercase()
                && chars.clone().next().is_some_and(|c| !c.is_uppercase())
            {
                result.extend(c.to_lowercase());
            } else {
                result.push(c);
            }
            result.push_str(chars.as_str());
            start = false;
        }
    }
    result
}

fn pascal(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let words = text.split_inclusive('.');
    // A line break does not end a word.
    for word in words.flat_map(|part| part.split(['_', ' ', '\t', '-'])) {
        let mut chars = word.chars();
        let Some(c) = chars.next() else {
            continue;
        };
        let upper = |line: &str| !line.is_empty() && line.chars().all(char::is_uppercase);
        let mut lines = chars.as_str().split('\n');
        let first = lines
            .next()
            .is_some_and(|line| line.is_empty() || upper(line));
        result.extend(c.to_uppercase());
        if first && c.is_alphabetic() || lines.any(upper) {
            result.push_str(&chars.as_str().to_lowercase());
        } else {
            result.push_str(chars.as_str());
        }
    }
    result
}
