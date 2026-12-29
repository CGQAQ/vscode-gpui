//! What else is known about a setting than its value: where it is changed too,
//! who changed its default, and why it may not count. The page says that
//! beside the name, like VS Code.
use super::*;
use crate::workbench::locale::phrase;
use host::Preference;
use std::{collections::BTreeSet, sync::LazyLock};

/// The extensions of VS Code that `language::DEFAULTS` come from.
static SOURCES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../host/src/language-default-sources.json"
    ))
    .expect("the bundled sources of defaults are valid")
});

/// Where a setting has a value.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Place {
    /// None stands for the default of the language.
    pub scope: Option<Scope>,
    /// Empty if the value is for all files.
    pub language: String,
}

/// Show a setting where it has another value.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct Visit(pub String, pub Place);

impl Place {
    fn of_language(id: &str) -> Self {
        Self {
            scope: None,
            language: id.into(),
        }
    }

    fn file(&self) -> &'static str {
        match self.scope {
            Some(Scope::Workspace) => "Workspace",
            Some(Scope::There) => "Remote",
            Some(Scope::Folder(_)) => "Folder",
            Some(Scope::User) | None => "User",
        }
    }

    /// The words of a link.
    pub fn label(&self) -> String {
        let language = document::languages::title(&self.language);
        match (&self.scope, self.language.is_empty()) {
            (None, _) => language,
            (_, true) => say(self.file()).into(),
            _ => format!("{language} > {}", say(self.file())),
        }
    }

    /// The same in a sentence that is read aloud.
    fn spoken(&self) -> String {
        if self.language.is_empty() {
            return say(self.file()).into();
        }
        let (file, language) = (self.file().to_lowercase(), self.label());
        let language = language.split(" > ").next().unwrap_or_default();
        phrase(&format!("the {file} scope for {language}")).into_owned()
    }
}

#[derive(Debug, Default, PartialEq)]
pub(in crate::workbench) struct Notes {
    /// `Preview` or `Experimental`.
    pub stage: Option<&'static str>,
    pub advanced: bool,
    /// It doesn't count, because nobody trusts the folder.
    pub untrusted: bool,
    /// An administrator decides.
    pub managed: bool,
    /// All profiles have the same value.
    pub shared: bool,
    /// It has a value where the page is.
    pub here: bool,
    pub places: Vec<Place>,
    /// Languages with another default.
    pub languages: Vec<Place>,
    /// Extensions that changed the default.
    pub sources: Vec<String>,
}

/// "A", "A & B" or "A, B & C".
fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [name] => name.clone(),
        [first @ .., last] => format!("{} & {last}", first.join(", ")),
    }
}

impl Notes {
    /// The place that can stand in the note itself.
    pub fn only(&self) -> Option<&Place> {
        match (&*self.places, &*self.languages) {
            ([place], []) => Some(place),
            _ => None,
        }
    }

    /// The beginning of the note about other places, if there is one.
    pub fn elsewhere(&self) -> Option<&'static str> {
        if self.managed || self.shared || self.places.is_empty() && self.languages.is_empty() {
            return None;
        }
        Some(match (self.only().is_some(), self.here) {
            (true, true) => "Also modified in",
            (true, false) => "Modified in",
            (false, true) => "Also modified elsewhere",
            (false, false) => "Modified elsewhere",
        })
    }

    /// Who changed the default, in a sentence.
    pub fn source(&self) -> Option<String> {
        let names = listed(&self.sources);
        let text = match self.sources.len() {
            0 => return None,
            1 => format!("Default setting value overridden by {names}"),
            _ => format!("Default values have been set by {names}"),
        };
        Some(text)
    }

    /// All of it for a screen reader.
    pub fn spoken(&self) -> String {
        let mut parts: Vec<String> = vec![];
        parts.extend(self.stage.map(|stage| say(stage).into()));
        if self.advanced {
            parts.push(say("Advanced").into());
        }
        if self.untrusted {
            parts.push(say("Workspace untrusted; setting value not applied").into());
        }
        if self.managed {
            // The row says that already.
        } else if self.shared {
            parts.push(say("Setting value retained when switching profiles").into());
        } else if !self.places.is_empty() {
            let start = match self.here {
                true => "Also modified in",
                false => "Modified in",
            };
            let places: Vec<_> = self.places.iter().map(Place::spoken).collect();
            parts.push(format!("{} {}", say(start), places.join(", ")));
        }
        if !self.sources.is_empty() {
            let end = match self.sources.len() {
                1 => "overrides the default value",
                _ => "override the default value",
            };
            let text = format!("{} {end}", listed(&self.sources));
            parts.push(phrase(&text).into_owned());
        }
        if !self.languages.is_empty() {
            let names: Vec<_> = self.languages.iter().map(Place::label).collect();
            let text = format!(
                "Language-specific default values exist for {}",
                names.join(", ")
            );
            parts.push(phrase(&text).into_owned());
        }
        parts.join(". ")
    }
}

/// The languages whose blocks have a setting. Names that nobody knows don't
/// count.
fn languages_with<'a>(layer: &'a Value, key: &str) -> Vec<&'a str> {
    let blocks = layer.as_object().into_iter().flatten();
    let blocks = blocks.filter(|(name, block)| name.starts_with('[') && block.get(key).is_some());
    blocks
        .flat_map(|(name, _)| language::identifiers(name).unwrap_or_default())
        .filter(|id| document::languages::is_known(id))
        .collect()
}

/// Everywhere that a setting has a value, but where the page is. As in VS
/// Code, the page of a folder names the workspace, and not the other way.
fn places(item: &Preference, settings: &Settings, scope: &Scope, language: &str) -> Vec<Place> {
    let key = item.key.as_str();
    let files: Vec<_> = [Scope::Workspace, Scope::There, Scope::User]
        .into_iter()
        .filter(|file| file.counts(settings, item))
        .filter_map(|file| Some((file.layer(settings)?, file)))
        .collect();
    let mut found = vec![];
    for (layer, file) in &files {
        if (!language.is_empty() || file != scope) && layer.get(key).is_some() {
            found.push(Place {
                scope: Some(file.clone()),
                language: String::new(),
            });
        }
    }
    if item.scope != "language-overridable" {
        return found;
    }
    let blocks: Vec<_> = files
        .iter()
        .map(|(layer, file)| (languages_with(layer, key), file))
        .collect();
    let all: BTreeSet<_> = blocks.iter().flat_map(|(ids, _)| ids).copied().collect();
    let here = |id: &str| language == id || language::members(language).contains(&id);
    for id in all {
        for (ids, file) in &blocks {
            if ids.contains(&id) && !(here(id) && *file == scope) {
                found.push(Place {
                    scope: Some((*file).clone()),
                    language: id.into(),
                });
            }
        }
    }
    found
}

/// The other languages for which the default is not the usual one.
fn languages(item: &Preference, settings: &Settings, language: &str) -> Vec<Place> {
    if item.scope != "language-overridable" {
        return vec![];
    }
    let layers = [&*language::DEFAULTS, &settings.defaults].into_iter();
    let ids: BTreeSet<_> = layers
        .flat_map(|layer| languages_with(layer, &item.key))
        .filter(|id| *id != language)
        .collect();
    ids.into_iter().map(Place::of_language).collect()
}

/// `all` is what the extension host says about the extensions that it has.
fn sources(all: &Value, key: &str, language: &str) -> Vec<String> {
    let tag = language::tag(language);
    let own = [all, &SOURCES]
        .into_iter()
        .filter(|_| !language.is_empty())
        .find_map(|from| from.get(&tag)?.get(key));
    match own.or_else(|| all.get(key)) {
        Some(Value::String(name)) => vec![name.clone()],
        Some(Value::Array(names)) => {
            let names = names.iter().filter_map(Value::as_str);
            names.map(String::from).collect()
        }
        _ => vec![],
    }
}

/// The search for a setting at another place. The rest of it stays.
pub(super) fn query(old: &str, key: &str, language: &str) -> String {
    let mut words = vec![format!("@id:{key}")];
    if !language.is_empty() {
        words.push(format!("@lang:{language}"));
    }
    let rest = old.split_whitespace();
    let rest = rest.filter(|word| !word.starts_with("@lang:") && !word.starts_with("@id:"));
    words.extend(rest.map(String::from));
    words.join(" ")
}

impl Workbench {
    pub(in crate::workbench) fn setting_notes(&self, page: &Page, item: &Preference) -> Notes {
        let (settings, language) = (&self.settings, page.language.as_str());
        let managed = settings.policies.get(&item.key).is_some();
        let shared = matches!(&*item.scope, "application" | "application-machine")
            || is_application(&item.key)
            || self.applies_everywhere(&item.key);
        let tagged = |tag: &'static str| filters::tagged(item, tag);
        Notes {
            stage: match (tagged("preview"), tagged("experimental")) {
                (true, _) => Some("Preview"),
                (_, true) => Some("Experimental"),
                _ => None,
            },
            advanced: tagged("advanced"),
            untrusted: matches!(page.scope, Scope::Workspace | Scope::Folder(_))
                && !self.is_trusted(),
            managed,
            shared: page.scope == Scope::User && shared,
            here: !managed && page.scope.slot(settings, &item.key, language).is_some(),
            places: places(item, settings, &page.scope, language),
            languages: languages(item, settings, language),
            sources: sources(&self.default_sources, &item.key, language),
        }
    }

    pub(in crate::workbench) fn visit_setting(
        &mut self,
        visit: &Visit,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preference_action(Action::Visit(visit.clone()), w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(key: &str) -> Preference {
        Preference {
            key: key.into(),
            scope: "language-overridable".into(),
            ..Default::default()
        }
    }

    fn labels(places: &[Place]) -> Vec<String> {
        places.iter().map(Place::label).collect()
    }

    #[test]
    fn other_places_are_all_but_the_one_of_the_page() {
        let settings = Settings {
            user: json!({
                "editor.tabSize": 3, "[rust][go]": {"editor.tabSize": 5},
                "[nobody-knows-it]": {"editor.tabSize": 6}, "[python]": {"editor.wordWrap": "on"},
            }),
            workspace: json!({"editor.tabSize": 2, "[rust]": {"editor.tabSize": 4}}),
            ..Default::default()
        };
        let item = item("editor.tabSize");
        let at = |scope: &Scope, language: &str| {
            labels(&places(&item, &settings, scope, language)).join(", ")
        };
        let folder = Scope::Folder("api".into());
        let rust = "Rust > Workspace, Rust > User";
        assert_eq!(
            at(&Scope::User, ""),
            format!("Workspace, Go > User, {rust}")
        );
        assert_eq!(
            at(&Scope::Workspace, ""),
            format!("User, Go > User, {rust}")
        );
        assert_eq!(
            at(&folder, ""),
            format!("Workspace, User, Go > User, {rust}")
        );
        // With a language, the values for all files are other places as well.
        assert_eq!(
            at(&Scope::User, "rust"),
            "Workspace, User, Go > User, Rust > Workspace"
        );
        assert_eq!(
            at(&Scope::User, "[go][rust]"),
            "Workspace, User, Rust > Workspace"
        );
        // Nothing can set it for a language or in a folder.
        let own = Preference {
            scope: "application".into(),
            ..item.clone()
        };
        assert_eq!(places(&own, &settings, &Scope::User, ""), []);
    }

    #[test]
    fn defaults_of_languages_have_names_and_sources() {
        let settings = Settings {
            defaults: json!({"[python]": {"editor.insertSpaces": true}}),
            ..Default::default()
        };
        let item = item("editor.insertSpaces");
        let names = |language| labels(&languages(&item, &settings, language));
        let all = names("");
        for name in ["Go", "Makefile", "Python"] {
            assert!(all.iter().any(|known| known == name), "{name}: {all:?}");
        }
        assert_eq!(names("go").len(), all.len() - 1);

        let own = json!({
            "a.size": ["One"], "a.map": ["One", "Two", "Three"],
            "[go]": {"a.size": ["Two"]},
        });
        assert_eq!(sources(&own, "a.size", ""), ["One"]);
        assert_eq!(sources(&own, "a.size", "go"), ["Two"]);
        assert_eq!(sources(&own, "a.size", "rust"), ["One"]);
        assert_eq!(
            sources(&own, "editor.insertSpaces", "go"),
            ["Go Language Basics"]
        );
        assert!(sources(&own, "editor.insertSpaces", "").is_empty());
        let notes = Notes {
            sources: sources(&own, "a.map", ""),
            ..Default::default()
        };
        assert_eq!(
            notes.source().unwrap(),
            "Default values have been set by One, Two & Three"
        );
    }

    #[test]
    fn every_source_belongs_to_a_default() {
        let (defaults, sources) = (language::DEFAULTS.as_object(), SOURCES.as_object());
        for (tag, block) in defaults.unwrap() {
            for key in block.as_object().unwrap().keys() {
                assert!(sources.unwrap()[tag][key].is_string(), "{tag} {key}");
            }
        }
    }

    #[test]
    fn a_note_names_one_place_or_says_that_there_are_more() {
        let place = |scope, language: &str| Place {
            scope: Some(scope),
            language: language.into(),
        };
        let mut notes = Notes::default();
        assert_eq!((notes.elsewhere(), notes.spoken()), (None, String::new()));
        notes.places = vec![place(Scope::Workspace, "")];
        assert_eq!(notes.elsewhere(), Some("Modified in"));
        assert_eq!(notes.spoken(), "Modified in Workspace");
        notes.here = true;
        notes.places.push(place(Scope::User, "rust"));
        assert_eq!(notes.elsewhere(), Some("Also modified elsewhere"));
        notes.languages = vec![Place::of_language("go")];
        notes.sources = vec!["One".into()];
        notes.stage = Some("Preview");
        assert_eq!(
            notes.spoken(),
            "Preview. Also modified in Workspace, the user scope for Rust. One overrides the default value. Language-specific default values exist for Go"
        );
        // These are more important.
        for (managed, shared) in [(true, false), (false, true)] {
            let notes = Notes {
                managed,
                shared,
                places: vec![place(Scope::Workspace, "")],
                ..Default::default()
            };
            assert_eq!(notes.elsewhere(), None);
        }
    }

    #[test]
    fn a_link_keeps_the_rest_of_the_search() {
        assert_eq!(query("", "a.b", ""), "@id:a.b");
        assert_eq!(
            query("size @lang:rust @id:c.d @modified", "a.b", "go"),
            "@id:a.b @lang:go size @modified"
        );
    }
}
