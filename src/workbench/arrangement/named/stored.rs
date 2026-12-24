//! The named layouts of all windows.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, fs, io::ErrorKind, path::Path, time::Duration};

const FILE: &str = "named-layouts.json";
const MAX_BYTES: u64 = 4 * 1024 * 1024;
const BUSY: &str = "The named layouts are in use by another window";

/// One value for each thing that a layout arranges. A newer version may know
/// more of them.
pub type State = BTreeMap<String, Value>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub name: String,
    #[serde(default)]
    pub state: State,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stored {
    #[serde(default)]
    pub layouts: BTreeMap<String, Layout>,
}

impl Stored {
    /// IDs and names, in the order of the lists.
    pub fn names(&self) -> Vec<(String, String)> {
        let layouts = self.layouts.iter();
        let mut names: Vec<_> = (layouts.map(|(id, one)| (id.clone(), one.name.clone()))).collect();
        names.sort_by_cached_key(|(id, name)| (name.to_lowercase(), id.clone()));
        names
    }
}

pub fn read(dir: &Path) -> Result<Stored> {
    match fs::File::open(dir.join(FILE)) {
        Ok(file) => {
            ensure!(
                file.metadata()?.len() <= MAX_BYTES,
                "The file of the named layouts is too large"
            );
            Ok(serde_json::from_reader(std::io::BufReader::new(file))?)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Stored::default()),
        Err(error) => Err(error.into()),
    }
}

pub fn change<T>(dir: &Path, change: impl FnOnce(&mut Stored) -> T) -> Result<T> {
    fs::create_dir_all(dir)?;
    let lock = || crate::profile_lock::ProfileLock::acquire(dir.join("named-layouts.lock"), BUSY);
    // Windows that close together save one after another.
    let mut tries = 0;
    let _lock = loop {
        match lock() {
            Ok(lock) => break lock,
            Err(error) if tries == 20 => return Err(error),
            Err(_) => std::thread::sleep(Duration::from_millis(10)),
        }
        tries += 1;
    };
    let mut state = read(dir)?;
    let before = state.clone();
    let result = change(&mut state);
    if state != before {
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(file.as_file_mut(), &state)?;
        crate::document::replace(file, &dir.join(FILE))?;
    }
    Ok(result)
}

/// Sizes that were divided and put together again are never quite the same.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => {
            matches!((a.as_f64(), b.as_f64()), (Some(a), Some(b)) if (a - b).abs() < 0.01)
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && (a.iter()).all(|(key, a)| b.get(key).is_some_and(|b| same(a, b)))
        }
        _ => a == b,
    }
}

/// The values of `next` that aren't the ones of `state`.
pub fn changed(state: &State, next: &State) -> State {
    let known = |key: &String, value: &Value| state.get(key).is_some_and(|old| same(old, value));
    (next.iter().filter(|(key, value)| !known(key, value)))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn state(value: Value) -> State {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn only_what_changed_replaces_what_another_window_stored() {
        let base = state(json!({"size": 200.0, "open": true, "grid": {"parts": [0.5, 0.5]}}));
        let now = state(json!({"size": 200.004, "open": false, "grid": {"parts": [0.5, 0.503]}}));
        let news = changed(&base, &now);
        assert_eq!(news, state(json!({"open": false})));
        let wider = state(json!({"size": 201, "grid": {"parts": [0.6, 0.4]}, "new": 1}));
        assert_eq!(changed(&base, &wider), wider);
        // A value that this window can't tell now isn't a change.
        assert!(changed(&base, &State::new()).is_empty());
        assert_eq!(
            changed(&base, &state(json!({"grid": {"parts": [0.5]}}))).len(),
            1
        );
    }

    #[test]
    fn windows_share_the_layouts() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert_eq!(read(dir).unwrap(), Stored::default());
        let add = |id: &str, name: &str| {
            let layout = Layout {
                name: name.into(),
                state: state(json!({"open": true})),
            };
            change(dir, |all| all.layouts.insert(id.into(), layout)).unwrap();
        };
        add("1", "writing");
        add("2", "Debugging");
        let all = read(dir).unwrap();
        let names: Vec<_> = all.names().into_iter().map(|(_, name)| name).collect();
        assert_eq!(names, ["Debugging", "writing"]);
        assert_eq!(all.layouts["1"].state["open"], true);
        // A file that can't be read isn't replaced.
        fs::write(dir.join(FILE), "{").unwrap();
        assert!(change(dir, |all| all.layouts.clear()).is_err());
        assert_eq!(fs::read_to_string(dir.join(FILE)).unwrap(), "{");
    }
}
