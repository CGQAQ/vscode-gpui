//! Files that the editor shows without allowing changes. A choice made for
//! this session wins over the settings, and the settings win over file
//! permissions.
use super::*;
use crate::{
    glob::Glob,
    remote::{self, known},
};
use serde_json::Map;

pub(super) const SET: &str = "workbench.action.files.setActiveEditorReadonlyInSession";
pub(super) const CLEAR: &str = "workbench.action.files.setActiveEditorWriteableInSession";
pub(super) const TOGGLE: &str = "workbench.action.files.toggleActiveEditorReadonlyInSession";
pub(super) const RESET: &str = "workbench.action.files.resetActiveEditorReadonlyInSession";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reason {
    Session,
    Settings,
    Permissions,
    /// An extension only lets people read its files.
    Provider,
    /// It says so about this one.
    File,
}

impl Reason {
    pub(super) fn message(self) -> &'static str {
        match self {
            Self::Session => {
                "This file is read-only in this session. Use Set Active Editor Writeable in Session to edit it."
            }
            Self::Settings => {
                "Your settings make this file read-only. Use Set Active Editor Writeable in Session to edit it anyway."
            }
            Self::Permissions => {
                "This file is read-only because of its permissions. Use Set Active Editor Writeable in Session to edit it anyway."
            }
            Self::Provider => "This file is read-only because its file system is read-only.",
            Self::File => "This file is read-only.",
        }
    }
}

/// An edit from an extension names a file that must not change.
#[derive(Debug)]
pub(super) struct Refused(pub String);

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} is read-only", self.0)
    }
}

impl std::error::Error for Refused {}

/// Patterns are relative to the workspace folder. If one of them is absolute,
/// they also count for the full path, as they do outside of every folder.
fn matches(rules: &Map<String, Value>, folder: Option<&Path>, path: &Path) -> bool {
    let relative = folder.and_then(|folder| path.strip_prefix(folder).ok());
    let rooted = |key: &String| key.starts_with('/') || Path::new(key).is_absolute();
    let small = |mut text: String| {
        if cfg!(windows) && text.as_bytes().get(1) == Some(&b':') {
            text[..1].make_ascii_lowercase();
        }
        text
    };
    let name = |path: &Path| small(path.to_string_lossy().into_owned());
    let mut targets = vec![name(relative.unwrap_or(path))];
    if relative.is_some() && rules.keys().any(rooted) {
        targets.push(name(path));
    }
    let enabled = rules.iter().filter(|(_, enabled)| **enabled == true);
    enabled.map(|(key, _)| key).any(|key| {
        let glob = Glob::new(&small(key.clone()), false);
        targets.iter().any(|target| glob.is_match(target))
    })
}

impl Workbench {
    pub(super) fn readonly_reason(&self, path: &Path) -> Option<Reason> {
        if self.provider_forbids(path).is_some() {
            return Some(Reason::Provider);
        }
        if let Some(&readonly) = self.saves.readonly.get(path) {
            return readonly.then_some(Reason::Session);
        }
        // A pattern such as **/*.json must not lock the user out of settings.
        let project = &self.workspace.project;
        if project.file.as_deref() == Some(path)
            || settings::profile().is_ok_and(|profile| path.starts_with(profile))
        {
            return None;
        }
        let folder = project.folder(path).map(|folder| folder.path.as_path());
        let rules = |key| self.settings.merged(Some(path), key);
        if matches(&rules("files.readonlyInclude"), folder, path) {
            let excluded = matches(&rules("files.readonlyExclude"), folder, path);
            return (!excluded).then_some(Reason::Settings);
        }
        let key = "files.readonlyFromPermissions";
        let counts = self.settings.at(Some(path), key, "") == true;
        if remote::is(path) {
            let limits = known::limits(path);
            return match limits.locked && counts {
                true => Some(Reason::Permissions),
                false => limits.readonly.then_some(Reason::File),
            };
        }
        (counts && std::fs::metadata(path).is_ok_and(|meta| meta.permissions().readonly()))
            .then_some(Reason::Permissions)
    }

    /// Whether anybody can change this at all, or what an extension says
    /// against it.
    pub(super) fn may_change(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(why) = self.provider_forbids(path) {
            let why = why.unwrap_or_else(|| {
                let scheme = remote::provided::scheme(path).unwrap_or_default();
                format!("The files of {scheme}: are read-only.")
            });
            anyhow::bail!("{why}");
        }
        let readonly = remote::is(path) && known::limits(path).readonly;
        anyhow::ensure!(!readonly, "“{}” is read-only.", name(path));
        Ok(())
    }

    pub(super) fn refresh_readonly(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(doc) = self.tabs[ix].doc() else {
            return;
        };
        let reason = doc
            .path
            .as_deref()
            .and_then(|path| self.readonly_reason(path));
        let changed = doc.readonly.is_some() != reason.is_some();
        let doc = self.tabs[ix].doc_mut().unwrap();
        doc.readonly = reason;
        if !changed {
            return;
        }
        doc.snippet = None;
        doc.editor
            .update(cx, |state, cx| state.set_readonly(reason.is_some(), cx));
        // Menus and shortcuts depend on this in the extension host.
        if let Some(host) = &self.host {
            host.send(self.tabs[ix].doc().unwrap().snapshot(ix == self.active));
        }
        if ix == self.active {
            self.cancel_completion(cx);
            self.cancel_inline(false, cx);
        }
        cx.notify();
    }

    pub(super) fn refresh_all_readonly(&mut self, cx: &mut Context<Self>) {
        for ix in 0..self.tabs.len() {
            self.refresh_readonly(ix, cx);
        }
        self.refresh_all_held();
    }

    /// File permissions can change while another program is in front.
    pub(super) fn refresh_file_permissions(&mut self, cx: &mut Context<Self>) {
        for ix in 0..self.tabs.len() {
            let path = self.tabs[ix].doc().and_then(|doc| doc.path.as_deref());
            let key = "files.readonlyFromPermissions";
            if path.is_some_and(|path| self.settings.at(Some(path), key, "") == true) {
                self.refresh_readonly(ix, cx);
            }
        }
    }

    pub(super) fn active_file(&self) -> Option<usize> {
        self.model_index(self.active)
            .filter(|&ix| self.tabs[ix].doc().is_some_and(|doc| doc.path.is_some()))
    }

    pub(super) fn readonly_command(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(ix) = self.active_file() else {
            return self.message("info", "Open a file to change this.", cx);
        };
        let doc = self.tabs[ix].doc().unwrap();
        let path = doc.path.clone().unwrap();
        let readonly = match id {
            SET => Some(true),
            CLEAR => Some(false),
            TOGGLE => Some(doc.readonly.is_none()),
            _ => None,
        };
        match readonly {
            Some(value) => self.saves.readonly.insert(path, value),
            None => self.saves.readonly.remove(&path),
        };
        self.refresh_readonly(ix, cx);
    }

    pub(super) fn active_readonly(&self) -> Option<Reason> {
        self.tabs[self.model_index(self.active)?].doc()?.readonly
    }

    /// Explain why typing does nothing.
    pub(super) fn readonly_key(
        &mut self,
        event: &gpui::KeyDownEvent,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        let types = event.keystroke.key_char.is_some()
            || matches!(
                event.keystroke.key.as_str(),
                "backspace" | "delete" | "enter"
            );
        if !types || modifiers.control || modifiers.platform || modifiers.alt {
            return;
        }
        if self.picker.is_none()
            && let Some(reason) = self.active_readonly()
            && let Some(editor) = self.tabs[self.active].editor()
            && editor.focus_handle(cx).is_focused(w)
        {
            let path = self.tabs[self.active].path();
            let own = path.and_then(|path| self.provider_forbids(path)).flatten();
            let text = own.unwrap_or_else(|| reason.message().into());
            self.message("info", text, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns_follow_the_folder_and_accept_absolute_paths() {
        let folder = std::env::temp_dir().join("project");
        let rules = |value: Value| value.as_object().unwrap().clone();
        let hit = |value: Value, path: &Path| matches(&rules(value), Some(&folder), path);
        let lock = folder.join("web/yarn.lock");
        assert!(hit(json!({"**/*.lock": true}), &lock));
        assert!(!hit(json!({"**/*.lock": false}), &lock));
        // One star stays inside one folder.
        assert!(!hit(json!({"*.lock": true}), &lock));
        assert!(hit(json!({"*.lock": true}), &folder.join("Cargo.lock")));
        assert!(hit(json!({"web/**": true}), &lock));
        let absolute = lock.to_string_lossy().into_owned();
        assert!(hit(json!({absolute.clone(): true}), &lock));
        assert!(matches(&rules(json!({absolute: true})), None, &lock));
        assert!(matches(&rules(json!({"**/*.lock": true})), None, &lock));
    }
}
