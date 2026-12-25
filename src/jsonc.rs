use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use std::{fs, ops::Range, path::Path};

pub mod edit;
mod scan;
pub mod tolerant;

// Strip JSONC comments and trailing commas outside strings. Preserve offsets so
// that a syntax error still identifies the original location.
pub fn stripped(raw: &str) -> Result<Vec<u8>> {
    let raw = raw.trim_start_matches('\u{feff}');
    let mut text = raw.as_bytes().to_vec();
    let mut i = 0;
    let mut comma = None;
    // Whether a comma can be too much here, which is so behind a value.
    let mut value = false;
    while i < text.len() {
        match text[i] {
            b'"' => {
                comma = None;
                value = true;
                i += 1;
                while i < text.len() && text[i] != b'"' {
                    i += if text[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            b'/' if text.get(i + 1) == Some(&b'/') => {
                while i < text.len() && !matches!(text[i], b'\n' | b'\r') {
                    text[i] = b' ';
                    i += 1;
                }
            }
            b'/' if text.get(i + 1) == Some(&b'*') => {
                let start = i;
                i += 2;
                while i + 1 < text.len() && &text[i..i + 2] != b"*/" {
                    i += 1;
                }
                ensure!(i + 1 < text.len(), "Unterminated block comment");
                i += 2;
                for b in &mut text[start..i] {
                    if !matches!(*b, b'\n' | b'\r') {
                        *b = b' ';
                    }
                }
            }
            b',' => {
                comma = value.then_some(i);
                value = false;
                i += 1;
            }
            b'}' | b']' => {
                if let Some(at) = comma.take() {
                    text[at] = b' ';
                }
                value = true;
                i += 1;
            }
            b' ' | b'\t' | b'\r' | b'\n' => i += 1,
            c => {
                // Other blanks count as spaces.
                let letter = raw[i..].chars().next().unwrap_or_default();
                let next = i + letter.len_utf8();
                if scan::is_blank(letter) {
                    text[i..next].fill(b' ');
                } else {
                    comma = None;
                    value = !matches!(c, b'{' | b'[' | b':');
                }
                i = next;
            }
        }
    }
    Ok(text)
}

pub fn jsonc(raw: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&stripped(raw)?)?)
}

fn text_of(path: &Path) -> Result<Option<String>> {
    if !path.try_exists()? {
        return Ok(None);
    }
    let meta = fs::metadata(path)?;
    ensure!(
        meta.is_file() && meta.len() <= 2 * 1024 * 1024,
        "Expected a JSON file under 2 MiB"
    );
    Ok(Some(fs::read_to_string(path)?))
}

pub fn read(path: &Path, default: Value) -> Result<Value> {
    let (value, fault) = readable(path, default)?;
    fault.map_or(Ok(value), Err)
}

/// What can be read of a file. If it has mistakes, the first one comes along.
pub fn readable(path: &Path, default: Value) -> Result<(Value, Option<anyhow::Error>)> {
    Ok(match text_of(path)? {
        Some(raw) => found(&raw, path, default),
        None => (default, None),
    })
}

/// The same for the text of a file. One with nothing but comments is as good
/// as none.
pub fn found(raw: &str, path: &Path, default: Value) -> (Value, Option<anyhow::Error>) {
    if stripped(raw).is_ok_and(|plain| plain.trim_ascii().is_empty()) {
        return (default, None);
    }
    match jsonc(raw) {
        Ok(value) => (value, None),
        Err(fault) => {
            let value = tolerant::parse(raw).0.unwrap_or(default);
            let context = format!("Invalid JSONC in {}", crate::remote::label(path));
            (value, Some(fault.context(context)))
        }
    }
}

// Decode only keys. serde_json walks values, so quotes, escapes, nested
// structures and property names in strings do not confuse byte offsets.
pub(crate) fn skip(plain: &[u8], mut at: usize) -> usize {
    while plain.get(at).is_some_and(u8::is_ascii_whitespace) {
        at += 1;
    }
    at
}

pub(crate) fn end(plain: &[u8], at: usize) -> Result<usize> {
    let mut values =
        serde_json::Deserializer::from_slice(&plain[at..]).into_iter::<serde::de::IgnoredAny>();
    values.next().context("Expected a JSON value")??;
    Ok(at + values.byte_offset())
}

pub(crate) fn member(plain: &[u8], key: &str) -> Result<Option<Range<usize>>> {
    let mut at = skip(plain, 0);
    ensure!(plain.get(at) == Some(&b'{'), "Expected a JSON object");
    let mut found = None;
    loop {
        at = skip(plain, at + 1);
        if plain.get(at) == Some(&b'}') {
            break;
        }
        let key_end = end(plain, at)?;
        let name = serde_json::from_slice::<String>(&plain[at..key_end])?;
        let start = skip(plain, skip(plain, key_end) + 1);
        let stop = end(plain, start)?;
        if name == key {
            ensure!(found.is_none(), "Ambiguous duplicate JSON key: {key}");
            found = Some(start..stop);
        }
        at = skip(plain, stop);
        if plain.get(at) != Some(&b',') {
            break;
        }
    }
    Ok(found)
}
