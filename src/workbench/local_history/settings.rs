//! The settings of local history.
use super::*;
use crate::host::Preference;

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    let most = f64::from(i32::MAX);
    let row = |key: &str, title: &str, help: &str, default: Value| Preference {
        key: format!("workbench.localHistory.{key}"),
        title: format!("Workbench · Local History: {title}"),
        help: help.into(),
        default,
        kind: "number".into(),
        scope: "resource".into(),
        ..Default::default()
    };
    [
        Preference {
            kind: "native".into(),
            choices: vec![json!(true), json!(false)],
            ..row(
                "enabled",
                "Enabled",
                "Keep the text of files that are saved, to compare or restore it later. Entries that exist already stay.",
                json!(true),
            )
        },
        Preference {
            minimum: Some(1.),
            maximum: Some(most),
            ..row(
                "maxFileSize",
                "Max File Size",
                "Larger files (in KB) are not kept.",
                json!(256),
            )
        },
        Preference {
            minimum: Some(0.),
            maximum: Some(most),
            ..row(
                "maxFileEntries",
                "Max File Entries",
                "Entries that are kept for each file. The oldest ones are deleted when there are more.",
                json!(50),
            )
        },
        Preference {
            kind: "object".into(),
            collection: Some(super::super::settings::collection::exclude_schema()),
            ..row(
                "exclude",
                "Exclude",
                "Paths or glob patterns of files that are not kept. They are relative to the workspace folder unless they are absolute.",
                json!({}),
            )
        },
        Preference {
            minimum: Some(1.),
            maximum: Some(most),
            ..row(
                "mergeWindow",
                "Merge Window",
                "Seconds in which another save replaces the last entry instead of adding one.",
                json!(10),
            )
        },
    ]
    .into_iter()
}

#[test]
fn every_setting_belongs_to_a_resource() {
    let rows: Vec<_> = preferences().collect();
    assert_eq!(rows.len(), 5);
    assert!(rows.iter().all(|row| row.scope == "resource"));
    let default = |key: &str| {
        let row = rows.iter().find(|row| row.key.ends_with(key)).unwrap();
        row.default.clone()
    };
    let limits = Limits::default();
    assert_eq!(default(".enabled"), true);
    assert_eq!(default(".maxFileSize"), 256);
    assert_eq!(default(".mergeWindow"), 10);
    assert!(default(".maxFileEntries").as_u64() < Some(limits.file as u64));
}
