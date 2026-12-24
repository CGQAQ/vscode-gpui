//! Paths such as `\\host\share` lead to another computer, which learns who
//! asks as soon as somebody looks there. Only hosts that the user allows can
//! open. This exists on Windows alone.
use serde_json::Value;
use std::{
    collections::BTreeSet,
    path::{Component, Path, Prefix},
    sync::RwLock,
};

pub const HOSTS: &str = "security.allowedUNCHosts";
pub const RESTRICT: &str = "security.restrictUNCAccess";

#[derive(Default)]
struct Rules {
    /// Nothing is refused before somebody has read the settings.
    on: bool,
    listed: BTreeSet<String>,
    /// Allowed until the app ends.
    met: BTreeSet<String>,
}

impl Rules {
    fn read(&mut self, settings: &Value) {
        self.on = settings[RESTRICT] != false;
        let hosts = settings[HOSTS].as_array().into_iter().flatten();
        self.listed = (hosts.filter_map(Value::as_str))
            .map(str::to_lowercase)
            .collect();
    }

    fn refused(&self, path: &Path) -> Option<String> {
        let host = host(path).filter(|_| self.on)?;
        let name = host.to_lowercase();
        (!self.listed.contains(&name) && !self.met.contains(&name)).then_some(host)
    }
}

static RULES: RwLock<Rules> = RwLock::new(Rules {
    on: false,
    listed: BTreeSet::new(),
    met: BTreeSet::new(),
});

/// The other computer that a path leads to.
pub fn host(path: &Path) -> Option<String> {
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else {
        return None;
    };
    let host = match prefix.kind() {
        Prefix::UNC(host, _) | Prefix::VerbatimUNC(host, _) => host.to_owned(),
        // `\\.\UNC\host\share`
        Prefix::DeviceNS(name) if name.eq_ignore_ascii_case("UNC") => parts
            .find_map(|part| match part {
                Component::Normal(host) => Some(host.to_owned()),
                _ => None,
            })
            .unwrap_or_default(),
        _ => return None,
    };
    Some(host.to_string_lossy().into_owned())
}

/// The host of a path that must not open.
pub fn refused(path: &Path) -> Option<String> {
    let rules = RULES.read().unwrap_or_else(|error| error.into_inner());
    rules.refused(path)
}

pub fn configure(settings: &Value) {
    let mut rules = RULES.write().unwrap_or_else(|error| error.into_inner());
    rules.read(settings);
}

/// Allow a host until the app ends.
pub fn allow(host: &str) {
    let mut rules = RULES.write().unwrap_or_else(|error| error.into_inner());
    rules.met.insert(host.to_lowercase());
}

/// A drive letter can stand for a folder of another computer, which the user
/// has chosen for it. `real` is what a path leads to.
pub fn follow(path: &Path, real: &Path) {
    let Some(wanted) = refused(real) else {
        return;
    };
    let Ok(path) = std::path::absolute(path) else {
        return;
    };
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return;
    };
    if let Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) = prefix.kind() {
        let drive = format!("{}:\\", char::from(letter));
        let drive = std::fs::canonicalize(drive).ok();
        // A link in a folder says nothing about the whole drive.
        if drive.and_then(|drive| host(&drive)).as_ref() == Some(&wanted) {
            allow(&wanted);
        }
    }
}

pub fn problem(host: &str) -> String {
    format!(
        "The host '{host}' is not allowed. Add it to the setting '{HOSTS}' if you want to allow it."
    )
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_the_host_of_every_way_to_write_a_path() {
        for (path, found) in [
            (r"\\Server\share\a.txt", Some("Server")),
            (r"//server/share/a.txt", Some("server")),
            (r"\\?\UNC\server\share", Some("server")),
            (r"\\.\UNC\server\share", Some("server")),
            (r"\\.\unc\server\share", Some("server")),
            (r"\\wsl.localhost\Ubuntu\home", Some("wsl.localhost")),
            (r"C:\a.txt", None),
            (r"\\?\C:\a.txt", None),
            (r"\\.\COM1", None),
            (r"a\b.txt", None),
            (r"\a.txt", None),
        ] {
            assert_eq!(host(Path::new(path)).as_deref(), found, "{path}");
        }
        // It is refused although nobody can tell its name.
        assert_eq!(host(Path::new(r"\\.\UNC\")).as_deref(), Some(""));
    }

    #[test]
    fn refuses_what_nobody_allowed() {
        let path = Path::new(r"\\Server\share\a.txt");
        let mut rules = Rules::default();
        assert_eq!(rules.refused(path), None);
        rules.read(&json!({}));
        assert_eq!(rules.refused(path).as_deref(), Some("Server"));
        assert_eq!(rules.refused(Path::new(r"C:\a.txt")), None);
        rules.read(&json!({HOSTS: ["other", 3, "SERVER"]}));
        assert_eq!(rules.refused(path), None);
        rules.read(&json!({HOSTS: "server"}));
        assert!(rules.refused(path).is_some());
        rules.met.insert("server".into());
        assert_eq!(rules.refused(path), None);
        rules.met.clear();
        rules.read(&json!({RESTRICT: false}));
        assert_eq!(rules.refused(path), None);
    }
}
