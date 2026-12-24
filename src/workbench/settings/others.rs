//! Settings of parts that have no table of their own.
use super::*;
use host::Preference;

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
            color_themes::DETECT_CONTRAST,
            "Window · Auto Detect High Contrast",
            "Take the color theme from `workbench.preferredHighContrastColorTheme` or `workbench.preferredHighContrastLightColorTheme` while the system uses high contrast.",
            switch(),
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
            color_themes::THEME,
            "Workbench · Color Theme",
            "The colors of the window and of the text, unless the system chooses another theme.",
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
            "editor.defaultFoldingRangeProvider",
            "Editor · Default Folding Range Provider",
            "The ID of the extension that says what can be folded. Without one, all extensions do.",
            Value::Null,
            None,
        ),
        (
            ICON_THEME,
            "Workbench · File Icon Theme",
            "The icons of files and folders. An empty text means a few simple icons, and `null` no icons.",
            json!("vs-seti"),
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
        (
            "Dark",
            "The color theme while the system is dark, if `window.autoDetectColorScheme` is on.",
        ),
        (
            "Light",
            "The color theme while the system is light, if `window.autoDetectColorScheme` is on.",
        ),
        (
            "High Contrast",
            "The color theme while the system uses a dark high contrast, if `window.autoDetectHighContrast` is on.",
        ),
        (
            "High Contrast Light",
            "The color theme while the system uses a light high contrast, if `window.autoDetectHighContrast` is on.",
        ),
    ];
    let themes = color_themes::PREFERRED.into_iter().zip(kinds);
    let themes = themes.map(|((_, key, default), (name, help))| Preference {
        key: key.into(),
        title: format!("Workbench · Preferred {name} Color Theme"),
        help: format!("{help} The command to toggle between light and dark themes also uses it."),
        kind: "string".into(),
        scope: "window".into(),
        default: json!(default),
        ..Default::default()
    });
    let locales = Preference {
        key: "editor.wordSegmenterLocales".into(),
        title: "Editor · Word Segmenter Locales".into(),
        help: "Languages that write without spaces, such as ja, th or zh-CN. Commands that move the cursor by words or delete words know theirs.".into(),
        kind: "array".into(),
        scope: "language-overridable".into(),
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
                gallery::trust::CONFIRMED,
                "Extensions · Confirmed Uri Handler Extension Ids",
                "The IDs of extensions that open links to them without a question.",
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
        .chain([locales])
}
