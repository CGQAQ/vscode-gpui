use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use std::{fs, path::Path};

// Strip JSONC comments and trailing commas outside strings. Preserve offsets so
// that a syntax error still identifies the original location.
pub fn stripped(raw: &str) -> Result<Vec<u8>> {
    let mut text = raw.trim_start_matches('\u{feff}').as_bytes().to_vec();
    let mut i = 0;
    let mut comma = None;
    while i < text.len() {
        match text[i] {
            b'"' => {
                comma = None;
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
                comma = Some(i);
                i += 1;
            }
            b'}' | b']' => {
                if let Some(at) = comma.take() {
                    text[at] = b' ';
                }
                i += 1;
            }
            c => {
                if !c.is_ascii_whitespace() {
                    comma = None;
                }
                i += 1;
            }
        }
    }
    Ok(text)
}

pub fn jsonc(raw: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&stripped(raw)?)?)
}

pub fn read(path: &Path, default: Value) -> Result<Value> {
    if !path.try_exists()? {
        return Ok(default);
    }
    let meta = fs::metadata(path)?;
    ensure!(
        meta.is_file() && meta.len() <= 2 * 1024 * 1024,
        "Expected a JSON file under 2 MiB"
    );
    let raw = fs::read_to_string(path)?;
    if raw.trim().is_empty() {
        return Ok(default);
    }
    jsonc(&raw).with_context(|| format!("Invalid JSONC in {}", path.display()))
}
