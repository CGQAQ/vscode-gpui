//! Extensions in Restricted Mode. The extension host decides which of them
//! run, and starts nothing for them. This window doesn't rely on it for
//! everything that a folder could start.
use super::*;
use crate::{
    host::{
        Event,
        restricted::{KINDS, Layout, Limits, Mode, VIRTUAL},
        terminals::{Action, TerminalEvent},
    },
    remote,
};

/// Whether a program of this computer would run in a terminal.
fn starts_shell(event: &TerminalEvent) -> bool {
    matches!(&event.action, Action::Open { config } if !config.custom)
}

/// What only a trusted folder may bring about, and the request that waits for
/// an answer. The extension host sends none of these in Restricted Mode.
fn closed(event: &Event) -> Option<Option<u64>> {
    use Event::*;
    Some(match event {
        Git { request_id, .. } | Notebook { request_id, .. } => *request_id,
        GitRepositories { request_id }
        | GitOriginal { request_id, .. }
        | NotebookEdits { request_id, .. }
        | DebugTerminalReview { request_id, .. }
        | StartDebugTerminal { request_id, .. }
        | TaskConfirm { request_id, .. } => Some(*request_id),
        WorkspaceFolders(edit) => Some(edit.request_id),
        GitRepositoryChanged { .. }
        | Debug { .. }
        | Task { .. }
        | Terminal { .. }
        | TerminalEnvironment { .. }
        | Testing { .. }
        | TestResults { .. }
        | TestCoverage { .. }
        | TestCoverageDetails(_) => None,
        _ => return None,
    })
}

impl Workbench {
    /// Whether an event has to wait for trust in the folder.
    pub(super) fn refuses(&self, event: &Event) -> bool {
        let there = match event {
            // The user trusts the other computer, and these programs run
            // there. For a virtual folder, extensions are the programs.
            Event::Task { .. }
            | Event::Debug { .. }
            | Event::Testing { .. }
            | Event::TestResults { .. }
            | Event::TestCoverage { .. }
            | Event::TestCoverageDetails(_) => true,
            Event::Terminal { event } => !(self.is_virtual() && starts_shell(event)),
            Event::TaskConfirm { review, .. } => {
                !self.is_virtual() || review.definition.is_some() || review.input_command
            }
            Event::TerminalEnvironment { .. }
            | Event::DebugTerminalReview { .. }
            | Event::StartDebugTerminal { .. } => self.authority().is_some(),
            Event::WorkspaceFolders(_) => self.is_virtual(),
            // Notebooks also open in the folders of extensions.
            Event::Notebook { .. } | Event::NotebookEdits { .. } => true,
            _ => false,
        };
        if self.trust.trusted || (there && self.is_trusted()) {
            return false;
        }
        let Some(request) = closed(event) else {
            return false;
        };
        // Git can run on another computer that has the folder.
        let is_git = matches!(
            event,
            Event::Git { .. } | Event::GitOriginal { .. } | Event::GitRepositories { .. }
        );
        if is_git && self.git_may_run() {
            return false;
        }
        if let Some(id) = request {
            self.reply(id, false, Value::Null);
        }
        true
    }

    /// How the next extension host starts. Without trust it always hears so.
    /// The extensions from `first_far` on are those of another computer.
    pub(super) fn restricted_mode(&self, extensions: &[PathBuf], first_far: usize) -> Option<Mode> {
        if self.trust.trusted {
            return None;
        }
        let folders = self.workspace.project.folders.iter();
        let folders: Vec<_> = folders.map(|folder| folder.path.clone()).collect();
        let mut mode = Mode::new(&self.settings.user, &folders, extensions);
        if let Some(authority) = self.authority() {
            mode.remote = Some(authority.to_owned());
            mode.granted = self.distant.trusted;
            mode.kinds = self.settings.get(KINDS, "").clone();
            mode.far = self.far_side(first_far);
            let project = &self.workspace.project;
            match project.multi() {
                true => {
                    let file = project.file.as_deref().and_then(|file| {
                        remote::uri(file).or_else(|| Some(file.to_str()?.to_owned()))
                    });
                    mode.layout = Some(Layout {
                        folders: self.far_folders(),
                        file,
                    });
                }
                false => mode.folder = self.far_folders().pop(),
            }
        } else if remote::is(&self.workspace.root) {
            mode.granted = self.distant.trusted;
            mode.folders = Some(self.far_folders());
            let wishes = &self.settings.user[VIRTUAL];
            mode.wishes = Some(wishes).filter(|it| it.is_object()).cloned().into();
        }
        Some(mode)
    }

    /// Whether extensions can start or stop now. A new one needs more: `can_restart_host`.
    pub(super) fn can_turn_extensions(&mut self, cx: &mut Context<Self>) -> bool {
        (!self.trust.trusted || self.require_trust(cx)) && self.host_is_idle(cx)
    }

    /// Whether the extensions that run here may show or change something.
    pub(super) fn may_use_extensions(&mut self, cx: &mut Context<Self>) -> bool {
        (!self.trust.trusted && self.host.is_some()) || self.require_trust(cx)
    }

    /// Whether edits of extensions can create, rename and delete files.
    pub(super) fn edits_files(&self) -> bool {
        self.trust.trusted || self.host.is_some()
    }

    /// Other extensions run now that trust in the folder came or went.
    pub(super) fn follow_trust(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let wanted = !self.disable_extensions
            && (!self.installed.is_empty()
                || !self.extension_paths.is_empty()
                || self.has_script_tabs());
        if (wanted || self.host.is_some()) && !self.start_host(w, cx) && self.trust.trusted {
            // A message says what has to end first. Until then those that run
            // already learn that the folder is trusted.
            self.send(json!({"type": "trusted"}));
        }
        self.start_host_soon(w, cx);
    }

    /// What Restricted Mode takes away from an extension.
    pub(super) fn restricted_limits(&self, id: &str) -> Option<&Limits> {
        // Trust doesn't bring back one that may not run at all.
        let refused = &self.gallery.rules.refused;
        if refused.contains_key(&id.to_ascii_lowercase()) {
            return None;
        }
        self.local_info(id)?.restricted.as_ref()
    }

    /// How many extensions are off until the folder is trusted.
    pub(super) fn count_restricted(&self) -> usize {
        let known = self.gallery.inactive.iter().chain(&self.gallery.builtins);
        let off = |ext: &&host::Extension| {
            !self.explicitly_disabled(&ext.id)
                && (self.restricted_limits(&ext.id)).is_some_and(Limits::wait_for_trust)
        };
        known.filter(off).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_of_an_extension_starts_nothing() {
        let starts = |more: Value| {
            let mut value = json!({"id":1, "op":"open", "name":"A", "cwd":"/", "args":[], "env":{}, "strict":false});
            value
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            starts_shell(&serde_json::from_value(value).unwrap())
        };
        assert!(starts(json!({"custom":false, "shell":"tool"})));
        assert!(!starts(json!({"custom":true})));
        assert!(!starts_shell(
            &serde_json::from_value(json!({"op":"close", "id":1})).unwrap()
        ));
    }

    #[test]
    fn whatever_runs_something_waits_for_trust() {
        let event = |value: Value| serde_json::from_value::<Event>(value).unwrap();
        for value in [
            json!({"type":"gitRepositories", "requestId":7}),
            json!({"type":"gitOriginal", "requestId":7, "path":"a"}),
            json!({"type":"startDebugTerminal", "requestId":7, "reviewId":1}),
            json!({"type":"notebookEdits", "requestId":7, "edits":[]}),
            json!({"type":"workspaceFolders", "requestId":7, "extensionName":"A", "revision":0, "index":0, "deleteCount":1, "additions":[]}),
        ] {
            assert_eq!(closed(&event(value.clone())), Some(Some(7)), "{value}");
        }
        for value in [
            json!({"type":"gitRepositoryChanged", "root":"a"}),
            json!({"type":"terminalEnvironment", "folders":[]}),
            json!({"type":"terminal", "event":{"op":"close", "id":1}}),
            json!({"type":"testResults", "runs":[], "removed":[]}),
        ] {
            assert_eq!(closed(&event(value.clone())), Some(None), "{value}");
        }
        for value in [
            json!({"type":"output", "text":"a"}),
            json!({"type":"requestTrust"}),
            json!({"type":"stopped"}),
        ] {
            assert_eq!(closed(&event(value.clone())), None, "{value}");
        }
    }
}
