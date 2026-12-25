//! Settings that an administrator fixes for everybody on a computer: a group
//! policy on Windows, a managed preference on macOS, a file on Linux. The list
//! of them is `host/src/policies.json`. The templates for administrators come
//! from it, too, and the window tells the extension host what counts.
use serde::{Deserialize, Deserializer as _, de};
use serde_json::{Map, Value};
use std::{
    fmt,
    sync::{Arc, LazyLock},
};

#[cfg(any(test, feature = "smoke", not(windows)))]
mod file;
#[cfg(all(target_os = "macos", not(any(test, feature = "smoke"))))]
mod preferences;
#[cfg(all(windows, not(feature = "smoke")))]
mod registry;

#[cfg(all(
    not(test),
    any(feature = "smoke", not(any(windows, target_os = "macos")))
))]
use file as system;
#[cfg(feature = "smoke")]
pub use file::FILE;
#[cfg(all(target_os = "macos", not(any(test, feature = "smoke"))))]
use preferences as system;
#[cfg(all(windows, not(any(test, feature = "smoke"))))]
use registry as system;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Kind {
    String,
    Number,
    Object,
}

/// A policy and the setting that it fixes.
#[derive(Debug, Deserialize, PartialEq)]
pub struct Rule {
    pub name: String,
    pub setting: String,
    #[serde(rename = "type")]
    kind: Kind,
    /// The values of a text, and what they mean.
    #[serde(default)]
    choices: Vec<(String, String)>,
    minimum: Option<f64>,
}

pub static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let list = include_str!("../host/src/policies.json");
    serde_json::from_str(list).expect("a list of policies")
});

/// JSON in which no name of an object comes twice. Nobody could tell which one
/// counts.
fn parse(text: &str) -> Result<Value, String> {
    struct Names;
    impl<'de> de::Visitor<'de> for Names {
        type Value = usize;

        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            f.write_str("an object")
        }

        fn visit_map<A: de::MapAccess<'de>>(self, mut map: A) -> Result<usize, A::Error> {
            let mut count = 0;
            while map
                .next_entry::<de::IgnoredAny, de::IgnoredAny>()?
                .is_some()
            {
                count += 1;
            }
            Ok(count)
        }
    }
    let plain = crate::jsonc::stripped(text).map_err(|error| error.to_string())?;
    let value: Value = serde_json::from_slice(&plain).map_err(|error| error.to_string())?;
    if let Value::Object(object) = &value {
        let names = serde_json::Deserializer::from_slice(&plain).deserialize_map(Names);
        if names.is_ok_and(|names| names != object.len()) {
            return Err("A name comes twice in the object.".into());
        }
    }
    Ok(value)
}

impl Rule {
    /// The value for the setting. Text is JSON, unless the setting is a text.
    fn value(&self, raw: Value) -> Result<Value, String> {
        let value = match raw {
            Value::String(text) if self.kind != Kind::String => parse(&text)?,
            raw => raw,
        };
        let wanted = match self.kind {
            Kind::String => {
                let known = |text: &str| self.choices.iter().any(|(own, _)| own == text);
                if value.as_str().is_some_and(known) {
                    return Ok(value);
                }
                let names: Vec<_> = self.choices.iter().map(|(own, _)| own.as_str()).collect();
                format!("one of {}", names.join(", "))
            }
            Kind::Number => {
                let minimum = self.minimum.unwrap_or(f64::MIN);
                if value.as_f64().is_some_and(|number| number >= minimum) {
                    return Ok(value);
                }
                match self.minimum {
                    Some(minimum) => format!("a number from {minimum}"),
                    None => "a number".to_owned(),
                }
            }
            Kind::Object => {
                if value.is_object() {
                    return Ok(value);
                }
                "an object".to_owned()
            }
        };
        Err(format!("Expected {wanted}."))
    }
}

/// What the system has for a policy, before anybody has looked at it.
struct Entry {
    /// None is about all of them.
    rule: Option<&'static Rule>,
    place: String,
    value: Result<Value, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fixed {
    pub rule: &'static Rule,
    pub value: Value,
    /// Who says so.
    pub place: String,
}

/// Something that doesn't count.
#[derive(Clone, Debug, PartialEq)]
pub struct Fault {
    pub rule: Option<&'static Rule>,
    pub place: String,
    pub reason: String,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self.rule {
            Some(rule) => write!(f, "The policy {} is ignored.", rule.name)?,
            None => write!(f, "The policies are ignored.")?,
        }
        write!(f, " {} ({})", self.reason, self.place)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Policies {
    pub fixed: Vec<Fixed>,
    pub faults: Vec<Fault>,
}

impl Policies {
    /// The first place that has a good value for a policy decides.
    fn new(entries: Vec<Entry>) -> Self {
        let mut all = Self::default();
        for Entry { rule, place, value } in entries {
            let value = value.and_then(|raw| match rule {
                Some(rule) => rule.value(raw).map(|value| (rule, value)),
                None => Err(String::new()),
            });
            match value {
                Ok((rule, value)) => {
                    if all.fixed.iter().all(|known| known.rule != rule) {
                        all.fixed.push(Fixed { rule, value, place });
                    }
                }
                Err(reason) => all.faults.push(Fault {
                    rule,
                    place,
                    reason,
                }),
            }
        }
        all
    }

    /// The value that a setting has for everybody.
    pub fn get(&self, setting: &str) -> Option<&Value> {
        let mut fixed = self.fixed.iter();
        let own = fixed.find(|fixed| fixed.rule.setting == setting)?;
        Some(&own.value)
    }

    /// By setting, for the extension host.
    pub fn values(&self) -> Map<String, Value> {
        let fixed = self.fixed.iter();
        fixed
            .map(|fixed| (fixed.rule.setting.clone(), fixed.value.clone()))
            .collect()
    }
}

#[cfg(not(test))]
mod known {
    use super::{Arc, Policies, system};
    use std::sync::Mutex;

    static KNOWN: Mutex<Option<(system::Watch, Arc<Policies>)>> = Mutex::new(None);

    fn known(again: bool) -> Arc<Policies> {
        let mut known = KNOWN.lock().unwrap_or_else(|error| error.into_inner());
        if let Some((watch, policies)) = &mut *known {
            if again && watch.changed() {
                // Windows also tells when it has applied the same ones again.
                let next = Policies::new(system::read());
                if next != **policies {
                    *policies = Arc::new(next);
                }
            }
            return policies.clone();
        }
        // A change after this line is seen the next time.
        let watch = system::Watch::new();
        let policies = Arc::new(Policies::new(system::read()));
        known.insert((watch, policies)).1.clone()
    }

    /// What counts for all windows and for the command line.
    pub fn current() -> Arc<Policies> {
        known(false)
    }

    /// The same, after a look whether something has changed.
    pub fn refresh() -> Arc<Policies> {
        known(true)
    }
}
#[cfg(not(test))]
pub use known::{current, refresh};

/// Tests must not depend on the computer that runs them.
#[cfg(test)]
pub use tests::{current, current as refresh};

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;

    thread_local! {
        static POLICIES: RefCell<Arc<Policies>> = RefCell::default();
    }

    pub fn current() -> Arc<Policies> {
        POLICIES.with_borrow(Clone::clone)
    }

    pub fn policies(values: Value) -> Policies {
        let Value::Object(values) = values else {
            panic!("{values}");
        };
        let entries = values.into_iter().map(|(name, value)| Entry {
            rule: RULES.iter().find(|rule| rule.name == name),
            place: "test".into(),
            value: Ok(value),
        });
        Policies::new(entries.collect())
    }

    /// Policies for the rest of this test.
    pub fn fix(values: Value) {
        POLICIES.set(Arc::new(policies(values)));
    }

    fn rule(name: &str) -> &'static Rule {
        RULES.iter().find(|rule| rule.name == name).unwrap()
    }

    #[test]
    fn values_have_the_kind_of_the_setting() {
        let good = [
            ("UpdateMode", json!("none"), json!("none")),
            ("ExtensionsAutoUpdateDelay", json!(0), json!(0)),
            ("ExtensionsAutoUpdateDelay", json!("36"), json!(36)),
            (
                "AllowedExtensions",
                json!("{\n\"a\": true, // One\n\"b.c\": [\"1.0.0\"]}"),
                json!({"a": true, "b.c": ["1.0.0"]}),
            ),
            ("AllowedExtensions", json!({"a": 1}), json!({"a": 1})),
        ];
        for (name, raw, value) in good {
            assert_eq!(rule(name).value(raw), Ok(value), "{name}");
        }
        let bad = [
            ("UpdateMode", json!("never"), "one of none, manual"),
            ("UpdateMode", json!(1), "one of none, manual"),
            ("ExtensionsAutoUpdateDelay", json!(-1), "a number from 0"),
            ("ExtensionsAutoUpdateDelay", json!("\"3\""), "a number"),
            ("ExtensionsAutoUpdateDelay", json!(true), "a number"),
            ("AllowedExtensions", json!("[]"), "an object"),
            ("AllowedExtensions", json!(""), "EOF"),
            ("AllowedExtensions", json!("{\"a\": true"), "EOF"),
            ("AllowedExtensions", json!("{\"a\":true,\"a\":1}"), "twice"),
        ];
        for (name, raw, reason) in bad {
            let error = rule(name).value(raw.clone()).unwrap_err();
            assert!(error.contains(reason), "{raw}: {error}");
        }
    }

    #[test]
    fn the_first_good_value_counts_and_the_others_are_named() {
        let entry = |place: &str, value| Entry {
            rule: Some(rule("UpdateMode")),
            place: place.into(),
            value,
        };
        let all = Policies::new(vec![
            entry("one", Err("The value has another type.".into())),
            entry("two", Ok(json!("start"))),
            entry("three", Ok(json!("none"))),
            Entry {
                rule: None,
                ..entry("file", Err("Expected an object.".into()))
            },
        ]);
        assert_eq!(all.get("update.mode"), Some(&json!("start")));
        assert_eq!(all.get("extensions.allowed"), None);
        assert_eq!(all.fixed[0].place, "two");
        assert_eq!(Value::Object(all.values()), json!({"update.mode": "start"}));
        let faults: Vec<_> = all.faults.iter().map(ToString::to_string).collect();
        assert_eq!(
            faults,
            [
                "The policy UpdateMode is ignored. The value has another type. (one)",
                "The policies are ignored. Expected an object. (file)",
            ]
        );
    }
}
