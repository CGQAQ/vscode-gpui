//! Which Git runs. Only the user can say so, never a folder that is open.
use crate::shell_env;
use serde_json::Value;
use std::{path::PathBuf, process::Command, sync::RwLock};

/// Nothing means the one that the system finds.
static CHOSEN: RwLock<Option<PathBuf>> = RwLock::new(None);

/// The setting is a path, or several of which the first one that exists counts.
fn choose(setting: &Value) -> Option<PathBuf> {
    let paths = match setting {
        Value::Array(paths) => paths.as_slice(),
        path => std::slice::from_ref(path),
    };
    let paths = paths.iter().filter_map(Value::as_str).map(PathBuf::from);
    paths
        .into_iter()
        .find(|path| path.is_absolute() && path.is_file())
}

/// Follow the setting. Says whether that changes something.
pub(in crate::workbench) fn follow(setting: &Value) -> bool {
    let path = choose(setting);
    let mut chosen = CHOSEN.write().unwrap_or_else(|lock| lock.into_inner());
    let changes = *chosen != path;
    *chosen = path;
    changes
}

fn chosen() -> Option<PathBuf> {
    let chosen = CHOSEN.read().unwrap_or_else(|lock| lock.into_inner());
    chosen.clone()
}

pub(super) fn git() -> Command {
    let name = chosen().unwrap_or_else(|| "git".into());
    #[cfg(target_os = "macos")]
    let name = if name.is_absolute() {
        name
    } else {
        // Nothing has this name, so Git is missing.
        path().unwrap_or_else(|| "/usr/bin/git/missing".into())
    };
    let mut git = Command::new(name);
    git.envs(shell_env::vars());
    git
}

/// Without the developer tools, the Git of macOS only opens a dialog that
/// offers them, each time that it runs.
#[cfg(target_os = "macos")]
fn is_placeholder(path: &std::path::Path) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    if path != "/usr/bin/git" || INSTALLED.load(Ordering::Relaxed) {
        return false;
    }
    let tools = Command::new("/usr/bin/xcode-select").arg("-p").output();
    let installed = tools.is_ok_and(|tools| tools.status.success());
    INSTALLED.store(installed, Ordering::Relaxed);
    !installed
}

/// Where it is. The system looks for its name in the same folders.
pub(super) fn path() -> Option<PathBuf> {
    if let Some(path) = chosen() {
        return Some(path);
    }
    let name = format!("git{}", std::env::consts::EXE_SUFFIX);
    let folders = shell_env::var("PATH")?;
    let mut all = std::env::split_paths(&folders).map(|folder| folder.join(&name));
    let found = all.find(|path| path.is_file());
    #[cfg(target_os = "macos")]
    let found = found.filter(|path| !is_placeholder(path));
    found
}

#[test]
fn the_first_program_that_exists_counts() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let [one, two] = ["one", "two"].map(|name| dir.path().join(name));
    for path in [&one, &two] {
        std::fs::write(path, "").unwrap();
    }
    let missing = dir.path().join("missing");
    assert_eq!(choose(&json!(one)), Some(one.clone()));
    assert_eq!(choose(&json!([missing, two, one])), Some(two));
    for wrong in [
        json!(null),
        json!(""),
        json!("git"),
        json!(missing),
        json!(dir.path()),
        json!([]),
    ] {
        assert_eq!(choose(&wrong), None, "{wrong}");
    }
}
