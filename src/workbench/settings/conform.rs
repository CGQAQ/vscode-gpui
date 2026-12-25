//! How VS Code joins and finds settings, compared with the app.
//! `node scripts/conform-functions.mjs settings` writes the examples.
use super::*;
use serde::de::DeserializeOwned;

fn examples<T: DeserializeOwned>(name: &str) -> Vec<T> {
    let all: Value = serde_json::from_str(include_str!("conform/settings.json")).unwrap();
    serde_json::from_value(all[name].clone()).unwrap()
}

#[test]
fn layers_of_settings_are_joined_the_same_way() {
    let names = ["editor.tabSize", "editor.quickSuggestions", "files.exclude"];
    for (layers, language, values) in examples::<(Vec<Value>, String, Vec<Vec<Value>>)>("joined") {
        let mut layers = layers;
        layers.iter_mut().for_each(spread);
        let layers: Vec<_> = layers.iter().map(Some).collect();
        for (name, value) in names.into_iter().zip(values) {
            let found = language::joined(&layers, name, &language);
            assert_eq!(
                found.as_ref(),
                value.first(),
                "{layers:?} {name} {language}"
            );
        }
    }
}

#[test]
fn a_search_finds_the_same_settings_in_the_same_order() {
    type Row = (String, String, Vec<String>, Vec<Value>, Value);
    let items = examples::<Row>("settings").into_iter();
    let items = items.map(|(key, help, keywords, choices, default)| host::Preference {
        key,
        help,
        keywords,
        choices,
        default,
        ..Default::default()
    });
    let items: Vec<_> = items.collect();
    for (text, wanted) in examples::<(String, Vec<String>)>("searched") {
        let mut found = items.clone();
        let text = relevance::text(&text.to_lowercase());
        relevance::sort(&mut found, &text, |item| item.default.clone());
        let found: Vec<_> = found.iter().map(|item| &item.key).collect();
        assert_eq!(found, wanted.iter().collect::<Vec<_>>(), "{text}");
    }
}
