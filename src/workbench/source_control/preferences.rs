//! The settings of the Source Control view, for the settings page.
use super::*;
use host::Preference;

fn row(key: &str, title: &str, help: &str, default: Value) -> Preference {
    Preference {
        key: format!("scm.{key}"),
        title: format!("Source Control · {title}"),
        help: help.into(),
        kind: match default {
            Value::Bool(_) => "boolean",
            Value::Number(_) => "number",
            _ => "native",
        }
        .into(),
        scope: "window".into(),
        choices: match default {
            Value::Bool(_) => vec![json!(true), json!(false)],
            _ => vec![],
        },
        default,
        ..Default::default()
    }
}

/// The first choice is the usual one.
fn choices(key: &str, title: &str, help: &str, all: &[(&str, &str)]) -> Preference {
    Preference {
        choices: all.iter().map(|(value, _)| json!(value)).collect(),
        descriptions: all.iter().map(|(_, text)| (*text).into()).collect(),
        ..row(key, title, help, json!(all[0].0))
    }
}

fn lines(key: &str, title: &str, help: &str, default: u8) -> Preference {
    Preference {
        minimum: Some(1.),
        maximum: Some(50.),
        ..row(key, title, help, json!(default))
    }
}

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    [
        choices(
            "defaultViewMode",
            "Default View Mode",
            "How changes are shown until you choose a view in the menu.",
            &[
                ("list", "All files below each other."),
                ("tree", "Files in their folders."),
            ],
        ),
        choices(
            "defaultViewSortKey",
            "Default View Sort Key",
            "Order of the changes in a list until you choose another one in the menu.",
            &[
                ("path", "By folder and name."),
                ("name", "By name."),
                (
                    "status",
                    "By what happened to the file, such as added or deleted.",
                ),
            ],
        ),
        row(
            "compactFolders",
            "Compact Folders",
            "Show folders that hold nothing but another folder in one row of the tree.",
            json!(true),
        ),
        row(
            "autoReveal",
            "Auto Reveal",
            "Select the file of the active editor in the list of changes.",
            json!(true),
        ),
        row(
            "alwaysShowActions",
            "Always Show Actions",
            "Show the buttons of every change, not only below the mouse and in the selected row.",
            json!(false),
        ),
        row(
            "alwaysShowRepositories",
            "Always Show Repositories",
            "Show the list of repositories even if there is only one.",
            json!(false),
        ),
        choices(
            "countBadge",
            "Count Badge",
            "What the number on the Source Control icon counts.",
            &[
                ("all", "The changes in all repositories."),
                ("focused", "The changes in the selected repository."),
                ("off", "Nothing."),
            ],
        ),
        choices(
            "providerCountBadge",
            "Provider Count Badge",
            "Whether each repository in the list shows how many changes it has.",
            &[
                ("hidden", "Never."),
                ("auto", "Only if there are changes."),
                ("visible", "Always."),
            ],
        ),
        row(
            "showActionButton",
            "Show Action Button",
            "Show the button below the message that commits the changes.",
            json!(true),
        ),
        row(
            "showInputActionButton",
            "Show Input Action Button",
            "Show the button that extensions add to the field for the message.",
            json!(true),
        ),
        lines(
            "inputMinLineCount",
            "Input Min Line Count",
            "Lines that the field for the message has at least.",
            1,
        ),
        lines(
            "inputMaxLineCount",
            "Input Max Line Count",
            "Lines that the field for the message grows to.",
            10,
        ),
        choices(
            "repositories.sortOrder",
            "Repositories: Sort Order",
            "Order of the repositories until you choose another one in the menu.",
            &[
                (
                    "discovery time",
                    "Folders as in the workspace, then what extensions add.",
                ),
                ("name", "By name."),
                ("path", "By path."),
            ],
        ),
        choices(
            "repositories.selectionMode",
            "Repositories: Selection Mode",
            "How many repositories of the list show their changes.",
            &[
                ("multiple", "Several at the same time, one below the other."),
                ("single", "Only one."),
            ],
        ),
        Preference {
            minimum: Some(0.),
            maximum: Some(100.),
            ..row(
                "repositories.visible",
                "Repositories: Visible",
                "How many repositories show before their list scrolls. 0 shows all of them.",
                json!(10),
            )
        },
        row(
            "repositories.explorer",
            "Repositories: Explorer",
            "Show the branches, stashes, tags and worktrees below each repository in the list. This needs the selection mode for a single repository.",
            json!(false),
        ),
        row(
            "graph.pageOnScroll",
            "Graph: Page on Scroll",
            "Load more commits when you scroll to the end of the graph. Otherwise its last row loads them.",
            json!(true),
        ),
        Preference {
            minimum: Some(1.),
            maximum: Some(1000.),
            ..row(
                "graph.pageSize",
                "Graph: Page Size",
                "How many commits the graph loads at a time.",
                json!(50),
            )
        },
        choices(
            "graph.badges",
            "Graph: Badges",
            "Which names of branches and tags show beside commits.",
            &[
                ("filter", "Those that the graph starts from."),
                ("all", "All of them."),
            ],
        ),
        row(
            "graph.showIncomingChanges",
            "Graph: Show Incoming Changes",
            "Show a row in the graph for commits that only the remote branch has.",
            json!(true),
        ),
        row(
            "graph.showOutgoingChanges",
            "Graph: Show Outgoing Changes",
            "Show a row in the graph for commits that the remote branch lacks.",
            json!(true),
        ),
        row(
            "workingSets.enabled",
            "Working Sets: Enabled",
            "Remember the open editors of each branch, and open them again when you switch back to it.",
            json!(false),
        ),
        choices(
            "workingSets.default",
            "Working Sets: Default",
            "What is open on a branch that has no editors of its own yet.",
            &[
                ("current", "The editors that are open already."),
                ("empty", "Nothing."),
            ],
        ),
        Preference {
            key: "terminal.sourceControlRepositoriesKind".into(),
            title: "Terminal · Source Control Repositories Kind".into(),
            ..choices(
                "",
                "",
                "Which terminal the menu of a repository offers.",
                &[
                    ("integrated", "The terminal in the window."),
                    ("external", "The terminal of the system."),
                    ("both", "Both of them."),
                ],
            )
        },
    ]
    .into_iter()
}

#[test]
fn rows_accept_their_own_defaults() {
    let rows = preferences().collect::<Vec<_>>();
    assert_eq!(rows.len(), 24);
    for row in rows {
        let fits = row.choices.is_empty() || row.choices.contains(&row.default);
        assert!(fits, "{}", row.key);
        assert!(row.descriptions.is_empty() || row.descriptions.len() == row.choices.len());
    }
}
