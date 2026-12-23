//! Open a file with another kind of editor, without choosing from a list.
use super::*;

pub(super) const TOGGLE: &str = "workbench.action.toggleEditorType";
pub(super) const AS_TEXT: &str = "workbench.action.reopenTextEditor";
/// Extensions name the editor. Without a name, this is a list.
pub(super) const WITH: &str = "reopenActiveEditorWith";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, TOGGLE | AS_TEXT)
}

impl Workbench {
    /// Whether the active editor is a file that extensions can open too.
    pub(super) fn editor_type_available(&self) -> bool {
        let tab = self.tabs.get(self.active);
        let kind = match tab {
            Some(
                Tab::Doc(_) | Tab::Linked(_) | Tab::Custom(_) | Tab::Image(_) | Tab::Notebook(_),
            ) => true,
            Some(Tab::Unopened(page)) => {
                matches!(page.why, unopened::Why::Binary | unopened::Why::Encoding)
            }
            _ => false,
        };
        kind && self.host.is_some()
            && !self.detached_tab(self.active)
            && tab.and_then(Tab::path).is_some()
    }

    pub(super) fn editor_type_command(&self, id: &str) {
        if id == AS_TEXT {
            self.reopen_as("default");
        } else {
            self.reopen(json!({"toggle": true}));
        }
    }

    pub(super) fn reopen_as(&self, view_type: &str) {
        self.reopen(json!({"viewType": view_type}));
    }

    fn reopen(&self, mut event: Value) {
        if !self.editor_type_available() {
            return;
        }
        let tab = &self.tabs[self.active];
        event["type"] = "openEditor".into();
        event["path"] = json!(tab.path());
        if let Tab::Unopened(page) = tab {
            event["readError"] = page.why.text().into();
        } else if matches!(tab, Tab::Image(_)) {
            event["readError"] = media::SHOWN.into();
            event["shown"] = media::IMAGE.into();
        }
        self.send(event);
    }
}
