//! The rows of the signals in the Settings editor.
use super::{table::ROWS, *};
use host::{Preference, PreferenceCollection};

fn row(key: &str, title: &str, help: &str, default: Value) -> Preference {
    Preference {
        key: key.into(),
        title: title.into(),
        help: help.into(),
        kind: "native".into(),
        scope: "window".into(),
        default,
        ..Default::default()
    }
}

fn signal(row: &Row) -> Preference {
    let field = |way: Way| {
        let values: &[&str] = match way {
            _ if row.by_user() => &["never", "userGesture", "always"],
            Way::Sound => &["auto", "on", "off"],
            Way::Text => &["auto", "off"],
        };
        Preference {
            key: way.key().into(),
            help: match way {
                Way::Sound => "Play a sound. With auto only for a screen reader.",
                Way::Text => "Let a screen reader say it.",
            }
            .into(),
            kind: "string".into(),
            default: row.usual(way).into(),
            choices: values.iter().map(|value| json!(value)).collect(),
            ..Default::default()
        }
    };
    let ways = [Way::Sound, Way::Text];
    let ways = ways
        .into_iter()
        .filter(|way| *way == Way::Sound || row.text.is_some());
    let fields: Vec<_> = ways.map(field).collect();
    let usual = |field: &Preference| (field.key.clone(), field.default.clone());
    Preference {
        kind: "object".into(),
        default: Value::Object(fields.iter().map(usual).collect()),
        help: match row.by_user() {
            true => format!(
                "Tell with a sound or a text {}: never, when you do it yourself (userGesture), or always.",
                row.when
            ),
            false => format!("Tell with a sound or a text {}.", row.when),
        },
        collection: Some(Box::new(PreferenceCollection {
            fields,
            ..Default::default()
        })),
        ..self::row(
            &row.setting(),
            &format!("Accessibility Signals · {}", row.name),
            "",
            Value::Null,
        )
    }
}

fn delays(name: &str, title: &str, help: &str, sound: u64) -> Preference {
    let field = |way: Way, time: u64| Preference {
        key: way.key().into(),
        kind: "integer".into(),
        default: json!(time),
        minimum: Some(0.),
        maximum: Some(60_000.),
        ..Default::default()
    };
    Preference {
        kind: "object".into(),
        collection: Some(Box::new(PreferenceCollection {
            fields: vec![field(Way::Sound, sound), field(Way::Text, 3000)],
            ..Default::default()
        })),
        ..row(
            &format!("accessibility.signalOptions.experimental.delays.{name}"),
            &format!("Accessibility Signals · {title}"),
            help,
            json!({}),
        )
    }
}

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    let choices = |row: Preference, values: &[Value]| Preference {
        choices: values.to_vec(),
        ..row
    };
    let others = [
        choices(
            row(
                READER,
                "Editor · Accessibility Support",
                "Whether the window serves a screen reader. With auto it does while one runs.",
                json!("auto"),
            ),
            &[json!("auto"), json!("on"), json!("off")],
        ),
        Preference {
            kind: "number".into(),
            minimum: Some(0.),
            maximum: Some(100.),
            ..row(
                VOLUME,
                "Accessibility Signals · Volume",
                "How loud the sounds are, in percent.",
                json!(70),
            )
        },
        choices(
            row(
                "accessibility.signalOptions.debouncePositionChanges",
                "Accessibility Signals · Debounce Position Changes",
                "Wait until the cursor rests before telling what is there.",
                json!(false),
            ),
            &[json!(true), json!(false)],
        ),
        delays(
            "general",
            "Delays",
            "How many milliseconds the cursor has to rest on a line, with Debounce Position Changes.",
            400,
        ),
        delays(
            "errorAtPosition",
            "Delays of Error at Position",
            "How many milliseconds the cursor has to rest in an error, with Debounce Position Changes.",
            1000,
        ),
        delays(
            "warningAtPosition",
            "Delays of Warning at Position",
            "How many milliseconds the cursor has to rest in a warning, with Debounce Position Changes.",
            1000,
        ),
    ];
    others.into_iter().chain(ROWS.iter().map(signal))
}

#[test]
fn rows_accept_their_own_defaults() {
    let rows: Vec<_> = preferences().collect();
    assert_eq!(rows.len(), 6 + ROWS.len());
    for row in rows {
        assert!(row.choices.is_empty() || row.choices.contains(&row.default));
        let Some(list) = &row.collection else {
            continue;
        };
        for field in &list.fields {
            // The usual delays stand in the field and not in the setting.
            let own = &row.default[&field.key];
            assert!(own.is_null() || *own == field.default, "{}", row.key);
            assert!(field.choices.is_empty() || field.choices.contains(&field.default));
        }
        let own = row.default.as_object().unwrap().len();
        assert!(own == 0 || own == list.fields.len());
    }
}
