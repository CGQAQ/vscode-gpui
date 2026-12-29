//! The texts that extensions read without a tab. A tab that shows one later
//! goes on with its number, and extensions learn whether it can change.
use super::*;
use std::collections::HashMap;

#[derive(Default)]
struct Held {
    version: u64,
    readonly: bool,
}

#[derive(Default)]
pub(super) struct Texts(HashMap<PathBuf, Held>);

impl Texts {
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

impl Workbench {
    /// An extension reads this text, or no longer does.
    pub(super) fn text_held(&mut self, path: PathBuf, version: Option<u64>) {
        match version {
            Some(version) => {
                self.held.0.entry(path.clone()).or_default().version = version;
                self.refresh_held(&path);
            }
            None => {
                self.held.0.remove(&path);
            }
        }
    }

    fn refresh_held(&mut self, path: &Path) {
        let readonly = self.readonly_reason(path).is_some();
        if let Some(held) = self.held.0.get_mut(path)
            && held.readonly != readonly
        {
            held.readonly = readonly;
            self.send(json!({"type":"heldReadonly","path":path,"readonly":readonly}));
        }
    }

    pub(super) fn refresh_all_held(&mut self) {
        for path in self.held.0.keys().cloned().collect::<Vec<_>>() {
            self.refresh_held(&path);
        }
    }

    /// The number of a text that gets a tab. Without an extension that has it
    /// already, no answer for an earlier tab of the file can fit.
    pub(super) fn first_version(&mut self, path: Option<&Path>) -> u64 {
        if let Some(held) = path.and_then(|path| self.held.0.remove(path)) {
            self.version = self.version.max(held.version);
            return held.version;
        }
        self.version += 1;
        self.version
    }
}
