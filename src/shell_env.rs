//! An app that starts from Finder, the Dock or a menu does not get what the
//! files of the shell set, such as a longer PATH. So a new window asks the
//! shell once, as VS Code does, and gives the answer to the programs that it
//! starts. Windows keeps such variables in the account and needs none of this.
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    sync::{Mutex, OnceLock},
};

#[cfg(unix)]
mod ask;

#[cfg(unix)]
pub use ask::{start, worker};

type Vars = BTreeMap<OsString, OsString>;

static FOUND: OnceLock<Result<Vars, String>> = OnceLock::new();
static ASKING: Mutex<Option<async_channel::Receiver<()>>> = Mutex::new(None);

/// What the shell has set, or nothing without an answer.
pub fn vars() -> impl Iterator<Item = (&'static OsStr, &'static OsStr)> {
    let found = FOUND.get().and_then(|found| found.as_ref().ok());
    let vars = found.into_iter().flatten();
    vars.map(|(name, value)| (name.as_os_str(), value.as_os_str()))
}

/// A variable as the programs see it.
pub fn var(name: &str) -> Option<OsString> {
    let mut vars = vars();
    let found = vars.find(|(own, _)| *own == name);
    found.map_or_else(|| std::env::var_os(name), |(_, value)| Some(value.into()))
}

/// Closes as soon as the shell has answered.
pub fn waiting() -> Option<async_channel::Receiver<()>> {
    let asking = ASKING.lock().unwrap_or_else(|lock| lock.into_inner());
    asking.clone().filter(|asking| !asking.is_closed())
}

/// Why there is no answer.
pub fn problem() -> Option<String> {
    let why = match FOUND.get() {
        Some(Ok(_)) => return None,
        Some(Err(why)) => why,
        None => "It takes too long.",
    };
    Some(format!(
        "Could not read the environment of your shell. {why} Check the files that your shell reads at its start, or raise application.shellEnvironmentResolutionTimeout. Then start Code GPUI again."
    ))
}
