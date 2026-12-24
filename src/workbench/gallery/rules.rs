//! What the user decided about all extensions, in this window: which ones may
//! be installed and run. `installed::policy` keeps the decisions themselves.
use super::*;
use crate::installed::{
    policy::{self, Policy},
    support::Support,
};
use std::sync::Arc;

/// The IDs of extensions that may not run, and why.
pub(in crate::workbench) type Refused = BTreeMap<String, String>;

/// Only this file counts, whatever profile or folder is open.
fn read() -> Option<Arc<Policy>> {
    let file = settings::profile().ok()?.join("settings.json");
    Some(policy::reload(&file))
}

pub(in crate::workbench) struct Rules {
    policy: Option<Arc<Policy>>,
    /// Those that the extension host has not started.
    pub refused: Refused,
}

impl Rules {
    pub fn new() -> Self {
        Self {
            policy: read(),
            refused: Default::default(),
        }
    }
}

impl Workbench {
    /// The settings changed. Other rules can turn extensions off or on.
    pub(in crate::workbench) fn follow_allowed(&mut self, cx: &mut Context<Self>) {
        let Some(next) = read() else { return };
        let before = self.gallery.rules.policy.replace(next.clone());
        if before.is_none_or(|before| before.allowed == next.allowed) {
            return;
        }
        cx.notify();
        cx.spawn(async move |this, cx| {
            let _ = this.update_here(cx, |app, w, cx| app.apply_rules(w, cx));
        })
        .detach();
    }

    fn apply_rules(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.gallery.auto.recheck();
        if self.host.is_none() || self.disable_extensions || self.installed.is_empty() {
            return;
        }
        if self.refused_packages() != self.gallery.rules.refused && !self.start_host(w, cx) {
            let text =
                "The list of allowed extensions changed. Restart the extensions to apply it.";
            self.offer_restart(text.to_owned(), cx);
        }
        // Another version can be the newest one now.
        self.check_updates_again();
    }

    /// Installed extensions that may not run. Those that belong to the app or
    /// are only loaded for this session have nothing to do with the list.
    pub(in crate::workbench) fn refused_packages(&self) -> Refused {
        let policy = policy::current();
        let packages = self.installed.iter();
        let mut refused: Refused = packages
            .filter_map(|package| policy.allowed.refusal_of(package))
            .collect();
        if !refused.is_empty() {
            for path in &self.extension_paths {
                if let Ok(own) = Support::read(path) {
                    refused.remove(&own.id);
                }
            }
        }
        refused
    }

    /// Why this extension doesn't run, or can't be installed.
    pub(in crate::workbench) fn refusal(&self, id: &str) -> Option<String> {
        if let Some(reason) = self.gallery.rules.refused.get(&id.to_ascii_lowercase()) {
            return Some(format!("This extension is disabled because {reason}."));
        }
        if self.is_installed(id) || self.local_info(id).is_some() {
            return None;
        }
        let candidate = crate::installed::allowed::Candidate::any(id);
        let reason = policy::current().allowed.refusal(candidate)?;
        Some(format!(
            "This extension cannot be installed because {reason}."
        ))
    }
}

/// Their rows in the settings editor.
pub(in crate::workbench) fn preferences() -> impl Iterator<Item = host::Preference> {
    let row = |key: &str, title: &str, help: &str, default: Value| host::Preference {
        key: key.into(),
        title: format!("Extensions · {title}"),
        help: help.into(),
        kind: "boolean".into(),
        scope: "application".into(),
        default,
        ..Default::default()
    };
    let allowed = host::Preference {
        kind: "json".into(),
        ..row(
            crate::installed::allowed::SETTING,
            "Allowed",
            "Which extensions can be installed and run, by publisher or by ID, for example { \"publisher\": true, \"publisher.name\": false }. \"stable\" leaves out pre-releases, and a list such as [\"1.2.3\", \"2.0.0@win32-x64\"] allows only these versions of one extension. What is not in the list is not allowed, unless it has \"*\": true. Extensions of the app itself always run.",
            json!("*"),
        )
    };
    let timeout = host::Preference {
        kind: "integer".into(),
        minimum: Some(0.),
        ..row(
            policy::TIMEOUT,
            "Request Timeout",
            "How long Open VSX may take to answer a request, in milliseconds. 0 waits without an end.",
            json!(60_000),
        )
    };
    let verify = row(
        policy::VERIFY,
        "Verify Signature",
        "Check the signature that Open VSX has for a package before it is installed. While this is off, only its checksum is checked, and extensions don't update themselves.",
        json!(true),
    );
    let restart = host::Preference {
        scope: "window".into(),
        ..row(
            auto::RESTART,
            "Auto Restart",
            "Restart the extensions for updates that are ready while you use another window. This waits as long as you have open notebooks, unsaved custom editors, or terminals of extensions, or while a task, a test or the debugger runs.",
            json!(false),
        )
    };
    let report = host::Preference {
        scope: "window".into(),
        ..row(
            crate::workbench::quick_access::issues::SETTING,
            "Experimental: Issue Quick Access",
            "Type \"issue\" in Quick Open to choose the extension that a report is about.",
            json!(true),
        )
    };
    [allowed, timeout, verify, restart, report].into_iter()
}
