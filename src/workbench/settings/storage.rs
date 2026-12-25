//! Saved workspaces and language overrides are nested JSONC objects. A
//! property edit must not rewrite sibling entries, comments or other scopes.
use super::*;

// Preserve opaque siblings, comments and ordering when a map is edited.
// Avoid reassigning comments to different entries when a list changes length.
fn replace_value(raw: &str, before: &Value, after: &Value) -> Result<String> {
    if let (Some(old), Some(new)) = (before.as_object(), after.as_object()) {
        let mut result = raw.to_owned();
        for (name, was) in old {
            if new.get(name) != Some(was) {
                result = change(&result, &[name], new.get(name))?;
            }
        }
        for (name, value) in new {
            if !old.contains_key(name) {
                result = change(&result, &[name], Some(value))?;
            }
        }
        ensure!(
            jsonc(&result)? == *after,
            "Could not update this object safely."
        );
        return Ok(result);
    }
    if let (Some(old), Some(new)) = (before.as_array(), after.as_array()) {
        let plain = stripped(raw)?;
        if old.len() == new.len() {
            let mut next = String::new();
            let mut last = 0;
            for (was, value) in old.iter().zip(new) {
                let start = crate::jsonc::skip(&plain, crate::jsonc::skip(&plain, last) + 1);
                let end = crate::jsonc::end(&plain, start)?;
                next.push_str(&raw[last..start]);
                if was == value {
                    next.push_str(&raw[start..end]);
                } else {
                    next.push_str(&value.to_string());
                }
                last = end;
            }
            next.push_str(&raw[last..]);
            ensure!(
                jsonc(&next)? == *after,
                "Could not update this list safely."
            );
            return Ok(next);
        }
        ensure!(
            !raw.bytes().zip(plain).any(|(a, b)| a == b'/' && b == b' '),
            "Use Open JSON to add or remove entries in a commented list."
        );
    }
    Ok(after.to_string())
}

pub(super) fn change(raw: &str, keys: &[&str], value: Option<&Value>) -> Result<String> {
    if let Some(rest) = raw.strip_prefix('\u{feff}') {
        return Ok(format!("\u{feff}{}", change(rest, keys, value)?));
    }
    let (key, rest) = keys.split_first().context("Missing setting name")?;
    let raw = if raw.trim().is_empty() { "{}\n" } else { raw };
    let mut expected = jsonc(raw)?;
    let object = expected
        .as_object_mut()
        .context("Expected a settings object")?;
    let mut plain = stripped(raw)?;
    let close = plain
        .iter()
        .rposition(|&x| x == b'}')
        .context("Expected object end")?;
    // Keep a trailing comma visible to the scanner, even with a comment
    // after it. Inserting a sentinel property prevents stripped masking it.
    let mut probe = raw[..close].to_owned();
    probe.push_str(" \"_\":null}");
    plain = stripped(&probe)?;
    let skip = |i: &mut usize| {
        while plain.get(*i).is_some_and(u8::is_ascii_whitespace) {
            *i += 1;
        }
    };
    let mut i = plain
        .iter()
        .position(|&x| x == b'{')
        .context("Expected an object")?
        + 1;
    let mut found = None;
    let mut previous = None;
    let mut last = i;
    for _ in 0..=object.len() {
        skip(&mut i);
        if i >= close {
            break;
        }
        let start = i;
        let mut names = serde_json::Deserializer::from_slice(&plain[i..]).into_iter::<String>();
        let name = names.next().context("Missing setting name")??;
        i += names.byte_offset();
        skip(&mut i);
        i += 1;
        skip(&mut i);
        let begin = i;
        let mut values =
            serde_json::Deserializer::from_slice(&plain[i..]).into_iter::<serde::de::IgnoredAny>();
        values.next().context("Missing value")??;
        i += values.byte_offset();
        last = i;
        skip(&mut i);
        let comma = (plain.get(i) == Some(&b',')).then_some(i);
        if name == *key {
            ensure!(
                found.is_none(),
                "Duplicate key. Edit settings.json directly."
            );
            found = Some((start, begin..last, comma.or(previous)));
        }
        previous = comma;
        i += usize::from(comma.is_some());
    }
    ensure!(
        i >= close || plain[i..close].iter().all(u8::is_ascii_whitespace),
        "Duplicate settings. Edit JSON directly."
    );
    let mut result = raw.to_string();
    if let Some((start, span, separator)) = found {
        if rest.is_empty() && value.is_none() {
            // Removing the final map override removes its parent. Check the
            // member in the original JSONC first, since parsing can collapse
            // duplicate property names and erase comments.
            if let Some(map) = object[*key].as_object()
                && map.len() == 1
                && let Some((name, entry)) = map.iter().next()
            {
                let member = &raw[span.clone()];
                change(member, &[name], Some(entry))?;
                ensure!(
                    !member
                        .bytes()
                        .zip(stripped(member)?)
                        .any(|(a, b)| a == b'/' && b == b' '),
                    "Use Open JSON to remove the last entry in a commented map."
                );
            }
            object.remove(*key);
            if let Some(comma) = separator.filter(|&pos| pos >= span.end) {
                result.remove(comma);
            }
            result.replace_range(start..span.end, "");
            if let Some(comma) = separator.filter(|&pos| pos < start) {
                result.remove(comma);
            }
        } else {
            let text = if rest.is_empty() {
                replace_value(&raw[span.clone()], &object[*key], value.unwrap())?
            } else {
                change(&raw[span.clone()], rest, value)?
            };
            object.insert(key.to_string(), jsonc(&text)?);
            result.replace_range(span, &text);
        }
    } else if let Some(value) = value {
        let mut nested = value.clone();
        for key in rest.iter().rev() {
            nested = json!({(*key):nested});
        }
        let prefix = if object.is_empty() { "" } else { "," };
        let nl = if raw.contains("\r\n") { "\r\n" } else { "\n" };
        let suffix = if raw[last..].starts_with('}') { nl } else { "" };
        result.insert_str(
            last,
            &format!("{prefix}{nl}    {}: {nested}{suffix}", json!(key)),
        );
        object.insert(key.to_string(), nested);
    }
    ensure!(
        jsonc(&result)? == expected,
        "Could not update settings safely"
    );
    Ok(result)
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
            Ok(data)
        };
        files.all().try_for_each(check)?;
        let mut settings = Settings {
            user: files.load()?,
            ..Default::default()
        };
        ensure!(settings.user.is_object(), "Settings must be an object.");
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
        let current = keys.iter().try_fold(&existing, |obj, name| obj.get(*name));
        ensure!(
            current == expected,
            "The value changed on disk. Review the latest value before editing."
        );
        let next = change(raw, &keys, value)?;
        ensure!(
            next.len() + 3 * usize::from(file.bom) <= 2 * 1024 * 1024,
            "Settings would exceed 2 MiB"
        );
        let parsed = jsonc(&next)?;
        let snapshot = if workspace_file {
            parsed["settings"].clone()
        } else {
            parsed
        };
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
        assert!(changed.contains(r#""width" : 9, /* keep */ "private": {"a":1,}"#));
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
