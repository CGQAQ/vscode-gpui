//! The settings for branches, stashes and remotes.
use super::*;
use git_settings::{choices, row, switch};
use host::{Preference, PreferenceCollection};

fn text(key: &str, title: &str, help: &str, default: &str) -> Preference {
    Preference {
        kind: "string".into(),
        ..row(key, title, help, json!(default))
    }
}

/// A list of words, each of them one of these.
fn words(key: &str, title: &str, help: &str, default: &[&str], all: &[&str]) -> Preference {
    Preference {
        kind: "array".into(),
        collection: Some(Box::new(PreferenceCollection {
            entry: Some(Preference {
                kind: "string".into(),
                choices: all.iter().map(|word| json!(word)).collect(),
                ..Default::default()
            }),
            ..Default::default()
        })),
        ..row(key, title, help, json!(default))
    }
}

fn button(key: &str, help: &str) -> Preference {
    Preference {
        key: key.into(),
        help: help.into(),
        kind: "boolean".into(),
        choices: vec![json!(true), json!(false)],
        ..Default::default()
    }
}

/// These count for the whole window, not for each folder.
const SHARED: [&str; 11] = [
    "git.allowForcePush",
    "git.branchSortOrder",
    "git.branchValidationRegex",
    "git.branchWhitespaceChar",
    "git.checkoutType",
    "git.confirmForcePush",
    "git.ignoreRebaseWarning",
    "git.showPushSuccessNotification",
    "git.showReferenceDetails",
    "git.useForcePushIfIncludes",
    "git.useForcePushWithLease",
];

pub(super) fn preferences() -> impl Iterator<Item = Preference> {
    let mut rows = vec![
        words(
            "checkoutType",
            "Checkout Type",
            "What Git: Checkout to… lists, in this order.",
            &["local", "remote", "tags"],
            &["local", "remote", "tags"],
        ),
        choices(
            "branchSortOrder",
            "Branch Sort Order",
            "How lists of branches and tags are sorted.",
            &[
                ("committerdate", "The ones with the newest commits first."),
                ("alphabetically", "By name."),
            ],
        ),
        switch(
            "showReferenceDetails",
            "Show Reference Details",
            "Show the author, the time and the message of the last commit in lists of branches and tags.",
        ),
        Preference {
            minimum: Some(7.),
            maximum: Some(64.),
            ..row(
                "commitShortHashLength",
                "Commit Short Hash Length",
                "How many characters of the ID of a commit are shown in lists.",
                json!(7),
            )
        },
        switch(
            "pullBeforeCheckout",
            "Pull Before Checkout",
            "Bring a branch without commits of its own up to date before it is checked out.",
        ),
        Preference {
            kind: "array".into(),
            collection: Some(settings::collection::text_schema()),
            ..row(
                "branchProtection",
                "Branch Protection",
                "Branches that nobody should commit to by mistake. Names can have wildcards, such as release/*.",
                json!([]),
            )
        },
        choices(
            "branchProtectionPrompt",
            "Branch Protection Prompt",
            "What happens before a commit to a protected branch.",
            &[
                ("alwaysPrompt", "Ask."),
                ("alwaysCommit", "Commit to it."),
                ("alwaysCommitToNewBranch", "Commit to a new branch."),
            ],
        ),
        text(
            "branchPrefix",
            "Branch Prefix",
            "What the names of new branches start with.",
            "",
        ),
        text(
            "branchValidationRegex",
            "Branch Validation Regex",
            "A regular expression that the names of new branches have to match.",
            "",
        ),
        text(
            "branchWhitespaceChar",
            "Branch Whitespace Char",
            "What replaces spaces in the names of new branches, and separates the words of random names.",
            "-",
        ),
        switch(
            "branchRandomName.enable",
            "Branch Random Name: Enable",
            "Propose a random name for a new branch.",
        ),
        words(
            "branchRandomName.dictionary",
            "Branch Random Name: Dictionary",
            "The lists that a random name takes a word from, in this order.",
            &["adjectives", "animals"],
            &["adjectives", "animals", "colors", "numbers"],
        ),
        switch(
            "pruneOnFetch",
            "Prune on Fetch",
            "Forget branches that the remote does not have any more when fetching.",
        ),
        switch(
            "fetchOnPull",
            "Fetch on Pull",
            "Fetch all branches of all remotes when pulling. Otherwise only the current branch.",
        ),
        switch("pullTags", "Pull Tags", "Fetch all tags when pulling."),
        switch(
            "replaceTagsWhenPull",
            "Replace Tags When Pull",
            "Replace tags without asking if the remote has other ones with the same names.",
        ),
        switch(
            "autoStash",
            "Auto Stash",
            "Stash changes before pulling, and bring them back afterwards.",
        ),
        Preference {
            kind: "native".into(),
            choices: vec![json!(true), json!(false), json!("all")],
            descriptions: vec![
                "From the remote that the current branch follows.".into(),
                "Only when you fetch yourself.".into(),
                "From all remotes.".into(),
            ],
            ..row(
                "autofetch",
                "Autofetch",
                "Fetch from time to time while a window is in use.",
                json!(false),
            )
        },
        Preference {
            minimum: Some(1.),
            ..row(
                "autofetchPeriod",
                "Autofetch Period",
                "Seconds between two fetches of Autofetch.",
                json!(180),
            )
        },
        switch(
            "ignoreRebaseWarning",
            "Ignore Rebase Warning",
            "Pull without a question if the branch looks as if it had been rebased.",
        ),
        switch(
            "rebaseWhenSync",
            "Rebase When Sync",
            "Rebase the commits of the current branch when syncing. Otherwise the configuration of Git decides.",
        ),
        switch(
            "followTagsWhenSync",
            "Follow Tags When Sync",
            "Push annotated tags as well when syncing.",
        ),
        switch(
            "showPushSuccessNotification",
            "Show Push Success Notification",
            "Say when a push is done.",
        ),
        switch(
            "allowForcePush",
            "Allow Force Push",
            "Allow pushes that replace commits of the remote.",
        ),
        switch(
            "confirmForcePush",
            "Confirm Force Push",
            "Ask before such a push.",
        ),
        switch(
            "useForcePushWithLease",
            "Use Force Push with Lease",
            "Only replace commits of the remote if it is as it was at the last fetch.",
        ),
        switch(
            "useForcePushIfIncludes",
            "Use Force Push If Includes",
            "Only replace commits of the remote if you had them in your branch. This needs Use Force Push with Lease.",
        ),
        choices(
            "promptToSaveFilesBeforeStash",
            "Prompt to Save Files Before Stash",
            "Ask about files with unsaved changes before a stash.",
            &[
                ("always", "All files in the folder."),
                ("staged", "Only files with staged changes."),
                ("never", "Do not ask."),
            ],
        ),
        switch(
            "useCommitInputAsStashMessage",
            "Use Commit Input as Stash Message",
            "Propose the message of the next commit as the message of a stash.",
        ),
        switch(
            "enableStatusBarSync",
            "Enable Status Bar Sync",
            "Show in the status bar how far the branch and its remote are apart, with a click to sync.",
        ),
        Preference {
            kind: "object".into(),
            collection: Some(Box::new(PreferenceCollection {
                fields: vec![
                    button("commit", "The button to commit."),
                    button("publish", "Publish Branch, if the remote does not have it."),
                    button(
                        "sync",
                        "Sync Changes, if there is something to pull or push.",
                    ),
                ],
                ..Default::default()
            })),
            ..row(
                "showActionButton",
                "Show Action Button",
                "Which buttons are below the message.",
                json!({"commit": true, "publish": true, "sync": true}),
            )
        },
    ];
    for row in &mut rows {
        if SHARED.contains(&row.key.as_str()) {
            row.scope = "window".into();
        }
    }
    rows.into_iter()
}
