//! When suggestions come while someone types.
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Quick {
    On,
    /// Only the grey text at the cursor.
    Inline,
    Off,
    /// Not while an extension shows text at the cursor.
    Unless,
}

/// For code, comments and strings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuickOptions([Quick; 3]);

const DEFAULTS: [Quick; 3] = [Quick::Unless, Quick::Off, Quick::Off];

fn quick(value: &Value) -> Option<Quick> {
    Some(match value {
        Value::Bool(true) => Quick::On,
        Value::Bool(false) => Quick::Off,
        Value::String(text) => match text.as_str() {
            "on" => Quick::On,
            "inline" => Quick::Inline,
            "off" => Quick::Off,
            "offWhenInlineCompletions" => Quick::Unless,
            _ => return None,
        },
        _ => return None,
    })
}

impl QuickOptions {
    pub fn parse(value: &Value) -> Self {
        Self(match value {
            Value::Bool(_) | Value::String(_) => [quick(value).unwrap_or(DEFAULTS[0]); 3],
            Value::Object(_) => {
                let one = |ix: usize, key| quick(&value[key]).unwrap_or(DEFAULTS[ix]);
                [one(0, "other"), one(1, "comments"), one(2, "strings")]
            }
            _ => DEFAULTS,
        })
    }

    /// The value that counts for every kind of text, if there is one.
    pub fn everywhere(self) -> Option<Quick> {
        let [first, rest @ ..] = self.0;
        (rest.iter().all(|value| *value == first)).then_some(first)
    }

    /// For a kind of token: 1 is a comment and 2 a string.
    pub fn at(self, token: u64) -> Quick {
        self.0[match token {
            1 => 1,
            2 => 2,
            _ => 0,
        }]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn one_value_can_count_for_every_kind_of_text() {
        let all = |value: Value| QuickOptions::parse(&value).everywhere();
        assert_eq!(all(json!(true)), Some(Quick::On));
        assert_eq!(all(json!(false)), Some(Quick::Off));
        assert_eq!(all(json!("inline")), Some(Quick::Inline));
        assert_eq!(all(json!("other")), Some(Quick::Unless));
        assert_eq!(all(Value::Null), None);
        assert_eq!(all(json!({"other": false})), Some(Quick::Off));
    }

    #[test]
    fn every_kind_of_text_can_have_its_own_value() {
        let options = QuickOptions::parse(&json!({"comments": true, "strings": "on", "other": 3}));
        assert_eq!(
            [0, 1, 2, 3].map(|token| options.at(token)),
            [Quick::Unless, Quick::On, Quick::On, Quick::Unless]
        );
    }
}
