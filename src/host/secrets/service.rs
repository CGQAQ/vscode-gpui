//! The keyring of a Linux desktop: GNOME Keyring, KWallet and others with the
//! same interface. One item has the secrets of one extension as JSON.
use super::keeper::{Change, Keyring, Lack, Trouble};
use anyhow::Result;
use oo7::{Error, dbus};
use std::{
    fs::File,
    pin::pin,
    sync::Arc,
    task::{Context, Poll, Wake},
    thread::{self, Thread},
};

pub struct Service {
    /// Several starts share the keyring.
    pub lock: std::path::PathBuf,
}

/// The work of D-Bus has threads of its own, so this one can just sleep.
fn wait<T>(work: impl Future<Output = T>) -> T {
    struct Sleeper(Thread);
    impl Wake for Sleeper {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Arc::new(Sleeper(thread::current())).into();
    let mut cx = Context::from_waker(&waker);
    let mut work = pin!(work);
    loop {
        match work.as_mut().poll(&mut cx) {
            Poll::Ready(found) => return found,
            Poll::Pending => thread::park(),
        }
    }
}

/// The keyring, open for reading and writing. This can ask the user for its
/// password.
async fn open() -> Result<oo7::Keyring, Lack> {
    let lack = |error: Error| match error {
        Error::DBus(dbus::Error::Dismissed) => Lack::Locked,
        _ => Lack::Missing,
    };
    let keyring = oo7::Keyring::new().await.map_err(lack)?;
    keyring.unlock().await.map_err(lack)?;
    match keyring.is_locked().await {
        Ok(false) => Ok(keyring),
        Ok(true) => Err(Lack::Locked),
        Err(error) => Err(lack(error)),
    }
}

impl Keyring for Service {
    fn change(
        &self,
        id: &str,
        decide: &mut dyn FnMut(Option<String>) -> Result<Change>,
    ) -> Result<(), Trouble> {
        // The whole of reading and writing belongs together, also for other
        // starts of the app.
        if let Some(dir) = self.lock.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let lock = File::options().create(true).append(true).open(&self.lock)?;
        lock.lock()?;
        wait(async {
            let keyring = open().await.map_err(Trouble::Lack)?;
            let attributes = vec![("application", "code-gpui"), ("extension", id)];
            let found = keyring.search_items(&attributes).await?;
            let text = match found.first() {
                Some(item) => {
                    let secret = item.secret().await?;
                    Some(std::str::from_utf8(secret.as_bytes())?.to_owned())
                }
                None => None,
            };
            match decide(text)? {
                Change::Nothing => {}
                Change::Write(text) => {
                    let label = format!("Code GPUI: secrets of {id}");
                    let secret = oo7::Secret::text(text);
                    keyring
                        .create_item(&label, &attributes, secret, true)
                        .await?;
                }
                Change::Delete => keyring.delete(&attributes).await?,
            }
            Ok(())
        })
    }
}
