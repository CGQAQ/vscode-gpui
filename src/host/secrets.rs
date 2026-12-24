//! Protect one JSON dictionary per extension with macOS Keychain or Windows DPAPI.
//! Only the requested value leaves the native process. Never log payloads.
use anyhow::Result;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "camelCase")]
#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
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

#[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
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

#[cfg(any(target_os = "macos", windows))]
fn extension_id(id: &str) -> Result<String> {
    anyhow::ensure!(
        !id.is_empty()
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b)),
        "invalid extension id"
    );
    Ok(id.to_ascii_lowercase())
}

#[cfg(target_os = "macos")]
pub fn perform(id: &str, operation: Operation) -> Result<Value> {
    use anyhow::ensure;
    use gpui_apple::keychain;
    use std::fs::{self, File};

    let id = extension_id(id)?;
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

#[cfg(windows)]
pub use dpapi::perform;

#[cfg(windows)]
mod dpapi {
    use super::*;
    use anyhow::{Context, ensure};
    use sha2::{Digest, Sha256};
    use std::{
        env,
        fs::{self, File},
        io::{ErrorKind, Write},
        path::{Path, PathBuf},
    };
    use windows::{
        Win32::{
            Foundation::HLOCAL,
            Security::Cryptography::{
                CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
            },
        },
        core::Owned,
    };

    fn blob(data: &[u8]) -> Result<CRYPT_INTEGER_BLOB> {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: data.len().try_into()?,
            pbData: data.as_ptr().cast_mut(),
        })
    }

    // DPAPI defaults to the current Windows user. Binding each blob to the
    // extension ID prevents a renamed file from being read by another extension.
    fn crypt<T>(
        bytes: &[u8],
        entropy: &[u8],
        protect: bool,
        consume: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<T> {
        let input = blob(bytes)?;
        let entropy = blob(entropy)?;
        let mut output = CRYPT_INTEGER_BLOB::default();
        // SAFETY: DPAPI reads the borrowed inputs synchronously. On success
        // it gives us cbData bytes to release with LocalFree via Owned<HLOCAL>.
        unsafe {
            if protect {
                CryptProtectData(
                    &input,
                    None,
                    Some(&entropy),
                    None,
                    None,
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )?;
            } else {
                CryptUnprotectData(
                    &input,
                    None,
                    Some(&entropy),
                    None,
                    None,
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )?;
            }
            let _allocation = Owned::new(HLOCAL(output.pbData.cast()));
            ensure!(!output.pbData.is_null(), "Missing DPAPI output");
            consume(std::slice::from_raw_parts(
                output.pbData,
                output.cbData as usize,
            ))
        }
    }

    pub fn perform(id: &str, operation: Operation) -> Result<Value> {
        let profile = env::var_os("CODE_GPUI_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|home| home.join(".code-gpui")))
            .context("Missing profile directory")?;
        perform_in(&profile.join("secrets"), id, operation)
    }

    fn perform_in(dir: &Path, id: &str, operation: Operation) -> Result<Value> {
        let id = extension_id(id)?;
        let entropy = Sha256::digest(format!("code-gpui.secrets.{id}"));
        let path = dir.join(format!("{entropy:x}.dpapi"));
        fs::create_dir_all(dir)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join("secrets.lock"))?;
        lock.lock()?;
        let mut values = match fs::read(&path) {
            Ok(bytes) => crypt(&bytes, &entropy, false, |data| {
                Ok(serde_json::from_slice(data)?)
            })?,
            Err(e) if e.kind() == ErrorKind::NotFound => BTreeMap::new(),
            Err(e) => return Err(e.into()),
        };
        let (result, changed) = apply(&mut values, operation);
        if changed {
            if values.is_empty() {
                fs::remove_file(path)?;
            } else {
                crypt(&serde_json::to_vec(&values)?, &entropy, true, |encrypted| {
                    let mut file = tempfile::NamedTempFile::new_in(dir)?;
                    file.write_all(encrypted)?;
                    file.as_file().sync_all()?;
                    crate::document::replace(file, &path)?;
                    Ok(())
                })?;
            }
        }
        Ok(result)
    }

    #[test]
    fn encrypts_and_isolates_extension_dictionaries() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path();
        let store = |id, value: &str| {
            perform_in(
                dir,
                id,
                Operation::Store {
                    key: "test-key".into(),
                    value: value.into(),
                },
            )
        };
        let get = |id| {
            perform_in(
                dir,
                id,
                Operation::Get {
                    key: "test-key".into(),
                },
            )
        };
        let first = "demo.First";
        let second = "demo.second";
        assert!(get("../invalid").is_err());
        assert_eq!(get(first)?, Value::Null);
        store(first, "old dummy")?;
        let dummy = "dummy value 🔒".repeat(512);
        store(first, &dummy)?;
        assert_eq!(get("demo.first")?, dummy);
        assert_eq!(get(second)?, Value::Null);
        let path = fs::read_dir(dir)?
            .flatten()
            .map(|item| item.path())
            .find(|path| path.extension().is_some_and(|ext| ext == "dpapi"))
            .unwrap();
        let encrypted = fs::read(&path)?;
        assert!(!encrypted.windows(5).any(|part| part == b"dummy"));
        store(second, "other dummy")?;
        perform_in(
            dir,
            first,
            Operation::Delete {
                key: "test-key".into(),
            },
        )?;
        assert!(!path.exists());
        assert_eq!(get(second)?, "other dummy");
        fs::write(&path, b"corrupt")?;
        assert!(store(first, "replacement").is_err());
        assert_eq!(fs::read(path)?, b"corrupt");
        Ok(())
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn perform(_: &str, _: Operation) -> Result<Value> {
    anyhow::bail!("Secret storage requires macOS or Windows")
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
