//! Shortcuts and their file in VS Code, compared with the app.
//! `node scripts/conform-functions.mjs shortcuts` writes the examples.
use super::*;
use crate::jsonc::{
    edit::{self, Step, Style},
    jsonc, tolerant,
};
use serde::de::DeserializeOwned;

fn examples<T: DeserializeOwned>(name: &str) -> Vec<T> {
    let all: Value = serde_json::from_str(include_str!("conform/shortcuts.json")).unwrap();
    serde_json::from_value(all[name].clone()).unwrap()
}

fn system(name: &str) -> OperatingSystem {
    match name {
        "windows" => OperatingSystem::Windows,
        "mac" => OperatingSystem::Mac,
        _ => OperatingSystem::Linux,
    }
}

fn keys(text: &str, os: OperatingSystem) -> Vec<KeybindingKeystroke> {
    let strokes = chord(&text.to_lowercase()).and_then(|keys| parse_strokes(&keys, os));
    strokes.unwrap_or_default()
}

/// 1 and 1.0 are the same number.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            let other = |(name, a): (&String, &Value)| b.get(name).is_some_and(|b| same(a, b));
            a.len() == b.len() && a.iter().all(other)
        }
        _ => a == b,
    }
}

#[test]
fn files_with_mistakes_are_read_the_same_way() {
    for (text, value, sound) in examples::<(String, Vec<Value>, bool)>("read") {
        let (found, known) = tolerant::parse(&text);
        let found: Vec<_> = found.into_iter().collect();
        assert_eq!((found.len(), known), (value.len(), sound), "{text}");
        assert!(found.iter().zip(&value).all(|(a, b)| same(a, b)), "{text}");
        assert!(
            text.trim().is_empty() || jsonc(&text).is_ok() == sound,
            "{text}"
        );
    }
}

#[test]
fn files_look_the_same_after_a_change() -> Result<()> {
    type Row = (String, Vec<Value>, Vec<Value>, (usize, String), String);
    for (text, path, value, (tab, eol), wanted) in examples::<Row>("changed") {
        let steps = path.iter().map(|step| match step.as_str() {
            Some(name) => Step::Key(name),
            // At the end, in VS Code -1.
            None => Step::At(step.as_u64().map_or(usize::MAX, |at| at as usize)),
        });
        let style = Style {
            tab: if tab == 0 { 4 } else { tab },
            spaces: tab > 0,
            eol: &eol,
        };
        let found = edit::set(&text, &steps.collect::<Vec<_>>(), value.first(), style)?;
        assert_eq!(found, wanted, "{text} {path:?} {value:?}");
    }
    Ok(())
}

#[test]
fn keys_have_the_same_names() {
    for [name, text, label, written] in examples::<[String; 4]>("keys") {
        let os = system(&name);
        let keys = keys(&text, os);
        let found = (key_label(&keys, os), key_text(&keys, os));
        assert_eq!(found, (label, written), "{name} {text}");
    }
}

#[test]
fn a_search_finds_the_same_shortcuts() {
    let all: Vec<[String; 5]> = examples("shortcuts");
    for (name, text, wanted) in examples::<(String, String, Vec<usize>)>("listed") {
        let os = system(&name);
        let filter = Filter::new(&text, &HashMap::new(), os);
        let found = all
            .iter()
            .enumerate()
            .filter(|(_, [id, title, held, when, source])| {
                let row = Row {
                    id: id.clone(),
                    title: title.clone(),
                    strokes: keys(held, os),
                    when: when.clone(),
                    source: source.clone(),
                    ..Default::default()
                };
                filter.fits(&row, os)
            });
        let found: Vec<_> = found.map(|(at, _)| at).collect();
        assert_eq!(found, wanted, "{name} {text}");
    }
}
