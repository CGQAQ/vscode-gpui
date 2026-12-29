//! The texts of the app in the language of a pack. A pack knows a text by the
//! name that VS Code gives it. `words.json` has these names for the texts
//! that this app writes in the same words.
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    sync::{LazyLock, RwLock},
};

const NAMES: &str = include_str!("words.json");
const NAME: &str = "Code GPUI";
static TABLE: LazyLock<Value> =
    LazyLock::new(|| serde_json::from_str(NAMES).expect("names of texts"));

#[derive(Default)]
pub struct Words {
    texts: HashMap<&'static str, &'static str>,
    sentences: Vec<Sentence>,
    /// The letters of menus whose translated names do not contain them.
    letters: HashMap<&'static str, char>,
}

/// A text with names in it.
struct Sentence {
    /// What stands between the names, and the number of each name.
    parts: Vec<&'static str>,
    places: Vec<usize>,
    foreign: &'static str,
}

/// The words that are in use. They stay in memory, so texts can be shown as
/// long as a window has them.
static SPOKEN: RwLock<Option<&'static Words>> = RwLock::new(None);

fn spoken() -> Option<&'static Words> {
    *SPOKEN.read().unwrap_or_else(|error| error.into_inner())
}

pub fn speak(words: Option<Words>) {
    let words = words.map(|words| &*Box::leak(Box::new(words)));
    *SPOKEN.write().unwrap_or_else(|error| error.into_inner()) = words;
}

/// Whether the texts are not in English.
pub fn foreign() -> bool {
    spoken().is_some()
}

/// A text of the app as people read it.
pub fn say(text: &str) -> &str {
    spoken().map_or(text, |words| words.say(text))
}

/// The same for a text that can have names in it.
pub fn phrase(text: &str) -> Cow<'_, str> {
    spoken().map_or(Cow::Borrowed(text), |words| words.phrase(text))
}

/// The title of a command, if it has other words.
pub fn command(title: &str) -> Option<String> {
    spoken()?.command(title)
}

/// The name of a menu in the menu bar. A letter in brackets opens it when the
/// name is not in Latin letters.
pub fn menu(text: &str) -> Cow<'_, str> {
    let Some(words) = spoken() else {
        return Cow::Borrowed(text);
    };
    match words.letters.get(text) {
        Some(letter) => Cow::Owned(format!("{}({letter})", words.say(text))),
        None => Cow::Borrowed(words.say(text)),
    }
}

/// The texts of extensions of VS Code that the app writes too.
pub fn modules() -> impl Iterator<Item = &'static str> {
    let modules = TABLE["modules"].as_array().into_iter().flatten();
    let modules = modules.filter_map(Value::as_str);
    modules.filter(|name| name.starts_with("vscode."))
}

fn leaked(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

/// What a pack has under a name. That can be more than the text of the app.
fn find<'a>(texts: &'a Value, name: &str, text: &str) -> Option<&'a str> {
    // One line of what an empty view says. A link in a line of its own is a button.
    if let Some((name, line)) = name.split_once('\n') {
        let line = texts[name].as_str()?.split('\n').nth(line.parse().ok()?)?;
        let link = line
            .strip_prefix('[')
            .and_then(|line| line.split_once("]("));
        return Some(link.map_or(line, |(label, _)| label));
    }
    let foreign = texts[name].as_str()?;
    // The app draws the icon in front of such a text itself.
    match name.starts_with("{0} ") && !text.contains("{0}") {
        true => foreign.strip_prefix("{0}").map(str::trim_start),
        false => Some(foreign),
    }
}

/// Takes out the marks for the letters of menus: `&&File` and `文件(&&F)`.
fn unmarked(text: &str) -> (String, Option<char>) {
    let Some(at) = text.find("&&") else {
        return (text.replace("...", "…"), None);
    };
    let (before, after) = (&text[..at], &text[at + 2..]);
    let mut rest = after.chars();
    let letter = rest.next();
    let (plain, letter) = match (before.strip_suffix('('), rest.as_str().strip_prefix(')')) {
        (Some(before), Some(after)) => (format!("{before}{after}"), letter),
        _ => (format!("{before}{after}"), None),
    };
    (plain.replace("...", "…"), letter)
}

/// Texts without the numbers of places for names, such as `{0}`.
fn between(text: &str) -> Option<(Vec<&str>, Vec<usize>)> {
    let (mut parts, mut places) = (vec![], vec![]);
    let mut rest = text;
    while let Some(at) = rest.find('{') {
        let end = at + rest[at..].find('}')?;
        places.push(rest[at + 1..end].parse().ok()?);
        parts.push(&rest[..at]);
        rest = &rest[end + 1..];
    }
    parts.push(rest);
    (!places.is_empty()).then_some((parts, places))
}

/// The names in a text that has these parts around them.
fn names<'a>(text: &'a str, parts: &[&str]) -> Option<Vec<&'a str>> {
    let (first, rest) = parts.split_first()?;
    let (last, middle) = rest.split_last()?;
    let mut text = text.strip_prefix(first)?.strip_suffix(last)?;
    let mut found = vec![];
    for part in middle {
        let (name, rest) = text.split_once(part)?;
        found.push(name);
        text = rest;
    }
    found.push(text);
    found.iter().all(|name| !name.is_empty()).then_some(found)
}

impl Words {
    /// `contents` has the texts of a pack by module and name.
    pub fn new(contents: &Value, titles: impl Iterator<Item = &'static str>) -> Self {
        Self::read(&TABLE, contents, titles)
    }

    fn read(
        table: &'static Value,
        contents: &Value,
        titles: impl Iterator<Item = &'static str>,
    ) -> Self {
        let modules = &table["modules"];
        let mut words = Self::default();
        for (text, names) in table["words"].as_object().into_iter().flatten() {
            let found = names.as_array().into_iter().flatten().filter_map(|name| {
                let module = modules[name[0].as_u64()? as usize].as_str()?;
                find(&contents[module], name[1].as_str()?, text)
            });
            // Most of the names of a text mean the same.
            let found: Vec<_> = found.map(unmarked).collect();
            let votes = |text: &str| found.iter().filter(|other| other.0 == text).count();
            let best = found.iter().rev().max_by_key(|other| votes(&other.0));
            let Some((best, _)) = best.filter(|best| !best.0.trim().is_empty()) else {
                continue;
            };
            let letter = found.iter().find_map(|(_, letter)| *letter);
            words.learn(text, best, letter);
        }
        // Commands have their category in front.
        for title in titles.collect::<HashSet<_>>() {
            if !words.texts.contains_key(title)
                && let Some(both) = words.command(title)
            {
                words.texts.insert(title, leaked(both));
            }
        }
        words
    }

    fn learn(&mut self, text: &'static str, foreign: &str, letter: Option<char>) {
        let loud = text.chars().any(char::is_uppercase) && !text.chars().any(char::is_lowercase);
        let foreign = if loud && text.chars().count() > 2 {
            leaked(foreign.to_uppercase())
        } else {
            leaked(foreign.to_owned())
        };
        // The app has one character for the dots where VS Code has three.
        let own = match text.contains("...") {
            true => leaked(text.replace("...", "…")),
            false => text,
        };
        match between(own) {
            Some((parts, places)) if between(foreign).is_some() => {
                // VS Code has a place for its name. Here it is a part of the text.
                if let [place] = places[..] {
                    let named = own.replace(&format!("{{{place}}}"), NAME);
                    let foreign = leaked(foreign.replace(&format!("{{{place}}}"), NAME));
                    self.texts.entry(leaked(named)).or_insert(foreign);
                }
                self.sentences.push(Sentence {
                    parts,
                    places,
                    foreign,
                });
            }
            Some(_) => {}
            None => {
                self.texts.insert(text, foreign);
                self.texts.insert(own, foreign);
                if let Some(letter) = letter {
                    self.letters.insert(own, letter);
                }
            }
        }
    }

    fn command(&self, title: &str) -> Option<String> {
        if let Some(known) = self.texts.get(title) {
            return Some((*known).to_owned());
        }
        let (kind, name) = title.split_once(": ")?;
        let name = self.texts.get(name)?;
        Some(format!("{}: {name}", self.say(kind)))
    }

    fn say<'a>(&self, text: &'a str) -> &'a str {
        self.texts.get(text).copied().unwrap_or(text)
    }

    fn phrase<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if let Some(known) = self.texts.get(text) {
            return Cow::Borrowed(known);
        }
        // The one with the most words of its own fits best.
        let fits = (self.sentences.iter())
            .filter_map(|sentence| Some((sentence, names(text, &sentence.parts)?)))
            .max_by_key(|(known, _)| known.parts.iter().map(|part| part.len()).sum::<usize>());
        let Some((known, names)) = fits else {
            return Cow::Borrowed(text);
        };
        let mut result = String::new();
        let (parts, places) = between(known.foreign).expect("a sentence with names");
        for (part, place) in parts.iter().zip(places) {
            result.push_str(part);
            let at = known.places.iter().position(|known| *known == place);
            result.push_str(at.map_or("", |at| names[at]));
        }
        result.push_str(parts.last().copied().unwrap_or_default());
        Cow::Owned(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn words() -> Words {
        let table = json!({
            "modules": ["vs/menu", "vs/files", "vscode.git/package", "vscode.git/bundle"],
            "words": {
                "File": [[0, "file"]],
                "Go": [[0, "go"]],
                "EXPLORER": [[0, "explorer"]],
                "Open": [[0, "open"], [1, "open"], [1, "openToo"]],
                "Open File...": [[1, "openFile"]],
                "Unknown": [[1, "unknown"]],
                "View": [[0, "view"]],
                "Close Panel": [[0, "close"]],
                "Rename {0} to {1}": [[1, "rename"]],
                "Rename {0}": [[1, "renameOne"]],
                "By {1} for {0}": [[1, "by"]],
                "There is nothing.": [[2, "empty\n0"]],
                "Clone": [[2, "empty\n1"]],
                "Ask": [[2, "empty\n2"]],
                "Fetch all": [[3, "{0} Fetch all"]],
                "Pull": [[3, "Pull/A verb"]],
            }
        });
        let contents = json!({
            "vs/menu": {
                "file": "&&Datei",
                "go": "转到(&&G)",
                "explorer": "Explorer-Ansicht",
                "open": "Offen",
                "view": "Ansicht",
                "close": "Bereich schließen",
            },
            "vs/files": {
                "open": "Öffnen",
                "openToo": "&&Öffnen",
                "openFile": "Datei öffnen...",
                "rename": "Aus {0} wird {1}",
                "renameOne": "{0} umbenennen",
                "by": "Für {0} von {1}",
            },
            "vscode.git/package": { "empty": "Hier ist nichts.\n[Klonen](command:git.clone)" },
            "vscode.git/bundle": { "{0} Fetch all": "{0} Alles holen", "Pull/A verb": "Ziehen" },
        });
        let table = Box::leak(Box::new(table));
        let titles = ["View: Close Panel", "Tasks: Close Panel", "View: Else"];
        Words::read(table, &contents, titles.into_iter())
    }

    #[test]
    fn texts_have_no_marks_and_three_dots_are_one() {
        let words = words();
        assert_eq!(words.say("File"), "Datei");
        assert_eq!(words.say("Go"), "转到");
        assert_eq!(words.letters.get("Go"), Some(&'G'));
        assert_eq!(words.letters.get("File"), None);
        assert_eq!(words.say("EXPLORER"), "EXPLORER-ANSICHT");
        assert_eq!(words.say("Open File…"), "Datei öffnen…");
        assert_eq!(words.say("Open File..."), "Datei öffnen…");
        // Two of three names have this word.
        assert_eq!(words.say("Open"), "Öffnen");
        assert_eq!(words.say("Unknown"), "Unknown");
        assert_eq!(words.say("My own words"), "My own words");
    }

    #[test]
    fn extensions_of_vs_code_name_their_texts_in_other_ways() {
        let words = words();
        for (text, foreign) in [
            ("There is nothing.", "Hier ist nichts."),
            ("Clone", "Klonen"),
            ("Ask", "Ask"),
            ("Fetch all", "Alles holen"),
            ("Pull", "Ziehen"),
        ] {
            assert_eq!(words.say(text), foreign);
        }
        let git: Vec<_> = modules().filter(|name| name.contains(".git/")).collect();
        assert_eq!(git, ["vscode.git/bundle", "vscode.git/package"]);
    }

    #[test]
    fn commands_keep_their_category() {
        let words = words();
        assert_eq!(words.say("View: Close Panel"), "Ansicht: Bereich schließen");
        assert_eq!(words.say("Tasks: Close Panel"), "Tasks: Bereich schließen");
        assert_eq!(words.say("View: Else"), "View: Else");
        // The host has some of its own.
        assert_eq!(words.command("File: Open").unwrap(), "Datei: Öffnen");
        assert_eq!(words.command("Open File...").unwrap(), "Datei öffnen…");
        assert_eq!(words.command("File: Else"), None);
    }

    #[test]
    fn names_move_to_their_places() {
        let words = words();
        assert_eq!(
            words.phrase("Rename a.txt to b.txt"),
            "Aus a.txt wird b.txt"
        );
        assert_eq!(words.phrase("Rename a.txt"), "a.txt umbenennen");
        assert_eq!(words.phrase("By me for you"), "Für you von me");
        assert_eq!(words.phrase("Rename "), "Rename ");
        assert_eq!(words.say("Rename a.txt"), "Rename a.txt");
        // Menus have the name of the app as it is.
        assert_eq!(words.say("Rename Code GPUI"), "Code GPUI umbenennen");
        assert_eq!(words.phrase("Open"), "Öffnen");
        assert_eq!(words.phrase("Say {0}"), "Say {0}");
    }

    #[test]
    fn the_table_knows_the_texts_of_the_app() {
        let table: Value = serde_json::from_str(NAMES).unwrap();
        for text in ["File", "Explorer", "Command Palette...", "Ln {0}, Col {1}"] {
            let names = table["words"][text].as_array().unwrap();
            let module = names[0][0].as_u64().unwrap() as usize;
            assert!(
                table["modules"][module]
                    .as_str()
                    .unwrap()
                    .starts_with("vs/")
            );
        }
    }
}
