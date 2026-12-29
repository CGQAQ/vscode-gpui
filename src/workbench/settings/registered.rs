//! What VS Code registers for its settings: who may set them, their tags, the
//! limits of their numbers and their usual values on each system. The Settings page takes
//! that over. `npm run settings --prefix host` writes the list.
use super::*;
use host::Preference;
use serde::Deserialize;
use std::{collections::HashMap, sync::LazyLock};

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
struct Fact {
    /// The systems where VS Code hides it. Only a test of the host asks.
    #[serde(rename = "without")]
    _without: Vec<String>,
    /// Missing where only the user decides here, and also a folder there.
    scope: Option<String>,
    /// For the filter `@tag:`, and for words beside the name.
    tags: Vec<String>,
    /// Only for numbers: `number` or `integer`.
    kind: Option<String>,
    nullable: bool,
    minimum: Option<f64>,
    maximum: Option<f64>,
    above: Option<f64>,
    below: Option<f64>,
    pattern: Option<String>,
    pattern_error: String,
    old: bool,
    /// Missing where the app starts with another value on purpose.
    default: Option<Value>,
    mac: Other,
    linux: Other,
}

/// What is different on a system.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Other {
    default: Option<Value>,
}

static ALL: LazyLock<HashMap<String, Fact>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("registered.json"))
        .expect("the settings of VS Code are valid")
});

fn default(fact: &Fact) -> Option<&Value> {
    let other = if cfg!(target_os = "macos") {
        &fact.mac
    } else if cfg!(target_os = "linux") {
        &fact.linux
    } else {
        return fact.default.as_ref();
    };
    other.default.as_ref().or(fact.default.as_ref())
}

/// Which files may have a setting. Nobody knows it for those of extensions.
pub(in crate::workbench) fn scope(key: &str) -> Option<&'static str> {
    ALL.get(key)?.scope.as_deref()
}

/// Whether a setting is about the programs and files of one computer. Then the
/// settings of the user here say nothing about another one.
pub(super) fn is_of_machine(scope: &str) -> bool {
    matches!(
        scope,
        "machine" | "machine-overridable" | "application-machine"
    )
}

/// Whether the user can set it on another computer. Nobody else knows more
/// than `scope` about the settings of extensions and of this app.
pub(super) fn is_for_there(key: &str, scope: &str) -> bool {
    match ALL.get(key) {
        Some(fact) => match &fact.scope {
            Some(scope) => scope != "application",
            None => !is_application(key),
        },
        None => scope != "application" && !is_application(key),
    }
}

/// Take away what counts for the whole application.
pub(super) fn keep_elsewhere(settings: &mut Value) {
    let Some(settings) = settings.as_object_mut() else {
        return;
    };
    settings.retain(|key, value| {
        if key.starts_with('[') && value.is_object() {
            keep_elsewhere(value);
            return true;
        }
        is_for_there(key, "")
    });
}

/// Take away what the file of a workspace, or of one of its folders, has no
/// say in. VS Code ignores that as well.
pub(super) fn keep_allowed(settings: &mut Value, in_folder: bool) {
    let Some(settings) = settings.as_object_mut() else {
        return;
    };
    settings.retain(|key, value| {
        if key.starts_with('[') && value.is_object() {
            keep_allowed(value, in_folder);
            return true;
        }
        if is_application(key) {
            return false;
        }
        match scope(key) {
            Some("application" | "application-machine" | "machine") => false,
            Some("window") => !in_folder,
            _ => true,
        }
    });
}

/// Give a row of the page what VS Code has for it.
pub(in crate::workbench) fn apply(row: &mut Preference) {
    let Some(fact) = ALL.get(&row.key) else {
        return;
    };
    if let Some(scope) = &fact.scope {
        row.scope.clone_from(scope);
    }
    row.deprecated |= fact.old;
    row.tags.clone_from(&fact.tags);
    if fact.mac.default.is_some() || fact.linux.default.is_some() {
        row.default = default(fact).cloned().unwrap_or_default();
    }
    if let Some(kind) = &fact.kind {
        row.kind.clone_from(kind);
        row.nullable = fact.nullable;
        row.choices.clear();
        row.labels.clear();
        row.descriptions.clear();
        (row.minimum, row.maximum) = (fact.minimum, fact.maximum);
        (row.above, row.below) = (fact.above, fact.below);
    }
    if row.kind == "string" && fact.pattern.is_some() {
        row.pattern.clone_from(&fact.pattern);
        row.pattern_error.clone_from(&fact.pattern_error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_start_with_the_values_of_vs_code() {
        let mut wrong = vec![];
        for row in view::preferences::native() {
            let Some(usual) = ALL.get(&row.key).and_then(default) else {
                continue;
            };
            if defaults::value(&row) != *usual && row.default != *usual {
                wrong.push(format!("{}: {usual}, here {}", row.key, row.default));
            }
        }
        // Another value needs its reason in host/protocol/setting-reasons.mjs.
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn a_file_only_keeps_what_it_has_a_say_in() {
        let all = json!({
            "window.confirmBeforeClose":"always", "workbench.browser.pageZoom":"50%", "breadcrumbs.enabled":false,
            "files.eol":"\n", "mine.size":1, "[rust]":{"editor.tabSize":2, "update.mode":"none"},
        });
        let left = |in_folder| {
            let mut left = all.clone();
            keep_allowed(&mut left, in_folder);
            left
        };
        let folder = json!({"files.eol":"\n", "mine.size":1, "[rust]":{"editor.tabSize":2}});
        assert_eq!(left(true), folder);
        let mut workspace = folder;
        workspace["breadcrumbs.enabled"] = json!(false);
        assert_eq!(left(false), workspace);
    }

    #[test]
    fn rows_have_the_scopes_and_limits_of_vs_code() {
        let rows: Vec<_> = view::preferences::native().collect();
        let row = |key: &str| rows.iter().find(|row| row.key == key).unwrap();
        for (key, scope) in [
            ("window.confirmBeforeClose", "application"),
            ("files.autoSave", "language-overridable"),
            ("scm.countBadge", "resource"),
            ("workbench.browser.pageZoom", "machine"),
        ] {
            assert_eq!(row(key).scope, scope, "{key}");
        }
        let size = row("editor.tabSize");
        assert_eq!((&*size.kind, size.choices.len()), ("number", 0));
        assert_eq!((size.minimum, size.maximum), (Some(1.), Some(100.)));
        assert!(row("search.maxResults").nullable);
        assert!(row("terminal.integrated.enableBell").deprecated);
        assert!(checks::text(row("http.proxy"), "http://localhost:8080").is_ok());
        assert!(checks::text(row("http.proxy"), "http://[::1]:8080/").is_ok());
        assert!(checks::text(row("http.proxy"), "localhost").is_err());
    }
}
