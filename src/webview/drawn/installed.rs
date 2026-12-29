//! Finds a browser on this computer that can draw pages. Those that are made
//! of Chromium can do so without a window of their own.
use std::{
    env,
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::Mutex,
};

#[cfg(feature = "smoke")]
thread_local! {
    pub static HIDDEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Names another program for pages, with its path.
const CHOICE: &str = "CODE_GPUI_BROWSER";
/// In the order of preference. The one of Snap can't see every folder, so a
/// folder on `PATH` that belongs to Snap comes last.
#[cfg_attr(windows, allow(dead_code))]
const NAMES: [&str; 13] = [
    "chromium",
    "google-chrome-stable",
    "google-chrome",
    "chromium-browser",
    "microsoft-edge-stable",
    "microsoft-edge",
    "brave-browser",
    "brave-browser-stable",
    "vivaldi-stable",
    "vivaldi",
    "google-chrome-beta",
    "google-chrome-unstable",
    "ungoogled-chromium",
];
/// Where they are when `PATH` doesn't lead there.
#[cfg_attr(windows, allow(dead_code))]
const PLACES: [&str; 6] = [
    "/opt/google/chrome/chrome",
    "/opt/microsoft/msedge/msedge",
    "/opt/brave.com/brave/brave",
    "/usr/lib/chromium/chromium",
    "/usr/lib64/chromium-browser/chromium-browser",
    "/snap/bin/chromium",
];

#[cfg_attr(windows, allow(dead_code))]
fn on_path(folders: &OsStr, is_there: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    let (snaps, folders): (Vec<_>, Vec<_>) = env::split_paths(folders)
        .filter(|folder| folder.is_absolute())
        .partition(|folder| folder.starts_with("/snap"));
    let every = |folders: &[PathBuf]| {
        let mut paths = (NAMES.iter()).flat_map(|name| folders.iter().map(move |at| at.join(name)));
        paths.find(|path| is_there(path))
    };
    every(&folders).or_else(|| every(&snaps))
}

fn is_program(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .is_ok_and(|facts| facts.is_file() && facts.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    path.is_file()
}

fn look() -> Option<PathBuf> {
    if let Some(chosen) = env::var_os(CHOICE).filter(|chosen| !chosen.is_empty()) {
        return Some(chosen.into());
    }
    // The checks use the one of Windows.
    #[cfg(windows)]
    {
        let folders = ["ProgramFiles(x86)", "ProgramFiles"].map(env::var_os);
        let mut paths = folders
            .into_iter()
            .flatten()
            .map(|folder| Path::new(&folder).join(r"Microsoft\Edge\Application\msedge.exe"));
        paths.find(|path| path.is_file())
    }
    #[cfg(not(windows))]
    {
        let found = env::var_os("PATH").and_then(|path| on_path(&path, &is_program));
        let mut places = PLACES.iter().map(PathBuf::from);
        found.or_else(|| places.find(|path| is_program(path)))
    }
}

/// The browser that draws pages. Someone can install one while the app runs.
pub fn browser() -> Option<PathBuf> {
    static LAST: Mutex<Option<PathBuf>> = Mutex::new(None);
    #[cfg(feature = "smoke")]
    if HIDDEN.get() {
        return None;
    }
    let mut last = LAST.lock().unwrap_or_else(|error| error.into_inner());
    if last.as_ref().is_none_or(|path| !is_program(path)) {
        *last = look();
    }
    last.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    #[cfg(unix)]
    #[test]
    fn a_browser_of_snap_comes_last() {
        let there = |paths: &'static [&'static str]| {
            move |path: &Path| paths.iter().any(|there| Path::new(there) == path)
        };
        let find = |paths| {
            let folders = OsStr::new("/snap/bin:/usr/local/bin:here:/usr/bin");
            on_path(folders, &there(paths)).map(|path| path.to_str().unwrap().to_owned())
        };
        assert_eq!(find(&[]), None);
        assert_eq!(find(&["here/chromium"]), None);
        assert_eq!(find(&["/snap/bin/chromium"]).unwrap(), "/snap/bin/chromium");
        let both = &["/snap/bin/chromium", "/usr/bin/microsoft-edge"];
        assert_eq!(find(both).unwrap(), "/usr/bin/microsoft-edge");
        let two = &["/usr/bin/microsoft-edge", "/usr/bin/google-chrome"];
        assert_eq!(find(two).unwrap(), "/usr/bin/google-chrome");
    }

    #[test]
    fn programs_are_files() {
        let folder = tempfile::tempdir().unwrap();
        assert!(!is_program(folder.path()));
        assert!(!is_program(&folder.path().join("none")));
        assert!(is_program(&env::current_exe().unwrap()));
        assert!(PLACES.iter().all(|place| place.starts_with('/')));
        assert_eq!(on_path(OsStr::new(""), &|_| true), None);
    }
}
