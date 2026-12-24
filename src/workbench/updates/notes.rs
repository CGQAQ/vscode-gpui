//! The changes of each version, from the list that the app brings along.
use semver::Version;
use std::sync::LazyLock;

const CHANGES: &str = include_str!("../../../CHANGELOG.md");
/// A page starts with so many versions.
pub const SOME: usize = 20;

pub struct Section {
    pub version: Version,
    /// Markdown without the version in front.
    pub text: &'static str,
}

/// The newest version comes first.
pub static SECTIONS: LazyLock<Vec<Section>> = LazyLock::new(|| sections(CHANGES));

fn sections(text: &'static str) -> Vec<Section> {
    let mut found = vec![];
    // Every version has a line such as "## 0.521.0".
    let mut parts = text.split("\n## ");
    parts.next();
    for part in parts {
        let (title, text) = part.split_once('\n').unwrap_or((part, ""));
        let name = title.split_whitespace().next().unwrap_or_default();
        let name = name.trim_matches(['[', ']']);
        if let Ok(version) = name.parse() {
            let text = text.trim();
            found.push(Section { version, text });
        }
    }
    found
}

fn written(sections: &[Section]) -> String {
    let mut text = String::new();
    for section in sections {
        text += &format!("## {}\n\n{}\n\n", section.version, section.text);
    }
    text
}

/// The changes of a version and the ones before it. `count` limits them, and
/// `since` is a version that the user knows. The number is how many are left.
pub fn page(version: &Version, since: Option<&Version>, count: usize) -> Option<(String, usize)> {
    let start = SECTIONS.iter().position(|one| one.version == *version)?;
    let rest = &SECTIONS[start..];
    let new = since.and_then(|since| rest.iter().position(|one| one.version <= *since));
    let shown = new.filter(|new| *new > 0).unwrap_or(rest.len()).min(count);
    Some((written(&rest[..shown]), rest.len() - shown))
}

/// The changes of one version alone.
pub fn one(version: &Version) -> Option<&'static str> {
    let section = SECTIONS.iter().find(|one| one.version == *version)?;
    Some(section.text)
}

/// Whether the first two numbers are not the same any more.
pub fn is_big(before: &Version, now: &Version) -> bool {
    (before.major, before.minor) != (now.major, now.minor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_of_changes_has_sections() {
        let found = sections(
            "# Changelog\n\nAll changes.\n\n## 0.3.0\n\n- New\n\n### More\n\n- b\n\n## [0.2.1] - 2026\n\n- Old\n\n## Later\n",
        );
        let names: Vec<_> = found.iter().map(|one| one.version.to_string()).collect();
        assert_eq!(names, ["0.3.0", "0.2.1"]);
        assert_eq!(found[0].text, "- New\n\n### More\n\n- b");
        assert_eq!(found[1].text, "- Old");
    }

    #[test]
    fn the_app_brings_its_changes_along() {
        assert!(SECTIONS.len() > 500);
        assert!(SECTIONS.is_sorted_by(|a, b| a.version > b.version));
        let version = Version::new(0, 521, 0);
        let (text, left) = page(&version, None, SOME).unwrap();
        assert!(text.starts_with("## 0.521.0\n\n"));
        assert_eq!(text.matches("\n## ").count(), SOME - 1);
        assert!(left > 400);
        // After an update, only what the user has not seen.
        let (text, left) = page(&version, Some(&Version::new(0, 519, 5)), SOME).unwrap();
        assert_eq!(text.matches("## 0.").count(), 2);
        assert!(!text.contains("## 0.519") && left > 400);
        assert!(page(&Version::new(9, 0, 0), None, SOME).is_none());
        assert!(one(&version).is_some());
    }

    #[test]
    fn a_big_step_changes_the_first_numbers() {
        let version = |text: &str| text.parse().unwrap();
        assert!(is_big(&version("0.1.0"), &version("0.2.0")));
        assert!(is_big(&version("1.1.0"), &version("2.1.0")));
        assert!(!is_big(&version("0.1.0"), &version("0.1.9")));
    }
}
