//! How much Git reads, and how the window shows that it works.
use super::*;
use git_settings::{choices, everywhere, row, switch};
use host::Preference;

fn number(key: &str, title: &str, help: &str, default: u32, most: Option<f64>) -> Preference {
    Preference {
        kind: "integer".into(),
        minimum: Some(0.),
        maximum: most,
        ..row(key, title, help, json!(default))
    }
}

pub(super) fn preferences() -> impl Iterator<Item = Preference> {
    [
        number(
            "statusLimit",
            "Status Limit",
            "How many changes of a repository are shown. 0 has no limit.",
            10_000,
            None,
        ),
        switch(
            "ignoreLimitWarning",
            "Ignore Limit Warning",
            "Say nothing when a repository has more changes than that.",
        ),
        number(
            "similarityThreshold",
            "Similarity Threshold",
            "How much of a deleted and a new file has to be the same, in percent, to be shown as one file with a new name.",
            50,
            Some(100.),
        ),
        switch(
            "optimisticUpdate",
            "Optimistic Update",
            "Change the list right after a command, before Git has read all files again.",
        ),
        switch(
            "showProgress",
            "Show Progress",
            "Show a moving line above the changes while Git works.",
        ),
        switch(
            "supportCancellation",
            "Support Cancellation",
            "Show a button in the status bar that stops the first half of a sync, which brings commits from the remote.",
        ),
        Preference {
            kind: "array".into(),
            collection: Some(settings::collection::text_schema()),
            ..row(
                "commandsToLog",
                "Commands To Log",
                "Commands of Git, such as commit or push. What they write goes to the output of Git.",
                json!([]),
            )
        },
        everywhere(choices(
            "timeline.date",
            "Timeline: Date",
            "Which date commits have in the Timeline.",
            &[
                ("committed", "When the commit was made in this form."),
                ("authored", "When somebody wrote the change first."),
            ],
        )),
        everywhere(switch(
            "timeline.showAuthor",
            "Timeline: Show Author",
            "Show who made a commit in the Timeline.",
        )),
        everywhere(switch(
            "timeline.showUncommitted",
            "Timeline: Show Uncommitted",
            "Show changes that are not staged yet in the Timeline.",
        )),
    ]
    .into_iter()
}
