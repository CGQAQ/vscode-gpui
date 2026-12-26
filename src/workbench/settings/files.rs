//! Settings and shortcuts as JSON, alone or beside all of their defaults.
use super::*;
use halves::{SHOW_DEFAULT_KEYS as DEFAULT_KEYS, SHOW_DEFAULTS as DEFAULTS, SPLIT_JSON as SPLIT};
use host::Preference;
use std::ops::Range;

/// The page, whatever the settings say.
pub(in crate::workbench) const PAGE: &str = "workbench.action.openSettings2";
const EDITOR: &str = "workbench.settings.editor";
pub(super) const ADVANCED: &str = "workbench.settings.alwaysShowAdvancedSettings";

/// Where the name of a setting starts, and where its value is.
pub(in crate::workbench) fn find(text: &str, keys: &[&str]) -> Option<(usize, Range<usize>)> {
    let shift = text.len() - text.trim_start_matches('\u{feff}').len();
    let plain = stripped(text).ok()?;
    let mut area = 0..plain.len();
    let mut name = 0;
    for key in keys {
        let value = crate::jsonc::member(&plain[area.clone()], key).ok()??;
        let value = area.start + value.start..area.start + value.end;
        let before = &text[shift + area.start..shift + value.start];
        name = area.start + before.rfind(&json!(key).to_string())?;
        area = value;
    }
    Some((shift + name, shift + area.start..shift + area.end))
}

/// The place inside of a value where something is missing.
fn inside(text: &str, value: &Range<usize>) -> usize {
    match text[value.clone()].starts_with(['{', '[']) {
        true => value.start + 1,
        false => value.end,
    }
}

fn is_language(key: &str) -> bool {
    key.starts_with('[') && key.ends_with(']')
}

/// The setting that a search asks for, if it is just one.
fn named(query: &str) -> &str {
    let query = query.trim();
    query.strip_prefix("@id:").unwrap_or(query).trim()
}

/// What an extension wants to see, such as `{"key": "[css]", "edit": true}`.
pub(in crate::workbench) fn wanted(arg: &Value) -> Option<(&str, bool)> {
    let wanted = &arg["revealSetting"];
    Some((wanted["key"].as_str()?, wanted["edit"] == true))
}

/// Shows the page with the settings of the file in front.
pub(in crate::workbench) const SAME: &str = "_workbench.openUserSettingsEditor";

impl Workbench {
    /// Whose settings a file has, if it is one for them.
    pub(in crate::workbench) fn scope_of_file(&self, path: &Path) -> Option<Scope> {
        let first = settings::profile().map(|dir| dir.join("settings.json"));
        let own = self.profiles.file(profiles::Part::Settings);
        if [first, own].iter().flatten().any(|file| file == path) {
            return Some(Scope::User);
        }
        if self.settings_of_computer().is_some_and(|own| own == path) {
            return Some(Scope::There);
        }
        let project = &self.workspace.project;
        let mut folders = project.folders.iter();
        let folder = folders.find(|folder| folder.path.join(".vscode/settings.json") == path)?;
        Some(match project.multi() {
            false => Scope::Workspace,
            true => Scope::Folder(folder.path.clone()),
        })
    }

    pub(in crate::workbench) fn show_same_settings(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let front = self.tabs.get(self.modal_tab().unwrap_or(self.active));
        if let Some(scope) = front.and_then(|tab| self.scope_of_file(tab.path()?)) {
            self.show_scope(scope, None, w, cx);
        }
    }

    fn prefers_json(&self) -> bool {
        self.settings.get(EDITOR, "") == "json"
    }

    /// Open the settings of the user in the editor that the settings name.
    pub(in crate::workbench) fn open_settings(
        &mut self,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = arg.as_str().or_else(|| arg["query"].as_str());
        let json = arg["jsonEditor"]
            .as_bool()
            .unwrap_or_else(|| self.prefers_json());
        if query.is_some() || !json {
            return self.show_settings(query, w, cx);
        }
        self.open_preference_file("settings.user", w, cx);
        self.reveal_wanted(arg, w, cx);
    }

    pub(super) fn open_scope(
        &mut self,
        scope: Scope,
        query: Option<&str>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.prefers_json() {
            return self.show_scope(scope, query, w, cx);
        }
        match self.open_scope_file(&scope, w, cx) {
            Ok(()) => {
                if let Some(query) = query {
                    self.reveal_setting(named(query), false, w, cx);
                }
            }
            Err(error) => self.message(
                "error",
                format!("Could not open preferences. {error:#}"),
                cx,
            ),
        }
    }

    pub(super) fn open_language_settings(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.prefers_json() {
            self.open_preference_file("settings.user", w, cx);
            self.reveal_setting(&format!("[{id}]"), true, w, cx);
        } else {
            self.show_settings(Some(&format!("@lang:{id}")), w, cx);
        }
    }

    pub(in crate::workbench) fn reveal_wanted(
        &mut self,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((key, edit)) = wanted(arg) {
            self.reveal_setting(key, edit, w, cx);
        }
    }

    /// Go to a setting in the file in front. With `edit` it is added first.
    pub(super) fn reveal_setting(
        &mut self,
        key: &str,
        edit: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::doc) else {
            return;
        };
        let saved = doc.path.as_deref().is_some_and(|path| {
            (path.extension()).is_some_and(|ending| ending.eq_ignore_ascii_case("code-workspace"))
        });
        let keys: Vec<_> = saved
            .then_some("settings")
            .into_iter()
            .chain([key])
            .collect();
        let text = doc.text.clone();
        if let Some((name, value)) = find(&text, &keys) {
            let at = if edit { inside(&text, &value) } else { name };
            super::super::finder::reveal(&doc.editor, &(at..at), cx);
            doc.editor.update(cx, |state, cx| {
                state.set_selections(vec![(at..at, false)], cx)
            });
            return;
        }
        if !edit || doc.readonly.is_some() {
            return;
        }
        let default = if is_language(key) {
            json!({})
        } else {
            let mut all = view::preferences::native().chain(self.preferences.iter().cloned());
            let Some(item) = all.find(|item| item.key == key) else {
                return;
            };
            defaults::value(&item)
        };
        let Ok(changed) = storage::change(&text, &keys, Some(&default)) else {
            return;
        };
        if let Some((_, value)) = find(&changed, &keys) {
            let at = changed[..inside(&changed, &value)].encode_utf16().count();
            let stop = serde_json::from_value(json!({"index": 0, "start": at, "end": at}));
            self.insert_suggestion(changed, None, stop.into_iter().collect(), w, cx);
        }
    }

    /// Open a file with settings or shortcuts. The defaults can be beside it.
    pub(super) fn open_setting_file(
        &mut self,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let keys = path.ends_with(Part::Keys.file());
        if !keys || self.settings.get(DEFAULT_KEYS, "") != true {
            return self.open_or_create(path, w, cx);
        }
        self.show_default_keys(w, cx);
        let placement = host::Placement {
            column: Some(-2),
            preview: Some(false),
            ..Default::default()
        };
        self.open_or_create_at(path, placement, w, cx)
    }
}

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    let row = |key: &str, title: &str, help: &str| Preference {
        key: key.into(),
        title: format!("Workbench · Settings: {title}"),
        help: help.into(),
        kind: "boolean".into(),
        scope: "window".into(),
        default: json!(false),
        ..Default::default()
    };
    [
        Preference {
            kind: "string".into(),
            default: json!("ui"),
            choices: vec![json!("ui"), json!("json")],
            descriptions: vec![
                "The page with all settings.".into(),
                "The JSON file.".into(),
            ],
            ..row(EDITOR, "Editor", "What opens to change your settings.")
        },
        row(
            DEFAULTS,
            "Open Default Settings",
            "Show all default settings beside a JSON file with settings.",
        ),
        row(
            SPLIT,
            "Use Split JSON",
            "Show a JSON file with settings beside the default settings.",
        ),
        row(
            DEFAULT_KEYS,
            "Open Default Keybindings",
            "Show all default shortcuts beside the JSON file with your shortcuts.",
        ),
        row(
            ADVANCED,
            "Always Show Advanced Settings",
            "Show settings for experts, too. Without this, search for `@tag:advanced` to see them.",
        ),
    ]
    .into_iter()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_setting_is_found_between_comments_and_in_a_workspace() {
        let text = "{\n  // \"a.size\": 1\n  \"a.list\": [\"a.size\"],\n  \"a.size\": 4,\n  \"[css]\": {}\n}";
        let (name, value) = find(text, &["a.size"]).unwrap();
        assert!(text[name..].starts_with("\"a.size\": 4"));
        assert_eq!(&text[value.clone()], "4");
        assert_eq!(inside(text, &value), value.end);
        let (_, value) = find(text, &["[css]"]).unwrap();
        assert_eq!(&text[inside(text, &value)..], "}\n}");
        assert_eq!(find(text, &["a.other"]), None);
        assert_eq!(find("{", &["a.size"]), None);

        for mark in ["", "\u{feff}"] {
            let text = format!(
                "{mark}{}",
                r#"{"folders": [], "settings": {"é": 1, "a.size": 2}}"#
            );
            let (name, value) = find(&text, &["settings", "a.size"]).unwrap();
            assert_eq!(&text[name..value.end], "\"a.size\": 2");
            assert_eq!(find(&text, &["a.size"]), None);
        }
    }

    #[test]
    fn a_new_setting_gets_the_cursor_between_its_braces() {
        let text = storage::change("{\n}\n", &["[css]"], Some(&json!({}))).unwrap();
        let (_, value) = find(&text, &["[css]"]).unwrap();
        let at = inside(&text, &value);
        assert_eq!(
            (&text[..at], &text[at..]),
            ("{\n    \"[css]\": {", "}\n}\n")
        );
    }

    #[test]
    fn extensions_name_the_setting_that_they_want() {
        let arg = json!({"revealSetting": {"key": "[css]", "edit": true}});
        assert_eq!(wanted(&arg), Some(("[css]", true)));
        assert_eq!(wanted(&json!({"revealSetting": {}})), None);
        assert_eq!(named(" @id:editor.tabSize "), "editor.tabSize");
        assert_eq!(named("editor.tabSize"), "editor.tabSize");
        assert!(is_language("[css][less]") && !is_language("css"));
    }
}
