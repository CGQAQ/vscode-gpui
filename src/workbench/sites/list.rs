//! The file with the rules. All windows and profiles share it.
use crate::{document, jsonc, workbench::settings};
use anyhow::{Context as _, Result, ensure};
use serde_json::Value;
use std::path::PathBuf;

const NEW: &str = r#"// Links matching one or more entries in the list below can be opened without link protection.
// The following examples show what entries can look like:
// - "https://example.com": Matches this specific domain using https
// - "https://example.com:8080": Matches this specific domain on this port using https
// - "https://example.com:*": Matches this specific domain on any port using https
// - "https://example.com/foo": Matches https://example.com/foo and https://example.com/foo/bar,
//   but not https://example.com/foobar or https://example.com/bar
// - "https://*.example.com": Matches example.com and all domains below it using https
// - "example.com": Matches this specific domain using either http or https
// - "*.example.com": Matches example.com and all domains below it using either http or https
// - "http://192.168.0.1": Matches this specific IP using http
// - "http://192.168.0.*": Matches all IPs with this prefix using http
// - "*": Matches all domains using either http or https
//
// Pages of this computer, such as "localhost", are always trusted.
//
// You can use the "Manage Trusted Domains" command to open this file.
// Save this file to apply the trusted domains rules.
[
	// "https://example.com"
]
"#;

fn path() -> Result<PathBuf> {
    let path = settings::profile()?.join("trusted-domains.jsonc");
    ensure!(!path.is_symlink(), "The file is a symbolic link");
    Ok(path)
}

/// The file, which may be new.
pub fn file() -> Result<PathBuf> {
    let path = path()?;
    if !path.try_exists()? {
        std::fs::create_dir_all(path.parent().context("Missing settings folder")?)?;
        document::save(&path, NEW, &Default::default(), true)?;
    }
    Ok(path)
}

/// A file with an error in it trusts nothing.
pub fn read() -> Vec<String> {
    let rules = path().and_then(|path| jsonc::read(&path, Value::Null));
    let rules = rules.unwrap_or_default();
    let texts = rules
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    texts.map(str::to_owned).collect()
}

/// Trusts one more site. Comments and other rules stay as they are.
pub fn add(rule: &str) -> Result<()> {
    if read().iter().any(|known| known == rule) {
        return Ok(());
    }
    let path = file()?;
    let saved = document::read(&path)?;
    document::save(&path, &with(&saved.text, rule)?, &saved, false)?;
    Ok(())
}

fn with(text: &str, rule: &str) -> Result<String> {
    let rule = serde_json::to_string(rule)?;
    let plain = jsonc::stripped(text)?;
    let start = jsonc::skip(&plain, 0);
    if start == plain.len() {
        return Ok(format!("{text}[\n\t{rule}\n]\n"));
    }
    ensure!(plain[start] == b'[', "Expected a list in the file");
    let (mut at, mut last) = (start, None);
    loop {
        at = jsonc::skip(&plain, at + 1);
        if plain.get(at) == Some(&b']') {
            break;
        }
        let end = jsonc::end(&plain, at)?;
        last = Some(end);
        at = jsonc::skip(&plain, end);
        if plain.get(at) != Some(&b',') {
            break;
        }
    }
    ensure!(
        plain.get(at) == Some(&b']'),
        "The list in the file has no end"
    );
    let (place, new) = match last {
        Some(end) => (end, format!(",\n\t{rule}")),
        None => {
            let line = text[start + 1..].starts_with(['\n', '\r']);
            (
                start + 1,
                format!("\n\t{rule}{}", if line { "" } else { "\n" }),
            )
        }
    };
    let (before, after) = text.split_at(place);
    Ok(format!("{before}{new}{after}"))
}

/// Where to write the first rule, or where it is.
pub fn first(text: &str) -> usize {
    let Ok(plain) = jsonc::stripped(text) else {
        return 0;
    };
    let start = jsonc::skip(&plain, 0);
    if plain.get(start) != Some(&b'[') {
        return 0;
    }
    let at = jsonc::skip(&plain, start + 1);
    match plain.get(at) {
        None | Some(b']') => start + 1,
        Some(_) => at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(text: &str) -> Value {
        jsonc::jsonc(text).unwrap()
    }

    #[test]
    fn a_new_rule_leaves_the_rest_of_the_file_alone() {
        let one = with(NEW, "https://a.test").unwrap();
        assert_eq!(rules(&one), serde_json::json!(["https://a.test"]));
        assert_eq!(one.replace("\n\t\"https://a.test\"", ""), NEW);
        let two = with(&one, "*.b.test").unwrap();
        let expected =
            "[\n\t\"https://a.test\",\n\t\"*.b.test\"\n\t// \"https://example.com\"\n]\n";
        assert!(two.ends_with(expected), "{two}");
        for (text, expected) in [
            ("", "[\n\t\"x\"\n]\n"),
            ("[]", "[\n\t\"x\"\n]"),
            ("[\"a\",]", "[\"a\",\n\t\"x\",]"),
            ("[ /* ] */ ]", "[\n\t\"x\"\n /* ] */ ]"),
        ] {
            assert_eq!(with(text, "x").unwrap(), expected);
        }
        for text in ["{}", "[\"a\"", "[\"a\" \"b\"]", "/* "] {
            assert!(with(text, "x").is_err(), "{text}");
        }
    }

    #[test]
    fn the_cursor_starts_in_the_list() {
        assert!(NEW[..first(NEW)].ends_with("[") && NEW[first(NEW)..].starts_with("\n\t//"));
        assert_eq!(first("// [\n[ \"a\", \"b\"]"), 7);
        assert_eq!((first("{}"), first(""), first("[")), (0, 0, 1));
    }
}
