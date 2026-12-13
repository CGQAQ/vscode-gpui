//! Native preferences are also available without a running extension host.
use super::*;
use anyhow::{Context as _, Result, ensure};
use std::fs;

pub(super) fn profile() -> Result<PathBuf> {
    #[cfg(feature = "smoke")]
    if let Some(path) = menus::shortcuts::probe::PROFILE.get() {
        return Ok(path.clone());
    }
    std::env::var_os("CODE_GPUI_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|p| p.join(".code-gpui")))
        .context("Missing profile directory")
}

pub(super) use crate::jsonc::read;
use crate::jsonc::{jsonc, stripped};

#[derive(Clone, Default)]
pub(super) struct Settings {
    pub user: Value,
    pub workspace: Value,
    folders: Vec<(PathBuf, Value)>,
}

impl Workbench {
    pub(super) fn refresh_color_themes(&mut self, selected: Option<&str>, cx: &mut Context<Self>) {
        let mut themes = theme::builtins();
        themes.extend_from_slice(&self.contributed_themes);
        for theme in &mut themes {
            theme.customize(&self.settings.user, &self.settings.workspace);
        }
        let id = selected.or_else(|| self.settings.get("workbench.colorTheme", "").as_str());
        let selected = id
            .and_then(|id| themes.iter().find(|t| t.id == id || t.label == id))
            .unwrap_or(&themes[0]);
        let active = cx.global::<theme::Active>();
        if selected.id != active.id || !self.themes.contains(selected) {
            selected.apply(cx);
        }
        self.themes = themes;
    }
}

impl Settings {
    pub fn load(project: &workspace::Project, trusted: bool) -> Result<Self> {
        let user = read(&profile()?.join("settings.json"), json!({}))?;
        Self::scoped(user, project, trusted)
    }

    fn scoped(user: Value, project: &workspace::Project, trusted: bool) -> Result<Self> {
        let mut workspace = json!({});
        let mut folders = vec![];
        if trusted {
            if let Some(file) = &project.file {
                let raw = read(file, json!({}))?;
                if let Some(settings) = raw.get("settings") {
                    workspace = settings.clone();
                }
            }
            for folder in &project.folders {
                let settings = read(&folder.path.join(".vscode/settings.json"), json!({}))?;
                ensure!(
                    settings.is_object(),
                    "Expected an object in {}/.vscode/settings.json",
                    folder.path.display()
                );
                if project.multi() {
                    folders.push((folder.path.clone(), settings));
                } else {
                    workspace = settings;
                }
            }
        }
        ensure!(
            user.is_object() && workspace.is_object(),
            "Settings must be JSON objects"
        );
        folders.sort_by_key(|(path, _)| std::cmp::Reverse(path.as_os_str().len()));
        Ok(Self {
            user,
            workspace,
            folders,
        })
    }

    pub fn update_excludes(&self, workspace: &mut Workspace) -> bool {
        workspace.excludes.update(
            &workspace.project,
            &self.user,
            &self.workspace,
            &self.folders,
        )
    }

    pub fn get(&self, key: &str, language: &str) -> &Value {
        self.at(None, key, language)
    }

    pub fn at(&self, path: Option<&Path>, key: &str, language: &str) -> &Value {
        let folder = path
            .and_then(|p| self.folders.iter().find(|(dir, _)| p.starts_with(dir)))
            .map(|(_, v)| v);
        let language = format!("[{language}]");
        let scopes = [folder, Some(&self.workspace), Some(&self.user)];
        scopes
            .into_iter()
            .flatten()
            .find_map(|scope| scope.get(&language)?.get(key))
            .or_else(|| {
                scopes
                    .into_iter()
                    .flatten()
                    .find_map(|scope| scope.get(key))
            })
            .unwrap_or(&Value::Null)
    }

    pub fn tab_size(&self, path: Option<&Path>, language: &str) -> TabSize {
        TabSize {
            tab_size: self
                .at(path, "editor.tabSize", language)
                .as_u64()
                .unwrap_or(4)
                .clamp(1, 32) as usize,
            hard_tabs: self.at(path, "editor.insertSpaces", language) == false,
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
    fn nested_settings_preserve_the_entire_workspace() {
        let raw = r#"{
          // keep the folder list
          "folders": [{"path":"."}],
          "settings": {/* keep */ "editor.tabSize": 3,},
          "tasks": {"version":"2.0.0"},
        }"#;
        let result = update_object(raw, "settings", &json!(7), Some("editor.tabSize")).unwrap();
        assert_eq!(result, raw.replace(": 3,", ": 7,"));
        let raw = r#"{"folders":[{"path":"."}]}"#;
        let result =
            update_object(raw, "settings", &json!(false), Some("editor.insertSpaces")).unwrap();
        assert_eq!(
            jsonc(&result).unwrap()["settings"]["editor.insertSpaces"],
            false
        );
        assert!(update_object(r#"{"settings":[]}"#, "settings", &json!(0), Some("a")).is_err());
    }

    #[test]
    fn nested_folder_overrides_are_local_and_require_trust() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = workspace::canonicalize(tmp.path())?;
        let file = base.join("Sample.code-workspace");
        fs::write(
            &file,
            r#"{"folders":[{"path":"."},{"path":"src"}],"settings":{"editor.tabSize":2}}"#,
        )?;
        fs::create_dir_all(base.join("src/.vscode"))?;
        fs::write(
            base.join("src/.vscode/settings.json"),
            r#"{"editor.tabSize":5,"[rust]":{"editor.tabSize":6}}"#,
        )?;
        let project = workspace::Project::open(vec![file])?;
        let editor = Settings::scoped(json!({}), &project, true)?;
        let src = base.join("src/test.rs");
        assert_eq!(editor.tab_size(Some(&base), "go").tab_size, 2);
        assert_eq!(editor.tab_size(Some(&src), "go").tab_size, 5);
        assert_eq!(editor.tab_size(Some(&src), "rust").tab_size, 6);
        let restricted = Settings::scoped(json!({}), &project, false)?;
        assert!(restricted.folders.is_empty());
        assert_eq!(restricted.workspace, json!({}));
        Ok(())
    }
    #[test]
    fn language_and_folder_precedence() {
        let s = Settings {
            user: json!({"files.autoSave":"off","[rust]":{"files.autoSave":"onFocusChange"}}),
            workspace: json!({"files.autoSave":"afterDelay"}),
            folders: vec![],
        };
        assert_eq!(s.get("files.autoSave", "rust"), "onFocusChange");
        assert_eq!(s.get("files.autoSave", "go"), "afterDelay");
    }
}

// Locate top-level properties in the comment-masked copy. Change only the
// requested value, preserving other properties, comments, BOM and line endings.
pub(super) fn updated(raw: &str, key: &str, value: &Value) -> Result<String> {
    update_object(raw, key, value, None)
}

// Work only on the requested subobject of a saved workspace. Retain all
// comments and formatting in the outer file as well as the settings block.
fn update_object(raw: &str, key: &str, value: &Value, nested: Option<&str>) -> Result<String> {
    if let Some(rest) = raw.strip_prefix('\u{feff}') {
        return Ok(format!(
            "\u{feff}{}",
            update_object(rest, key, value, nested)?
        ));
    }
    let raw = if raw.trim().is_empty() { "{}\n" } else { raw };
    let plain = stripped(raw)?;
    let mut expected: Value = serde_json::from_slice(&plain)?;
    let object = expected
        .as_object_mut()
        .context("Settings must be an object")?;
    let mut replacement = value.clone();
    if let Some(inner) = nested {
        replacement = object.get(key).cloned().unwrap_or_else(|| json!({}));
        replacement
            .as_object_mut()
            .context("Expected workspace settings to be an object")?
            .insert(inner.to_owned(), value.clone());
    }
    object.insert(key.into(), replacement.clone());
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
        let text = match nested {
            Some(inner) => updated(&raw[range.clone()], inner, value)?,
            None => value.to_string(),
        };
        result.replace_range(range, &text);
    } else {
        let prefix = if empty { "" } else { "," };
        let suffix = if raw[insert..].starts_with('}') {
            "\n"
        } else {
            ""
        };
        result.insert_str(
            insert,
            &format!("{prefix}\n    {}: {replacement}{suffix}", json!(key)),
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
            if self.workspace.project.multi() {
                let file = self
                    .workspace
                    .project
                    .file
                    .as_ref()
                    .context("Save the workspace to a file first.")?;
                ensure!(
                    file.is_file() && !file.is_symlink(),
                    "Workspace file is missing or has been replaced by a symbolic link"
                );
                return Ok(file.clone());
            }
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
        if let Err(e) = self.write_preference(workspace, key, value, cx) {
            self.message("error", format!("Could not update preferences. {e:#}"), cx);
        }
    }

    pub(super) fn write_preference(
        &mut self,
        workspace: bool,
        key: &str,
        value: Value,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(
            !workspace || self.require_trust(cx),
            "Workspace is in Restricted Mode."
        );
        let path = self.preference_path(if workspace {
            "settings.workspace"
        } else {
            "settings.user"
        })?;
        if let Some(ix) = self.index(&workspace::canonicalize(&path).unwrap_or(path.clone())) {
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
        let saved = workspace && self.workspace.project.file.is_some();
        let next = if saved {
            update_object(&file.text, "settings", &value, Some(key))?
        } else {
            updated(&file.text, key, &value)?
        };
        let mut snapshot = jsonc(&next)?;
        if saved {
            snapshot = snapshot["settings"].take();
        }
        document::save(&path, &next, &file, new)?;
        if workspace {
            self.settings.workspace = snapshot;
        } else {
            self.settings.user = snapshot;
        }
        self.apply_settings(cx);
        Ok(())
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
