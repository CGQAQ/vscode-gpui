//! What an editor is called in its tab: a rule from the settings, the first
//! line of an untitled document, or the name of the file.
use super::*;
use crate::glob::Glob;
use crate::workbench::locale::phrase;
use cursor_motion::words::DEFAULT_SEPARATORS;
use settings::Settings;
use unicode_segmentation::UnicodeSegmentation as _;

struct Rule {
    glob: Glob,
    absolute: bool,
    template: String,
}

#[derive(Default)]
pub(super) struct Names {
    rules: Vec<Rule>,
    first_line: bool,
}

/// The most specific pattern wins.
fn weight(pattern: &str) -> usize {
    let part = |part: &str| match part {
        "" => 0,
        "**" => 1,
        "*" => 10,
        _ if part.contains(['*', '?']) => 50,
        _ => 100,
    };
    pattern.split('/').map(part).sum()
}

fn forward(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.into_owned()
    }
}

impl Names {
    pub(super) fn read(settings: &Settings) -> Self {
        let mut rules = vec![];
        if settings.get("workbench.editor.customLabels.enabled", "") != false {
            for (pattern, template) in
                settings.merged(None, "workbench.editor.customLabels.patterns")
            {
                let Some(template) = template.as_str() else {
                    continue;
                };
                let useful = template.contains(|c: char| c.is_ascii_alphanumeric());
                if !useful || pattern.len() > 4096 || template.len() > 4096 {
                    continue;
                }
                let rule = Rule {
                    glob: Glob::new(&pattern, true),
                    absolute: pattern.starts_with('/') || Path::new(&pattern).is_absolute(),
                    template: template.to_owned(),
                };
                rules.push((weight(&pattern), rule));
            }
        }
        rules.sort_by_key(|(weight, _)| std::cmp::Reverse(*weight));
        Self {
            rules: rules.into_iter().map(|(_, rule)| rule).collect(),
            first_line: settings.get("workbench.editor.untitled.labelFormat", "") != "name",
        }
    }

    /// `folder` is the workspace folder of the file. Patterns start with its
    /// name.
    fn custom(&self, path: &Path, folder: Option<&Path>) -> Option<String> {
        if self.rules.is_empty() {
            return None;
        }
        let name = path.file_name()?.to_string_lossy();
        let absolute = forward(path);
        let relative = folder
            .and_then(|folder| {
                let inside = path.strip_prefix(folder).ok()?;
                Some(forward(&Path::new(folder.file_name()?).join(inside)))
            })
            .unwrap_or_else(|| absolute.clone());
        self.rules.iter().find_map(|rule| {
            let target = if rule.absolute { &absolute } else { &relative };
            let found = rule.glob.is_match(target)
                || (cfg!(windows) && rule.absolute && rule.glob.is_match(&format!("/{target}")));
            let folders = target.trim_start_matches('/').rsplit_once('/');
            let folders = folders.map_or("", |(folders, _)| folders);
            found.then(|| fill(&rule.template, &name, folders))
        })
    }
}

/// Replace the variables that have a value here. Others stay as written.
fn fill(template: &str, name: &str, folders: &str) -> String {
    let mut text = String::new();
    let mut rest = template;
    while let Some((before, after)) = rest.split_once("${") {
        text.push_str(before);
        let value = after
            .split_once('}')
            .and_then(|(key, tail)| Some((variable(key, name, folders)?, tail)));
        if let Some((value, tail)) = value {
            text.push_str(&value);
            rest = tail;
        } else {
            text.push_str("${");
            rest = after;
        }
    }
    text.push_str(rest);
    text
}

fn variable(key: &str, name: &str, folders: &str) -> Option<String> {
    let plain = name.trim_start_matches('.');
    let extensions = || plain.split('.').skip(1).collect::<Vec<_>>();
    let value = match key {
        "filename" => {
            let dots = name.len() - plain.len();
            let end = plain.find('.').unwrap_or(plain.len());
            name[..dots + end].to_owned()
        }
        "extname" => extensions().join("."),
        "dirname" => nth(&folders.split('/').collect::<Vec<_>>(), 0)?,
        _ => {
            let (kind, number) = key.strip_suffix(')')?.split_once('(')?;
            let number = number.parse().ok()?;
            match kind {
                "extname" => nth(&extensions(), number)?,
                "dirname" => nth(&folders.split('/').collect::<Vec<_>>(), number)?,
                _ => return None,
            }
        }
    };
    Some(value).filter(|value| !value.is_empty())
}

/// Count from the end, or from the start with a negative number.
fn nth(parts: &[&str], number: i32) -> Option<String> {
    let number = if number < 0 {
        number.unsigned_abs() as usize - 1
    } else {
        parts.len().checked_sub(number as usize + 1)?
    };
    parts.get(number).map(|part| part.to_string())
}

/// Untitled documents are named after their first line, if it has more than
/// spaces and signs that separate words.
fn first_line(text: &str) -> Option<String> {
    let line = text
        .chars()
        .take(400)
        .take_while(|c| !matches!(c, '\r' | '\n'))
        .collect::<String>();
    let words = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = words.replace('\u{202e}', "");
    let mut room = 40;
    let mut name = String::new();
    for letter in words.graphemes(true) {
        let Some(left) = usize::checked_sub(room, letter.encode_utf16().count()) else {
            break;
        };
        room = left;
        name.push_str(letter);
    }
    let separates = |c: char| c.is_whitespace() || DEFAULT_SEPARATORS.contains(c);
    let name = name.trim_end();
    (!name.chars().all(separates)).then(|| name.to_owned())
}

/// A name to offer for a new file. None if the platform would reject it.
fn file_name(name: &str, language: &str) -> Option<String> {
    let reserved = |c: char| c.is_control() || r#"\/:*?"<>|"#.contains(c);
    let device = name.split('.').next().unwrap_or_default().to_uppercase();
    let numbered = |kind| {
        device
            .strip_prefix(kind)
            .is_some_and(|rest| rest.len() == 1 && rest.chars().all(|c| c.is_ascii_digit()))
    };
    if name.contains(reserved)
        || name.ends_with(['.', ' '])
        || matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || numbered("COM")
        || numbered("LPT")
    {
        return None;
    }
    if document::language(Path::new(name)) == language {
        return Some(name.to_owned());
    }
    Some(document::languages::suggest(name, language))
}

impl Tab {
    /// The file whose name the tab has. A saved search is named after its words.
    pub(super) fn named_file(&self) -> Option<&Path> {
        self.file().filter(|_| !matches!(self, Self::Search(_)))
    }
}

impl Workbench {
    pub(super) fn tab_name(&self, ix: usize) -> String {
        let tab = &self.tabs[ix];
        if let Some(path) = tab.named_file() {
            let folder = self.workspace.project.folder(path);
            let folder = folder.map(|folder| folder.path.as_path());
            if let Some(name) = self.names.custom(path, folder) {
                return name;
            }
        } else if self.names.first_line
            && let Some(doc) = self.model_index(ix).and_then(|ix| self.tabs[ix].doc())
            && self.merge_for(doc).is_none()
            && let Some(name) = first_line(&doc.text)
        {
            return name;
        }
        self.own_title(tab)
    }

    /// The name without a pattern of the user. Only names that this app gives
    /// follow the display language.
    pub(super) fn own_title(&self, tab: &Tab) -> String {
        let is_ours = match tab {
            Tab::Extension(_) | Tab::Tool(_) | Tab::Search(_) | Tab::Carousel(_) => true,
            Tab::Doc(doc) => self.merge_for(doc).is_some(),
            _ => false,
        };
        match is_ours {
            true => phrase(tab.title()).into_owned(),
            false => tab.title().to_owned(),
        }
    }

    /// What Save As offers for a document without a file.
    pub(super) fn new_file_name(&self, ix: usize) -> Option<String> {
        let doc = self.tabs[ix].doc().filter(|doc| doc.path.is_none())?;
        if let Some(name) = self.merge_name(doc) {
            return Some(name);
        }
        let language = doc.language();
        file_name(&self.tab_name(ix), language).or_else(|| file_name(&doc.title, language))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(patterns: Value) -> Names {
        Names::read(&Settings {
            user: json!({"workbench.editor.customLabels.patterns": patterns}),
            ..Default::default()
        })
    }

    #[test]
    fn untitled_names_come_from_words_in_the_first_line() {
        assert_eq!(
            first_line("  Meeting\t notes  \nrest").unwrap(),
            "Meeting notes"
        );
        assert_eq!(first_line("\nsecond line"), None);
        assert_eq!(first_line("--- ***"), None);
        assert_eq!(first_line(""), None);
        assert_eq!(first_line("$_😀").unwrap(), "$_😀");
        let long = "123456789012345678901234567890123456789";
        assert_eq!(first_line(&format!("{long}A\u{30c}")).unwrap(), long);
        assert_eq!(first_line("日本語のメモ").unwrap(), "日本語のメモ");
        let long = first_line(&"word ".repeat(30)).unwrap();
        assert!(long.chars().count() <= 40 && long.ends_with("word"));
        assert_eq!(first_line(&"x".repeat(100_000)).unwrap().len(), 40);
    }

    #[test]
    fn new_files_get_a_name_that_the_platform_accepts() {
        let name = |text, language| file_name(text, language);
        assert_eq!(name("Meeting notes", "plaintext").unwrap(), "Meeting notes");
        assert_eq!(name("main", "rust").unwrap(), "main.rs");
        assert_eq!(name("index.ts", "typescript").unwrap(), "index.ts");
        assert_eq!(name("fn main() {", "rust").unwrap(), "fn main() {.rs");
        for text in ["a/b", "what?", "aux", "com1.txt", "end."] {
            assert_eq!(name(text, "plaintext"), None);
        }
    }

    #[test]
    fn the_most_specific_pattern_names_the_file() {
        let names = names(json!({
            "**/*.html": "${filename}",
            "**/static/**/*.html": "${filename} - ${dirname} (${extname})",
            "app/src/**": "${dirname(-1)}/${dirname(1)} ${extname(1)} ${extname(-1)} ${other}",
            "**/skip.txt": "---",
        }));
        let root = Path::new(if cfg!(windows) {
            "C:/work/app"
        } else {
            "/work/app"
        });
        let name = |file: &str| names.custom(&root.join(file), Some(root));
        assert_eq!(
            name("static/folder/file.html").unwrap(),
            "file - folder (html)"
        );
        assert_eq!(name("pages/index.HTML").unwrap(), "index");
        assert_eq!(name("src/one/two/a.b.c.d").unwrap(), "app/one c b ${other}");
        assert_eq!(name("skip.txt"), None);
        assert_eq!(name("docs/readme.md"), None);
        assert_eq!(
            fill("${filename}|${extname}", ".eslintrc.json", ""),
            ".eslintrc|json"
        );
        assert_eq!(
            fill("${extname} ${dirname}", "Makefile", ""),
            "${extname} ${dirname}"
        );
        assert_eq!(fill("a ${ b", "x", "y"), "a ${ b");
    }

    #[test]
    fn absolute_patterns_match_the_whole_path() {
        let names = names(json!({"/**/etc/*.conf": "${filename} config"}));
        let path = Path::new(if cfg!(windows) {
            "C:/etc/a.conf"
        } else {
            "/etc/a.conf"
        });
        assert_eq!(names.custom(path, None).unwrap(), "a config");
    }
}
