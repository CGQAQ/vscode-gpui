//! What a match turns into. A pattern can name parts of the match, as in VS Code.
use super::letter_case;
use anyhow::{Context as _, Result};
use regex::Captures;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A text to insert, and whether it names parts of the match.
struct Template {
    text: String,
    named: bool,
}

/// `\n`, `\t` and `\\` stand for one character, and `$0` for the whole match.
fn parse(input: &str) -> Template {
    let bytes = input.as_bytes();
    let (mut text, mut named) = (String::new(), false);
    let (mut from, mut ix) = (0, 0);
    while ix < bytes.len() {
        let sign = bytes[ix];
        ix += 1;
        let Some(next) = bytes.get(ix).filter(|_| matches!(sign, b'\\' | b'$')) else {
            continue;
        };
        let instead = match (sign, next) {
            (b'\\', b'\\') => Some("\\"),
            (b'\\', b'n') => Some("\n"),
            (b'\\', b't') => Some("\t"),
            (b'$', b'0') => Some("$&"),
            _ => None,
        };
        if let Some(instead) = instead {
            text.push_str(&input[from..ix - 1]);
            text.push_str(instead);
            from = ix + 1;
        }
        if sign == b'$' {
            let digits = bytes[ix..].iter().take(3);
            let digits = digits.take_while(|byte| byte.is_ascii_digit()).count();
            named |= match next {
                b'0' | b'`' | b'\'' => true,
                b'1'..=b'9' => {
                    ix += digits - 1;
                    digits < 3
                }
                _ => false,
            };
        }
        ix += 1;
    }
    text.push_str(&input[from..]);
    Template { text, named }
}

/// `\u` and `\l` change one character of the group behind them, `\U` and `\L`
/// change what is left of it.
fn change_case(text: &str, captures: &Captures<'_>) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(at) = rest.match_indices('$').map(|(at, _)| at).find(|at| {
        let digit = rest.as_bytes().get(at + 1);
        digit.is_some_and(u8::is_ascii_digit)
    }) {
        let digits = rest[at + 1..].bytes().take_while(u8::is_ascii_digit);
        let end = at + 1 + digits.count();
        let mut start = at;
        while start >= 2
            && matches!(
                &rest.as_bytes()[start - 2..start],
                [b'\\', b'u' | b'U' | b'l' | b'L']
            )
        {
            start -= 2;
        }
        let group = rest[at + 1..end].parse().ok();
        let group = group.and_then(|ix| captures.get(ix)).map(|m| m.as_str());
        match group.filter(|group| start < at && !group.is_empty()) {
            None => result.push_str(&rest[..end]),
            Some(mut group) => {
                result.push_str(&rest[..start]);
                for sign in rest[start..at].bytes().skip(1).step_by(2) {
                    let first = group.chars().next().map_or(0, char::len_utf8);
                    let len = match sign {
                        b'u' | b'l' => first,
                        _ => group.len(),
                    };
                    let (part, left) = group.split_at(len);
                    result.push_str(&match sign {
                        b'u' | b'U' => part.to_uppercase(),
                        _ => part.to_lowercase(),
                    });
                    group = left;
                }
                result.push_str(group);
            }
        }
        rest = &rest[end..];
    }
    result + rest
}

/// Put the parts of the match where the text names them, as JavaScript does.
/// Nothing is around the match.
fn insert(
    text: &str,
    captures: &Captures<'_>,
    names: &[&str],
    append: &mut impl FnMut(&str) -> Result<()>,
) -> Result<()> {
    let group = |ix| captures.get(ix).map_or("", |found| found.as_str());
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        append(&rest[..at])?;
        rest = &rest[at..];
        let digits: Vec<usize> = (rest.bytes().skip(1).take(2))
            .map_while(|byte| char::from(byte).to_digit(10))
            .map(|digit| digit as usize)
            .collect();
        let two = digits.get(1).map(|digit| digits[0] * 10 + digit);
        let known = |ix: &usize| (1..captures.len()).contains(ix);
        let (part, len) = match rest.as_bytes().get(1) {
            Some(b'$') => ("$", 2),
            Some(b'&') => (group(0), 2),
            Some(b'`' | b'\'') => ("", 2),
            Some(b'<') if !names.is_empty() && rest.contains('>') => {
                let end = rest.find('>').unwrap();
                let name = captures.name(&rest[2..end]);
                (name.map_or("", |found| found.as_str()), end + 1)
            }
            _ => match (two.filter(known), digits.first().copied().filter(known)) {
                (Some(ix), _) => (group(ix), 3),
                (None, Some(ix)) => (group(ix), 2),
                _ => ("$", 1),
            },
        };
        append(part)?;
        rest = &rest[len..];
    }
    append(rest)
}

/// The text for one match. A large part of a match that a short pattern names
/// many times could need far more memory than the file, so there is a limit.
/// `names` are the groups that have names, or nothing if the search was for a
/// fixed text.
pub(in crate::workspace) fn replacement(
    pattern: &str,
    names: Option<&[&str]>,
    captures: &Captures<'_>,
    preserve_case: bool,
    budget: &AtomicUsize,
) -> Result<String> {
    let mut result = String::new();
    let mut append = |text: &str| -> Result<()> {
        let take = |left: usize| left.checked_sub(text.len());
        budget
            .try_update(Ordering::Relaxed, Ordering::Relaxed, take)
            .ok()
            .context("Replacement preview exceeds 64 MiB")?;
        result.push_str(text);
        Ok(())
    };
    let mut template = match names {
        Some(_) => parse(pattern),
        None => Template {
            text: pattern.to_owned(),
            named: false,
        },
    };
    if preserve_case {
        template.text = letter_case::preserve(&captures[0], &template.text);
    }
    match names.filter(|_| template.named) {
        Some(names) => {
            let text = change_case(&template.text, captures);
            insert(&text, captures, names, &mut append)?;
        }
        None => append(&template.text)?,
    }
    Ok(result)
}
