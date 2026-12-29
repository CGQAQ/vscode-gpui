//! One file for the secrets of each extension.
use super::{Operation, Values, apply, extension_id};
use anyhow::Result;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{ErrorKind, Write},
    path::Path,
};

/// How a file protects what is in it.
pub trait Seal {
    const ENDING: &str;
    fn open(bytes: &[u8], entropy: &[u8]) -> Result<Values>;
    fn close(values: &Values, entropy: &[u8]) -> Result<Vec<u8>>;
}

/// No protection but the rights of the file: only its owner can read it.
#[cfg(keyring)]
pub struct Plain;

#[cfg(keyring)]
impl Seal for Plain {
    const ENDING: &str = "json";
    fn open(bytes: &[u8], _: &[u8]) -> Result<Values> {
        Ok(serde_json::from_slice(bytes)?)
    }
    fn close(values: &Values, _: &[u8]) -> Result<Vec<u8>> {
        Ok(serde_json::to_vec(values)?)
    }
}

fn create(dir: &Path) -> std::io::Result<()> {
    let mut folder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
    folder.recursive(true).create(dir)
}

pub fn perform<S: Seal>(dir: &Path, id: &str, operation: Operation) -> Result<Value> {
    let id = extension_id(id)?;
    let entropy = Sha256::digest(format!("code-gpui.secrets.{id}"));
    let path = dir.join(format!("{entropy:x}.{}", S::ENDING));
    create(dir)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("secrets.lock"))?;
    lock.lock()?;
    let mut values = match fs::read(&path) {
        Ok(bytes) => S::open(&bytes, &entropy)?,
        Err(e) if e.kind() == ErrorKind::NotFound => Values::new(),
        Err(e) => return Err(e.into()),
    };
    let (result, changed) = apply(&mut values, operation);
    if changed {
        if values.is_empty() {
            fs::remove_file(path)?;
        } else {
            // On Unix nobody else can read such a file.
            let mut file = tempfile::NamedTempFile::new_in(dir)?;
            file.write_all(&S::close(&values, &entropy)?)?;
            file.as_file().sync_all()?;
            crate::document::replace(file, &path)?;
        }
    }
    Ok(result)
}
