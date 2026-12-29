//! Where secrets are on Linux: in the keyring of the desktop, only in memory
//! if there is none, or in files if the user prefers that.
use super::{
    Operation, Values, apply, extension_id,
    files::{self, Plain},
};
use anyhow::Result;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::{Mutex, MutexGuard, PoisonError},
};

/// Why nothing can be in the keyring.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lack {
    /// The desktop has none.
    Missing,
    /// The user did not unlock it.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    Locked,
}

#[derive(Debug)]
pub enum Trouble {
    Lack(Lack),
    Other(anyhow::Error),
}

impl<E: Into<anyhow::Error>> From<E> for Trouble {
    fn from(error: E) -> Self {
        Self::Other(error.into())
    }
}

/// What becomes of the text that the keyring has for an extension.
#[derive(Debug, PartialEq)]
pub enum Change {
    Nothing,
    Write(String),
    Delete,
}

type Decide<'a> = &'a mut dyn FnMut(Option<String>) -> Result<Change>;

pub trait Keyring: Send + Sync {
    /// Reads the text of an extension and changes it. A lack comes before
    /// anybody has to decide something.
    fn change(&self, id: &str, decide: Decide) -> Result<(), Trouble>;
}

enum Place {
    /// Nobody has looked for a keyring yet.
    Unknown,
    Keyring,
    Memory {
        lack: Lack,
        all: BTreeMap<String, Values>,
        told: bool,
    },
    Files,
}

pub struct Keeper {
    keyring: Box<dyn Keyring>,
    dir: PathBuf,
    place: Mutex<Place>,
    /// Hears once that a secret will be lost at the end.
    tell: async_channel::Sender<Lack>,
}

impl Keeper {
    /// `files` is the choice of the user against a keyring.
    pub fn new(
        keyring: Box<dyn Keyring>,
        dir: PathBuf,
        files: bool,
        tell: async_channel::Sender<Lack>,
    ) -> Self {
        let place = if files { Place::Files } else { Place::Unknown };
        Self {
            keyring,
            dir,
            place: Mutex::new(place),
            tell,
        }
    }

    fn place(&self) -> MutexGuard<'_, Place> {
        self.place.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn perform(&self, id: &str, operation: Operation) -> Result<Value> {
        let id = extension_id(id)?;
        let mut place = self.place();
        let mut operation = Some(operation);
        if let Place::Unknown | Place::Keyring = *place {
            let mut result = Value::Null;
            let done = self.keyring.change(&id, &mut |text| {
                let mut values: Values = match text {
                    Some(text) => serde_json::from_str(&text)?,
                    None => Values::new(),
                };
                let Some(operation) = operation.take() else {
                    anyhow::bail!("The keyring asked twice");
                };
                let changed;
                (result, changed) = apply(&mut values, operation);
                Ok(match changed {
                    false => Change::Nothing,
                    true if values.is_empty() => Change::Delete,
                    true => Change::Write(serde_json::to_string(&values)?),
                })
            });
            match (done, &*place) {
                (Ok(()), _) => {
                    *place = Place::Keyring;
                    return Ok(result);
                }
                // An extension must not take this for a user without a sign-in.
                (Err(Trouble::Lack(lack)), Place::Keyring) => {
                    anyhow::bail!("The keyring is gone: {lack:?}")
                }
                (Err(Trouble::Lack(lack)), _) => {
                    *place = Place::Memory {
                        lack,
                        all: BTreeMap::new(),
                        told: false,
                    }
                }
                (Err(Trouble::Other(error)), _) => return Err(error),
            }
        }
        let Some(operation) = operation else {
            anyhow::bail!("The keyring did not finish");
        };
        match &mut *place {
            Place::Memory { lack, all, told } => {
                let stores = matches!(operation, Operation::Store { .. });
                let (result, _) = apply(all.entry(id).or_default(), operation);
                if stores && !std::mem::replace(told, true) {
                    let _ = self.tell.try_send(*lack);
                }
                Ok(result)
            }
            _ => files::perform::<Plain>(&self.dir, &id, operation),
        }
    }

    /// Keeps the secrets in files from now on, also those that are only in
    /// memory.
    pub fn use_files(&self) -> Result<()> {
        let mut place = self.place();
        if let Place::Memory { all, .. } = &*place {
            for (id, values) in all {
                for (key, value) in values {
                    let (key, value) = (key.clone(), value.clone());
                    files::perform::<Plain>(&self.dir, id, Operation::Store { key, value })?;
                }
            }
        }
        *place = Place::Files;
        Ok(())
    }
}

/// A keyring that a check has instead of the one of the desktop.
#[cfg(any(test, feature = "smoke"))]
#[derive(Debug, Default)]
pub struct StandIn {
    pub lack: Mutex<Option<Lack>>,
    pub texts: Mutex<BTreeMap<String, String>>,
}

#[cfg(any(test, feature = "smoke"))]
impl Keyring for std::sync::Arc<StandIn> {
    fn change(&self, id: &str, decide: Decide) -> Result<(), Trouble> {
        if let Some(lack) = *self.lack.lock().unwrap() {
            return Err(Trouble::Lack(lack));
        }
        let mut texts = self.texts.lock().unwrap();
        match decide(texts.get(id).cloned())? {
            Change::Nothing => {}
            Change::Write(text) => _ = texts.insert(id.to_owned(), text),
            Change::Delete => _ = texts.remove(id),
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    struct Desk {
        _temp: tempfile::TempDir,
        dir: PathBuf,
        ring: Arc<StandIn>,
        keeper: Keeper,
        told: async_channel::Receiver<Lack>,
    }

    fn desk(lack: Option<Lack>, files: bool) -> Desk {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("secrets");
        let ring = Arc::new(StandIn::default());
        *ring.lack.lock().unwrap() = lack;
        let (tell, told) = async_channel::unbounded();
        let keeper = Keeper::new(Box::new(ring.clone()), dir.clone(), files, tell);
        Desk {
            _temp: temp,
            dir,
            ring,
            keeper,
            told,
        }
    }

    impl Keeper {
        fn store(&self, id: &str, value: &str) -> Result<Value> {
            let (key, value) = ("key".into(), value.into());
            self.perform(id, Operation::Store { key, value })
        }
        fn get(&self, id: &str) -> Value {
            self.perform(id, Operation::Get { key: "key".into() })
                .unwrap()
        }
        fn delete(&self, id: &str) {
            self.perform(id, Operation::Delete { key: "key".into() })
                .unwrap();
        }
    }

    #[test]
    fn a_keyring_has_one_text_for_each_extension() {
        let desk = desk(None, false);
        assert_eq!(desk.keeper.get("demo.First"), Value::Null);
        assert!(desk.ring.texts.lock().unwrap().is_empty());
        desk.keeper.store("demo.First", "one 🔒").unwrap();
        desk.keeper.store("demo.second", "two").unwrap();
        assert_eq!(desk.keeper.get("demo.first"), "one 🔒");
        let texts = desk.ring.texts.lock().unwrap().clone();
        assert_eq!(texts["demo.first"], json!({"key":"one 🔒"}).to_string());
        assert_eq!(texts.len(), 2);
        desk.keeper.delete("demo.first");
        assert_eq!(desk.ring.texts.lock().unwrap().len(), 1);
        assert!(desk.keeper.store("../bad", "x").is_err());
        assert!(!desk.dir.exists());
        assert!(desk.told.is_empty());
    }

    #[test]
    fn a_keyring_that_goes_away_is_an_error() {
        let desk = desk(None, false);
        desk.keeper.store("demo.first", "one").unwrap();
        *desk.ring.lack.lock().unwrap() = Some(Lack::Missing);
        assert!(desk.keeper.store("demo.first", "two").is_err());
        *desk.ring.lack.lock().unwrap() = None;
        assert_eq!(desk.keeper.get("demo.first"), "one");
        // Neither is a text that nobody can read lost.
        let broken = "{".to_owned();
        (desk.ring.texts.lock().unwrap()).insert("demo.first".into(), broken.clone());
        assert!(desk.keeper.store("demo.first", "two").is_err());
        assert_eq!(desk.ring.texts.lock().unwrap()["demo.first"], broken);
    }

    #[test]
    fn without_a_keyring_secrets_stay_in_memory_until_the_user_wants_files() {
        for lack in [Lack::Missing, Lack::Locked] {
            let desk = desk(Some(lack), false);
            assert_eq!(desk.keeper.get("demo.first"), Value::Null);
            assert!(desk.told.is_empty());
            desk.keeper.store("demo.first", "one").unwrap();
            desk.keeper.store("demo.second", "two").unwrap();
            assert_eq!(desk.told.try_recv(), Ok(lack));
            assert!(desk.told.is_empty());
            // A keyring that comes later is for the next start.
            *desk.ring.lack.lock().unwrap() = None;
            assert_eq!(desk.keeper.get("demo.first"), "one");
            assert!(desk.ring.texts.lock().unwrap().is_empty());
            assert!(!desk.dir.exists());

            desk.keeper.use_files().unwrap();
            assert_eq!(desk.keeper.get("demo.second"), "two");
            desk.keeper.delete("demo.second");
            let (tell, _told) = async_channel::unbounded();
            let next = Keeper::new(Box::new(desk.ring.clone()), desk.dir.clone(), true, tell);
            assert_eq!(next.get("demo.first"), "one");
            assert_eq!(next.get("demo.second"), Value::Null);
            assert!(desk.ring.texts.lock().unwrap().is_empty());
        }
    }

    #[cfg(unix)]
    #[test]
    fn nobody_else_can_read_the_files() {
        use std::os::unix::fs::PermissionsExt;
        let desk = desk(None, true);
        desk.keeper.store("demo.first", "one").unwrap();
        desk.keeper.store("demo.first", "two").unwrap();
        let rights = |path: &std::path::Path| {
            let facts = std::fs::metadata(path).unwrap();
            facts.permissions().mode() & 0o777
        };
        assert_eq!(rights(&desk.dir), 0o700);
        for entry in std::fs::read_dir(&desk.dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|ending| ending == "json") {
                assert_eq!(rights(&path), 0o600);
            }
        }
    }
}
