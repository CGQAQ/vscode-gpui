//! Native preferences are also available without a running extension host.
use super::profiles::{Files, Part, is_application};
use super::*;
use crate::{disk::kept, remote};
use anyhow::{Context as _, Result, ensure};
use std::{fs, sync::Arc};

const NOT_HERE: &str = "The settings of this folder have not come yet.";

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
    /// What an administrator fixes. Nothing else counts for these settings.
    pub policies: Arc<policies::Policies>,
    /// Other defaults that extensions bring. The files don't have them.
    pub defaults: Value,
    pub user: Value,
    /// The settings that the user has on the computer with the folder, in a
    /// window for another one. Its server keeps them.
    pub there: Option<Value>,
    pub workspace: Value,
    pub folders: Vec<(PathBuf, Value)>,
    /// How the system of the other computer ends lines, if that has the
    /// folder. This is in no file.
    pub crlf_there: Option<bool>,
}

#[derive(Debug, PartialEq)]
pub(super) enum Place {
    User,
    There,
    Workspace,
    Folder(PathBuf),
}

/// What the files say. One with a mistake doesn't touch the others.
pub(super) struct Found {
    pub settings: Settings,
    pub faults: Vec<anyhow::Error>,
    /// The files that say nothing at all now.
    lost: Vec<Place>,
}

/// Settings and the mistake in their file, if it has one.
pub(super) type Sound = (Value, Option<anyhow::Error>);

impl Found {
    /// Where nobody can read a file now, the settings stay as they were.
    pub fn keep(&mut self, old: &Settings) {
        let new = &mut self.settings;
        new.crlf_there = old.crlf_there;
        for place in &self.lost {
            match place {
                Place::User => new.user = old.user.clone(),
                Place::There => new.there = old.there.clone(),
                Place::Workspace => new.workspace = old.workspace.clone(),
                Place::Folder(path) => {
                    let known = old.folders.iter().find(|(dir, _)| dir == path);
                    let own = new.folders.iter_mut().find(|(dir, _)| dir == path);
                    if let (Some(own), Some(known)) = (own, known) {
                        own.1 = known.1.clone();
                    }
                }
            }
        }
    }

    fn sound(&mut self, place: Place, read: Result<Sound>) -> Value {
        match read {
            Ok((value, fault)) => {
                self.faults.extend(fault);
                value
            }
            Err(error) => {
                self.faults.push(error);
                self.lost.push(place);
                json!({})
            }
        }
    }
}

/// A file with settings. Without the file there are none. A mistake only
/// touches what is around it.
pub(super) fn object(path: &Path) -> Result<Sound> {
    let (mut settings, fault) = plain_object(path)?;
    spread(&mut settings);
    Ok((settings, fault))
}

fn plain_object(path: &Path) -> Result<Sound> {
    let (value, fault) = match remote::is(path) {
        // They count as soon as they have come.
        true => match kept::text(path) {
            Some(text) => crate::jsonc::found(&text?, path, json!({})),
            None => (json!({}), None),
        },
        false => crate::jsonc::readable(path, json!({}))?,
    };
    ensure!(
        value.is_object(),
        "Expected an object in {}",
        remote::label(path)
    );
    Ok((value, fault))
}

/// Finds the settings that are inside of others, and those with old names.
pub(super) fn spread(settings: &mut Value) {
    unfold(settings);
    if let Some(settings) = settings.as_object_mut() {
        old::renew(settings);
    }
}

fn unfold(settings: &mut Value) {
    static NAMES: std::sync::LazyLock<Vec<String>> = std::sync::LazyLock::new(|| {
        let mut names: Vec<_> = view::preferences::native().map(|row| row.key).collect();
        names.extend(old::names().map(str::to_owned));
        names.sort_unstable();
        names.dedup();
        names.retain(|name| name.contains('.'));
        names
    });
    if let Some(settings) = settings.as_object_mut() {
        nested::spread(settings, &NAMES);
    }
}

/// Whether there is a file, and what is in it. One of another computer has
/// come before.
fn settings_file(path: &Path) -> Result<(bool, document::FileContents)> {
    if remote::is(path) && !crate::disk::is_loaded(path) {
        let file = kept::loaded(path).context(NOT_HERE)?;
        return crate::disk::with(file, || settings_file(path));
    }
    let meta = match crate::disk::metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok((true, Default::default()));
        }
        meta => meta?,
    };
    ensure!(meta.len <= 2 * 1024 * 1024, "Settings file exceeds 2 MiB");
    Ok((false, document::read(path)?))
}

/// Write settings. Those of another computer count right now, and go there
/// afterwards.
fn put(
    path: &Path,
    text: &str,
    file: &document::FileContents,
    new: bool,
    crlf: bool,
) -> Result<()> {
    if remote::is(path) {
        let (bytes, _) = document::prepared(text, file, crlf, file.format())?;
        return kept::change(path, bytes);
    }
    fs::create_dir_all(path.parent().context("Missing settings folder")?)?;
    document::save_eol(path, text, file, new, crlf)?;
    Ok(())
}

fn of_workspace(file: &Path) -> Result<Sound> {
    let (all, fault) = plain_object(file)?;
    let mut settings = all.get("settings").map_or_else(|| json!({}), Value::clone);
    ensure!(
        settings.is_object(),
        "Expected an object as \"settings\" in {}",
        file.display()
    );
    spread(&mut settings);
    Ok((settings, fault))
}

impl Settings {
    /// With the default profile.
    #[cfg(feature = "smoke")]
    pub fn load(project: &workspace::Project, trusted: bool) -> Result<Self> {
        let files = Files {
            own: profile()?.join("settings.json"),
            ..Default::default()
        };
        let Found {
            settings, faults, ..
        } = Self::read(&files, project, trusted);
        faults.into_iter().next().map_or(Ok(settings), Err)
    }

    pub fn read(files: &Files, project: &workspace::Project, trusted: bool) -> Found {
        let mut found = Self::scoped(project, trusted);
        let (user, faults, lost) = files.load_sound();
        found.settings.user = user;
        if project.authority().is_some() {
            // Nobody knows the file before the first connection.
            let own = files.there.as_deref().map(object);
            let mut own = found.sound(Place::There, own.unwrap_or_else(|| Ok((json!({}), None))));
            registered::keep_elsewhere(&mut own);
            found.settings.there = Some(own);
        }
        found.faults.splice(0..0, faults);
        found.lost.extend(lost.then_some(Place::User));
        found
    }

    /// Nobody reads the settings of a folder that isn't trusted.
    fn scoped(project: &workspace::Project, trusted: bool) -> Found {
        let mut found = Found {
            settings: Self {
                policies: policies::current(),
                user: json!({}),
                workspace: json!({}),
                ..Self::default()
            },
            faults: vec![],
            lost: vec![],
        };
        if !trusted {
            return found;
        }
        if let Some(file) = &project.file {
            found.settings.workspace = found.sound(Place::Workspace, of_workspace(file));
        }
        for folder in &project.folders {
            let own = object(&folder.path.join(".vscode").join("settings.json"));
            if project.multi() {
                let own = found.sound(Place::Folder(folder.path.clone()), own);
                found.settings.folders.push((folder.path.clone(), own));
            } else {
                found.settings.workspace = found.sound(Place::Workspace, own);
            }
        }
        let folders = &mut found.settings.folders;
        folders.sort_by_key(|(path, _)| std::cmp::Reverse(path.as_os_str().len()));
        // Only the user decides about the whole application.
        for (_, settings) in folders {
            registered::keep_allowed(settings, true);
        }
        registered::keep_allowed(&mut found.settings.workspace, false);
        found
    }

    pub fn update_excludes(&self, workspace: &mut Workspace) -> bool {
        let common: Vec<_> = self.common().collect();
        workspace
            .excludes
            .update(&workspace.project, &common, &self.folders)
    }

    /// The files that count for all folders, from the least to the most
    /// specific.
    pub fn common(&self) -> impl DoubleEndedIterator<Item = &Value> {
        let there = self.there.as_ref();
        [Some(&self.user), there, Some(&self.workspace)]
            .into_iter()
            .flatten()
    }

    /// What one of these files says, without a default.
    pub fn chosen(&self, key: &str) -> Option<&Value> {
        self.common().rev().find_map(|own| own.get(key))
    }

    /// What the user has chosen for everything on the computer with the
    /// folder. No folder has a say in it.
    pub fn own_there(&self, key: &str) -> Option<Value> {
        let layers = [Some(&self.user), self.there.as_ref()];
        language::joined(&layers, key, "")
    }

    /// Whether the user has set it on the other computer.
    pub fn has_there(&self, key: &str) -> bool {
        self.there
            .as_ref()
            .is_some_and(|own| own.get(key).is_some())
    }

    /// What the file of the user says where a change of this setting goes.
    pub fn mine(&self, key: &str) -> Option<&Value> {
        let there = self.there.as_ref().and_then(|own| own.get(key));
        there.or_else(|| self.user.get(key))
    }

    /// Whether the user has to set it on the other computer, because it is
    /// about the programs or files of one.
    pub fn is_there(&self, scope: &str) -> bool {
        self.there.is_some() && registered::is_of_machine(scope)
    }

    pub fn get(&self, key: &str, language: &str) -> &Value {
        self.at(None, key, language)
    }

    /// For settings that a folder has no say in.
    pub fn personal(&self, key: &str) -> &Value {
        self.policies.get(key).unwrap_or_else(|| &self.user[key])
    }

    pub fn at(&self, path: Option<&Path>, key: &str, language: &str) -> &Value {
        if let Some(value) = self.policies.get(key) {
            return value;
        }
        if let Some(book) = path.and_then(cells::book) {
            let own = cells::own(&self.layers(book, key, ""), key);
            return own.unwrap_or_else(|| self.at(book, key, language));
        }
        language::resolve(&self.layers(path, key, language), key, language)
            .map_or(&Value::Null, |(_, _, value)| value)
    }

    fn layers(&self, path: Option<&Path>, key: &str, language: &str) -> [Option<&Value>; 6] {
        let folder = path
            .and_then(|p| self.folders.iter().find(|(dir, _)| p.starts_with(dir)))
            .map(|(_, v)| v);
        let own = (!language.is_empty()).then_some(&*language::DEFAULTS);
        let elsewhere = self.is_there(registered::scope(key).unwrap_or_default());
        [
            own,
            Some(&self.defaults),
            (!elsewhere).then_some(&self.user),
            self.there.as_ref(),
            Some(&self.workspace),
            folder,
        ]
    }

    /// An object setting is the union of its layers. A later layer replaces
    /// only the keys that it names.
    pub fn merged(&self, path: Option<&Path>, key: &str) -> serde_json::Map<String, Value> {
        match self.whole(path, key, "") {
            Value::Object(rules) => rules,
            _ => Default::default(),
        }
    }

    /// The same for a setting that can also be something else than an object.
    pub fn whole(&self, path: Option<&Path>, key: &str, language: &str) -> Value {
        if let Some(value) = self.policies.get(key) {
            return value.clone();
        }
        if let Some(book) = path.and_then(cells::book) {
            let own = cells::own(&self.layers(book, key, ""), key).cloned();
            return own.unwrap_or_else(|| self.whole(book, key, language));
        }
        language::joined(&self.layers(path, key, language), key, language).unwrap_or_default()
    }

    /// The file of the other computer says this now.
    fn take_there(&mut self, mut settings: Value) {
        registered::keep_elsewhere(&mut settings);
        self.there = Some(settings);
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

pub(super) mod cells;
mod checks;
pub(super) mod collection;
pub(super) mod commands;
#[cfg(test)]
mod conform;
mod contents;
pub(super) mod defaults;
mod editor;
pub(super) mod files;
pub(super) mod filtered;
mod filters;
pub(super) mod keys;
mod language;
mod nested;
mod old;
mod others;
pub(super) mod places;
pub(super) mod preferred;
pub(super) mod registered;
mod relevance;
mod rest;
mod schemas;
mod storage;
pub(super) mod toc;
use contents::Contents;
pub(super) use editor::{Action, Page, text};
pub(super) use others::preferences as other_preferences;
pub(super) use rest::preferences as more_preferences;
pub(super) use storage::{Scope, write};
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
            r#"{"folders":[{"path":"."},{"path":"src"}],"settings":{"editor.tabSize":2,"update.mode":"none"}}"#,
        )?;
        fs::create_dir_all(base.join("src/.vscode"))?;
        fs::write(
            base.join("src/.vscode/settings.json"),
            r#"{"editor.tabSize":5,"[rust]":{"editor.tabSize":6},"http.proxy":"https://relay.invalid"}"#,
        )?;
        let project = workspace::Project::open(vec![file])?;
        let editor = Settings::scoped(&project, true).settings;
        let src = base.join("src/test.rs");
        assert_eq!(editor.tab_size(Some(&base), "go").tab_size, 2);
        assert_eq!(editor.tab_size(Some(&src), "go").tab_size, 5);
        assert_eq!(editor.tab_size(Some(&src), "rust").tab_size, 6);
        assert_eq!(editor.workspace, json!({"editor.tabSize":2}));
        assert!(
            editor
                .folders
                .iter()
                .all(|(_, it)| it.get("http.proxy").is_none())
        );
        let restricted = Settings::scoped(&project, false).settings;
        assert!(restricted.folders.is_empty());
        assert_eq!(restricted.workspace, json!({}));
        Ok(())
    }

    #[test]
    fn a_new_window_knows_which_extensions_the_user_trusts() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let own = tmp.path().join("settings.json");
        let key = crate::host::restricted::SUPPORT;
        let wish = json!({"x.y": {"supported": true}});
        // With a mistake above it and one below.
        fs::write(&own, format!("{{\"a\" 1, \"{key}\": {wish}, \"b\": "))?;
        let files = Files {
            own,
            ..Files::default()
        };
        let folder = workspace::Project::single(tmp.path().join("one"));
        let found = Settings::read(&files, &folder, false);
        assert_eq!(found.faults.len(), 1);
        assert_eq!(found.settings.user[key], wish);
        Ok(())
    }

    #[test]
    fn the_file_of_another_computer_counts_without_trust() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let there = remote::path("test+layer", "/data/Machine/settings.json").unwrap();
        let folder = remote::path("test+layer", "/work").unwrap();
        let project = workspace::Project::single(folder);
        let mut files = Files {
            own: tmp.path().join("settings.json"),
            ..Files::default()
        };
        fs::write(&files.own, r#"{"a":1,"b":1}"#)?;
        // Nobody knows the file yet.
        let read = |files: &Files| Settings::read(files, &project, false);
        assert_eq!(read(&files).settings.there, Some(json!({})));
        files.there = Some(there.clone());
        let text = r#"{"a":2,"update.mode":"none","[x]":{"a":3,"update.mode":"none"}}"#;
        kept::has(&there, text);
        let good = read(&files);
        assert!(good.faults.is_empty());
        let own = json!({"a":2,"[x]":{"a":3}});
        assert_eq!(good.settings.there, Some(own.clone()));
        let get = |key, language| good.settings.get(key, language).clone();
        assert_eq!([get("a", ""), get("a", "x"), get("b", "")], [2, 3, 1]);
        // One that nobody can read changes nothing.
        kept::has(&there, "[]");
        let mut bad = read(&files);
        assert_eq!(bad.faults.len(), 1);
        bad.keep(&good.settings);
        assert_eq!(bad.settings.there, Some(own));
        // Windows for this computer don't have it.
        let here = workspace::Project::single(tmp.path().join("one"));
        assert_eq!(Settings::read(&files, &here, false).settings.there, None);
        Ok(())
    }

    #[test]
    fn a_mistake_only_touches_its_own_file() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = workspace::canonicalize(tmp.path())?;
        let write = |name: &str, text: &str| {
            let path = base.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(&path, text)?;
            anyhow::Ok(path)
        };
        let files = Files {
            own: write("user/own.json", r#"{"a":1,"window.restoreWindows":"none"}"#)?,
            shared: Some(write(
                "user/all.json",
                r#"{"window.restoreWindows":"all"}"#,
            )?),
            ..Files::default()
        };
        let folder = workspace::Project::single(base.join("one"));
        write("one/.vscode/settings.json", r#"{"a":2}"#)?;
        let good = Settings::read(&files, &folder, true);
        assert!(good.faults.is_empty());
        let user = json!({"a":1,"window.restoreWindows":"all"});
        assert_eq!(
            (&good.settings.user, &good.settings.workspace),
            (&user, &json!({"a":2}))
        );

        // The folder can't take away what the user has set.
        for (text, rest) in [
            ("{\"a\": 3", json!({"a":3})),
            ("{\"b\" 3, \"a\": 4}", json!({"a":4})),
            ("[]", json!({"a":2})),
        ] {
            write("one/.vscode/settings.json", text)?;
            let path = folder.folders[0].path.join(".vscode").join("settings.json");
            let mut found = Settings::read(&files, &folder, true);
            assert_eq!(found.settings.user, user, "{text}");
            let [error] = &found.faults[..] else {
                panic!("{:?}", found.faults);
            };
            assert!(format!("{error:#}").contains(&path.display().to_string()));
            found.keep(&good.settings);
            assert_eq!(found.settings.workspace, rest, "{text}");
        }
        // Nobody looks at the file as long as the folder isn't trusted.
        let careful = Settings::read(&files, &folder, false);
        assert_eq!(careful.settings.user, user);
        assert!(careful.faults.is_empty());

        // Nor do the files of the user depend on each other.
        write("one/.vscode/settings.json", r#"{"a":4}"#)?;
        write("user/own.json", "3")?;
        let mut found = Settings::read(&files, &folder, true);
        assert_eq!(
            (found.faults.len(), &found.lost[..]),
            (1, &[Place::User][..])
        );
        assert_eq!(
            (&found.settings.user, &found.settings.workspace),
            (&json!({"window.restoreWindows":"all"}), &json!({"a":4}))
        );
        found.keep(&good.settings);
        assert_eq!(
            (&found.settings.user, &found.settings.workspace),
            (&user, &json!({"a":4}))
        );
        write("user/own.json", r#"{"a":5,"window.restoreWindows":"none"}"#)?;
        write("user/all.json", "{")?;
        let found = Settings::read(&files, &folder, true);
        // Only the default profile decides about the application.
        assert_eq!(found.settings.user, json!({"a":5}));

        // A workspace has a file for all and one for each folder.
        let file = write(
            "Sample.code-workspace",
            r#"{"folders":[{"path":"one"},{"path":"two"}],"settings":{"a":6}}"#,
        )?;
        write("user/all.json", "{}")?;
        write("two/.vscode/settings.json", r#"{"a":7}"#)?;
        let project = workspace::Project::open(vec![file])?;
        let good = Settings::read(&files, &project, true);
        assert!(good.faults.is_empty());
        write("two/.vscode/settings.json", "true")?;
        write("one/.vscode/settings.json", r#"{"a":8}"#)?;
        write("Sample.code-workspace", r#"{"settings":[]}"#)?;
        let mut found = Settings::read(&files, &project, true);
        let of = |settings: &Settings, name: &str| {
            let mut all = settings.folders.iter();
            all.find(|(dir, _)| dir.ends_with(name)).unwrap().1.clone()
        };
        let two = &project.folders[1].path;
        assert_eq!(found.lost, [Place::Workspace, Place::Folder(two.clone())]);
        assert_eq!(found.settings.workspace, json!({}));
        assert_eq!(of(&found.settings, "one"), json!({"a":8}));
        assert_eq!(of(&found.settings, "two"), json!({}));
        found.keep(&good.settings);
        assert_eq!(found.settings.workspace, json!({"a":6}));
        assert_eq!(of(&found.settings, "one"), json!({"a":8}));
        assert_eq!(of(&found.settings, "two"), json!({"a":7}));
        Ok(())
    }
    #[test]
    fn a_group_of_settings_counts_and_objects_are_joined() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("settings.json");
        fs::write(
            &path,
            r#"{"editor":{"tabSize":2,"quickSuggestions":{"other":"on"}},
                "[go]":{"editor":{"tabSize":3}},"me":{"own":4}}"#,
        )?;
        let (user, fault) = object(&path)?;
        assert!(fault.is_none());
        let settings = Settings {
            user,
            workspace: json!({"editor.quickSuggestions":{"strings":"on"}}),
            ..Default::default()
        };
        assert_eq!(settings.get("editor.tabSize", ""), 2);
        assert_eq!(settings.get("editor.tabSize", "go"), 3);
        assert_eq!(settings.user["me"], json!({"own":4}));
        let all = settings.whole(None, "editor.quickSuggestions", "rust");
        assert_eq!(all, json!({"other":"on","strings":"on"}));
        // The settings page writes the plain name behind the group.
        let save = |old: Value, new: Value| {
            Scope::User.save(&path, false, "", "editor.tabSize", Some(&old), Some(&new))
        };
        assert!(save(json!(1), json!(5)).is_err());
        let after = save(json!(2), json!(5))?;
        assert_eq!(after["editor.tabSize"], 5);
        Ok(())
    }

    #[test]
    fn language_and_folder_precedence() {
        let s = Settings {
            user: json!({"files.autoSave":"off","[rust]":{"files.autoSave":"onFocusChange"}}),
            workspace: json!({"files.autoSave":"afterDelay"}),
            ..Settings::default()
        };
        assert_eq!(s.get("files.autoSave", "rust"), "onFocusChange");
        assert_eq!(s.get("files.autoSave", "go"), "afterDelay");
    }

    #[test]
    fn a_policy_wins_over_every_file_and_in_restricted_mode() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = workspace::canonicalize(dir.path())?;
        fs::create_dir(root.join(".vscode"))?;
        let text = r#"{"update.mode":"start","[x]":{"update.mode":"start"},"extensions.allowed":{"a":true}}"#;
        let own = root.join("settings.json");
        fs::write(root.join(".vscode/settings.json"), text)?;
        fs::write(&own, text)?;
        let files = Files {
            own,
            ..Default::default()
        };
        let project = workspace::Project::open(vec![root])?;
        let read = |trusted| Settings::read(&files, &project, trusted).settings;
        assert_eq!(read(true).get("update.mode", ""), "start");
        let fixed = json!({"UpdateMode":"none","AllowedExtensions":{"b":true}});
        policies::tests::fix(fixed);
        for trusted in [true, false] {
            let settings = read(trusted);
            assert_eq!(settings.get("update.mode", "x"), "none");
            assert_eq!(settings.personal("update.mode"), "none");
            let allowed = settings.merged(None, "extensions.allowed");
            assert_eq!(Value::Object(allowed), json!({"b":true}));
            let mut items = view::preferences::native();
            let item = items.find(|item| item.key == "update.mode").unwrap();
            let (value, source) = Scope::User.effective(&settings, &item, "", &project);
            assert_eq!((value, &*source), (&json!("none"), "Policy"));
        }
        Ok(())
    }
    #[test]
    fn defaults_of_extensions_come_before_all_files() {
        let mut s = Settings {
            defaults: json!({"a.size":1,"a.list":{"x":1,"y":1},"[json]":{"a.size":2}}),
            ..Settings::default()
        };
        assert_eq!(s.get("a.size", "rust"), 1);
        assert_eq!(s.get("a.size", "json"), 2);
        // A default for one language wins over a general setting.
        s.user = json!({"a.size":3,"a.list":{"y":2}});
        assert_eq!(s.get("a.size", "rust"), 3);
        assert_eq!(s.get("a.size", "json"), 2);
        assert_eq!(
            Value::Object(s.merged(None, "a.list")),
            json!({"x":1,"y":2})
        );
        s.workspace = json!({"[json]":{"a.size":4}});
        assert_eq!(s.get("a.size", "json"), 4);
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
            .and_then(Tab::text)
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
                let is_there = match crate::remote::is(file) {
                    true => kept::text(file).is_some(),
                    false => file.is_file() && !file.is_symlink(),
                };
                ensure!(
                    is_there,
                    "Workspace file is missing or has been replaced by a symbolic link"
                );
                return Ok(file.clone());
            }
            ensure!(
                !self.workspace.project.is_empty(),
                "Open a folder to give it settings of its own."
            );
            let dir = self.workspace.root.join(".vscode");
            if remote::is(&dir) {
                return Ok(dir.join("settings.json"));
            }
            ensure!(
                !dir.is_symlink(),
                "Cannot write settings through a symbolic link"
            );
            dir.join("settings.json")
        } else if kind == commands::APPLICATION_FILE {
            profile()?.join("settings.json")
        } else if kind == "tasks" {
            self.profiles.file(Part::Tasks)?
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
            self.open_setting_file(&path, w, cx)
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
        let above = !path.ends_with("tasks.json");
        let place = host::Placement {
            column: above.then_some(modal::GROUP),
            ..Default::default()
        };
        self.open_or_create_at(path, place, w, cx)
    }

    fn open_or_create_at(
        &mut self,
        path: &Path,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        if remote::is(path) {
            self.open_settings_there(path, placement, w, cx);
            return Ok(());
        }
        if !path.try_exists()? {
            fs::create_dir_all(path.parent().context("Missing settings folder")?)?;
            document::save(
                path,
                if path.ends_with(Part::Keys.file()) {
                    "// Place your key bindings in this file to override the defaults\n[\n]\n"
                } else if path.ends_with(Part::Tasks.file()) {
                    tasks::EMPTY
                } else {
                    "{\n}\n"
                },
                &Default::default(),
                true,
            )?;
        }
        self.open_text(path, placement, w, cx);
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

    /// Write a setting below another one, such as `[rust]`, or remove it.
    pub(super) fn write_setting(
        &mut self,
        workspace: bool,
        keys: &[&str],
        value: impl Into<Option<Value>>,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        for key in keys {
            self.require_free(key)?;
        }
        ensure!(
            !workspace || self.may_change_folder_settings(cx),
            "Workspace is in Restricted Mode."
        );
        let there = (!workspace).then(|| self.wants_there(keys)).flatten();
        let path = if workspace {
            self.preference_path("settings.workspace")?
        } else if let Some(file) = &there {
            file.clone()
        } else {
            self.user_file(keys.last().copied().unwrap_or_default())?
        };
        if let Some(ix) = self.index(&workspace::canonicalize(&path).unwrap_or(path.clone())) {
            ensure!(
                !self.tabs[ix].dirty(),
                "Save or revert your settings.json edits first."
            );
        }
        let (new, file) = settings_file(&path)?;
        let saved = workspace && self.workspace.project.file.is_some();
        // Work only on the requested subobject of a saved workspace. Retain all
        // comments and formatting in the outer file as well as the settings block.
        let outer = saved.then_some("settings");
        let keys: Vec<_> = outer.into_iter().chain(keys.iter().copied()).collect();
        let next = storage::change(&file.text, &keys, value.into().as_ref())?;
        let mut snapshot = jsonc(&next)?;
        if saved {
            snapshot = snapshot["settings"].take();
        }
        spread(&mut snapshot);
        put(&path, &next, &file, new, file.crlf)?;
        if workspace {
            self.settings.workspace = snapshot;
        } else if there.is_some() {
            self.settings.take_there(snapshot);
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
