//! Changes one list of recommended extensions. The rest of the file keeps its
//! text, with its comments.
use crate::{
    document::Pos,
    jsonc::{end, jsonc, skip, stripped},
};
use anyhow::{Context as _, Result, ensure};
use serde_json::{Value, json};
use std::ops::Range;

pub const TEMPLATE: &str = r#"{
	// Extensions that this folder recommends. Each one is written as publisher.name.
	"recommendations": [
	],
	// Extensions that should not be recommended for this folder.
	"unwantedRecommendations": [
	]
}
"#;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum List {
    Wanted,
    Unwanted,
}

impl List {
    pub fn key(self) -> &'static str {
        match self {
            Self::Wanted => "recommendations",
            Self::Unwanted => "unwantedRecommendations",
        }
    }

    fn other(self) -> Self {
        match self {
            Self::Wanted => Self::Unwanted,
            Self::Unwanted => Self::Wanted,
        }
    }
}

/// An object or a list: its brackets, and the values inside.
struct Block {
    open: usize,
    close: usize,
    values: Vec<Range<usize>>,
}

/// The keys that lead to a list. A workspace file has other parts too.
fn keys(workspace: bool, list: List) -> Vec<&'static str> {
    let part = workspace.then_some("extensions");
    part.into_iter().chain([list.key()]).collect()
}

/// Read the brackets at `open`. `key` finds one member of an object.
fn block(plain: &[u8], open: usize, key: Option<&str>) -> Result<(Block, Option<usize>)> {
    let object = plain.get(open) == Some(&b'{');
    ensure!(
        object || (key.is_none() && plain.get(open) == Some(&b'[')),
        "Expected {}",
        if key.is_some() { "an object" } else { "a list" }
    );
    let mut values = vec![];
    let mut found = None;
    let mut at = skip(plain, open + 1);
    while !matches!(plain[at], b'}' | b']') {
        if object {
            let stop = end(plain, at)?;
            let name = serde_json::from_slice::<String>(&plain[at..stop])?;
            at = skip(plain, skip(plain, stop) + 1);
            if Some(name.as_str()) == key {
                ensure!(found.is_none(), "The file has {name} twice");
                found = Some(at);
            }
        }
        let stop = end(plain, at)?;
        values.push(at..stop);
        at = skip(plain, stop);
        if plain[at] == b',' {
            at = skip(plain, at + 1);
        }
    }
    let close = at;
    Ok((
        Block {
            open,
            close,
            values,
        },
        found,
    ))
}

/// The list, or the last object on the way to it and the keys it lacks.
fn find<'a>(plain: &[u8], keys: &'a [&'a str]) -> Result<(Block, &'a [&'a str])> {
    let mut open = skip(plain, 0);
    for (index, key) in keys.iter().enumerate() {
        match block(plain, open, Some(key))? {
            (_, Some(value)) => open = value,
            (object, None) => return Ok((object, &keys[index..])),
        }
    }
    ensure!(plain[open] == b'[', "{:?} is not a list", keys.join("."));
    Ok((block(plain, open, None)?.0, &[]))
}

/// The comma after a value, past spaces and comments.
fn comma(raw: &str, mut at: usize) -> Option<usize> {
    loop {
        let rest = raw[at..].trim_start();
        at = raw.len() - rest.len();
        at += match rest.get(..2) {
            _ if rest.starts_with(',') => return Some(at),
            Some("//") => rest.find('\n')?,
            Some("/*") => rest.find("*/")? + 2,
            _ => return None,
        };
    }
}

fn line_start(raw: &str, at: usize) -> usize {
    raw[..at].rfind('\n').map_or(0, |i| i + 1)
}

fn indent(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

struct Style {
    newline: &'static str,
    unit: String,
}

impl Style {
    fn of(raw: &str) -> Self {
        let unit = raw.lines().map(indent).find(|space| !space.is_empty());
        Self {
            newline: if raw.contains("\r\n") { "\r\n" } else { "\n" },
            unit: unit.unwrap_or("\t").to_owned(),
        }
    }

    /// Objects for these keys around a list with one ID, or an empty one.
    fn value(&self, keys: &[&str], id: Option<&Value>, pad: &str) -> String {
        let (nl, inner) = (self.newline, format!("{pad}{}", self.unit));
        match keys.split_first() {
            Some((key, rest)) => {
                let value = self.value(rest, id, &inner);
                format!("{{{nl}{inner}\"{key}\": {value}{nl}{pad}}}")
            }
            None => id.map_or("[]".to_owned(), |id| format!("[{nl}{inner}{id}{nl}{pad}]")),
        }
    }
}

/// Put a value last into a list or an object, on a line of its own unless the
/// list is written on one line.
fn append(raw: &str, block: &Block, style: &Style, text: impl Fn(&str) -> String) -> String {
    let nl = style.newline;
    let base = indent(&raw[line_start(raw, block.open)..]);
    let pad = format!("{base}{}", style.unit);
    let mut result = raw.to_owned();
    let last_line = line_start(raw, block.close);
    let own_line = last_line > block.open && raw[last_line..block.close].trim().is_empty();
    let Some(last) = block.values.last() else {
        if raw[block.open + 1..block.close].trim().is_empty() {
            let text = format!("{nl}{pad}{}{nl}{base}", text(&pad));
            result.replace_range(block.open + 1..block.close, &text);
        } else if own_line {
            result.insert_str(last_line, &format!("{pad}{}{nl}", text(&pad)));
        } else {
            result.insert_str(block.close, &text(&pad));
        }
        return result;
    };
    let trailing = comma(raw, last.end).is_some();
    if own_line && last_line > last.end {
        let pad = indent(&raw[line_start(raw, last.start)..]);
        let tail = if trailing { "," } else { "" };
        result.insert_str(last_line, &format!("{pad}{}{tail}{nl}", text(pad)));
        if !trailing {
            result.insert(last.end, ',');
        }
    } else {
        result.insert_str(last.end, &format!(", {}", text(&pad)));
    }
    result
}

/// Take out one value with its comma, and its line if nothing else is on it.
fn remove(raw: &str, block: &Block, index: usize) -> String {
    let item = block.values[index].clone();
    let mut result = raw.to_owned();
    let mut at = item.start;
    let after = comma(raw, item.end);
    if let Some(comma) = after {
        result.remove(comma);
    }
    result.replace_range(item, "");
    if after.is_none()
        && let Some(comma) = index
            .checked_sub(1)
            .and_then(|before| comma(raw, block.values[before].end))
    {
        result.remove(comma);
        at -= 1;
    }
    let start = line_start(&result, at);
    let stop = result[at..].find('\n').map(|length| at + length + 1);
    match stop {
        Some(stop) if result[start..stop].trim().is_empty() => {
            result.replace_range(start..stop, "");
        }
        _ => {
            let rest = &result[at..];
            let spaces = rest.len() - rest.trim_start_matches(' ').len();
            result.replace_range(at..at + spaces, "");
            if result[at..].starts_with(']') {
                let before = result[start..at].trim_end_matches(' ').len();
                result.replace_range(start + before..at, "");
            }
        }
    }
    result
}

fn names(value: &Value, id: &str) -> bool {
    (value.as_str()).is_some_and(|name| name.trim().eq_ignore_ascii_case(id))
}

/// The same change without the text around it, to compare with.
fn expected(mut data: Value, keys: &[&str], drop: List, id: &Value, add: bool) -> Value {
    let (list, parts) = keys.split_last().expect("a list");
    let mut node = &mut data;
    for part in parts {
        if !add && node.get(part).is_none() {
            return data;
        }
        node = &mut node[*part];
    }
    let id_text = id.as_str().unwrap_or_default();
    if let Some(items) = node.get_mut(drop.key()).and_then(Value::as_array_mut) {
        items.retain(|item| !names(item, id_text));
    }
    if add {
        match node.get_mut(*list).and_then(Value::as_array_mut) {
            Some(items) if items.iter().any(|item| names(item, id_text)) => {}
            Some(items) => items.push(id.clone()),
            None => node[*list] = json!([id]),
        }
    }
    data
}

/// Add an ID to one list and take it out of the other one, or only take it out.
pub fn change(raw: &str, workspace: bool, list: List, id: &str, add: bool) -> Result<String> {
    if let Some(rest) = raw.strip_prefix('\u{feff}') {
        let text = change(rest, workspace, list, id, add)?;
        return Ok(format!("\u{feff}{text}"));
    }
    let mut text = if raw.trim().is_empty() { "{}\n" } else { raw }.to_owned();
    let before = jsonc(&text)?;
    let drop = if add { list.other() } else { list };
    let id = json!(id);
    let position = |text: &str, list: List| -> Result<_> {
        let plain = stripped(text)?;
        let keys = keys(workspace, list);
        let (block, missing) = find(&plain, &keys)?;
        let index = missing.is_empty().then(|| {
            let mut values = block.values.iter();
            values.position(|value| {
                let value = serde_json::from_slice(&plain[value.clone()]);
                value.is_ok_and(|value| names(&value, id.as_str().unwrap_or_default()))
            })
        });
        Ok((block, missing.len(), index.flatten()))
    };
    // Both lists have to be lists before anything changes.
    position(&text, drop)?;
    position(&text, list)?;
    let wanted = expected(before, &keys(workspace, list), drop, &id, add);
    while let (block, _, Some(index)) = position(&text, drop)? {
        text = remove(&text, &block, index);
    }
    if add {
        let (block, missing, index) = position(&text, list)?;
        let style = Style::of(&text);
        let keys = keys(workspace, list);
        let lacking = &keys[keys.len() - missing..];
        text = match (index, lacking.split_first()) {
            (Some(_), _) => text,
            (None, None) => append(&text, &block, &style, |_| id.to_string()),
            (None, Some((key, rest))) => append(&text, &block, &style, |pad| {
                format!("\"{key}\": {}", style.value(rest, Some(&id), pad))
            }),
        };
    }
    ensure!(
        jsonc(&text)? == wanted,
        "Cannot change this list safely. Edit the file instead."
    );
    Ok(text)
}

/// The file with a list to fill, for someone who is about to edit it.
pub fn with_list(raw: &str, workspace: bool) -> Result<String> {
    if let Some(rest) = raw.strip_prefix('\u{feff}') {
        return Ok(format!("\u{feff}{}", with_list(rest, workspace)?));
    }
    let plain = stripped(raw)?;
    serde_json::from_slice::<Value>(&plain)?;
    let keys = keys(workspace, List::Wanted);
    let (block, missing) = find(&plain, &keys)?;
    let Some((key, rest)) = missing.split_first() else {
        return Ok(raw.to_owned());
    };
    let style = Style::of(raw);
    Ok(append(raw, &block, &style, |pad| {
        format!("\"{key}\": {}", style.value(rest, None, pad))
    }))
}

/// Where the next recommendation goes: after the last one.
pub fn position(raw: &str, workspace: bool) -> Result<Pos> {
    let raw = raw.trim_start_matches('\u{feff}');
    let plain = stripped(raw)?;
    serde_json::from_slice::<Value>(&plain).context("Invalid JSON")?;
    let keys = keys(workspace, List::Wanted);
    let (block, _) = find(&plain, &keys)?;
    let at = (block.values.last()).map_or(block.open + 1, |value| value.end);
    let before = &raw[..at];
    Ok(Pos {
        line: before.matches('\n').count(),
        character: before[line_start(before, at)..].encode_utf16().count(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn add(raw: &str, id: &str) -> String {
        change(raw, false, List::Wanted, id, true).unwrap()
    }

    fn drop(raw: &str, id: &str) -> String {
        change(raw, false, List::Wanted, id, false).unwrap()
    }

    #[test]
    fn a_new_id_follows_the_style_of_the_list() {
        assert_eq!(
            add("{}", "a.b"),
            "{\n\t\"recommendations\": [\n\t\t\"a.b\"\n\t]\n}"
        );
        assert_eq!(add("", "a.b"), add("{}\n", "a.b"));
        assert_eq!(
            add(r#"{"recommendations":["a.b"]}"#, "c.d"),
            r#"{"recommendations":["a.b", "c.d"]}"#
        );
        assert_eq!(
            add(r#"{"recommendations":["a.b",]}"#, "c.d"),
            r#"{"recommendations":["a.b", "c.d",]}"#
        );
        let spaces = "{\r\n  \"recommendations\": [\r\n    \"a.b\", // first, always\r\n    \"c.d\" // last\r\n  ]\r\n}\r\n";
        assert_eq!(
            add(spaces, "e.f"),
            spaces.replace("\"c.d\" // last\r\n", "\"c.d\", // last\r\n    \"e.f\"\r\n")
        );
        let commas = "{\n  \"recommendations\": [\n    \"a.b\",\n    // more\n  ],\n}\n";
        assert_eq!(
            add(commas, "c.d"),
            commas.replace("// more\n", "// more\n    \"c.d\",\n")
        );
        let text = add(TEMPLATE, "a.b");
        assert!(text.contains("\"recommendations\": [\n\t\t\"a.b\"\n\t],\n\t// Extensions"));
        assert!(text.contains("\"unwantedRecommendations\": [\n\t]"));
        assert_eq!(add(&text, "a.b"), text);
        assert_eq!(add("{\"recommendations\":[/* none */]}", "a.b"), {
            "{\"recommendations\":[/* none */\"a.b\"]}"
        });
        assert!(add("\u{feff}{}", "a.b").starts_with("\u{feff}{\n"));
    }

    #[test]
    fn removing_an_id_leaves_the_comments_of_the_others() {
        let raw =
            "{\n\t\"recommendations\": [\n\t\t\"a.b\", // one\n\t\t\"c.d\",\n\t\t\"e.f\"\n\t]\n}\n";
        assert_eq!(drop(raw, "c.d"), raw.replace("\t\t\"c.d\",\n", ""));
        assert_eq!(
            drop(raw, "e.f"),
            raw.replace("\"c.d\",\n\t\t\"e.f\"", "\"c.d\"")
        );
        assert_eq!(drop(raw, "a.b"), raw.replace("\"a.b\", ", ""));
        assert_eq!(drop(raw, "x.y"), raw);
        let line = r#"{"recommendations": ["a.b", "C.D", "e.f", "c.d"]}"#;
        assert_eq!(drop(line, "c.d"), r#"{"recommendations": ["a.b", "e.f"]}"#);
        assert_eq!(
            drop(line, "a.b"),
            r#"{"recommendations": ["C.D", "e.f", "c.d"]}"#
        );
        assert_eq!(
            drop(r#"{"recommendations": ["a.b"]}"#, "a.b"),
            r#"{"recommendations": []}"#
        );
    }

    #[test]
    fn an_id_is_only_in_one_of_the_lists() {
        let raw = r#"{"recommendations":["a.b"],"unwantedRecommendations":["C.d"]}"#;
        assert_eq!(
            add(raw, "c.d"),
            r#"{"recommendations":["a.b", "c.d"],"unwantedRecommendations":[]}"#
        );
        let text = change(raw, false, List::Unwanted, "a.b", true).unwrap();
        let data = jsonc(&text).unwrap();
        assert_eq!(data["recommendations"], json!([]));
        assert_eq!(data["unwantedRecommendations"], json!(["C.d", "a.b"]));
    }

    #[test]
    fn a_workspace_file_keeps_its_folders_and_settings() {
        let raw = "{\n  \"folders\": [{\"path\": \".\"}], // here\n  \"settings\": {}\n}\n";
        let text = change(raw, true, List::Wanted, "a.b", true).unwrap();
        assert_eq!(
            text,
            "{\n  \"folders\": [{\"path\": \".\"}], // here\n  \"settings\": {},\n  \"extensions\": {\n    \"recommendations\": [\n      \"a.b\"\n    ]\n  }\n}\n"
        );
        let text = change(&text, true, List::Unwanted, "a.b", true).unwrap();
        assert!(text.contains(
            "\"recommendations\": [\n    ],\n    \"unwantedRecommendations\": [\n      \"a.b\"\n    ]\n"
        ));
        assert_eq!(change(raw, true, List::Wanted, "a.b", false).unwrap(), raw);
    }

    #[test]
    fn editing_starts_with_a_list_to_fill() {
        let raw = "{\n  \"folders\": [],\n}\n";
        let text = with_list(raw, true).unwrap();
        assert_eq!(
            text,
            "{\n  \"folders\": [],\n  \"extensions\": {\n    \"recommendations\": []\n  },\n}\n"
        );
        assert_eq!(with_list(&text, true).unwrap(), text);
        assert!(with_list("[]", true).is_err());
    }

    #[test]
    fn files_that_have_another_form_stay_as_they_are() {
        for raw in [
            "[]",
            "{bad",
            r#"{"recommendations":"a.b"}"#,
            r#"{"recommendations":[],"recommendations":[]}"#,
        ] {
            assert!(change(raw, false, List::Wanted, "a.b", true).is_err());
        }
        assert!(change(r#"{"extensions":[]}"#, true, List::Wanted, "a.b", true).is_err());
    }

    #[test]
    fn the_cursor_goes_behind_the_last_recommendation() {
        let at = |raw, workspace| {
            let pos = position(raw, workspace).unwrap();
            (pos.line, pos.character)
        };
        assert_eq!(at(TEMPLATE, false), (2, 21));
        assert_eq!(
            at("\u{feff}{\"recommendations\":[\n\"ä.😀\",\n]}", false),
            (1, 6)
        );
        let raw = "{\"extensions\":{\"recommendations\":[]}}";
        assert_eq!(at(raw, true), (0, 34));
        assert!(position("{", false).is_err());
    }
}
