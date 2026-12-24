//! The table of contents of the settings. Each setting belongs to the first
//! category that names it. Inner categories come before the one around them.
use host::Preference;
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
};

use super::*;

pub(in crate::workbench) const BEHAVIOR: &str = "workbench.settings.settingsSearchTocBehavior";
pub(in crate::workbench) const COMMON: &str = "commonlyUsed";
const EXTENSIONS: &str = "extensions";
/// Below this width there is only room for the list.
pub(in crate::workbench) const NARROW: f32 = 700.;

const COMMONLY_USED: [&str; 11] = [
    "editor.fontSize",
    "editor.formatOnSave",
    "files.autoSave",
    "editor.defaultFormatter",
    "editor.fontFamily",
    "editor.wordWrap",
    "files.exclude",
    "workbench.colorTheme",
    "editor.tabSize",
    "editor.mouseWheelZoom",
    "editor.formatOnPaste",
];

struct Group {
    id: &'static str,
    label: &'static str,
    keys: &'static [&'static str],
    children: &'static [Group],
}

const fn group(
    id: &'static str,
    label: &'static str,
    keys: &'static [&'static str],
    children: &'static [Group],
) -> Group {
    Group {
        id,
        label,
        keys,
        children,
    }
}

const GROUPS: &[Group] = &[
    group(
        "editor",
        "Text Editor",
        &["editor.*"],
        &[
            group("editor/cursor", "Cursor", &["editor.cursor*"], &[]),
            group("editor/find", "Find", &["editor.find.*"], &[]),
            group("editor/font", "Font", &["editor.font*"], &[]),
            group("editor/format", "Formatting", &["editor.format*"], &[]),
            group("editor/diffEditor", "Diff Editor", &["diffeditor.*"], &[]),
            group(
                "editor/multiDiffEditor",
                "Multi-File Diff Editor",
                &["multidiffeditor.*"],
                &[],
            ),
            group("editor/minimap", "Minimap", &["editor.minimap.*"], &[]),
            group(
                "editor/suggestions",
                "Suggestions",
                &["editor.*suggest*"],
                &[],
            ),
            group("editor/files", "Files", &["files.*"], &[]),
        ],
    ),
    group(
        "workbench",
        "Workbench",
        &["workbench.*"],
        &[
            group(
                "workbench/appearance",
                "Appearance",
                &[
                    "workbench.activitybar.*",
                    "workbench.*color*",
                    "workbench.fontaliasing",
                    "workbench.icontheme",
                    "workbench.sidebar.location",
                    "workbench.*.visible",
                    "workbench.tips.enabled",
                    "workbench.tree.*",
                    "workbench.view.*",
                ],
                &[],
            ),
            group(
                "workbench/breadcrumbs",
                "Breadcrumbs",
                &["breadcrumbs.*"],
                &[],
            ),
            group(
                "workbench/editor",
                "Editor Management",
                &["workbench.editor.*", "mediapreview.*"],
                &[],
            ),
            group(
                "workbench/settings",
                "Settings Editor",
                &["workbench.settings.*"],
                &[],
            ),
            group("workbench/zenmode", "Zen Mode", &["zenmode.*"], &[]),
            group(
                "workbench/screencastmode",
                "Screencast Mode",
                &["screencastmode.*"],
                &[],
            ),
            group(
                "workbench/browser",
                "Browser",
                &["workbench.browser.*"],
                &[],
            ),
        ],
    ),
    group(
        "window",
        "Window",
        &["window.*"],
        &[group(
            "window/newWindow",
            "New Window",
            &["window.*newwindow*"],
            &[],
        )],
    ),
    group(
        "features",
        "Features",
        &[],
        &[
            group(
                "features/accessibilitySignals",
                "Accessibility Signals",
                &["accessibility.signal*"],
                &[],
            ),
            group(
                "features/accessibility",
                "Accessibility",
                &["accessibility.*"],
                &[],
            ),
            group(
                "features/explorer",
                "Explorer",
                &["explorer.*", "outline.*", "imagecarousel.*"],
                &[],
            ),
            group("features/search", "Search", &["search.*"], &[]),
            group("features/debug", "Debug", &["debug.*", "launch"], &[]),
            group("features/testing", "Testing", &["testing.*"], &[]),
            group("features/scm", "Source Control", &["scm.*"], &[]),
            group("features/extensions", "Extensions", &["extensions.*"], &[]),
            group("features/terminal", "Terminal", &["terminal.*"], &[]),
            group("features/task", "Task", &["task.*"], &[]),
            group("features/problems", "Problems", &["problems.*"], &[]),
            group("features/output", "Output", &["output.*"], &[]),
            group("features/comments", "Comments", &["comments.*"], &[]),
            group("features/remote", "Remote", &["remote.*"], &[]),
            group("features/timeline", "Timeline", &["timeline.*"], &[]),
            group(
                "features/notebook",
                "Notebook",
                &["notebook.*", "interactivewindow.*"],
                &[],
            ),
            group(
                "features/mergeEditor",
                "Merge Editor",
                &["mergeeditor.*"],
                &[],
            ),
            group(
                "features/issueReporter",
                "Issue Reporter",
                &["issuereporter.*"],
                &[],
            ),
        ],
    ),
    group(
        "application",
        "Application",
        &[],
        &[
            group("application/http", "Proxy", &["http.*"], &[]),
            group("application/keyboard", "Keyboard", &["keyboard.*"], &[]),
            group("application/update", "Update", &["update.*"], &[]),
            group("application/network", "Network", &["network.*"], &[]),
            group("application/other", "Other", &["application.*"], &[]),
        ],
    ),
    group(
        "security",
        "Security",
        &["security.*"],
        &[group(
            "security/workspace",
            "Workspace",
            &["security.workspace.*"],
            &[],
        )],
    ),
];

/// A star stands for any text. Both are in lower case.
fn fits(pattern: &str, key: &str) -> bool {
    let mut parts = pattern.split('*');
    let first = parts.next().unwrap_or_default();
    let Some(mut rest) = key.strip_prefix(first) else {
        return false;
    };
    let Some(last) = parts.next_back() else {
        return rest.is_empty();
    };
    for part in parts {
        let Some(at) = rest.find(part) else {
            return false;
        };
        rest = &rest[at + part.len()..];
    }
    rest.ends_with(last)
}

fn named<'a>(groups: &'a [Group], key: &str) -> Option<&'a Group> {
    groups.iter().find_map(|group| {
        named(group.children, key)
            .or_else(|| group.keys.iter().any(|p| fits(p, key)).then_some(group))
    })
}

/// The part of a built-in key that names its area. Git is an extension in
/// VS Code, and has no category of its own.
fn area(item: &Preference) -> &str {
    item.key.split('.').next().unwrap_or_default()
}

fn extension(item: &Preference) -> String {
    if item.owner.is_empty() {
        let mut chars = area(item).chars();
        return (chars.next().into_iter())
            .flat_map(char::to_uppercase)
            .chain(chars)
            .collect();
    }
    if item.extension.is_empty() {
        item.title.clone()
    } else {
        item.extension.clone()
    }
}

/// The category of a setting. Extensions with several categories have one
/// more level.
fn place(item: &Preference) -> Cow<'static, str> {
    if item.owner.is_empty() {
        return match named(GROUPS, &item.key.to_ascii_lowercase()) {
            Some(group) => group.id.into(),
            None => format!("{EXTENSIONS}/{}", area(item)).into(),
        };
    }
    let owner = format!("{EXTENSIONS}/{}", item.owner.to_lowercase());
    if item.title == extension(item) {
        return owner.into();
    }
    format!("{owner}/{}", item.title.replace('/', "\\")).into()
}

fn inside(place: &str, category: &str) -> bool {
    (place.strip_prefix(category)).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn common(key: &str) -> Option<usize> {
    COMMONLY_USED.iter().position(|common| *common == key)
}

/// Whether a category or one inside it has the setting.
pub(super) fn within(item: &Preference, category: &str) -> bool {
    if category == COMMON {
        return common(&item.key).is_some();
    }
    inside(&place(item), category)
}

fn walk(groups: &'static [Group], depth: usize, visit: &mut impl FnMut(&'static Group, usize)) {
    for group in groups {
        visit(group, depth);
        walk(group.children, depth + 1, visit);
    }
}

/// The category with the ones around it, such as "Text Editor › Font".
pub(super) fn label(item: &Preference) -> String {
    let place = place(item);
    let mut names = vec![];
    walk(GROUPS, 0, &mut |group, _| {
        if inside(&place, group.id) {
            names.push(group.label.to_owned());
        }
    });
    if names.is_empty() {
        names.push(extension(item));
        if !item.owner.is_empty() && item.title != names[0] {
            names.push(item.title.clone());
        }
    }
    names.join(" › ")
}

/// Settings that aren't finished come last. An extension can order the others.
fn standing(item: &Preference) -> (u8, i64) {
    let has = |tag| item.tags.iter().any(|t| t == tag);
    let state = match () {
        _ if has("experimental") => 2,
        _ => u8::from(has("preview")),
    };
    let order = item.order.map_or(i64::MAX, |order| (order * 1000.) as i64);
    (state, order)
}

/// Settings follow the table of contents and then the alphabet.
pub(super) fn sort(items: &mut [Preference], category: &str) {
    if category == COMMON {
        return items.sort_by_key(|item| common(&item.key));
    }
    let mut order = BTreeMap::new();
    walk(GROUPS, 0, &mut |group, _| {
        order.insert(group.id, order.len());
    });
    items.sort_by_cached_key(|item| {
        let place = place(item);
        let key = (standing(item), item.key.to_lowercase());
        if let Some(&rank) = order.get(place.as_ref()) {
            return (rank, Default::default(), place, key);
        }
        let label = extension(item);
        let child = (item.title != label).then_some(item.rank);
        (order.len(), (label.to_lowercase(), child), place, key)
    });
}

#[derive(Clone, PartialEq, Debug)]
pub(in crate::workbench) struct Entry {
    pub id: String,
    pub label: String,
    pub depth: usize,
    pub count: usize,
    /// Whether the categories inside are shown, if there are any.
    pub open: Option<bool>,
}

/// The categories that have one of these settings. A closed category hides
/// the ones inside.
pub(super) fn entries(items: &[Preference], open: impl Fn(&str) -> bool) -> Vec<Entry> {
    let mut counts = BTreeMap::<Cow<str>, usize>::new();
    let mut extensions = BTreeMap::new();
    let mut often = 0;
    for item in items {
        often += usize::from(common(&item.key).is_some());
        let place = place(item);
        if place.starts_with(EXTENSIONS) {
            let label = extension(item);
            let categories: &mut BTreeSet<_> = extensions
                .entry((
                    label.to_lowercase(),
                    item.owner.to_lowercase(),
                    label.clone(),
                ))
                .or_default();
            if !item.owner.is_empty() && item.title != label {
                categories.insert((item.rank, item.title.clone(), place.clone()));
            }
        }
        *counts.entry(place).or_default() += 1;
    }
    let total = |id: &str| -> usize {
        (counts.iter())
            .filter(|(place, _)| inside(place, id))
            .map(|(_, count)| count)
            .sum()
    };
    let mut list = vec![];
    let mut add = |id: &str, label: &str, depth: usize, count: usize, parent: bool| {
        list.push(Entry {
            id: id.to_owned(),
            label: label.to_owned(),
            depth,
            count,
            open: parent.then(|| open(id)),
        });
    };
    add(COMMON, "Commonly Used", 0, often, false);
    walk(GROUPS, 0, &mut |group, depth| {
        let parent = group.children.iter().any(|child| total(child.id) > 0);
        add(group.id, group.label, depth, total(group.id), parent);
    });
    let count = total(EXTENSIONS);
    add(EXTENSIONS, "Extensions", 0, count, count > 0);
    for ((name, owner, label), categories) in &extensions {
        let id = format!(
            "{EXTENSIONS}/{}",
            if owner.is_empty() { name } else { owner }
        );
        add(&id, label, 1, total(&id), !categories.is_empty());
        for (_, title, place) in categories {
            add(place, title, 2, total(place), false);
        }
    }
    let mut closed = None;
    list.retain(|entry| {
        if closed.is_some_and(|depth| entry.depth > depth) {
            return false;
        }
        closed = (entry.open == Some(false)).then_some(entry.depth);
        entry.count > 0
    });
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setting(key: &str, owner: &str, title: &str) -> Preference {
        Preference {
            key: key.into(),
            owner: owner.into(),
            title: title.into(),
            ..Default::default()
        }
    }

    #[test]
    fn patterns_accept_text_at_stars() {
        for (pattern, key, expected) in [
            ("editor.*", "editor.wordwrap", true),
            ("editor.*", "editor", false),
            ("launch", "launch", true),
            ("launch", "launches", false),
            ("editor.*suggest*", "editor.quicksuggestions", true),
            ("editor.*suggest*", "editor.wordwrap", false),
            ("workbench.*.visible", "workbench.statusbar.visible", true),
            ("workbench.*.visible", "workbench.visible", false),
            ("window.*newwindow*", "window.newwindowdimensions", true),
        ] {
            assert_eq!(fits(pattern, key), expected, "{pattern} {key}");
        }
    }

    #[test]
    fn inner_categories_take_a_setting_before_the_outer_one() {
        for (key, id) in [
            ("editor.fontSize", "editor/font"),
            ("editor.wordWrap", "editor"),
            ("editor.suggest.showWords", "editor/suggestions"),
            ("editor.minimap.enabled", "editor/minimap"),
            ("files.autoSave", "editor/files"),
            ("workbench.colorTheme", "workbench/appearance"),
            ("workbench.editor.showTabs", "workbench/editor"),
            ("workbench.quickOpen.preserveInput", "workbench"),
            ("zenMode.restore", "workbench/zenmode"),
            ("window.openFoldersInNewWindow", "window/newWindow"),
            ("outline.icons", "features/explorer"),
            ("security.workspace.trust.emptyWindow", "security/workspace"),
            ("security.workspace.trust.banner", "security/workspace"),
            ("security.allowedUNCHosts", "security"),
            ("git.blame.ignoreWhitespace", "extensions/git"),
        ] {
            assert_eq!(place(&setting(key, "", "")), id, "{key}");
        }
        assert_eq!(
            place(&setting("editor.mine", "Demo.Tool", "Tool")),
            "extensions/demo.tool"
        );
    }

    #[test]
    fn built_in_settings_have_a_category() {
        for item in view::preferences::native() {
            let place = place(&item);
            assert!(
                !place.starts_with(EXTENSIONS) || item.key.starts_with("git."),
                "{} is in {place}",
                item.key
            );
        }
    }

    #[test]
    fn entries_count_what_is_inside_and_hide_what_is_empty_or_closed() {
        let items = [
            setting("editor.fontSize", "", ""),
            setting("editor.wordWrap", "", ""),
            setting("search.mode", "", ""),
            setting("tool.b", "demo.tool", "Zebra"),
            setting("other.a", "demo.other", "apple"),
        ];
        let shown = |open: bool| {
            entries(&items, |_| open)
                .iter()
                .map(|e| format!("{}{} {}", "-".repeat(e.depth), e.label, e.count))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            shown(false),
            [
                "Commonly Used 2",
                "Text Editor 2",
                "Features 1",
                "Extensions 2"
            ]
        );
        assert_eq!(
            shown(true),
            [
                "Commonly Used 2",
                "Text Editor 2",
                "-Font 1",
                "Features 1",
                "-Search 1",
                "Extensions 2",
                "-apple 1",
                "-Zebra 1"
            ]
        );
        assert!(entries(&[], |_| true).is_empty());
        let large = ["Shape", "Colors", "Large"].map(|title| Preference {
            extension: "Large".into(),
            rank: usize::from(title == "Shape"),
            ..setting(&format!("large.{title}"), "demo.large", title)
        });
        let found = entries(&large, |_| true);
        let names: Vec<_> = found.iter().map(|e| (e.label.as_str(), e.count)).collect();
        assert_eq!(
            names,
            [("Extensions", 3), ("Large", 3), ("Colors", 1), ("Shape", 1)]
        );
        assert_eq!(label(&large[0]), "Large › Shape");
        assert!(within(&large[0], &found[3].id) && !within(&large[0], &found[2].id));
        let mut sorted = large.to_vec();
        sort(&mut sorted, "");
        assert_eq!(
            sorted.iter().map(|p| p.title.as_str()).collect::<Vec<_>>(),
            ["Large", "Colors", "Shape"]
        );
        let text = entries(&items[1..2], |_| true);
        assert_eq!(text[1].open, None);
    }

    #[test]
    fn categories_filter_and_order_the_settings() {
        let mut items = vec![
            setting("tool.b", "demo.tool", "Tool"),
            setting("search.mode", "", ""),
            setting("editor.wordWrap", "", ""),
            setting("editor.fontSize", "", ""),
            setting("editor.autoIndent", "", ""),
            setting("editor.fontFamily", "", ""),
        ];
        sort(&mut items, "");
        let keys = |items: &[Preference]| {
            items
                .iter()
                .map(|p| p.key.trim_start_matches("editor.").to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            keys(&items),
            [
                "autoIndent",
                "wordWrap",
                "fontFamily",
                "fontSize",
                "search.mode",
                "tool.b"
            ]
        );
        let inside = |category: &str| {
            let mut found: Vec<_> = (items.iter())
                .filter(|item| within(item, category))
                .cloned()
                .collect();
            sort(&mut found, category);
            keys(&found)
        };
        assert_eq!(inside(COMMON), ["fontSize", "fontFamily", "wordWrap"]);
        assert_eq!(inside("editor").len(), 4);
        assert_eq!(inside("editor/font"), ["fontFamily", "fontSize"]);
        assert_eq!(inside("extensions"), ["tool.b"]);
        assert!(inside("edit").is_empty());
    }
}
