//! Store one JSON dictionary per extension in the macOS login Keychain.
//! Only the requested value leaves the native process. Never log payloads.
use anyhow::Result;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
pub enum Operation {
    Get { key: String },
    Keys,
    Store { key: String, value: String },
    Delete { key: String },
}

impl std::fmt::Debug for Operation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("[redacted]")
    }
}

fn apply(values: &mut BTreeMap<String, String>, operation: Operation) -> (Value, bool) {
    match operation {
        Operation::Get { key } => (json!(values.get(&key)), false),
        Operation::Keys => (json!(values.keys().collect::<Vec<_>>()), false),
        Operation::Store { key, value } => {
            values.insert(key, value);
            (Value::Null, true)
        }
        Operation::Delete { key } => (Value::Null, values.remove(&key).is_some()),
    }
}

#[cfg(target_os = "macos")]
pub fn perform(id: &str, operation: Operation) -> Result<Value> {
    use anyhow::ensure;
    use gpui_apple::keychain;
    use std::fs::{self, File};

    ensure!(
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)),
        "invalid extension id"
    );
    let id = id.to_ascii_lowercase();
    let service = format!("code-gpui.secrets.{id}.invalid");
    // Multiple launches can share the login keychain. Guard the entire
    // read-modify-write operation, including writes from other processes.
    let dir = std::env::home_dir()
        .ok_or_else(|| anyhow::anyhow!("missing home"))?
        .join(".code-gpui");
    fs::create_dir_all(&dir)?;
    let lock = File::options()
        .create(true)
        .append(true)
        .open(dir.join("secrets.lock"))?;
    lock.lock()?;
    let mut values = match keychain::read_credentials(&service)? {
        None => BTreeMap::new(),
        Some((account, bytes)) => {
            ensure!(account == id, "unexpected keychain account");
            serde_json::from_slice(&bytes)?
        }
    };
    let (result, changed) = apply(&mut values, operation);
    if changed {
        if values.is_empty() {
            keychain::delete_credentials(&service)?;
        } else {
            keychain::write_credentials(&service, &id, &serde_json::to_vec(&values)?)?;
        }
    }
    Ok(result)
}

#[cfg(not(target_os = "macos"))]
pub fn perform(_: &str, _: Operation) -> Result<Value> {
    anyhow::bail!("Secret storage requires macOS Keychain")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_values_round_trip_without_logging() {
        let mut values = BTreeMap::new();
        let key = || "🔒".to_string();
        let op = Operation::Store {
            key: key(),
            value: "sensitive".into(),
        };
        assert!(!format!("{op:?}").contains("sensitive"));
        assert!(apply(&mut values, op).1);
        assert_eq!(apply(&mut values, Operation::Keys), (json!([key()]), false));
        assert_eq!(
            apply(&mut values, Operation::Get { key: key() }),
            (json!("sensitive"), false)
        );
        assert!(apply(&mut values, Operation::Delete { key: key() }).1);
        assert!(!apply(&mut values, Operation::Delete { key: key() }).1);
        assert!(values.is_empty());
    }
}
