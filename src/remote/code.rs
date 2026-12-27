//! What `code` in a terminal of another computer asks for. The program belongs
//! to the server, which passes the order on to the window with the terminal.
use super::link;
use serde::Deserialize;
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};

/// The files of programs that wait no longer, although nobody could say so.
static LEFT: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);

/// The program that made this file goes on.
pub fn release(marker: PathBuf) {
    if !ask(&marker) {
        LEFT.lock().unwrap().push(marker);
    }
}

fn ask(marker: &Path) -> bool {
    let authority = super::authority(marker).unwrap_or_default();
    let link = link::to(marker).ok().filter(|_| link::is_open(authority));
    // Nobody needs the answer. A file that is gone is fine, too.
    link.map(|link| link.ask("delete", marker, Value::Null, None))
        .is_some()
}

/// There is a connection again.
pub fn release_left(authority: &str) {
    let mut left = LEFT.lock().unwrap();
    left.retain(|marker| super::authority(marker) != Some(authority) || !ask(marker));
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    File,
    Folder,
    Workspace,
}

/// Something to open, by its address.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Target {
    pub kind: Kind,
    pub uri: String,
}

/// The options have the meaning that they have for `code` on this computer.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Open {
    pub targets: Vec<Target>,
    pub diff: bool,
    pub merge: bool,
    pub add: bool,
    pub remove: bool,
    pub goto: bool,
    pub reuse: bool,
    pub fresh: bool,
    /// A folder gets a window of its own unless the settings say otherwise.
    pub roams: bool,
    /// The program waits until somebody deletes this file.
    pub marker: Option<String>,
    /// An empty window is one of this computer.
    pub local: bool,
    pub authority: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct List {
    pub versions: bool,
    pub category: Option<String>,
}

/// IDs, or the addresses of packages.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Extensions {
    pub list: Option<List>,
    pub install: Vec<String>,
    pub uninstall: Vec<String>,
    pub force: bool,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "command", rename_all = "camelCase")]
pub enum Order {
    Open(Open),
    External { link: String },
    Status,
    Extensions(Extensions),
}
