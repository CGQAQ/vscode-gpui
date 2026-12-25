//! What a search in the settings can be limited to.
use super::*;
use host::Preference;

/// Built-in settings that VS Code marks as important for accessibility.
pub(super) const ACCESSIBLE: [&str; 5] = [
    signals::READER,
    reading::LABEL,
    "editor.screenReaderAnnounceInlineSuggestion",
    "window.zoomLevel",
    "window.zoomPerWindow",
];

/// Settings for experts that the page leaves out.
pub(super) const ADVANCED: [&str; 1] = ["editor.suggest.reopenOnDelete"];

/// Settings that make the window ask a server, or stop it from that.
const ONLINE: &[&str] = &[
    "extensions.autoCheckUpdates",
    "extensions.autoUpdate",
    "extensions.ignoreRecommendations",
    "extensions.showRecommendationsOnlyOnDemand",
    "network.meteredConnection",
    "update.mode",
    "update.showReleaseNotes",
];

/// Settings that a folder can't have before it is trusted, in VS Code. Here
/// that is true for all of them.
const RESTRICTED: &[&str] = &[
    "editor.inlineSuggest.fontFamily",
    "editor.unicodeHighlight.*",
    "http.*",
    "task.allowAutomaticTasks",
    "terminal.integrated.allowedLinkSchemes",
    "terminal.integrated.allowInUntrustedWorkspace",
    "terminal.integrated.automationProfile.*",
    "terminal.integrated.autoReplies",
    "terminal.integrated.cwd",
    "terminal.integrated.defaultProfile.*",
    "terminal.integrated.enableImages",
    "terminal.integrated.enableKittyKeyboardProtocol",
    "terminal.integrated.env.*",
    "terminal.integrated.profiles.*",
    "terminal.integrated.shellIntegration.*",
    "terminal.integrated.suggest.*",
    "workbench.externalBrowser",
];

const TAGS: [&str; 12] = [
    "@modified",
    managed::FILTER,
    "@tag:requireTrustedWorkspace",
    "@tag:workspaceTrust",
    "@tag:usesOnlineServices",
    "@tag:accessibility",
    "@tag:preview",
    "@tag:experimental",
    "@tag:advanced",
    "@stable",
    "@id:",
    "@ext:",
];

/// These have categories below Features.
const FEATURES: [&str; 10] = [
    "explorer",
    "search",
    "debug",
    "testing",
    "scm",
    "extensions",
    "terminal",
    "problems",
    "output",
    "comments",
];

fn is_in(key: &str, names: &[&str]) -> bool {
    names.iter().any(|name| match name.strip_suffix('*') {
        Some(start) => key.starts_with(start),
        None => key == *name,
    })
}

pub(super) fn tagged(item: &Preference, tag: &str) -> bool {
    let tags = |tag: &str| item.tags.iter().any(|t| t.eq_ignore_ascii_case(tag));
    let key = item.key.as_str();
    tags(tag)
        || item.owner.is_empty()
            && match tag.to_lowercase().as_str() {
                "accessibility" => key.starts_with("accessibility.") || is_in(key, &ACCESSIBLE),
                "advanced" => is_in(key, &ADVANCED),
                "usesonlineservices" => is_in(key, ONLINE),
                "requiretrustedworkspace" => is_in(key, RESTRICTED),
                "workspacetrust" => key.starts_with("security.workspace.trust."),
                tag => notebook::has_tag(key, tag),
            }
}

/// The words of a search. A filter can have blanks between quotes.
pub(super) fn words(query: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut quoted = false;
    for letter in query.chars() {
        let word = words.last_mut().expect("there is always one");
        match letter {
            '"' if quoted || word.starts_with('@') && word.ends_with(':') => quoted = !quoted,
            _ if letter.is_whitespace() && !quoted => words.push(String::new()),
            _ => word.push(letter),
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

/// Whether a setting passes the filters of a search in lowercase. `managed` is
/// about settings that an administrator fixes.
pub(super) fn matches(item: &Preference, query: &str, modified: bool, managed: bool) -> bool {
    if item.deprecated && !modified {
        return false;
    }
    let words = words(query);
    // One of several names is enough, also with commas between them.
    let among = |prefix: &str, fits: &dyn Fn(&str) -> bool| {
        let names = words.iter().filter_map(|word| word.strip_prefix(prefix));
        let names = names.flat_map(|names| names.split(',')).map(str::trim);
        let mut names = names.filter(|name| !name.is_empty()).peekable();
        names.peek().is_none() || names.any(fits)
    };
    let key = item.key.to_lowercase();
    among("@ext:", &|id| item.owner.eq_ignore_ascii_case(id))
        && among("@id:", &|id| is_in(&key, &[&id.to_lowercase()]))
        && among("@feature:", &|name| {
            item.owner.is_empty() && toc::within(item, &format!("features/{name}"))
        })
        && words.iter().all(|word| match word.as_str() {
            "@modified" => modified,
            "@haspolicy" => managed,
            "@stable" => !tagged(item, "preview") && !tagged(item, "experimental"),
            _ => word
                .strip_prefix("@tag:")
                .is_none_or(|tag| tagged(item, tag)),
        })
}

/// What can stand for the word that is typed. A filter that is complete has
/// a blank after it. `others` is the rest of the search.
pub(super) fn names<'a>(
    typed: &str,
    others: &str,
    owners: impl Iterator<Item = &'a str>,
) -> Vec<String> {
    let mut names: Vec<String> = if typed.starts_with("@lang:") {
        let ids = document::languages::list().into_iter();
        ids.map(|language| format!("@lang:{} ", language.id))
            .collect()
    } else if typed.starts_with("@ext:") {
        let ids = owners.filter(|id| !id.is_empty());
        ids.map(|id| format!("@ext:{id} ")).collect()
    } else {
        let tags = TAGS
            .into_iter()
            .chain(["@lang:"])
            .map(|name| match name.ends_with(':') {
                true => name.to_owned(),
                false => format!("{name} "),
            });
        let features = FEATURES.iter().map(|name| format!("@feature:{name} "));
        return tags
            .chain(features)
            .filter(|name| {
                !others
                    .split_whitespace()
                    .any(|word| word == name.trim_end())
            })
            .collect();
    };
    names.sort();
    names.dedup();
    names.retain(|name| {
        !others
            .split_whitespace()
            .any(|word| word == name.trim_end())
    });
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_of_one_kind_add_up_and_others_limit_them() {
        let find = |query: &str| -> Vec<String> {
            let query = query.to_lowercase();
            let all =
                view::preferences::native().filter(|item| matches(item, &query, false, false));
            all.map(|item| item.key).collect()
        };
        assert_eq!(find("@id:editor.fontSize,editor.wordWrap").len(), 2);
        assert_eq!(find("@id:\"editor.fontSize, editor.wordWrap\" x").len(), 2);
        let group = find("@id:editor.minimap.*");
        assert!(group.len() > 5 && group.iter().all(|key| key.starts_with("editor.minimap.")));
        for name in FEATURES {
            assert!(!find(&format!("@feature:{name}")).is_empty(), "{name}");
        }
        assert!(find("@feature:nothing").is_empty());
        let online = find("@tag:usesOnlineServices");
        assert!(
            online.contains(&"extensions.autoUpdate".to_owned()),
            "{online:?}"
        );
        for key in find("@tag:requireTrustedWorkspace") {
            assert!(is_in(&key, RESTRICTED), "{key}");
        }
        assert!(find("@stable").len() > 500);
        let item = view::preferences::native().next().unwrap();
        let query = managed::FILTER.to_lowercase();
        assert!(matches(&item, &query, false, true) && !matches(&item, &query, true, false));
    }

    #[test]
    fn a_filter_can_have_blanks_between_quotes() {
        let all = words("a \"b c\" @ext:\"d e\",f  @tag:x");
        assert_eq!(all, ["a", "\"b", "c\"", "@ext:d e,f", "@tag:x"]);
        assert_eq!(
            relevance::text("a \"b:c\" @ext:\"d e\" @x @modified"),
            "a b c @x"
        );
    }

    #[test]
    fn names_follow_the_filter_that_is_typed() {
        let owners = || ["b.c", "", "a.b", "b.c"].into_iter();
        assert_eq!(names("@ext:", "", owners()), ["@ext:a.b ", "@ext:b.c "]);
        assert_eq!(names("@ext:a", "@ext:b.c x", owners()), ["@ext:a.b "]);
        let all = names("@", "font @modified", owners());
        assert!(all.contains(&"@lang:".into()) && !all.contains(&"@modified ".into()));
        assert!(names("@lang:r", "", owners()).contains(&"@lang:rust ".into()));
    }
}
