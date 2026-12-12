//! Native preferences are also available without a running extension host.
use super::*;
use anyhow::{Context as _, Result, ensure};
use std::fs;

pub(super) fn profile() -> Result<PathBuf> {
    std::env::var_os("CODE_GPUI_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|p| p.join(".code-gpui")))
        .context("Missing profile directory")
}

// Strip JSONC comments and trailing commas outside strings. Preserve offsets so
// that a syntax error still identifies the original location.
fn jsonc(raw: &str) -> Result<Value> {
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
    Ok(serde_json::from_slice(&text)?)
}

pub(super) fn read(path: &Path, default: Value) -> Result<Value> {
    if !path.try_exists()? {
        return Ok(default);
    }
    let meta = fs::metadata(path)?;
    ensure!(
        meta.is_file() && meta.len() <= 2 * 1024 * 1024,
        "Expected a settings file under 2 MiB"
    );
    let raw = fs::read_to_string(path)?;
    if raw.trim().is_empty() {
        return Ok(default);
    }
    jsonc(&raw).with_context(|| format!("Invalid JSONC in {}", path.display()))
}

#[derive(Default)]
pub(super) struct Settings {
    pub user: Value,
    pub workspace: Value,
}

impl Settings {
    pub fn load(root: &Path) -> Result<Self> {
        let user = read(&profile()?.join("settings.json"), json!({}))?;
        let workspace = read(&root.join(".vscode/settings.json"), json!({}))?;
        ensure!(
            user.is_object() && workspace.is_object(),
            "Settings must be JSON objects"
        );
        Ok(Self { user, workspace })
    }

    pub fn get(&self, key: &str, language: &str) -> &Value {
        let language = format!("[{language}]");
        self.workspace
            .get(&language)
            .and_then(|v| v.get(key))
            .or_else(|| self.user.get(&language).and_then(|v| v.get(key)))
            .or_else(|| self.workspace.get(key))
            .unwrap_or(&self.user[key])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn jsonc_handles_comments_trailing_commas_escapes_and_unicode() {
        let value = jsonc(
            r#"{// 🦀
            "url":"https://example.org/\"/* */", /* one */ "list": [1,2, // two
            ],}"#,
        )
        .unwrap();
        assert_eq!(value["url"], "https://example.org/\"/* */");
        assert_eq!(value["list"], json!([1, 2]));
        assert!(jsonc("/* unterminated").is_err());
        assert!(jsonc("{bad}").is_err());
    }
    #[test]
    fn language_and_folder_precedence() {
        let s = Settings {
            user: json!({"files.autoSave":"off","[rust]":{"files.autoSave":"onFocusChange"}}),
            workspace: json!({"files.autoSave":"afterDelay"}),
        };
        assert_eq!(s.get("files.autoSave", "rust"), "onFocusChange");
        assert_eq!(s.get("files.autoSave", "go"), "afterDelay");
    }
}
