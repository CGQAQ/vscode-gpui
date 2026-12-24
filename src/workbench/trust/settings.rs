//! The settings of Workspace Trust and of paths that lead to other computers.
//! Only user settings count, because a folder must not decide about itself.
use super::*;
use crate::{host::Preference, unc};

pub(super) const ENABLED: &str = "security.workspace.trust.enabled";
pub(super) const FILES: &str = "security.workspace.trust.untrustedFiles";
pub(super) const EMPTY_WINDOW: &str = "security.workspace.trust.emptyWindow";

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    let choice = |key: &str, title: &str, help: &str, values: &[&str]| Preference {
        key: key.into(),
        title: title.into(),
        help: help.into(),
        kind: "string".into(),
        scope: "application".into(),
        default: json!(values[0]),
        choices: values.iter().map(|value| json!(value)).collect(),
        ..Default::default()
    };
    let switch = |key: &str, title: &str, help: &str| Preference {
        key: key.into(),
        title: title.into(),
        help: help.into(),
        kind: "boolean".into(),
        scope: "application".into(),
        default: json!(true),
        ..Default::default()
    };
    let hosts = Preference {
        key: unc::HOSTS.into(),
        title: "Security · Allowed UNC Hosts".into(),
        help: "Computers in a network whose files and folders open without a question, such as server for \\\\server\\share. User settings only.".into(),
        kind: "array".into(),
        scope: "application".into(),
        default: json!([]),
        collection: Some(Box::new(host::PreferenceCollection {
            entry: Some(Preference {
                kind: "string".into(),
                ..Default::default()
            }),
            ..Default::default()
        })),
        ..Default::default()
    };
    [
        switch(
            ENABLED,
            "Workspace Trust · Enabled",
            "Let folders open in Restricted Mode until you trust them. If you turn this off, every folder is trusted, also one from a stranger, and its settings and tasks can run code without a question. Counts for windows that open from now on. User settings only.",
        ),
        choice(
            FILES,
            "Workspace Trust · Untrusted Files",
            "What happens to files from folders that you don't trust when you open or drop them in a trusted window: ask, open them there, or open them in a new window in Restricted Mode. User settings only.",
            &["prompt", "open", "newWindow"],
        ),
    ]
    .into_iter()
    .chain(
        cfg!(windows)
            .then(|| {
                [
                    switch(
                        unc::RESTRICT,
                        "Security · Restrict UNC Access",
                        "Ask before something opens from another computer whose name is not among the allowed hosts. User settings only.",
                    ),
                    hosts,
                ]
            })
            .into_iter()
            .flatten(),
    )
}
