//! What the user decided about all extensions. Every window and the command
//! line ask here. Only the settings of the default profile count, never those
//! of a folder, and a mistake in a file doesn't open what was closed.
use super::allowed::{self, Allowed};
use crate::{policies, proxies::Choice};
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::{Arc, RwLock},
    time::Duration,
};

pub const VERIFY: &str = "extensions.verifySignature";
pub const TIMEOUT: &str = "extensions.requestTimeout";
const MINUTE: Duration = Duration::from_secs(60);
/// Nobody waits longer than this, and a clock can still count it.
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Debug, PartialEq)]
pub struct Policy {
    pub allowed: Allowed,
    /// Whether packages have to match the signature that the registry has.
    pub verify: bool,
    /// How long the registry may say nothing. None waits for ever.
    pub timeout: Option<Duration>,
    /// How the app itself gets to the registry and to new versions.
    pub proxies: Choice,
}

impl Policy {
    pub fn new(user: &Value) -> Self {
        let time = user[TIMEOUT].as_f64().filter(|time| *time >= 0.);
        let time = time.map_or(MINUTE, |time| {
            let time = Duration::try_from_secs_f64(time / 1000.);
            time.map_or(DAY, |time| time.min(DAY))
        });
        Self {
            allowed: Allowed::new(&user[allowed::SETTING]),
            verify: user[VERIFY] != false,
            timeout: Some(time).filter(|time| !time.is_zero()),
            proxies: Choice::new(user),
        }
    }

    /// The settings in this file and what an administrator says.
    fn read(file: &Path, last: Option<&Self>) -> Self {
        let mut policy = Self::of_file(file, last);
        if let Some(list) = policies::current().get(allowed::SETTING) {
            policy.allowed = Allowed::new(list);
        }
        policy
    }

    /// What counted before goes on while the file has a mistake.
    fn of_file(file: &Path, last: Option<&Self>) -> Self {
        let user = crate::jsonc::read(file, json!({}));
        if let Some(user) = user.ok().filter(Value::is_object) {
            return Self::new(&user);
        }
        if let Some(last) = last {
            return last.clone();
        }
        let text = fs::read_to_string(file).ok();
        let silent = |key| text.as_ref().is_some_and(|text| !text.contains(key));
        let mut policy = Self::new(&json!({}));
        if !silent(allowed::SETTING) {
            policy.allowed = Allowed::Unknown;
        }
        policy
    }
}

static CURRENT: RwLock<Option<Arc<Policy>>> = RwLock::new(None);

/// A window has read the settings again.
pub fn reload(file: &Path) -> Arc<Policy> {
    let mut current = CURRENT.write().unwrap_or_else(|error| error.into_inner());
    let next = Policy::read(file, current.as_deref());
    match &*current {
        Some(now) if **now == next => now.clone(),
        _ => current.insert(Arc::new(next)).clone(),
    }
}

/// Without a window this reads the settings of the default profile.
#[cfg(not(test))]
pub fn current() -> Arc<Policy> {
    let known = CURRENT.read().unwrap_or_else(|error| error.into_inner());
    if let Some(policy) = &*known {
        return policy.clone();
    }
    drop(known);
    match super::data() {
        Ok(dir) => reload(&dir.join("settings.json")),
        // Nothing can be installed without this folder either.
        Err(_) => Arc::new(Policy::new(&json!({}))),
    }
}

/// Tests must not depend on the settings of whoever runs them.
#[cfg(test)]
pub fn current() -> Arc<Policy> {
    tests::POLICY.with_borrow(Clone::clone)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::cell::RefCell;

    thread_local! {
        pub static POLICY: RefCell<Arc<Policy>> = RefCell::new(Arc::new(Policy::new(&json!({}))));
    }

    /// Settings for the rest of this test.
    pub fn choose(user: Value) {
        POLICY.set(Arc::new(Policy::new(&user)));
    }

    #[test]
    fn the_defaults_are_those_of_vs_code() {
        let policy = Policy::new(&json!({}));
        assert!(policy.verify && policy.allowed == Allowed::All);
        assert_eq!(policy.timeout, Some(MINUTE));
        for wrong in [json!(-1), json!("5"), json!(null)] {
            assert_eq!(Policy::new(&json!({TIMEOUT: wrong})), policy);
        }
        let own = Policy::new(&json!({TIMEOUT: 1500, VERIFY: false}));
        assert_eq!(own.timeout, Some(Duration::from_millis(1500)));
        assert!(!own.verify);
        assert_eq!(Policy::new(&json!({TIMEOUT: 0})).timeout, None);
        for long in [json!(1e12), json!(1e300)] {
            assert_eq!(Policy::new(&json!({TIMEOUT: long})).timeout, Some(DAY));
        }
        // Only a clear no turns the check off.
        assert!(Policy::new(&json!({VERIFY: "false"})).verify);
    }

    #[test]
    fn a_mistake_in_the_file_opens_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let read = |text: &str, last: Option<&Policy>| {
            fs::write(&file, text).unwrap();
            Policy::read(&file, last)
        };
        assert_eq!(Policy::read(&file, None), Policy::new(&json!({})));
        let strict = read(r#"{"extensions.allowed": {"a": true}}"#, None);
        assert_eq!(strict.allowed, Allowed::new(&json!({"a": true})));
        // What counted before goes on.
        for broken in ["{", "[]", r#"{"extensions.allowed": {"a": true"#] {
            assert_eq!(read(broken, Some(&strict)), strict, "{broken}");
        }
        // At the start nobody knows what was meant.
        let closed = read(r#"{"extensions.allowed": {"a": true"#, None);
        assert_eq!(closed.allowed, Allowed::Unknown);
        // Without a word about it, a mistake elsewhere takes nothing away.
        assert_eq!(read(r#"{"editor.fontSize": "#, None).allowed, Allowed::All);
        assert_eq!(read("{}", Some(&strict)).allowed, Allowed::All);
    }

    #[test]
    fn a_policy_of_the_computer_replaces_the_list_of_the_user() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        policies::tests::fix(json!({"AllowedExtensions": {"b": true}}));
        let own = r#"{"extensions.allowed": {"a": true}}"#;
        for text in ["{}", "{", own] {
            fs::write(&file, text).unwrap();
            let read = Policy::read(&file, None);
            assert_eq!(read.allowed, Allowed::new(&json!({"b": true})), "{text}");
        }
        policies::tests::fix(json!({}));
        let own = Allowed::new(&json!({"a": true}));
        assert_eq!(Policy::read(&file, None).allowed, own);
    }
}
