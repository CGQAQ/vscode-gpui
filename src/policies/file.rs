//! Policies in a file, as on Linux. Checks have one on every system.
#[cfg(any(test, feature = "smoke", not(target_os = "macos")))]
use super::{Entry, RULES};
#[cfg(any(test, feature = "smoke", not(target_os = "macos")))]
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[cfg(all(not(any(test, feature = "smoke")), not(target_os = "macos")))]
const FILE: &str = "/etc/code-gpui/policy.json";

/// Only a build for checks reads another file, and it never looks at what the
/// computer has.
#[cfg(feature = "smoke")]
pub static FILE: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Which files there are, and when they changed.
pub struct Files {
    paths: Vec<PathBuf>,
    stamps: Vec<Option<(SystemTime, u64)>>,
}

fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let known = fs::metadata(path).ok()?;
    Some((known.modified().ok()?, known.len()))
}

impl Files {
    pub fn new(paths: Vec<PathBuf>) -> Self {
        let stamps = paths.iter().map(|path| stamp(path)).collect();
        Self { paths, stamps }
    }

    pub fn changed(&mut self) -> bool {
        let next: Vec<_> = self.paths.iter().map(|path| stamp(path)).collect();
        std::mem::replace(&mut self.stamps, next) != self.stamps
    }
}

#[cfg(all(not(any(test, feature = "smoke")), not(target_os = "macos")))]
pub struct Watch(Files);

#[cfg(all(not(any(test, feature = "smoke")), not(target_os = "macos")))]
impl Watch {
    pub fn new() -> Self {
        Self(Files::new(vec![FILE.into()]))
    }

    pub fn changed(&mut self) -> bool {
        self.0.changed()
    }
}

#[cfg(all(not(any(test, feature = "smoke")), not(target_os = "macos")))]
pub fn read() -> Vec<Entry> {
    read_from(Path::new(FILE))
}

/// The names of the policies with their values. Other names are for other
/// versions.
#[cfg(any(test, feature = "smoke", not(target_os = "macos")))]
fn read_from(path: &Path) -> Vec<Entry> {
    let entry = |rule, value| Entry {
        rule,
        place: path.display().to_string(),
        value,
    };
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return vec![],
        Err(error) => return vec![entry(None, Err(format!("{error}.")))],
    };
    match serde_json::from_str(&text) {
        Ok(Value::Object(mut all)) => RULES
            .iter()
            .filter_map(|rule| Some(entry(Some(rule), Ok(all.remove(&rule.name)?))))
            .collect(),
        Ok(_) => vec![entry(None, Err("Expected an object.".into()))],
        Err(error) => vec![entry(None, Err(format!("{error}.")))],
    }
}

#[cfg(all(feature = "smoke", not(test)))]
mod smoke {
    use super::{Entry, FILE, Files, PathBuf, read_from};

    fn file() -> Option<PathBuf> {
        FILE.lock().unwrap().clone()
    }

    /// A workflow can choose its file at any time.
    pub struct Watch(Option<PathBuf>, Files);

    impl Watch {
        pub fn new() -> Self {
            let file = file();
            Self(file.clone(), Files::new(file.into_iter().collect()))
        }

        pub fn changed(&mut self) -> bool {
            if self.0 == file() {
                return self.1.changed();
            }
            *self = Self::new();
            true
        }
    }

    pub fn read() -> Vec<Entry> {
        file().map_or_else(Vec::new, |file| read_from(&file))
    }
}
#[cfg(all(feature = "smoke", not(test)))]
pub use smoke::{Watch, read};

#[test]
fn a_file_has_what_it_names_and_tells_when_it_changes() {
    use super::Policies;
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("policy.json");
    let mut files = Files::new(vec![path.clone()]);
    let mut read = |text: &str| {
        fs::write(&path, text).unwrap();
        assert!(files.changed() && !files.changed(), "{text}");
        Policies::new(read_from(&path))
    };
    let all = read(
        r#"{"UpdateMode": "none", "TelemetryLevel": "off", "AllowedExtensions": "{\"a\": true}",
            "ExtensionsAutoUpdateDelay": false}"#,
    );
    assert_eq!(
        serde_json::Value::Object(all.values()),
        json!({"update.mode": "none", "extensions.allowed": {"a": true}})
    );
    assert_eq!(all.fixed[0].place, path.display().to_string());
    let [fault] = &all.faults[..] else {
        panic!("{:?}", all.faults);
    };
    assert_eq!(fault.rule.unwrap().name, "ExtensionsAutoUpdateDelay");
    for text in ["", "[1]", "{\"UpdateMode\": \"none\",}"] {
        let all = read(text);
        assert!(all.fixed.is_empty() && all.faults.len() == 1, "{text}");
    }
    fs::remove_file(&path).unwrap();
    assert!(files.changed());
    assert_eq!(Policies::new(read_from(&path)), Policies::default());
}
