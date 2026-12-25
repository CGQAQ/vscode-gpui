//! What the search field of Keyboard Shortcuts understands.
use super::*;
use crate::workbench::{quick_input::matching::Query, words};

#[derive(Debug, PartialEq)]
enum Wanted {
    Any,
    /// These keys, more of them, or only the first ones.
    Near(Vec<KeybindingKeystroke>),
    /// Shortcuts that begin with these keys.
    Exact(String),
}

pub(super) struct Filter {
    command: Option<String>,
    when: Option<String>,
    source: Option<String>,
    owner: Option<String>,
    keys: Wanted,
    text: String,
    /// The words without accents, and as they are.
    words: Vec<(String, Query)>,
}

/// Take a part such as `@ext:name` or `@ext:"two words"` out of the text.
fn take(text: &mut String, name: &str, ends: &[char]) -> Option<String> {
    let start = text.to_ascii_lowercase().find(name)?;
    let rest = text[start + name.len()..].trim_start();
    let begin = text.len() - rest.len();
    let quoted = (rest.strip_prefix('"')).and_then(|rest| rest.split_once('"'));
    let (value, length) = match quoted {
        Some((value, _)) => (value, value.len() + 2),
        None => {
            let end = |c: char| c.is_whitespace() || ends.contains(&c);
            let word = rest.split(end).next().unwrap_or_default();
            (word, word.len())
        }
    };
    let value = value.to_owned();
    text.replace_range(start..begin + length, " ");
    (!value.is_empty()).then_some(value)
}

fn strokes(text: &str, os: OperatingSystem) -> Option<Vec<KeybindingKeystroke>> {
    parse_strokes(&chord(&text.trim().to_lowercase())?, os)
}

impl Filter {
    /// Extensions can also be named by their titles.
    pub fn new(text: &str, titles: &HashMap<String, String>, os: OperatingSystem) -> Self {
        let mut rest = text.trim().to_owned();
        let mut filter = Self {
            command: None,
            when: None,
            source: None,
            owner: None,
            keys: Wanted::Any,
            text: String::new(),
            words: vec![],
        };
        if let Some(keys) = rest.strip_prefix("@key:") {
            filter.keys = Wanted::Near(strokes(keys, os).unwrap_or_default());
            return filter;
        }
        if rest.to_ascii_lowercase().contains("@command:")
            && let Some(at) = rest.find("+when:")
        {
            let when = rest.split_off(at);
            filter.when = Some(when["+when:".len()..].trim().to_owned());
        }
        filter.command = take(&mut rest, "@command:", &['+']);
        filter.source = take(&mut rest, "@source:", &[]).map(|name| name.to_lowercase());
        filter.owner = take(&mut rest, "@ext:", &[])
            .map(|name| name.to_lowercase())
            .map(|name| titles.get(&name).cloned().unwrap_or(name));
        let keys = take(&mut rest, "@keybinding:", &[]);
        let rest = rest.trim();
        let quoted = rest.strip_prefix('"').and_then(|s| s.strip_suffix('"'));
        // Nothing else counts beside them.
        if let Some(keys) = keys.as_deref().or(quoted) {
            filter.keys = Wanted::Exact(keys.trim().to_lowercase());
            return filter;
        }
        filter.text = rest.trim_matches('"').trim().to_lowercase();
        let words = filter.text.split_whitespace();
        filter.words = words
            .map(|word| (words::base(word), Query::new(word)))
            .collect();
        filter
    }

    pub fn fits(&self, row: &Row, os: OperatingSystem) -> bool {
        let same = |id: &String| {
            row.id.eq_ignore_ascii_case(id)
                || canonical(&row.id).eq_ignore_ascii_case(canonical(id))
        };
        let source = row.source.to_lowercase();
        let from = |name: &String| match name.as_str() {
            "system" | "default" => row.is_native(),
            "extension" => !row.is_native() && !source.starts_with("user"),
            name => source.contains(name),
        };
        self.command.as_ref().is_none_or(same)
            && self.when.as_ref().is_none_or(|when| row.when == *when)
            && self.source.as_ref().is_none_or(from)
            && self.owner.as_ref().is_none_or(|owner| source == *owner)
            && match &self.keys {
                Wanted::Any => true,
                Wanted::Near(keys) => row.conflict(keys).is_some(),
                Wanted::Exact(keys) => !row.removed && key_words::fit(&row.strokes, keys, true, os),
            }
            && (self.text.is_empty() || self.has_words(row, os))
    }

    /// One column has all words, or they name keys.
    fn has_words(&self, row: &Row, os: OperatingSystem) -> bool {
        let text = words::base(&self.text);
        let all = |name: &str, first_letters: bool| {
            let lower = words::base(name);
            self.words.iter().all(|(word, query)| {
                words::begins(word, &lower, !first_letters)
                    || first_letters && query.initials(name).is_some()
            })
        };
        let within = |name: &str| {
            let name = words::base(name);
            name.contains(&text) || words::begins(&text, &name, false)
        };
        let id = known_name(&row.id);
        within(id)
            || all(id, true)
            || [&row.title, &row.source]
                .map(String::as_str)
                .into_iter()
                .any(|name| within(name) || all(name, false))
            || !row.when.is_empty() && all(&row.when, true)
            || key_words::fit(&row.strokes, &self.text, false, os)
    }

    /// The same without a condition that no shortcut has.
    pub fn without_condition(&mut self) -> bool {
        self.when.take().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OS: OperatingSystem = OperatingSystem::Windows;

    fn row(id: &str, keys: &str, source: &str) -> Row {
        Row {
            id: id.into(),
            title: "File: Save All".into(),
            strokes: parse_strokes(keys, OS).unwrap_or_default(),
            source: source.into(),
            ..Default::default()
        }
    }

    fn fits(text: &str, row: &Row) -> bool {
        let titles = HashMap::from([("two words".to_owned(), "me.tool".to_owned())]);
        Filter::new(text, &titles, OS).fits(row, OS)
    }

    #[test]
    fn names_find_commands_sources_and_extensions() {
        let own = row("saveAll", "ctrl-k s", "System");
        for text in [
            "",
            "@command:saveAll",
            "@command: workbench.action.files.saveAll",
            "@source:system",
            "@source: default save",
            "@SOURCE:default @command:saveall all",
            "workbench.action.files",
        ] {
            assert!(fits(text, &own), "{text}");
        }
        for text in ["@command:save", "@source:user", "@source:extension", "x"] {
            assert!(!fits(text, &own), "{text}");
        }
        let other = row("tool.run", "ctrl-k s", "me.tool");
        for text in [
            "@ext:me.tool run",
            "@ext:\"Two Words\"",
            "@source:extension",
        ] {
            assert!(fits(text, &other), "{text}");
            assert!(!fits(text, &own), "{text}");
        }
        assert!(fits("@source:user", &row("x", "", "User · Removed")));
    }

    #[test]
    fn a_condition_belongs_to_a_command() {
        let mut row = row("tool.run", "ctrl-j", "me.tool");
        row.when = "editorTextFocus && a == B".into();
        assert!(fits(
            "@command:tool.run+when:editorTextFocus && a == B",
            &row
        ));
        assert!(!fits("@command:tool.run +when: editorTextFocus", &row));
        let mut filter = Filter::new("@command:tool.run+when:x", &HashMap::new(), OS);
        assert!(!filter.fits(&row, OS));
        assert!(filter.without_condition() && filter.fits(&row, OS));
        assert!(!filter.without_condition());
    }

    #[test]
    fn quotes_ask_for_the_keys_from_the_first_one() {
        let row = row("saveAll", "ctrl-k ctrl-shift-s", "System");
        for text in [
            "\"ctrl+k ctrl+shift+s\"",
            "\"Ctrl+K\"",
            "@keybinding:\"ctrl+k ctrl+shift+s\"",
            "@keybinding:ctrl+k save",
            "shift+ctrl+s",
            "@key:ctrl+k ctrl+shift+s",
            "\"ctrl+k",
        ] {
            assert!(fits(text, &row), "{text}");
        }
        for text in [
            "\"ctrl+shift+s\"",
            "\"save\"",
            "@keybinding:ctrl+j",
            "\"ctrl\"",
        ] {
            assert!(!fits(text, &row), "{text}");
        }
    }
}
