//! Settings of parts that have no table of their own.
use super::*;
use host::Preference;

use color_themes::THEME;
const ICON_THEME: &str = "workbench.iconTheme";
const PRODUCT_ICON_THEME: &str = "workbench.productIconTheme";

/// The command with the list of values. It saves for the user.
pub(super) fn picker(key: &str) -> Option<&'static str> {
    Some(match key {
        ICON_THEME => "workbench.action.selectIconTheme",
        PRODUCT_ICON_THEME => "workbench.action.selectProductIconTheme",
        _ => return None,
    })
}

pub(in crate::workbench) fn preferences() -> impl Iterator<Item = Preference> {
    let choice = |key: &str, title: &str, help: &str, values: Vec<Value>| Preference {
        key: key.into(),
        title: title.into(),
        help: help.into(),
        kind: "native".into(),
        scope: "window".into(),
        default: values[0].clone(),
        choices: values,
        ..Default::default()
    };
    let switch = || vec![json!(true), json!(false)];
    let choices = [
        choice(
            color_themes::DETECT,
            "Window · Auto Detect Color Scheme",
            "Take the color theme from `workbench.preferredDarkColorTheme` while the system is dark, and from `workbench.preferredLightColorTheme` while it is light.",
            vec![json!(false), json!(true)],
        ),
        choice(
            "comments.openView",
            "Comments · Open View",
            "When the Comments view opens by itself: with every file that has comments, or only with the first one.",
            ["firstFile", "never", "file", "firstFileUnresolved"]
                .map(Value::from)
                .to_vec(),
        ),
        choice(
            "comments.visible",
            "Comments · Visible",
            "Show comments in editors, and a bar to add them. The Comments view always has them.",
            switch(),
        ),
        choice(
            "comments.collapseOnResolve",
            "Comments · Collapse On Resolve",
            "Collapse a discussion when it is resolved.",
            switch(),
        ),
        choice(
            "comments.useRelativeTime",
            "Comments · Relative Time",
            "Say how long ago a comment was written instead of the date.",
            switch(),
        ),
    ];
    let typed = fonts::typed(vec![
        (
            THEME,
            "Workbench · Color Theme",
            "The colors of the window and of the text, unless `window.autoDetectColorScheme` is on.",
            json!(theme::DARK),
            None,
        ),
        (
            "editor.defaultFormatter",
            "Editor · Default Formatter",
            "The ID of the extension that formats files, before all others. “Format Document With...” can fill this in for a language.",
            Value::Null,
            None,
        ),
        (
            ICON_THEME,
            "Workbench · File Icon Theme",
            "The icons of files and folders. Leave it empty for the icons of the editor.",
            json!(""),
            None,
        ),
        (
            PRODUCT_ICON_THEME,
            "Workbench · Product Icon Theme",
            "The icons of buttons and views.",
            json!("Default"),
            None,
        ),
        (
            "window.title",
            "Window · Title",
            "The title of the window. Names such as ${rootName} stand for a part of it.",
            json!(frame::title::DEFAULT),
            None,
        ),
        (
            "window.titleSeparator",
            "Window · Title Separator",
            "The text that ${separator} stands for in the title.",
            json!(frame::title::SEPARATOR),
            None,
        ),
        (
            "window.zoomLevel",
            "Window · Zoom Level",
            "Each level draws everything 20% larger, or smaller below 0.",
            json!(0),
            Some((-8., 8.)),
        ),
    ]);
    let kinds = [
        "The color theme while the system is dark and `window.autoDetectColorScheme` is on. The command to toggle between light and dark themes also uses it.",
        "The color theme while the system is light and `window.autoDetectColorScheme` is on. The command to toggle between light and dark themes also uses it.",
        "The dark color theme with high contrast for the command to toggle between light and dark themes.",
        "The light color theme with high contrast for the command to toggle between light and dark themes.",
    ];
    let titles = ["Dark", "Light", "High Contrast", "High Contrast Light"];
    let themes = color_themes::PREFERRED
        .into_iter()
        .zip(titles)
        .zip(kinds)
        .map(|(((_, key, default), name), help)| Preference {
            key: key.into(),
            title: format!("Workbench · Preferred {name} Color Theme"),
            help: help.into(),
            kind: "string".into(),
            scope: "window".into(),
            default: json!(default),
            ..Default::default()
        });
    let application = |key: &str, title: &str, help: &str, kind: &str, default| Preference {
        key: key.into(),
        title: title.into(),
        help: help.into(),
        kind: kind.into(),
        scope: "application".into(),
        default,
        ..Default::default()
    };
    let profiles = [
        application(
            profiles::NEW_WINDOWS,
            "Window · New Window Profile",
            "The name of the profile for new windows. Leave it empty to use the profile of the active window.",
            "string",
            json!(""),
        ),
        Preference {
            collection: Some(Box::new(host::PreferenceCollection {
                entry: Some(Preference {
                    kind: "string".into(),
                    ..Default::default()
                }),
                unique: true,
                ..Default::default()
            })),
            ..application(
                profiles::EVERYWHERE,
                "Workbench · Apply To All Profiles",
                "The names of settings that every profile takes from the Default profile.",
                "array",
                json!([]),
            )
        },
    ];
    choices
        .into_iter()
        .chain(typed)
        .chain(themes)
        .chain(profiles)
}
