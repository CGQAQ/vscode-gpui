//! Changes one value in a JSON text and leaves the rest alone, comments too.
//! The new piece is laid out as Code - OSS does it, see its `jsonEdit.ts` and
//! `jsonFormatter.ts`.
use super::scan::{Scanner, Token, decoded};
use anyhow::{Result, ensure};
use serde_json::Value;
use std::ops::Range;

/// Where a value is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step<'a> {
    Key(&'a str),
    /// Behind the last item of a list, if there is no such item.
    At(usize),
}

/// How new lines start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Style<'a> {
    pub tab: usize,
    pub spaces: bool,
    /// Only for a text with one line.
    pub eol: &'a str,
}

impl Default for Style<'_> {
    fn default() -> Self {
        Self {
            tab: 4,
            spaces: true,
            eol: "\n",
        }
    }
}

struct Item {
    name: String,
    /// With the name.
    start: usize,
    value: Range<usize>,
}

/// Goes over the value that begins with this token.
fn pass(scanner: &mut Scanner, first: Token) -> Result<Range<usize>> {
    let start = scanner.span.start;
    let mut depth = 0;
    let mut token = first;
    loop {
        match token {
            Token::Open | Token::OpenList => depth += 1,
            Token::Close | Token::CloseList => depth -= 1,
            Token::End => anyhow::bail!("Expected a JSON value"),
            _ => {}
        }
        if depth <= 0 {
            return Ok(start..scanner.span.end);
        }
        token = next(scanner);
    }
}

fn next(scanner: &mut Scanner) -> Token {
    loop {
        let token = scanner.next();
        if !token.is_comment() {
            return token;
        }
    }
}

/// What an object or a list consists of. `at` is where it begins.
fn items(text: &str, at: usize) -> Result<(Token, Vec<Item>)> {
    let mut scanner = Scanner::new(text);
    scanner.span = at..at;
    let kind = next(&mut scanner);
    let mut items = vec![];
    if !matches!(kind, Token::Open | Token::OpenList) {
        return Ok((kind, items));
    }
    loop {
        let mut token = next(&mut scanner);
        match token {
            Token::Close | Token::CloseList => return Ok((kind, items)),
            Token::Comma => continue,
            Token::End => anyhow::bail!("Expected the end of the JSON value"),
            _ => {}
        }
        let start = scanner.span.start;
        let mut name = String::new();
        if kind == Token::Open {
            name = decoded(scanner.piece()).0;
            ensure!(next(&mut scanner) == Token::Colon, "Expected a colon");
            token = next(&mut scanner);
        }
        let value = pass(&mut scanner, token)?;
        items.push(Item { name, start, value });
    }
}

/// The place of a value.
pub fn find(text: &str, path: &[Step]) -> Result<Option<Range<usize>>> {
    let mut scanner = Scanner::new(text);
    let first = next(&mut scanner);
    if first == Token::End {
        return Ok(None);
    }
    let mut place = pass(&mut scanner, first)?;
    for step in path {
        let (kind, items) = items(text, place.start)?;
        let found = match step {
            Step::Key(key) if kind == Token::Open => items.into_iter().find(|i| i.name == *key),
            Step::At(at) if kind == Token::OpenList => items.into_iter().nth(*at),
            _ => None,
        };
        match found {
            Some(item) => place = item.value,
            None => return Ok(None),
        }
    }
    Ok(Some(place))
}

/// The text without a value, its name and one comma. Everything around it
/// stays, so there can be an empty line.
pub fn without(text: &str, path: &[Step]) -> Result<String> {
    let Some((step, outer)) = path.split_last() else {
        return Ok(String::new());
    };
    let Some(parent) = find(text, outer)? else {
        return Ok(text.to_owned());
    };
    let (_, items) = items(text, parent.start)?;
    let found = match step {
        Step::Key(key) => items.iter().position(|item| item.name == *key),
        Step::At(at) => Some(*at).filter(|at| *at < items.len()),
    };
    let Some(at) = found else {
        return Ok(text.to_owned());
    };
    let comma = |item: &Item| {
        let mut scanner = Scanner::new(text);
        scanner.span = end(item);
        (next(&mut scanner) == Token::Comma).then_some(scanner.span)
    };
    let before = || comma(&items[at.checked_sub(1)?]);
    let whole = Some(items[at].start..items[at].value.end);
    let mut places = [whole, comma(&items[at]).or_else(before)];
    places.sort_by_key(|place| std::cmp::Reverse(place.as_ref().map(|place| place.start)));
    let mut result = text.to_owned();
    for place in places.into_iter().flatten() {
        result.replace_range(place, "");
    }
    Ok(result)
}

/// How many comments there are.
pub fn comments(text: &str) -> usize {
    let mut scanner = Scanner::new(text);
    let mut count = 0;
    loop {
        match scanner.next() {
            Token::End => return count,
            token => count += usize::from(token.is_comment()),
        }
    }
}

/// Whether an object on the way has the name more than once. Only the last one
/// counts, so a change of the first does nothing.
pub fn twice(text: &str, path: &[Step]) -> Result<bool> {
    for (at, step) in path.iter().enumerate() {
        let (Step::Key(key), Some(place)) = (step, find(text, &path[..at])?) else {
            continue;
        };
        let (_, items) = items(text, place.start)?;
        if items.iter().filter(|item| item.name == *key).count() > 1 {
            return Ok(true);
        }
    }
    Ok(false)
}

/// As JavaScript writes it.
fn written(value: &Value) -> String {
    fn plain(value: &Value) -> Value {
        match value {
            Value::Number(number) => match number.as_f64() {
                Some(float) if number.is_f64() && float.fract() == 0. && float.abs() < 1e15 => {
                    Value::from(float as i64)
                }
                _ => value.clone(),
            },
            Value::Array(list) => list.iter().map(plain).collect(),
            Value::Object(object) => {
                let items = object
                    .iter()
                    .map(|(name, value)| (name.clone(), plain(value)));
                Value::Object(items.collect())
            }
            _ => value.clone(),
        }
    }
    plain(value).to_string()
}

/// The text with another value in this place.
pub fn replaced(text: &str, place: Range<usize>, value: &Value, style: Style) -> String {
    laid_out(text, place, &written(value), style)
}

/// The text with another value, or without the one that is there. Objects and
/// lists on the way are made.
pub fn set(text: &str, path: &[Step], value: Option<&Value>, style: Style) -> Result<String> {
    let mut new = value.map(written);
    let mut path = path.to_vec();
    let mut parent = None;
    let mut last = None;
    while let Some(step) = path.pop() {
        last = Some(step);
        parent = find(text, &path)?;
        match &new {
            Some(value) if parent.is_none() => {
                new = Some(match step {
                    Step::Key(key) => format!("{{{}:{value}}}", Value::from(key)),
                    Step::At(_) => format!("[{value}]"),
                });
            }
            _ => break,
        }
    }
    let (Some(parent), Some(step)) = (parent, last) else {
        let place = find(text, &[])?.unwrap_or(0..0);
        return Ok(match new {
            Some(new) => laid_out(text, place, &new, style),
            None => text.to_owned(),
        });
    };
    let (kind, items) = items(text, parent.start)?;
    let (found, new) = match step {
        Step::Key(key) => {
            ensure!(kind == Token::Open, "Expected an object for {key}");
            let found = items.iter().position(|item| item.name == key);
            let name = Value::from(key);
            (
                found,
                new.map(|new| {
                    if found.is_some() {
                        new
                    } else {
                        format!("{name}: {new}")
                    }
                }),
            )
        }
        Step::At(at) => {
            ensure!(kind == Token::OpenList, "Expected a list");
            // As there, a new item goes before the one that is there.
            (
                Some(at).filter(|at| new.is_none() && *at < items.len()),
                new,
            )
        }
    };
    let list = kind == Token::OpenList;
    let (place, new) = match (new, found) {
        (None, None) => return Ok(text.to_owned()),
        (Some(new), Some(at)) => (items[at].value.clone(), new),
        (Some(new), None) => {
            let before = match step {
                Step::At(at) => at.min(items.len()),
                Step::Key(_) => items.len(),
            };
            match before.checked_sub(1) {
                Some(at) => (end(&items[at]), format!(",{new}")),
                None if items.is_empty() => (parent.start + 1..parent.start + 1, new),
                None => (parent.start + 1..parent.start + 1, format!("{new},")),
            }
        }
        (None, Some(at)) => {
            let next = items.get(at + 1).map(|item| item.start);
            let place = match (at.checked_sub(1), next) {
                (None, None) if list => parent.start + 1..parent.end - 1,
                (Some(before), None) if list => items[before].value.end..parent.end - 1,
                (_, Some(next)) if list => items[at].start..next,
                (Some(before), _) => items[before].value.end..items[at].value.end,
                (None, Some(next)) => parent.start + 1..next,
                (None, None) => {
                    let mut scanner = Scanner::new(text);
                    let end = items[at].value.end;
                    scanner.span = end..end;
                    let comma = self::next(&mut scanner) == Token::Comma;
                    parent.start + 1..if comma { scanner.span.end } else { end }
                }
            };
            (place, String::new())
        }
    };
    Ok(laid_out(text, place, &new, style))
}

fn end(item: &Item) -> Range<usize> {
    item.value.end..item.value.end
}

fn is_eol(text: &str, at: usize) -> bool {
    matches!(text.as_bytes().get(at), Some(b'\n' | b'\r'))
}

/// Puts a piece into the text and lays it out, with the rest of its lines if
/// it replaces nothing or if something goes away.
fn laid_out(text: &str, place: Range<usize>, new: &str, style: Style) -> String {
    let mut result = text.to_owned();
    result.replace_range(place.clone(), new);
    let mut area = place.start..place.start + new.len();
    if place.is_empty() || new.is_empty() {
        while area.start > 0 && !is_eol(&result, area.start - 1) {
            area.start -= 1;
        }
        while area.end < result.len() && !is_eol(&result, area.end) {
            area.end += 1;
        }
    }
    for (place, blank) in formatted(&result, area, style).into_iter().rev() {
        result.replace_range(place, &blank);
    }
    result
}

fn eol<'a>(text: &str, style: Style<'a>) -> &'a str {
    match text.find(['\r', '\n']) {
        Some(at) if text[at..].starts_with("\r\n") => "\r\n",
        Some(at) if text[at..].starts_with('\r') => "\r",
        Some(_) => "\n",
        None => style.eol,
    }
}

/// The blanks that change if this area is laid out, first to last.
pub fn formatted(text: &str, area: Range<usize>, style: Style) -> Vec<(Range<usize>, String)> {
    let mut start = area.start;
    while start > 0 && !is_eol(text, start - 1) {
        start -= 1;
    }
    let mut end = area.end;
    while end < text.len() && !is_eol(text, end) {
        end += 1;
    }
    let part = &text[start..end];
    let blanks = part.chars().take_while(|c| matches!(c, ' ' | '\t'));
    let width: usize = blanks.map(|c| if c == '\t' { style.tab } else { 1 }).sum();
    let outer = width / style.tab.max(1);
    let indent = match style.spaces {
        true => " ".repeat(style.tab),
        false => "\t".to_owned(),
    };
    let eol = eol(text, style);
    let line = |depth: isize| {
        let depth = outer.saturating_add_signed(depth);
        format!("{eol}{}", indent.repeat(depth))
    };

    let mut edits = vec![];
    let mut scanner = Scanner::new(part);
    let mut depth = 0;
    let mut first = scanner.next();
    let mut fault = first == Token::Unknown || !scanner.sound;
    let mut edit = |fault: bool, place: Range<usize>, blank: String| {
        let place = place.start + start..place.end + start;
        if !fault
            && place.start < area.end
            && place.end > area.start
            && text[place.clone()] != blank
        {
            edits.push((place, blank));
        }
    };
    if first != Token::End {
        edit(fault, 0..scanner.span.start, indent.repeat(outer));
    }
    while first != Token::End {
        let mut from = scanner.span.end;
        let mut second = scanner.next();
        fault = second == Token::Unknown || !scanner.sound;
        let mut blank = String::new();
        // Comments stay on their line.
        while !scanner.breaks && second.is_comment() {
            edit(fault, from..scanner.span.start, " ".into());
            from = scanner.span.end;
            blank = match second {
                Token::Line => line(depth),
                _ => String::new(),
            };
            second = scanner.next();
            fault = second == Token::Unknown || !scanner.sound;
        }
        let closed = match second {
            Token::Close => Some(Token::Open),
            Token::CloseList => Some(Token::OpenList),
            _ => None,
        };
        if let Some(opened) = closed {
            if first != opened {
                depth -= 1;
                blank = line(depth);
            }
        } else {
            match first {
                Token::Open | Token::OpenList => {
                    depth += 1;
                    blank = line(depth);
                }
                Token::Comma | Token::Line => blank = line(depth),
                Token::Block if scanner.breaks => blank = line(depth),
                Token::Block | Token::Colon => blank = " ".into(),
                Token::Text if second == Token::Colon => blank = String::new(),
                Token::Unknown => fault = true,
                Token::End => {}
                _ if second.is_comment() => blank = " ".into(),
                _ => fault |= !matches!(second, Token::Comma | Token::End),
            }
            if scanner.breaks && second.is_comment() {
                blank = line(depth);
            }
        }
        edit(fault, from..scanner.span.start, blank);
        first = second;
    }
    edits
}
