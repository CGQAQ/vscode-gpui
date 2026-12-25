//! `"editor": {"tabSize": 2}` means `editor.tabSize`, as in Code - OSS.
use serde_json::{Map, Value};

/// What a setting inside of others is. `rest` is its name behind theirs.
fn inside<'a>(value: &'a Value, rest: &str) -> Option<&'a Value> {
    rest.split('.')
        .try_fold(value, |value, name| value.get(name))
}

/// Puts the settings with these names where the app looks for them. What comes
/// later in a file counts.
pub fn spread(settings: &mut Map<String, Value>, names: &[String]) {
    let is_language = |key: &str| key.starts_with('[');
    let groups: Vec<_> = (settings.iter())
        .filter(|(key, value)| value.is_object() && !is_language(key))
        .map(|(key, _)| format!("{key}."))
        .collect();
    let mut spread = vec![];
    for name in names {
        if !groups.iter().any(|group| name.starts_with(group)) {
            continue;
        }
        let mut found = None;
        for (key, value) in &*settings {
            match name.strip_prefix(key.as_str()) {
                Some("") => found = Some(value),
                Some(rest) if rest.starts_with('.') => found = inside(value, &rest[1..]),
                _ => {}
            }
        }
        spread.push((name, found.cloned()));
    }
    for (name, value) in spread {
        match value {
            Some(value) => {
                settings.insert(name.clone(), value);
            }
            None => {
                settings.shift_remove(name);
            }
        }
    }
    for (_, block) in settings.iter_mut().filter(|(key, _)| is_language(key)) {
        if let Some(block) = block.as_object_mut() {
            self::spread(block, names);
        }
    }
}
