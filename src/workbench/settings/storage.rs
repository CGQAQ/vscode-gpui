//! Saved workspaces and language overrides are nested JSONC objects. A
//! property edit must not rewrite sibling entries, comments or other scopes.
use super::*;
use crate::jsonc::edit::{self, Step, Style};

/// New lines get the indentation of the others.
fn style(text: &str) -> Style<'static> {
    let four = document::indentation::Indent {
        tab_size: 4,
        insert_spaces: true,
        indent_size: None,
    };
    let found = four.detect(text);
    Style {
        tab: found.tab_size,
        spaces: found.insert_spaces,
        eol: "\n",
    }
}

fn commented(text: &str) -> Result<bool> {
    let mut both = text.bytes().zip(stripped(text)?);
    Ok(both.any(|(a, b)| a == b'/' && b == b' '))
}

/// Replaces only the parts that change, so that comments and the order of
/// everything else stay.
pub(in crate::workbench) fn write(
    text: &str,
    path: &[Step],
    old: Option<&Value>,
    new: Option<&Value>,
) -> Result<String> {
    if old == new {
        return Ok(text.to_owned());
    }
    let inside = |step| [path, &[step]].concat();
    match (old, new) {
        (Some(Value::Object(old)), Some(Value::Object(new))) => {
            let added = new.keys().filter(|name| !old.contains_key(*name));
            let mut names = old.keys().chain(added);
            names.try_fold(text.to_owned(), |text, name| {
                let path = inside(Step::Key(name));
                write(&text, &path, old.get(name), new.get(name))
            })
        }
        (Some(Value::Array(old)), Some(Value::Array(new))) if old.len() == new.len() => {
            (0..old.len()).try_fold(text.to_owned(), |text, at| {
                let path = inside(Step::At(at));
                write(&text, &path, old.get(at), new.get(at))
            })
        }
        _ => {
            ensure!(
                !edit::twice(text, path)?,
                "Duplicate key. Edit settings.json directly."
            );
            let place = edit::find(text, path)?.unwrap_or(0..0);
            if let (Some(Value::Array(_)), Some(Value::Array(_))) = (old, new) {
                ensure!(
                    !commented(&text[place.clone()])?,
                    "Use Open JSON to add or remove entries in a commented list."
                );
            }
            match new {
                Some(new) if !place.is_empty() => Ok(edit::replaced(text, place, new, style(text))),
                Some(new) => edit::set(text, path, Some(new), style(text)),
                None => {
                    // Code - OSS also removes the comments before and behind it.
                    let short = edit::set(text, path, None, style(text))?;
                    let long = edit::without(text, path)?;
                    let same = edit::comments(&short) == edit::comments(&long);
                    Ok(if same { short } else { long })
                }
            }
        }
    }
}

pub(super) fn change(raw: &str, keys: &[&str], value: Option<&Value>) -> Result<String> {
    if let Some(rest) = raw.strip_prefix('\u{feff}') {
        return Ok(format!("\u{feff}{}", change(rest, keys, value)?));
    }
    let raw = if raw.trim().is_empty() { "{}" } else { raw };
    let before = jsonc(raw)?;
    ensure!(before.is_object(), "Expected a settings object");
    let path: Vec<_> = keys.iter().map(|key| Step::Key(key)).collect();
    let old = keys.iter().try_fold(&before, |value, key| value.get(key));
    // Removing the final map override removes its parent. Parsing can collapse
    // duplicate property names and erase comments.
    if let (Some(Value::Object(map)), None) = (old, value)
        && map.len() == 1
        && let Some(place) = edit::find(raw, &path)?
    {
        let name = map.keys().next().map(|name| Step::Key(name));
        let path = path.iter().copied().chain(name).collect::<Vec<_>>();
        ensure!(
            !edit::twice(raw, &path)? && !commented(&raw[place])?,
            "Use Open JSON to remove the last entry in a commented map."
        );
    }
    let result = write(raw, &path, old, value)?;
    let after = jsonc(&result)?;
    let new = keys.iter().try_fold(&after, |value, key| value.get(key));
    ensure!(
        new == value && others(&before, keys) == others(&after, keys),
        "Could not update settings safely"
    );
    Ok(result)
}

/// Everything but the setting.
fn others(all: &Value, keys: &[&str]) -> Value {
    let mut rest = all.clone();
    let Some((key, outer)) = keys.split_last() else {
        return Value::Null;
    };
    let mut at = &mut rest;
    for name in outer {
        // The change can make an object on the way.
        at = match at.as_object_mut() {
            Some(object) => object.entry(*name).or_insert_with(|| json!({})),
            None => return rest,
        };
    }
    if let Some(object) = at.as_object_mut() {
        object.shift_remove(*key);
    }
    rest
}

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub(in crate::workbench) enum Scope {
    #[default]
    User,
    Workspace,
    Folder(PathBuf),
}

impl Scope {
    pub fn label(&self, project: &workspace::Project) -> String {
        match self {
            Self::User => "User".into(),
            Self::Workspace => "Workspace".into(),
            Self::Folder(root) => project
                .folders
                .iter()
                .find(|f| f.path == *root)
                .map(|f| format!("Folder · {}", f.name))
                .unwrap_or_else(|| "Removed folder".into()),
        }
    }

    pub fn available(project: &workspace::Project) -> Vec<Scope> {
        let mut scopes = vec![Self::User];
        if !project.is_empty() || project.file.is_some() {
            scopes.push(Self::Workspace);
        }
        if project.multi() {
            scopes.extend(project.folders.iter().map(|f| Self::Folder(f.path.clone())));
        }
        scopes
    }

    pub fn supports(&self, preference: &host::Preference, language: &str) -> bool {
        if !language.is_empty() && preference.scope != "language-overridable" {
            return false;
        }
        match self {
            Self::User => true,
            Self::Workspace => !matches!(preference.scope.as_str(), "application" | "machine"),
            Self::Folder(_) => matches!(
                preference.scope.as_str(),
                "resource" | "language-overridable" | "machine-overridable"
            ),
        }
    }

    pub fn layer<'a>(&self, settings: &'a Settings) -> Option<&'a Value> {
        match self {
            Self::User => Some(&settings.user),
            Self::Workspace => Some(&settings.workspace),
            Self::Folder(path) => settings
                .folders
                .iter()
                .find(|(p, _)| p == path)
                .map(|(_, v)| v),
        }
    }

    pub fn slot<'a>(&self, settings: &'a Settings, key: &str, language: &str) -> Option<&'a Value> {
        let layer = self.layer(settings)?;
        if language.is_empty() {
            layer.get(key)
        } else {
            layer.get(language::tag(language))?.get(key)
        }
    }

    pub fn effective<'a>(
        &self,
        settings: &'a Settings,
        preference: &'a host::Preference,
        language: &str,
        project: &workspace::Project,
    ) -> (&'a Value, String) {
        if let Some(value) = settings.policies.get(&preference.key) {
            return (value, "Policy".into());
        }
        let mut scopes = vec![Scope::User, Scope::Workspace];
        if matches!(self, Self::Folder(_)) {
            scopes.push(self.clone());
        }
        let files = scopes.iter().map(|scope| {
            scope
                .layer(settings)
                .filter(|_| scope.supports(preference, ""))
        });
        let layers = std::iter::once(Some(&settings.defaults))
            .chain(files)
            .collect::<Vec<_>>();
        let language = if self.supports(preference, language) {
            language
        } else {
            ""
        };
        if let Some((i, tag, value)) = language::resolve(&layers, &preference.key, language) {
            let mut label = match i {
                0 => "Default".into(),
                _ => scopes[i - 1].label(project),
            };
            if !tag.is_empty() {
                label.push(' ');
                label.push_str(tag);
            }
            (value, label)
        } else {
            (&preference.default, "Default".into())
        }
    }

    /// `user` is the file for the settings of the user.
    fn path(&self, project: &workspace::Project, user: &Path) -> Result<PathBuf> {
        let root = match self {
            Self::User => {
                ensure!(
                    !user.parent().is_some_and(Path::is_symlink),
                    "Cannot write linked user settings"
                );
                return Ok(user.into());
            }
            Self::Workspace if project.multi() => {
                let path = project
                    .file
                    .as_ref()
                    .context("Save the workspace to a file first.")?;
                ensure!(
                    path.is_file() && !path.is_symlink() && workspace::canonicalize(path)? == *path,
                    "Workspace file changed"
                );
                return Ok(path.clone());
            }
            Self::Workspace => {
                &project
                    .folders
                    .first()
                    .context("Open a folder to give it settings of its own.")?
                    .path
            }
            Self::Folder(path) => {
                ensure!(
                    project.multi() && project.is_root(path),
                    "This folder is no longer part of the workspace"
                );
                path
            }
        };
        ensure!(
            root.is_dir() && workspace::canonicalize(root)? == *root,
            "Workspace folder changed"
        );
        let dir = root.join(".vscode");
        ensure!(
            !dir.is_symlink(),
            "Cannot write settings through a symbolic link"
        );
        Ok(dir.join("settings.json"))
    }

    /// The file with one setting, or with most of them.
    pub(super) fn file(
        &self,
        app: &mut Workbench,
        key: &str,
        cx: &mut Context<Workbench>,
    ) -> Result<PathBuf> {
        ensure!(
            self == &Self::User || (app.require_trust(cx) && !app.folder_changes.pending),
            "Workspace settings are unavailable"
        );
        let path = self.path(&app.workspace.project, &app.user_file(key)?)?;
        ensure!(!path.is_symlink(), "Cannot edit a linked settings file");
        Ok(path)
    }

    /// Read only the layers that contribute to a draft at this scope.
    pub(super) fn current(
        &self,
        project: &workspace::Project,
        files: &Files,
        dirty: impl Fn(&Path) -> bool,
    ) -> Result<Settings> {
        let check = |path: &Path| -> Result<()> {
            ensure!(!path.is_symlink(), "Cannot edit linked settings.");
            ensure!(
                !dirty(path),
                "Save or revert edits to inherited settings first."
            );
            Ok(())
        };
        let load = |scope: &Scope| -> Result<Value> {
            let path = scope.path(project, &files.own)?;
            check(&path)?;
            let mut data = read(&path, json!({}))?;
            if scope == &Self::Workspace && project.file.is_some() {
                data = data.get("settings").cloned().unwrap_or_else(|| json!({}));
            }
            ensure!(data.is_object(), "Settings must be an object.");
            super::spread(&mut data);
            Ok(data)
        };
        files.all().try_for_each(check)?;
        let mut settings = Settings {
            user: files.load()?,
            ..Default::default()
        };
        ensure!(settings.user.is_object(), "Settings must be an object.");
        super::spread(&mut settings.user);
        if self != &Self::User && (!project.multi() || project.file.is_some()) {
            settings.workspace = load(&Self::Workspace)?;
        }
        if let Self::Folder(folder) = self {
            settings.folders.push((folder.clone(), load(self)?));
        }
        Ok(settings)
    }

    pub(super) fn save(
        &self,
        path: &Path,
        workspace_file: bool,
        language: &str,
        key: &str,
        expected: Option<&Value>,
        value: Option<&Value>,
    ) -> Result<Value> {
        let new = !path.try_exists()?;
        ensure!(
            !path.is_symlink() && (!new || !workspace_file),
            "Settings file changed"
        );
        if !new {
            ensure!(
                fs::metadata(path)?.len() <= 2 * 1024 * 1024,
                "Settings file exceeds 2 MiB"
            );
        }
        let file = if new {
            document::FileContents::default()
        } else {
            document::read(path)?
        };
        ensure!(
            file.encoding == document::Encoding::Utf8,
            "Expected UTF-8 settings"
        );
        let raw = file
            .original
            .strip_prefix('\u{feff}')
            .unwrap_or(&file.original);
        let existing = if raw.trim().is_empty() {
            json!({})
        } else {
            jsonc(raw)?
        };
        let layer = if workspace_file {
            existing.get("settings")
        } else {
            Some(&existing)
        };
        ensure!(
            language::target(language, layer)? == language,
            "The language group changed on disk. Review the latest target."
        );
        let tag = language::tag(language);
        let mut keys = Vec::new();
        if workspace_file {
            keys.push("settings");
        }
        if !language.is_empty() {
            keys.push(tag.as_str());
        }
        keys.push(key);
        // Settings can also be inside of others, such as `"editor": {}`.
        let known = |mut all: Value| {
            let mut settings = match workspace_file {
                true => all["settings"].take(),
                false => all,
            };
            super::spread(&mut settings);
            settings
        };
        let before = known(existing);
        let own = &keys[usize::from(workspace_file)..];
        let current = own.iter().try_fold(&before, |all, name| all.get(*name));
        ensure!(
            current == expected,
            "The value changed on disk. Review the latest value before editing."
        );
        let next = change(raw, &keys, value)?;
        ensure!(
            next.len() + 3 * usize::from(file.bom) <= 2 * 1024 * 1024,
            "Settings would exceed 2 MiB"
        );
        let snapshot = known(jsonc(&next)?);
        fs::create_dir_all(path.parent().context("Missing settings folder")?)?;
        document::save_eol(path, &next, &file, new, false)?;
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collections_preserve_comments_order_and_unrecognized_fields() -> Result<()> {
        let raw = r#"{ "layout": { "width" : 8, /* keep */ "private": {"a":1,}, "visible":true, },
            "colors": [ "red", /* first */ "🦀", ], }"#;
        let changed = change(
            raw,
            &["layout"],
            Some(&json!({"width":9,"private":{"a":1},"compact":true})),
        )?;
        let parts = [
            "\"width\"",
            "9,",
            "/* keep */",
            "\"private\"",
            "\"compact\"",
            "/* first */",
        ];
        let places = parts.map(|part| changed.find(part));
        assert!(places.is_sorted() && places[0].is_some(), "{changed}");
        assert!(!changed.contains("visible"));
        let next = change(&changed, &["colors"], Some(&json!(["red", "green"])))?;
        assert_eq!(next, changed.replace("🦀", "green"));
        assert!(change(&changed, &["colors"], Some(&json!(["red"]))).is_err());
        assert!(change(r#"{"map":{"a":1,"a":2}}"#, &["map"], Some(&json!({"a":3}))).is_err());
        Ok(())
    }

    #[test]
    fn final_map_removal_rejects_duplicate_members_and_comments_before_writing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("settings.json");
        for raw in [
            r#"{"demo.map":{"a":1,"a":2}}"#,
            r#"{"demo.map":{/* keep */ "a":2}}"#,
        ] {
            fs::write(&path, raw)?;
            assert!(
                Scope::User
                    .save(&path, false, "", "demo.map", Some(&json!({"a":2})), None)
                    .is_err()
            );
            assert_eq!(fs::read_to_string(&path)?, raw);
        }
        assert_eq!(
            change(r#"{"demo.map":{"a":2}}"#, &["demo.map"], None)?,
            "{}"
        );
        Ok(())
    }

    #[test]
    fn language_edits_preserve_comments_crlf_and_workspace_metadata() -> Result<()> {
        let source = "\u{feff}{\r\n  \"folders\": [], // don't touch\r\n  \"settings\": { \"[rust]\": { /* local */ \"demo.width\": 8, // setting\r\n \"other\": \"🦀\", }, },\r\n  \"tasks\": {\"version\":\"2.0.0\"}\r\n}\r\n";
        let keys = &["settings", "[rust]", "demo.width"];
        let changed = change(source, keys, Some(&json!(2)))?;
        assert_eq!(changed, source.replace(": 8,", ": 2,"));
        let reset = change(&changed, keys, None)?;
        assert_eq!(reset, source.replace("\"demo.width\": 8,", ""));
        let created = change(&reset, &["settings", "[go]", "demo.width"], Some(&json!(3)))?;
        assert_eq!(jsonc(&created)?["settings"]["[go]"]["demo.width"], 3);
        assert!(!created.replace("\r\n", "").contains('\n'));
        Ok(())
    }

    #[test]
    fn reset_handles_final_and_only_members_without_orphan_commas() -> Result<()> {
        for (input, key, expected) in [
            (r#"{"a":1,"b":2}"#, "b", json!({"a":1})),
            (r#"{"a":1,"b":2, /* trailing, */ }"#, "b", json!({"a":1})),
            (r#"{"a":1,/* , */}"#, "a", json!({})),
            (r#"{"a":1,"b":2}"#, "a", json!({"b":2})),
            (r#"{"a":1}"#, "missing", json!({"a":1})),
        ] {
            assert_eq!(jsonc(&change(input, &[key], None)?)?, expected);
        }
        assert!(change(r#"{"x":1,"x":2}"#, &["x"], None).is_err());
        assert!(change(r#"{"[rust]":false}"#, &["[rust]", "a"], Some(&json!(2))).is_err());
        Ok(())
    }

    #[test]
    fn settings_file_edits_reject_stale_values_and_preserve_unrelated_changes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("settings.json");
        let scope = Scope::User;
        let save = |old: Option<&Value>, new: Option<&Value>| {
            scope.save(&path, false, "rust", "demo.width", old, new)
        };
        save(None, Some(&json!(3)))?;
        let other = r#"{"foo":"unrelated", "[rust]":{"demo.width":4}}"#;
        fs::write(&path, other)?;
        assert!(save(Some(&json!(3)), Some(&json!(7))).is_err());
        assert_eq!(fs::read_to_string(&path)?, other);
        assert_eq!(
            save(Some(&json!(4)), None)?,
            json!({"foo":"unrelated","[rust]":{}})
        );
        Ok(())
    }

    #[test]
    fn target_checks_current_project_membership_and_refuses_replaced_folder() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let base = workspace::canonicalize(dir.path())?;
        let first = base.join("first");
        let second = base.join("second");
        fs::create_dir_all(&first)?;
        fs::create_dir_all(&second)?;
        let project = workspace::Project::open(vec![first.clone(), second.clone()])?;
        assert!(Scope::Workspace.path(&project, &base).is_err());
        assert!(Scope::Folder(base.clone()).path(&project, &base).is_err());
        let target = Scope::Folder(second.clone());
        assert_eq!(
            target.path(&project, &base)?,
            second.join(".vscode/settings.json")
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&first, second.join(".vscode"))?;
            assert!(target.path(&project, &base).is_err());
        }
        Ok(())
    }

    #[test]
    fn scope_eligibility_and_sources_follow_language_precedence() -> Result<()> {
        let root = PathBuf::from("api");
        let project = workspace::Project::single(root.clone());
        let mut settings = Settings {
            user: json!({"demo.width":2,"[rust]":{"demo.width":5}}),
            workspace: json!({"demo.width":3}),
            folders: vec![(root.clone(), json!({"demo.width":7}))],
            ..Default::default()
        };
        let mut schema = host::Preference {
            key: "demo.width".into(),
            scope: "language-overridable".into(),
            default: json!(1),
            ..Default::default()
        };
        let folder = Scope::Folder(root);
        let resolved = |settings: &Settings, lang, schema: &host::Preference| {
            let (value, source) = folder.effective(settings, schema, lang, &project);
            (value.clone(), source)
        };
        assert_eq!(
            resolved(&settings, "rust", &schema),
            (json!(5), "User [rust]".into())
        );
        assert_eq!(resolved(&settings, "go", &schema).0, json!(7));
        settings.folders[0].1["[rust]"] = json!({"demo.width":9});
        assert_eq!(resolved(&settings, "rust", &schema).0, json!(9));
        schema.scope = "resource".into();
        assert!(folder.supports(&schema, ""));
        assert!(!folder.supports(&schema, "rust"));
        schema.scope = "window".into();
        assert!(!folder.supports(&schema, ""));
        assert_eq!(resolved(&settings, "", &schema).0, json!(3));
        schema.scope = "machine".into();
        assert!(!Scope::Workspace.supports(&schema, ""));
        assert_eq!(resolved(&settings, "", &schema).0, json!(2));

        // An extension may give a language another default.
        settings = Settings {
            defaults: json!({"[rust]":{"demo.width":8}}),
            ..Default::default()
        };
        schema.scope = "language-overridable".into();
        assert_eq!(
            resolved(&settings, "go", &schema),
            (json!(1), "Default".into())
        );
        let changed = (json!(8), "Default [rust]".into());
        assert_eq!(resolved(&settings, "rust", &schema), changed);
        Ok(())
    }
}
