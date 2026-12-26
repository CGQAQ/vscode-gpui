//! What an extension calls the place of its folders, and how it wants their
//! paths written. Without that, people read the address.
use super::*;
use regex::{Captures, Regex};
use serde::Deserialize;
use std::sync::{LazyLock, RwLock};

/// A rule for labels, as the extension host has found it for one place.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Style {
    /// The address of the place.
    uri: String,
    /// Text with names in it, such as `${path}`.
    label: Option<String>,
    separator: String,
    /// Comes first if the address has a place.
    prefix: String,
    /// What the place is called.
    suffix: String,
    /// Whether a path goes without the separator at its start.
    bare: bool,
    /// How many folders at the start of a path go away.
    skipped: usize,
    /// Whether a drive gets a capital letter.
    drive: bool,
    /// Whether `~` stands for the folder of the user.
    home: bool,
}

static STYLES: RwLock<BTreeMap<String, Style>> = RwLock::new(BTreeMap::new());

/// The scheme and the place, which are the same in each window.
fn place(path: &Path) -> Option<(&str, &str, &str)> {
    let scheme = scheme(path)?;
    let (_, place, _) = split(path)?;
    let (place, query) = place.split_once('?').unwrap_or((place, ""));
    Some((scheme, place, query))
}

fn name_of(path: &Path) -> Option<String> {
    let (scheme, place, _) = place(path)?;
    Some(format!("{scheme}:{place}"))
}

/// The extension host has the names of the folders in its window.
pub fn call(styles: Vec<Style>) {
    let mut all = STYLES.write().unwrap_or_else(|lock| lock.into_inner());
    for style in styles {
        if let Some(name) = folder(&style.uri).and_then(|path| name_of(&path)) {
            all.insert(name, style);
        }
    }
}

fn style(path: &Path) -> Option<Style> {
    let all = STYLES.read().unwrap_or_else(|lock| lock.into_inner());
    all.get(&name_of(path)?).cloned()
}

fn plain(text: &str) -> String {
    percent_decode_str(text).decode_utf8_lossy().into_owned()
}

/// What the extension calls the place of a path.
pub fn called(path: &Path) -> Option<String> {
    style(path)
        .map(|style| style.suffix)
        .filter(|name| !name.is_empty())
}

/// The same, or the place in the address. Some addresses have none.
pub fn host(path: &Path) -> Option<String> {
    let place = || place(path).map(|(_, place, _)| plain(place));
    called(path).or_else(place).filter(|name| !name.is_empty())
}

pub(super) fn written(path: &Path) -> Option<String> {
    style(path)?.write(path)
}

/// The same for another program. It doesn't know `~`, and the user may want
/// another separator.
pub fn copied(path: &Path, separator: Option<&str>) -> Option<String> {
    let style = style(path)?;
    let separator = separator.map_or(style.separator.clone(), str::to_owned);
    Style {
        separator,
        home: false,
        ..style
    }
    .write(path)
}

impl Style {
    fn write(&self, path: &Path) -> Option<String> {
        static NAMES: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"\$\{(?:(scheme|authoritySuffix|authority|path)|query\.(.+?))\}").unwrap()
        });
        let label = self.label.as_ref()?;
        let (scheme, place, query) = place(path)?;
        let (place, query) = (plain(place), plain(query));
        let there = crate::remote::there(path)?;
        let value = |found: &Captures| {
            let name = found.get(1).map(|name| name.as_str());
            match (name, found.get(2)) {
                (Some("scheme"), _) => scheme.to_owned(),
                (Some("authority"), _) => place.clone(),
                (Some("authoritySuffix"), _) => {
                    let rest = place.split_once('+').map(|(_, rest)| rest);
                    rest.unwrap_or(&place).to_owned()
                }
                (Some(_), _) => self.shortened(&there).to_owned(),
                (None, Some(name)) => serde_json::from_str::<serde_json::Value>(&query)
                    .ok()
                    .and_then(|query| Some(query.get(name.as_str())?.as_str()?.to_owned()))
                    .unwrap_or_default(),
                (None, None) => String::new(),
            }
        };
        let mut text = NAMES.replace_all(label, value).into_owned();
        let mut start = text.chars();
        if self.drive
            && let (Some(_), Some(letter), Some(':')) = (start.next(), start.next(), start.next())
        {
            text = format!("{}:{}", letter.to_uppercase(), start.as_str());
        }
        if self.home
            && cfg!(not(windows))
            && let Some(home) = std::env::home_dir()
            && let Some(rest) = text.strip_prefix(&*home.to_string_lossy())
            && (rest.is_empty() || rest.starts_with('/'))
        {
            text = format!("~{rest}");
        }
        if !place.is_empty() {
            text.insert_str(0, &self.prefix);
        }
        let separators: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
        Some(text.replace(separators, &self.separator))
    }

    fn shortened<'a>(&self, path: &'a str) -> &'a str {
        let mut from = 0;
        for _ in 0..self.skipped {
            match path.get(from + 1..).and_then(|rest| rest.find('/')) {
                Some(next) => from += 1 + next,
                None => break,
            }
        }
        let path = &path[from..];
        match self.bare && !self.separator.is_empty() {
            true => path.strip_prefix(&*self.separator).unwrap_or(path),
            false => path,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{remote, workspace::Project};
    use serde_json::{from_value, json};

    /// `uri` as an extension writes it that has these rules for its place.
    fn write(uri: &str, rules: serde_json::Value) -> String {
        let style: Style = from_value(rules).unwrap();
        style.write(&folder(uri).unwrap()).unwrap()
    }

    #[test]
    fn paths_follow_the_rules_of_the_extension() {
        for (uri, rules, text) in [
            (
                "test:/a%20b/c",
                json!({"label": "Shelf ${path}", "separator": "/"}),
                "Shelf /a b/c",
            ),
            (
                "test://team+box/a/b",
                json!({"label": "${scheme}|${authority}|${authoritySuffix}${path}", "separator": "\\"}),
                r"test|team+box|box\a\b",
            ),
            (
                "test://box/a/b",
                json!({"label": "${path}", "separator": "/", "bare": true}),
                "a/b",
            ),
            (
                "test://box/one/two/three",
                json!({"label": "${path}", "separator": "/", "skipped": 2, "prefix": "@"}),
                "@/three",
            ),
            (
                "test:/one/two",
                json!({"label": "${path}", "separator": "/", "skipped": 9, "prefix": "@"}),
                "/two",
            ),
            (
                "test:/c%3A/src",
                json!({"label": "${path}", "separator": "\\", "drive": true}),
                r"C:\src",
            ),
            (
                "test:/a?%7B%22ref%22%3A%22main%22%7D",
                json!({"label": "${path} (${query.ref}${query.other})", "separator": "/"}),
                "/a (main)",
            ),
            (
                "test:/a",
                json!({"label": "$1 ${other} ${path}", "separator": "/"}),
                "$1 ${other} /a",
            ),
        ] {
            assert_eq!(write(uri, rules), text, "{uri}");
        }
    }

    #[test]
    fn a_place_has_the_name_of_its_extension() {
        let at = |uri: &str| folder(uri).unwrap();
        let file = at("test-names://box/a/b.txt");
        assert_eq!(called(&file), None);
        assert_eq!(host(&file).unwrap(), "box");
        assert_eq!(host(&at("test-names:/a")), None);
        assert_eq!(remote::full_label(&file), "test-names://box/a/b.txt");
        call(from_value(json!([
            {"uri": "test-names://box/", "label": "Box ${path}", "separator": "/", "suffix": "Test: Box"},
            {"uri": "test-names:/"},
            {"uri": "nothing"}
        ])).unwrap());
        assert_eq!(called(&file).unwrap(), "Test: Box");
        assert_eq!(host(&file), called(&file));
        assert_eq!(remote::full_label(&file), "Box /a/b.txt");
        assert_eq!(copied(&file, None).unwrap(), "Box /a/b.txt");
        assert_eq!(copied(&file, Some("\\")).unwrap(), r"Box \a\b.txt");
        assert_eq!(copied(&at("test-names:/a"), None), None);
        assert_eq!(host(&at("test-names:/a")), None);
        assert_eq!(remote::full_label(&at("test-names:/a")), "test-names:/a");
        assert_eq!(
            remote::full_label(&at("test-names://other/a")),
            "test-names://other/a"
        );
        let project = Project::single(at("test-names://box/a"));
        assert_eq!(project.name(), "a [Test: Box]");
        assert_eq!(Project::single(at("test-names:/a")).name(), "a");
    }
}
