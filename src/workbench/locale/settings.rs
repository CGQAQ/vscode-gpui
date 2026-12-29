//! The descriptions of settings in the language of a pack. `settings.json`
//! has their names in VS Code. The names of settings stay in English there too.
use crate::host::Preference;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{LazyLock, RwLock},
};

const NAMES: &str = include_str!("settings.json");
/// The extension that has the settings for Git in VS Code.
const GIT: &str = "vscode.git";
/// What the settings of Git have in its manifest.
pub const GIT_TEXTS: &str = "vscode.git/package";

struct Described {
    help: Option<String>,
    values: Vec<(&'static Value, String)>,
}

type Texts = HashMap<&'static str, Described>;

static SPOKEN: RwLock<Option<&'static Texts>> = RwLock::new(None);

/// Texts without links to other settings and pages.
fn plain(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("](") {
        let (Some(start), Some(end)) = (rest[..at].rfind('['), rest[at..].find(')')) else {
            break;
        };
        result.push_str(&rest[..start]);
        result.push_str(&rest[start + 1..at]);
        rest = &rest[at + end + 1..];
    }
    result.push_str(rest);
    result.replace("`#", "`").replace("#`", "`")
}

/// `{0}` stands for the first of the values.
fn filled(text: &str, values: &[Value]) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        let inside = rest[at + 1..].split_once('}');
        let value = inside.and_then(|(place, after)| {
            Some((values.get(place.parse::<usize>().ok()?)?.as_str()?, after))
        });
        match value {
            Some((value, after)) => {
                result.push_str(&rest[..at]);
                result.push_str(value);
                rest = after;
            }
            None => {
                result.push_str(&rest[..=at]);
                rest = &rest[at + 1..];
            }
        }
    }
    result + rest
}

/// A text from its pieces, if the pack has all of them.
fn joined<'a>(
    pieces: &Value,
    modules: &Value,
    texts: &dyn Fn(&str, &str) -> Option<&'a str>,
) -> Option<String> {
    let mut result = String::new();
    let pieces = pieces.as_array().filter(|pieces| !pieces.is_empty())?;
    for piece in pieces {
        match piece {
            Value::String(same) => result.push_str(same),
            Value::Array(name) => {
                let module = modules[name.first()?.as_u64()? as usize].as_str()?;
                let text = texts(module, name.get(1)?.as_str()?)?;
                result.push_str(&filled(text, &name[2..]));
            }
            _ => return None,
        }
    }
    Some(plain(&result)).filter(|text| !text.trim().is_empty())
}

fn read<'a>(table: &'static Value, texts: &dyn Fn(&str, &str) -> Option<&'a str>) -> Texts {
    let modules = &table["modules"];
    let settings = table["settings"].as_object().into_iter().flatten();
    let described = settings.filter_map(|(key, row)| {
        let help = joined(&row[0], modules, texts);
        let values: Vec<_> = (row[1].as_array().into_iter().flatten())
            .filter_map(|row| Some((&row[0], joined(&row[1], modules, texts)?)))
            .collect();
        (help.is_some() || !values.is_empty()).then_some((key.as_str(), Described { help, values }))
    });
    described.collect()
}

/// `contents` has the texts of a pack by module and name, and `git` those of the
/// Git extension.
pub fn speak(texts: Option<(&Value, &Value)>) {
    static TABLE: LazyLock<Value> =
        LazyLock::new(|| serde_json::from_str(NAMES).expect("names of descriptions"));
    let texts = texts.map(|(contents, git)| {
        let find = |module: &str, name: &str| match module {
            GIT => git[name].as_str(),
            _ => contents[module][name].as_str(),
        };
        &*Box::leak(Box::new(read(&TABLE, &find)))
    });
    *SPOKEN.write().unwrap_or_else(|error| error.into_inner()) = texts;
}

/// Gives a setting its description, and those of its values.
pub fn describe(row: &mut Preference) {
    let spoken = *SPOKEN.read().unwrap_or_else(|error| error.into_inner());
    let Some(known) = spoken.and_then(|texts| texts.get(&*row.key)) else {
        return;
    };
    known.apply(row);
}

impl Described {
    fn apply(&self, row: &mut Preference) {
        if let Some(help) = &self.help {
            row.help.clone_from(help);
        }
        let note = |value| (self.values.iter()).find(|(known, _)| *known == value);
        if row.choices.iter().all(|value| note(value).is_none()) {
            return;
        }
        row.descriptions.resize(row.choices.len(), String::new());
        for (value, text) in row.choices.iter().zip(&mut row.descriptions) {
            if let Some((_, known)) = note(value) {
                text.clone_from(known);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn links_become_plain_words() {
        assert_eq!(
            plain("Wie `#files.autoSave#`, siehe [hier](https://a.b/c#d) und [da](command:x)."),
            "Wie `files.autoSave`, siehe hier und da."
        );
        assert_eq!(plain("a[0](b"), "a[0](b");
        assert_eq!(plain("](x)"), "](x)");
    }

    #[test]
    fn names_stand_at_their_places() {
        let values = [json!("eins"), json!("{0}")];
        assert_eq!(filled("{1} und {0}", &values), "{0} und eins");
        assert_eq!(filled("{2} {a} ${x} {", &values), "{2} {a} ${x} {");
    }

    #[test]
    fn a_setting_gets_what_the_pack_has() {
        let table = json!({
            "modules": ["vs/editor", GIT],
            "settings": {
                "editor.wrap": [[[0, "wrap", "`#editor.size#`"], "\n- ", [0, "more"]],
                    [["on", [[0, "on"]]], ["off", [[0, "off"]]], [true, [[0, "yes"]]]]],
                "editor.half": [[[0, "wrap"], [0, "nothing"]], []],
                "git.path": [[[1, "config.path"]], []],
            }
        });
        let table = Box::leak(Box::new(table));
        let contents = json!({"wrap": "Bricht um bei {0}.", "more": "Mehr", "on": "An"});
        let texts = read(table, &|module, name| match module {
            GIT => (name == "config.path").then_some("Pfad von Git"),
            _ => contents[name].as_str(),
        });
        let row = |choices: Vec<Value>, descriptions: Vec<String>| Preference {
            help: "English".into(),
            choices,
            descriptions,
            ..Default::default()
        };
        let mut wrap = row(vec![json!("off"), json!("on"), json!("own")], vec![]);
        texts["editor.wrap"].apply(&mut wrap);
        assert_eq!(wrap.help, "Bricht um bei `editor.size`.\n- Mehr");
        assert_eq!(wrap.descriptions, ["", "An", ""]);
        let mut other = row(vec![json!("off")], vec!["Never".into()]);
        texts["editor.wrap"].apply(&mut other);
        assert_eq!(other.descriptions, ["Never"]);
        // Half of a text would only confuse.
        assert!(!texts.contains_key("editor.half"));
        let mut git = row(vec![], vec![]);
        texts["git.path"].apply(&mut git);
        assert_eq!(git.help, "Pfad von Git");
        assert!(git.descriptions.is_empty());
    }

    #[test]
    fn the_table_describes_most_settings() {
        let table = Box::leak(Box::new(serde_json::from_str(NAMES).unwrap()));
        let texts = read(table, &|_, _| Some("Text"));
        let rows: Vec<_> = crate::workbench::view::preferences::native().collect();
        let without = rows.iter().filter(|row| !texts.contains_key(&*row.key));
        let without: Vec<_> = without.map(|row| &row.key).collect();
        assert!(without.len() < 60, "{without:#?}");
    }
}
