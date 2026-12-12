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
fn stripped(raw: &str) -> Result<Vec<u8>> {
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

fn jsonc(raw: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&stripped(raw)?)?)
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
    pub fn load(root: &Path, trusted: bool) -> Result<Self> {
        let user = read(&profile()?.join("settings.json"), json!({}))?;
        let workspace = if trusted {
            read(&root.join(".vscode/settings.json"), json!({}))?
        } else {
            json!({})
        };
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

impl Settings {
    pub fn tab_size(&self, language: &str) -> TabSize {
        TabSize {
            tab_size: self
                .get("editor.tabSize", language)
                .as_u64()
                .unwrap_or(4)
                .clamp(1, 32) as usize,
            hard_tabs: self.get("editor.insertSpaces", language) == false,
        }
    }
}

pub(super) struct Page {
    pub filter: Entity<InputState>,
    pub workspace: bool,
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

// Locate top-level properties in the comment-masked copy. Change only the
// requested value, preserving other properties, comments, BOM and line endings.
fn updated(raw: &str, key: &str, value: &Value) -> Result<String> {
    let raw = if raw.trim().is_empty() { "{}\n" } else { raw };
    let plain = stripped(raw)?;
    let mut expected: Value = serde_json::from_slice(&plain)?;
    expected
        .as_object_mut()
        .context("Settings must be an object")?
        .insert(key.into(), value.clone());
    let mut i = 0;
    let skip = |i: &mut usize| {
        while plain.get(*i).is_some_and(u8::is_ascii_whitespace) {
            *i += 1;
        }
    };
    skip(&mut i);
    i += 1;
    let mut insert = i;
    let mut found = None;
    let mut empty = true;
    loop {
        skip(&mut i);
        if plain[i] == b'}' {
            break;
        }
        if !empty {
            i += 1;
            skip(&mut i);
        }
        let mut keys = serde_json::Deserializer::from_slice(&plain[i..]).into_iter::<String>();
        let name = keys.next().context("Missing key")??;
        i += keys.byte_offset();
        skip(&mut i);
        i += 1;
        skip(&mut i);
        let mut values =
            serde_json::Deserializer::from_slice(&plain[i..]).into_iter::<serde::de::IgnoredAny>();
        values.next().context("Missing setting")??;
        let end = i + values.byte_offset();
        if name == key {
            ensure!(
                found.is_none(),
                "Duplicate key. Edit settings.json directly."
            );
            found = Some(i..end);
        }
        empty = false;
        i = end;
        insert = end;
    }
    let mut result = raw.to_string();
    if let Some(range) = found {
        result.replace_range(range, &value.to_string());
    } else {
        let prefix = if empty { "" } else { "," };
        let suffix = if raw[insert..].starts_with('}') {
            "\n"
        } else {
            ""
        };
        result.insert_str(
            insert,
            &format!("{prefix}\n    {}: {value}{suffix}", json!(key)),
        );
    }
    ensure!(
        jsonc(&result)? == expected,
        "Could not update settings safely"
    );
    Ok(result)
}

impl Workbench {
    pub(super) fn show_preferences(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ix = if let Some(ix) = self.tabs.iter().position(|t| matches!(t, Tab::Settings(_))) {
            ix
        } else {
            let filter = cx.new(|cx| InputState::new(w, cx).placeholder("Search settings"));
            cx.subscribe(&filter, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
            self.tabs.push(Tab::Settings(Page {
                filter,
                workspace: false,
            }));
            self.tabs.len() - 1
        };
        self.activate(ix, false, w, cx);
        if let Tab::Settings(page) = &self.tabs[ix] {
            w.focus(&page.filter.focus_handle(cx), cx);
        }
    }

    fn preference_path(&self, kind: &str) -> Result<PathBuf> {
        let dir = if kind == "settings.workspace" {
            let dir = self.workspace.root.join(".vscode");
            ensure!(
                !dir.is_symlink(),
                "Cannot write settings through a symbolic link"
            );
            dir
        } else {
            profile()?
        };
        let path = dir.join(if kind == "keybindings" {
            "keybindings.json"
        } else {
            "settings.json"
        });
        ensure!(
            !path.is_symlink(),
            "Cannot write settings through a symbolic link"
        );
        fs::create_dir_all(dir)?;
        Ok(path)
    }

    pub(super) fn open_preference_file(
        &mut self,
        kind: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = (|| -> Result<()> {
            let path = self.preference_path(kind)?;
            if !path.try_exists()? {
                document::save(
                    &path,
                    if kind == "keybindings" {
                        "[\n]\n"
                    } else {
                        "{\n}\n"
                    },
                    &Default::default(),
                    true,
                )?;
            }
            self.open_text(&path, Default::default(), w, cx);
            Ok(())
        })();
        if let Err(e) = result {
            self.message("error", format!("Could not open preferences. {e:#}"), cx);
        }
    }

    pub(super) fn set_preference(
        &mut self,
        workspace: bool,
        key: &str,
        value: Value,
        cx: &mut Context<Self>,
    ) {
        if workspace && !self.require_trust(cx) {
            return;
        }
        let result = (|| -> Result<()> {
            let path = self.preference_path(if workspace {
                "settings.workspace"
            } else {
                "settings.user"
            })?;
            if let Some(ix) = self.index(&path.canonicalize().unwrap_or(path.clone())) {
                ensure!(
                    !self.tabs[ix].dirty(),
                    "Save or revert your settings.json edits first."
                );
            }
            let new = !path.try_exists()?;
            let file = if new {
                document::FileContents::default()
            } else {
                document::read(&path)?
            };
            let next = updated(&file.text, key, &value)?;
            let snapshot = jsonc(&next)?;
            document::save(&path, &next, &file, new)?;
            if workspace {
                self.settings.workspace = snapshot;
            } else {
                self.settings.user = snapshot;
            }
            self.apply_settings(cx);
            Ok(())
        })();
        if let Err(e) = result {
            self.message("error", format!("Could not update preferences. {e:#}"), cx);
        }
    }
}

#[cfg(test)]
mod preference_tests {
    use super::*;
    #[test]
    fn preserves_jsonc_and_nested_properties() {
        let s = "{\n  // prefs\n  \"[rust]\": {\"editor.tabSize\": 8,},\n  \"editor.tabSize\": 2, // comment\n}";
        let t = updated(s, "editor.tabSize", &json!(4)).unwrap();
        assert_eq!(t, s.replace(": 2,", ": 4,"));
        let u = updated(&t, "editor.insertSpaces", &json!(true)).unwrap();
        assert!(u.contains("// comment"));
        assert_eq!(jsonc(&u).unwrap()["editor.insertSpaces"], true);
        assert_eq!(
            jsonc(&updated("{}", "a", &json!("b")).unwrap()).unwrap(),
            json!({"a":"b"})
        );
        assert!(updated(r#"{"a":2, "a":1}"#, "a", &json!(4)).is_err());
        assert!(updated("{", "a", &json!(4)).is_err());
    }
}
