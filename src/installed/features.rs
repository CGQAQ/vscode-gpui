//! What an extension adds to the editor, as tables for its page. The
//! manifest is untrusted text, so nothing in it does anything here.
use super::details::{MANIFEST_LIMIT, archived, local, selected_package};
use crate::registry::Listing;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

const MAX_ROWS: usize = 2000;
const MAX_TEXT: usize = 2000;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Feature {
    pub label: &'static str,
    pub heads: &'static [&'static str],
    pub rows: Vec<Vec<String>>,
}

/// One text or a list, as manifests allow it for many things.
fn many(value: &Value) -> impl Iterator<Item = &Value> {
    let list = value.as_array().map(|list| list.iter());
    let single = Some(value).filter(|value| !value.is_array() && !value.is_null());
    list.into_iter().flatten().chain(single)
}

fn text(value: &Value) -> String {
    let text = match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    match text.char_indices().nth(MAX_TEXT) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}

/// Help in Markdown without its marks: `code`, `#a.setting#` and links.
fn simple(help: &str) -> String {
    let mut out = String::with_capacity(help.len());
    for (index, part) in help.split('`').enumerate() {
        let setting = part.strip_prefix('#').and_then(|own| own.strip_suffix('#'));
        if index % 2 == 1 {
            out += setting.unwrap_or(part);
            continue;
        }
        let mut rest = part;
        while let Some((before, after)) = rest.split_once('[') {
            out += before;
            let link = after.split_once("](");
            let link = link.and_then(|(name, after)| Some((name, after.split_once(')')?.1)));
            match link {
                Some((name, after)) if !name.contains('\n') => {
                    out += name;
                    rest = after;
                }
                _ => {
                    out.push('[');
                    rest = after;
                }
            }
        }
        out += rest;
    }
    out
}

fn joined<'a>(values: impl Iterator<Item = &'a Value>, between: &str) -> String {
    values.map(text).collect::<Vec<_>>().join(between)
}

/// Rows with the fields of each entry.
fn fields(value: &Value, names: &[&str]) -> Vec<Vec<String>> {
    let entries = many(value).filter(|entry| entry.is_object());
    let row = |entry: &Value| names.iter().map(|name| text(&entry[name])).collect();
    entries.map(row).collect()
}

/// Rows of an object that has a list for each place.
fn placed(value: &Value, name: &str) -> Vec<Vec<String>> {
    let places = value.as_object().into_iter().flatten();
    places
        .flat_map(|(place, list)| {
            many(list).map(move |entry| vec![text(&entry["id"]), text(&entry[name]), place.clone()])
        })
        .collect()
}

fn key(binding: &Value) -> String {
    let own = match std::env::consts::OS {
        "windows" => &binding["win"],
        "macos" => &binding["mac"],
        _ => &binding["linux"],
    };
    let key = if own.is_string() {
        own
    } else {
        &binding["key"]
    };
    text(key)
}

fn commands(contributes: &Value) -> Vec<Vec<String>> {
    #[derive(Default)]
    struct Command {
        title: String,
        keys: Vec<String>,
        menus: Vec<String>,
    }
    let mut all = BTreeMap::<String, Command>::new();
    for command in many(&contributes["commands"]) {
        let Some(id) = command["command"].as_str() else {
            continue;
        };
        let title = &command["title"];
        let title = if title.is_object() {
            &title["value"]
        } else {
            title
        };
        all.entry(id.to_owned()).or_default().title = text(title);
    }
    // The palette has every command that no rule about it hides.
    let menus = &contributes["menus"];
    let ruled: Vec<_> = many(&menus["commandPalette"])
        .filter_map(|item| item["command"].as_str())
        .collect();
    for (id, command) in &mut all {
        if !ruled.contains(&&**id) {
            command.menus.push("commandPalette".to_owned());
        }
    }
    for (menu, items) in menus.as_object().into_iter().flatten() {
        for item in many(items).filter(|item| item["when"] != "false") {
            if let Some(id) = item["command"].as_str() {
                let command = all.entry(id.to_owned()).or_default();
                if !command.menus.contains(menu) {
                    command.menus.push(menu.clone());
                }
            }
        }
    }
    for binding in many(&contributes["keybindings"]) {
        let key = key(binding);
        if let Some(id) = binding["command"].as_str().filter(|_| !key.is_empty()) {
            all.entry(id.to_owned()).or_default().keys.push(key);
        }
    }
    let row = |(id, mut command): (String, Command)| {
        command.menus.sort_unstable();
        let (keys, menus) = (command.keys.join(", "), command.menus.join(", "));
        vec![id, command.title, keys, menus]
    };
    all.into_iter().map(row).collect()
}

fn usual(kind: &Value) -> Value {
    let kind = many(kind).next().and_then(Value::as_str);
    match kind.unwrap_or_default() {
        "boolean" => Value::Bool(false),
        "integer" | "number" => 0.into(),
        "string" => "".into(),
        "array" => Value::Array(vec![]),
        "object" => Value::Object(Default::default()),
        _ => Value::Null,
    }
}

fn settings(configuration: &Value) -> Vec<Vec<String>> {
    let mut rows = vec![];
    let mut nodes: Vec<_> = many(configuration).collect();
    while let Some(node) = nodes.pop() {
        for (id, setting) in node["properties"].as_object().into_iter().flatten() {
            let help = match setting["markdownDescription"].as_str() {
                Some(help) => simple(help),
                None => text(&setting["description"]),
            };
            let default = match &setting["default"] {
                Value::Null => usual(&setting["type"]),
                default => default.clone(),
            };
            rows.push(vec![
                id.clone(),
                text(&help.into()),
                text(&Value::from(default.to_string())),
            ]);
        }
        if rows.len() > MAX_ROWS {
            break;
        }
        nodes.extend(many(&node["allOf"]));
    }
    rows
}

fn overrides(defaults: &Value) -> Vec<Vec<String>> {
    let mut rows = vec![];
    for (key, value) in defaults.as_object().into_iter().flatten() {
        let languages = key.strip_prefix('[').and_then(|key| key.strip_suffix(']'));
        match (languages, value.as_object()) {
            (Some(languages), Some(values)) => {
                let languages = languages.replace("][", ", ");
                let row = |(key, value): (&String, &Value)| {
                    vec![
                        languages.clone(),
                        key.clone(),
                        text(&value.to_string().into()),
                    ]
                };
                rows.extend(values.iter().map(row));
            }
            _ => rows.push(vec![
                String::new(),
                key.clone(),
                text(&value.to_string().into()),
            ]),
        }
    }
    rows
}

fn languages(contributes: &Value) -> Vec<Vec<String>> {
    let has = |list: &str, id: &str| {
        let mut entries = many(&contributes[list]);
        entries.any(|entry| many(&entry["language"]).any(|own| own == id))
    };
    let mark = |yes| if yes { "Yes" } else { "—" }.to_owned();
    let mut all = BTreeMap::<String, (String, String)>::new();
    for language in many(&contributes["languages"]) {
        if let Some(id) = language["id"].as_str() {
            let name = many(&language["aliases"]).next().map(text);
            let files = joined(many(&language["extensions"]), ", ");
            all.insert(
                id.to_owned(),
                (name.unwrap_or_else(|| id.to_owned()), files),
            );
        }
    }
    // Grammars and snippets for a language of another extension.
    for list in ["grammars", "snippets"] {
        for entry in many(&contributes[list]) {
            for id in many(&entry["language"]).filter_map(Value::as_str) {
                all.entry(id.to_owned())
                    .or_insert_with(|| (id.to_owned(), String::new()));
            }
        }
    }
    let row = |(id, (name, files)): (String, (String, String))| {
        let (grammar, snippets) = (has("grammars", &id), has("snippets", &id));
        vec![id, name, files, mark(grammar), mark(snippets)]
    };
    all.into_iter().map(row).collect()
}

fn themes(contributes: &Value) -> Vec<Vec<String>> {
    let kinds = [
        ("themes", "Color Theme"),
        ("iconThemes", "File Icon Theme"),
        ("productIconThemes", "Product Icon Theme"),
    ];
    let rows = |(list, kind): (&str, &str)| {
        let themes = many(&contributes[list]).filter(|theme| theme.is_object());
        let name = |theme: &Value| match &theme["label"] {
            Value::Null => text(&theme["id"]),
            label => text(label),
        };
        themes
            .map(|theme| vec![name(theme), kind.to_owned()])
            .collect::<Vec<_>>()
    };
    kinds.into_iter().flat_map(rows).collect()
}

fn editors(value: &Value) -> Vec<Vec<String>> {
    let row = |editor: &Value| {
        let patterns = many(&editor["selector"]).map(|part| &part["filenamePattern"]);
        let priority = match text(&editor["priority"]) {
            text if text.is_empty() => "default".to_owned(),
            text => text,
        };
        vec![text(&editor["viewType"]), priority, joined(patterns, ", ")]
    };
    let editors = many(value).filter(|editor| editor.is_object());
    editors.map(row).collect()
}

/// The features of a manifest whose texts are already in the language of
/// the user, in the order of the page.
pub(crate) fn read(manifest: &Value) -> Vec<Feature> {
    let has = &manifest["contributes"];
    let lists = |value: &Value, names: &[&str]| {
        let rows = many(value).filter(|entry| entry.is_object());
        let row = |entry: &Value| {
            let cell = |name: &&str| joined(many(&entry[*name]), ", ");
            names.iter().map(cell).collect::<Vec<_>>()
        };
        rows.map(row).collect::<Vec<_>>()
    };
    let names = |value: &Value| {
        let names = many(value).filter(|name| name.is_string());
        names.map(|name| vec![text(name)]).collect::<Vec<_>>()
    };
    let mut colors = fields(&has["colors"], &["id", "description"]);
    for (row, color) in colors
        .iter_mut()
        .zip(many(&has["colors"]).filter(|c| c.is_object()))
    {
        let usual = &color["defaults"];
        row.extend(["dark", "light", "highContrast"].map(|kind| text(&usual[kind])));
    }
    let all: [(_, &[_], _, bool); 18] = [
        (
            "Activation Events",
            &["Event"],
            names(&manifest["activationEvents"]),
            false,
        ),
        (
            "API Proposals",
            &["Name"],
            names(&manifest["enabledApiProposals"]),
            true,
        ),
        (
            "Authentication",
            &["Label", "ID"],
            fields(&has["authentication"], &["label", "id"]),
            true,
        ),
        (
            "Colors",
            &[
                "ID",
                "Description",
                "Dark Default",
                "Light Default",
                "High Contrast Default",
            ],
            colors,
            true,
        ),
        (
            "Commands",
            &["ID", "Title", "Keyboard Shortcuts", "Menu Contexts"],
            commands(has),
            true,
        ),
        (
            "Custom Editors",
            &["View Type", "Priority", "Filename Pattern"],
            editors(&has["customEditors"]),
            false,
        ),
        (
            "Debuggers",
            &["Name", "Type"],
            fields(&has["debuggers"], &["label", "type"]),
            false,
        ),
        (
            "JSON Validation",
            &["File Match", "Schema"],
            lists(&has["jsonValidation"], &["fileMatch", "url"]),
            false,
        ),
        (
            "Language Model Tools",
            &["Name", "Description"],
            fields(&has["languageModelTools"], &["name", "modelDescription"]),
            true,
        ),
        (
            "Language Packs",
            &["Language ID", "Language Name", "Language Name (Localized)"],
            fields(
                &has["localizations"],
                &["languageId", "languageName", "localizedLanguageName"],
            ),
            true,
        ),
        (
            "Notebook Renderers",
            &["Name", "Mimetypes"],
            lists(&has["notebookRenderer"], &["displayName", "mimeTypes"]),
            true,
        ),
        (
            "Notebooks",
            &["ID", "Name"],
            fields(&has["notebooks"], &["type", "displayName"]),
            true,
        ),
        (
            "Programming Languages",
            &["ID", "Name", "File Extensions", "Grammar", "Snippets"],
            languages(has),
            true,
        ),
        (
            "Settings",
            &["ID", "Description", "Default"],
            settings(&has["configuration"]),
            true,
        ),
        (
            "Settings Default Overrides",
            &["Languages", "Setting", "Override Value"],
            overrides(&has["configurationDefaults"]),
            false,
        ),
        ("Themes", &["Name", "Kind"], themes(has), false),
        (
            "View Containers",
            &["ID", "Title", "Where"],
            placed(&has["viewsContainers"], "title"),
            true,
        ),
        (
            "Views",
            &["ID", "Name", "Where"],
            placed(&has["views"], "name"),
            true,
        ),
    ];
    let filled = all.into_iter().filter(|(_, _, rows, _)| !rows.is_empty());
    filled
        .map(|(label, heads, mut rows, sorted)| {
            if sorted {
                rows.sort_by_cached_key(|row| row[0].to_lowercase());
            }
            rows.truncate(MAX_ROWS);
            Feature { label, heads, rows }
        })
        .collect()
}

/// Put the texts of the package where the manifest only names them.
fn translate(value: &mut Value, texts: &Value) {
    match value {
        Value::String(text) => {
            let key = text.strip_prefix('%').and_then(|key| key.strip_suffix('%'));
            let found = key.map(|key| &texts[key]);
            let found = found.and_then(|own| own.as_str().or_else(|| own["message"].as_str()));
            if let Some(found) = found {
                *text = found.to_owned();
            }
        }
        Value::Array(list) => list.iter_mut().for_each(|value| translate(value, texts)),
        Value::Object(map) => map.values_mut().for_each(|value| translate(value, texts)),
        _ => {}
    }
}

/// The name and the version of a package.
pub(crate) fn title(package: &Path) -> Result<(String, String)> {
    let read = |file| -> Result<Value> {
        let text = super::details::text(package, file, MANIFEST_LIMIT)?;
        Ok(serde_json::from_str(text.trim_start_matches('\u{feff}'))?)
    };
    let mut manifest = read("package.json")?;
    let shown = manifest["displayName"].as_str();
    let field = match shown.is_some_and(|name| !name.trim().is_empty()) {
        true => "displayName",
        false => "name",
    };
    let mut name = manifest[field].take();
    if name.as_str().is_some_and(|name| name.starts_with('%'))
        && let Ok(texts) = read("package.nls.json")
    {
        translate(&mut name, &texts);
    }
    let name = name.as_str().context("Missing extension name")?.to_owned();
    let version = manifest["version"].as_str().unwrap_or_default();
    Ok((name, version.to_owned()))
}

/// The features of an installed package.
pub(crate) fn fetch(item: &Listing, package: &Path) -> Result<Vec<Feature>> {
    // It might be another version by now.
    let mut selected =
        selected_package(&item.id, package)?.context("The selected extension changed")?;
    ensure!(
        selected.manifest["version"].as_str() == Some(&item.version),
        "The selected extension version changed"
    );
    let texts = match &mut selected.zip {
        Some(zip) => archived(zip, "extension/package.nls.json", MANIFEST_LIMIT),
        None => local(package, "package.nls.json", MANIFEST_LIMIT),
    };
    let texts = texts
        .ok()
        .and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok());
    if let Some(texts) = texts {
        translate(&mut selected.manifest, &texts);
    }
    Ok(read(&selected.manifest))
}

/// The IDs that VS Code has for the tables, and their titles.
pub const TABLES: [(&str, &str); 18] = [
    ("activationEvents", "Activation Events"),
    ("enabledApiProposals", "API Proposals"),
    ("authentication", "Authentication"),
    ("colors", "Colors"),
    ("commands", "Commands"),
    ("customEditors", "Custom Editors"),
    ("debuggers", "Debuggers"),
    ("jsonValidation", "JSON Validation"),
    ("languageModelTools", "Language Model Tools"),
    ("localizations", "Language Packs"),
    ("notebookRenderer", "Notebook Renderers"),
    ("notebooks", "Notebooks"),
    ("languages", "Programming Languages"),
    ("configuration", "Settings"),
    ("configurationDefaults", "Settings Default Overrides"),
    ("themes", "Themes"),
    ("viewsContainers", "View Containers"),
    ("views", "Views"),
];

/// The table that an extension names by its ID in VS Code.
pub fn label_of(id: &str) -> Option<&'static str> {
    let mut tables = TABLES.iter();
    Some(tables.find(|(own, _)| *own == id)?.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn feature(manifest: &Value, label: &str) -> Vec<Vec<String>> {
        let found = read(manifest).into_iter().find(|own| own.label == label);
        let found = found.unwrap_or_else(|| panic!("No {label}"));
        assert!(found.rows.iter().all(|row| row.len() == found.heads.len()));
        found.rows
    }

    #[test]
    fn commands_know_their_keys_and_menus() {
        let manifest = json!({"contributes":{
            "commands":[
                {"command":"b.two", "title":"Two"}, {"command":"a.one", "title":{"value":"One"}},
                {"command":"c.hidden", "title":"Hidden"}, {"title":"No ID"}
            ],
            "menus":{
                "commandPalette":[{"command":"c.hidden", "when":"false"}],
                "editor/context":[{"command":"b.two"}, {"command":"b.two", "group":"x"}, {"submenu":"s"}]
            },
            "keybindings":{"command":"b.two", "key":"ctrl+1", "mac":"ctrl+1", "win":"ctrl+1", "linux":"ctrl+1"}
        }});
        assert_eq!(
            feature(&manifest, "Commands"),
            [
                ["a.one", "One", "", "commandPalette"],
                ["b.two", "Two", "ctrl+1", "commandPalette, editor/context"],
                ["c.hidden", "Hidden", "", ""],
            ]
        );
    }

    #[test]
    fn settings_have_a_default_even_if_the_manifest_has_none() {
        let manifest = json!({"contributes":{
            "configuration":[
                {"properties":{"x.on":{"type":"boolean", "description":"Plain"}}},
                {"properties":{"x.list":{"type":["array", "null"], "markdownDescription":"[A](b) `#rich.one#`", "default":[1]}}}
            ],
            "configurationDefaults":{"[rust][go]":{"editor.tabSize":3}, "editor.wordWrap":"on"}
        }});
        assert_eq!(
            feature(&manifest, "Settings"),
            [["x.list", "A rich.one", "[1]"], ["x.on", "Plain", "false"]]
        );
        let mut rows = feature(&manifest, "Settings Default Overrides");
        rows.sort();
        assert_eq!(
            rows,
            [
                ["", "editor.wordWrap", "\"on\""],
                ["rust, go", "editor.tabSize", "3"]
            ]
        );
    }

    #[test]
    fn help_loses_the_marks_of_links_and_code() {
        let help = "Use `#look.on#` or `#` with [a page](https://x.y), [1] and a[0](b.";
        assert_eq!(
            simple(help),
            "Use look.on or # with a page, [1] and a[0](b."
        );
        assert_eq!(simple(""), "");
    }

    #[test]
    fn languages_themes_views_and_editors_have_rows() {
        let manifest = json!({"activationEvents":["onStartupFinished"], "contributes":{
            "languages":[{"id":"toy", "aliases":["Toy"], "extensions":[".toy", ".t"]}],
            "grammars":[{"language":"toy"}, {"scopeName":"injected"}],
            "snippets":[{"language":"rust"}],
            "themes":[{"label":"Night"}], "iconThemes":[{"id":"small"}],
            "viewsContainers":{"activitybar":[{"id":"box", "title":"Box"}]},
            "views":{"box":[{"id":"box.list", "name":"List"}]},
            "customEditors":[{"viewType":"v", "selector":[{"filenamePattern":"*.a"}, {"filenamePattern":"*.b"}]}],
            "colors":[{"id":"c.x", "description":"A color", "defaults":{"dark":"#fff", "light":"focusBorder"}}]
        }});
        assert_eq!(
            feature(&manifest, "Programming Languages"),
            [
                ["rust", "rust", "", "—", "Yes"],
                ["toy", "Toy", ".toy, .t", "Yes", "—"]
            ]
        );
        assert_eq!(
            feature(&manifest, "Themes"),
            [["Night", "Color Theme"], ["small", "File Icon Theme"]]
        );
        assert_eq!(feature(&manifest, "Views"), [["box.list", "List", "box"]]);
        assert_eq!(
            feature(&manifest, "View Containers"),
            [["box", "Box", "activitybar"]]
        );
        assert_eq!(
            feature(&manifest, "Custom Editors"),
            [["v", "default", "*.a, *.b"]]
        );
        assert_eq!(
            feature(&manifest, "Colors"),
            [["c.x", "A color", "#fff", "focusBorder", ""]]
        );
        assert_eq!(
            feature(&manifest, "Activation Events"),
            [["onStartupFinished"]]
        );
    }

    #[test]
    fn strange_manifests_do_no_harm() {
        for contributes in [
            json!(null),
            json!([]),
            json!(3),
            json!({"commands":3, "views":[1], "languages":{"a":1},
            "configuration":"x", "themes":[1, null], "menus":[], "keybindings":[[]], "colors":[5]}),
        ] {
            assert_eq!(read(&json!({"contributes":contributes})), []);
        }
        let long = "ä".repeat(MAX_TEXT + 5);
        let rows = feature(&json!({"activationEvents":[long]}), "Activation Events");
        assert_eq!(rows[0][0].chars().count(), MAX_TEXT + 1);
    }

    #[test]
    fn a_folder_brings_the_texts_of_its_manifest() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let manifest = json!({"publisher":"Test", "name":"demo", "version":"1.0.0", "contributes":{
            "commands":[{"command":"demo.go", "title":"%go%"}, {"command":"demo.no", "title":"%no%"}]
        }});
        std::fs::write(dir.path().join("package.json"), manifest.to_string())?;
        let texts = json!({"go":{"message":"Go", "comment":["A verb"]}});
        std::fs::write(dir.path().join("package.nls.json"), texts.to_string())?;
        let mut item = Listing {
            id: "test.demo".into(),
            version: "1.0.0".into(),
            ..Default::default()
        };
        let found = fetch(&item, dir.path())?;
        let titles: Vec<_> = found[0].rows.iter().map(|row| &*row[1]).collect();
        assert_eq!(titles, ["Go", "%no%"]);
        item.version = "2.0.0".into();
        assert!(fetch(&item, dir.path()).is_err());
        Ok(())
    }
}
