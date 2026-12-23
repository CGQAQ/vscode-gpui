//! The settings of the marks, for the settings page.
use super::*;
use host::{Preference, PreferenceCollection};

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    let choices = |key: &str, title: &str, help: &str, choices: &[(&str, &str)], usual: &str| {
        let all = choices.iter();
        Preference {
            key: format!("scm.diffDecorations{key}"),
            title: format!("Source Control · Diff Decorations {title}"),
            help: help.into(),
            kind: "native".into(),
            scope: "window".into(),
            default: json!(usual),
            choices: all.clone().map(|(value, _)| json!(value)).collect(),
            descriptions: all.map(|(_, text)| (*text).into()).collect(),
            ..Default::default()
        }
    };
    let pattern = |key: &str, help: &str| Preference {
        key: key.into(),
        help: help.into(),
        kind: "boolean".into(),
        choices: vec![json!(true), json!(false)],
        ..Default::default()
    };
    [
        Preference {
            key: "scm.diffDecorationsGutterWidth".into(),
            title: "Source Control · Diff Decorations Gutter Width".into(),
            help: "Width in pixels of the marks beside added and changed lines.".into(),
            kind: "number".into(),
            scope: "window".into(),
            default: json!(3),
            choices: (1..=5).map(|width| json!(width)).collect(),
            minimum: Some(1.),
            maximum: Some(5.),
            ..Default::default()
        },
        choices(
            "GutterVisibility",
            "Gutter Visibility",
            "When the marks beside changed lines are visible.",
            &[
                ("always", "Always."),
                ("hover", "Only while the mouse is beside the text."),
            ],
            "always",
        ),
        choices(
            "GutterAction",
            "Gutter Action",
            "What a click on the mark of a change does.",
            &[
                ("diff", "Compare the changed lines with the original."),
                ("none", "Nothing."),
            ],
            "diff",
        ),
        Preference {
            key: "scm.diffDecorationsGutterPattern".into(),
            title: "Source Control · Diff Decorations Gutter Pattern".into(),
            help: "Whether the marks of added and of changed lines are striped.".into(),
            kind: "object".into(),
            scope: "window".into(),
            default: json!({"added": false, "modified": true}),
            collection: Some(Box::new(PreferenceCollection {
                fields: vec![
                    pattern("added", "Stripes for added lines."),
                    pattern("modified", "Stripes for changed lines."),
                ],
                ..Default::default()
            })),
            ..Default::default()
        },
        choices(
            "IgnoreTrimWhitespace",
            "Ignore Trim Whitespace",
            "Whether lines count as unchanged when only the space at their start or end differs.",
            &[
                ("true", "Ignore such changes."),
                ("false", "Mark such changes."),
                (
                    "inherit",
                    "Do what Diff Editor: Ignore Trim Whitespace says.",
                ),
            ],
            "false",
        ),
    ]
    .into_iter()
}

#[test]
fn rows_accept_their_own_defaults() {
    let rows = preferences().collect::<Vec<_>>();
    assert_eq!(rows.len(), 5);
    for row in rows {
        assert_eq!(row.scope, "window");
        assert!(
            row.choices.is_empty() || row.choices.contains(&row.default),
            "{}",
            row.key
        );
        assert!(row.descriptions.is_empty() || row.descriptions.len() == row.choices.len());
    }
}
