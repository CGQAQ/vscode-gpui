//! Native preferences are also available without a running extension host.
use super::profiles::{Files, Part};
use super::*;
use anyhow::{Context as _, Result, ensure};
use std::fs;

/// The data of the editor. Profiles have their own settings and shortcuts in it.
pub(super) fn profile() -> Result<PathBuf> {
    #[cfg(feature = "smoke")]
    if let Some(path) = menus::shortcuts::probe::PROFILE
        .get()
        .or_else(|| probe::PROFILE.get())
        .or_else(|| terminals::profiles::probe::PROFILE.get())
    {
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
    pub folders: Vec<(PathBuf, Value)>,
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
        // A theme that switches between light and dark brings its own font.
        self.refresh_fonts(cx);
        self.refresh_motion(cx);
        self.themes = themes;
    }
}

impl Settings {
    /// With the default profile.
    #[cfg(feature = "smoke")]
    pub fn load(project: &workspace::Project, trusted: bool) -> Result<Self> {
        let files = Files {
            own: profile()?.join("settings.json"),
            ..Default::default()
        };
        Self::read(&files, project, trusted)
    }

    pub fn read(files: &Files, project: &workspace::Project, trusted: bool) -> Result<Self> {
        Self::scoped(files.load()?, project, trusted)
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
        language::resolve(
            &[Some(&self.user), Some(&self.workspace), folder],
            key,
            language,
        )
        .map_or(&Value::Null, |(_, _, value)| value)
    }

    /// An object setting is the union of its layers. A later layer replaces
    /// only the keys that it names.
    pub fn merged(&self, path: Option<&Path>, key: &str) -> serde_json::Map<String, Value> {
        let folder = path
            .and_then(|p| self.folders.iter().find(|(dir, _)| p.starts_with(dir)))
            .map(|(_, v)| v);
        [Some(&self.user), Some(&self.workspace), folder]
            .into_iter()
            .flatten()
            .filter_map(|layer| layer.get(key)?.as_object())
            .flat_map(|rules| rules.clone())
            .collect()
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

pub(super) mod collection;
pub(super) mod commands;
mod contents;
mod defaults;
mod editor;
mod language;
mod others;
mod storage;
pub(super) mod toc;
use contents::Contents;
pub(super) use editor::{Action, Page, text};
pub(super) use others::preferences as other_preferences;
pub(super) use storage::Scope;
#[cfg(feature = "smoke")]
pub(super) mod probe;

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
        let set = |raw, value: Value, keys: &[&str]| storage::change(raw, keys, Some(&value));
        let result = set(raw, json!(7), &["settings", "editor.tabSize"]).unwrap();
        assert_eq!(result, raw.replace(": 3,", ": 7,"));
        let raw = r#"{"folders":[{"path":"."}]}"#;
        let result = set(raw, json!(false), &["settings", "editor.insertSpaces"]).unwrap();
        assert_eq!(
            jsonc(&result).unwrap()["settings"]["editor.insertSpaces"],
            false
        );
        assert!(set(r#"{"settings":[]}"#, json!(0), &["settings", "a"]).is_err());
        let raw = r#"{"settings":{"[rust]":{"editor.tabSize": 3 /* keep */}}}"#;
        let result = set(raw, json!(7), &["settings", "[rust]", "editor.tabSize"]).unwrap();
        assert_eq!(result, raw.replace(": 3", ": 7"));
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
    storage::change(raw, &[key], Some(value))
}

pub(super) fn without(raw: &str, key: &str) -> Result<String> {
    storage::change(raw, &[key], None)
}

impl Workbench {
    pub(super) fn show_preferences(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ix = if let Some(ix) = self.tabs.iter().position(|t| matches!(t, Tab::Settings(_))) {
            ix
        } else {
            let page = Page::new(w, cx);
            self.tabs.push(Tab::Settings(Box::new(page)));
            self.tabs.len() - 1
        };
        let lang = self
            .tabs
            .get(self.active)
            .and_then(Tab::doc)
            .map(|d| d.language().to_owned());
        if let Some(lang) = lang
            && let Tab::Settings(page) = &mut self.tabs[ix]
        {
            page.current_language = lang;
        }
        self.refresh_preferences(cx);
        self.activate(ix, w, cx);
        if let Tab::Settings(page) = &self.tabs[ix] {
            w.focus(&page.focus_target(cx), cx);
        }
    }

    fn preference_path(&self, kind: &str) -> Result<PathBuf> {
        let path = if kind == "settings.workspace" {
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
            ensure!(
                !self.workspace.project.is_empty(),
                "Open a folder to give it settings of its own."
            );
            let dir = self.workspace.root.join(".vscode");
            ensure!(
                !dir.is_symlink(),
                "Cannot write settings through a symbolic link"
            );
            dir.join("settings.json")
        } else if kind == commands::APPLICATION_FILE {
            profile()?.join("settings.json")
        } else if kind == "tasks" {
            profile()?.join("tasks.json")
        } else if kind == "keybindings" {
            self.profiles.file(Part::Keys)?
        } else {
            self.profiles.file(Part::Settings)?
        };
        ensure!(
            !path.is_symlink(),
            "Cannot write settings through a symbolic link"
        );
        fs::create_dir_all(path.parent().context("Missing settings folder")?)?;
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
            self.open_or_create(&path, w, cx)
        })();
        if let Err(e) = result {
            self.message("error", format!("Could not open preferences. {e:#}"), cx);
        }
    }

    /// Open a file with settings or shortcuts, which may not exist yet.
    pub(super) fn open_or_create(
        &mut self,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if !path.try_exists()? {
            fs::create_dir_all(path.parent().context("Missing settings folder")?)?;
            document::save(
                path,
                if path.ends_with(Part::Keys.file()) {
                    "// Place your key bindings in this file to override the defaults\n[\n]\n"
                } else if path.ends_with("tasks.json") {
                    tasks::EMPTY
                } else {
                    "{\n}\n"
                },
                &Default::default(),
                true,
            )?;
        }
        self.open_text(path, Default::default(), w, cx);
        Ok(())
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
        self.write_setting(workspace, &[key], value, cx)
    }

    /// Write a setting below another one, such as `[rust]`.
    pub(super) fn write_setting(
        &mut self,
        workspace: bool,
        keys: &[&str],
        value: Value,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        ensure!(
            !workspace || self.require_trust(cx),
            "Workspace is in Restricted Mode."
        );
        let path = if workspace {
            self.preference_path("settings.workspace")?
        } else {
            self.user_file(keys.last().copied().unwrap_or_default())?
        };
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
        // Work only on the requested subobject of a saved workspace. Retain all
        // comments and formatting in the outer file as well as the settings block.
        let outer = saved.then_some("settings");
        let keys: Vec<_> = outer.into_iter().chain(keys.iter().copied()).collect();
        let next = storage::change(&file.text, &keys, Some(&value))?;
        let mut snapshot = jsonc(&next)?;
        if saved {
            snapshot = snapshot["settings"].take();
        }
        document::save(&path, &next, &file, new)?;
        if workspace {
            self.settings.workspace = snapshot;
        } else {
            self.saved_user(snapshot)?;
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
