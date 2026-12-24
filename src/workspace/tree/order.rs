//! Sort Explorer rows by the rules that VS Code gets from ICU. Compute one key
//! per row, since a folder can hold thousands of files.
use super::Listed;
use std::{cmp::Reverse, path::Path, time::SystemTime};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    Default,
    Mixed,
    FilesFirst,
    Type,
    Modified,
    FoldersNestFiles,
}

impl Order {
    pub fn parse(name: &str) -> Self {
        match name {
            "mixed" => Self::Mixed,
            "filesFirst" => Self::FilesFirst,
            "type" => Self::Type,
            "modified" => Self::Modified,
            "foldersNestsFiles" => Self::FoldersNestFiles,
            _ => Self::Default,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Letters {
    #[default]
    Default,
    Upper,
    Lower,
    Unicode,
}

impl Letters {
    pub fn parse(name: &str) -> Self {
        match name {
            "upper" => Self::Upper,
            "lower" => Self::Lower,
            "unicode" => Self::Unicode,
            _ => Self::Default,
        }
    }
}

/// Compare letters first, then accents, then case. Numbers count by value.
#[derive(Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Collation {
    letters: Vec<u32>,
    accents: Vec<u32>,
    case: Vec<bool>,
}

const PUNCTUATION: &str = "\t _-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
/// The usual accents in their order: á, à, ă, â, ǎ, å, ä, ő, ã, ȧ, ç, ą, ā.
const ACCENTS: &str =
    "\u{301}\u{300}\u{306}\u{302}\u{30c}\u{30a}\u{308}\u{30b}\u{303}\u{307}\u{327}\u{328}\u{304}";
const SYMBOLS: u32 = 0x100;
const NUMBER: u32 = 0x20_0000;
const LETTERS: u32 = 0x30_0000;

impl Collation {
    /// Digits next to each other can count as one number.
    fn new(text: &str, numbers: bool) -> Self {
        let mut key = Self::default();
        let mut chars = icu_normalizer::DecomposingNormalizerBorrowed::new_nfd()
            .normalize_iter(text.chars())
            .peekable();
        while let Some(c) = chars.next() {
            if let Some(digit) = c.to_digit(10).filter(|_| numbers) {
                let mut number = vec![digit];
                while let Some(digit) = chars.peek().and_then(|c| c.to_digit(10)) {
                    number.push(digit);
                    chars.next();
                }
                let zeros = number.iter().take_while(|d| **d == 0).count();
                let number = &number[zeros..];
                key.letter(NUMBER, false);
                key.letters.push(number.len() as u32);
                key.letters.extend(number);
            } else if ('\u{300}'..='\u{36f}').contains(&c) {
                let rank = ACCENTS.chars().position(|accent| accent == c);
                key.accents
                    .push(rank.map_or(c as u32, |rank| 1 + rank as u32));
            } else if let Some(rank) = PUNCTUATION.find(c) {
                key.letter(rank as u32, false);
            } else if !c.is_alphanumeric() {
                key.letter(SYMBOLS + c as u32, false);
            } else {
                let upper = c.is_uppercase();
                for c in c.to_lowercase() {
                    let plain = match c {
                        'æ' => "ae",
                        'œ' => "oe",
                        'ß' => "ss",
                        'ø' => "o",
                        'ł' => "l",
                        'đ' => "d",
                        _ => {
                            key.letter(LETTERS + c as u32, upper);
                            continue;
                        }
                    };
                    for c in plain.chars() {
                        key.letter(LETTERS + c as u32, upper);
                    }
                    key.accents.push(c as u32);
                }
            }
        }
        key
    }

    fn letter(&mut self, value: u32, upper: bool) {
        self.letters.push(value);
        // Accents follow the letter they belong to. A plain letter comes first.
        self.accents.push(0);
        self.case.push(upper);
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Name {
    Text(u8, Collation, usize, String),
    Unicode(Vec<u16>),
}

/// Sorts any names the way that Explorer sorts files.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub struct NameKey(Name);

pub fn name_key(name: &str) -> NameKey {
    NameKey(Name::new(name, Letters::Default))
}

/// The same, but `10` comes before `2`.
pub fn plain_key(name: &str) -> NameKey {
    let key = Collation::new(name, false);
    NameKey(Name::Text(0, key, 0, name.to_owned()))
}

/// Sorts file types. The case of an extension does not count.
pub fn type_key(name: &str) -> NameKey {
    name_key(&extension(name).to_lowercase())
}

impl Name {
    fn new(text: &str, letters: Letters) -> Self {
        // Names that start with neither case keep their usual place on either
        // side of the letters, so that the groups never contradict the key.
        let group = match (letters, text.chars().next()) {
            (Letters::Unicode, _) => return Self::Unicode(text.encode_utf16().collect()),
            (Letters::Default, _) | (_, None) => 0,
            (_, Some(c)) if c.is_uppercase() => 1 + u8::from(letters == Letters::Lower),
            (_, Some(c)) if c.is_lowercase() => 1 + u8::from(letters == Letters::Upper),
            (_, Some(c)) => 3 * u8::from(c.is_alphabetic()),
        };
        // `foo1` and `foo01` are the same number. Put the shorter one first.
        let length = text.encode_utf16().count();
        Self::Text(group, Collation::new(text, true), length, text.to_owned())
    }
}

/// `main.test.ts` has the extension `ts`. `.gitignore` has none.
fn extension(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, extension)) if !stem.is_empty() && !stem.starts_with('.') => extension,
        _ => "",
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Key {
    group: u8,
    modified: Reverse<Option<SystemTime>>,
    extension: Option<Name>,
    name: Name,
}

fn text(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

pub(super) fn sort(items: &mut [Listed], order: Order, letters: Letters, reverse: bool) {
    items.sort_by_cached_key(|item| {
        let name = text(&item.path);
        Key {
            group: match order {
                Order::Mixed => 0,
                Order::FilesFirst => u8::from(item.is_dir),
                Order::FoldersNestFiles if !item.is_dir => 1 + u8::from(item.nested.is_empty()),
                _ => u8::from(!item.is_dir),
            },
            modified: Reverse(
                (order == Order::Modified)
                    .then_some(item.modified)
                    .flatten(),
            ),
            extension: (order == Order::Type && !item.is_dir).then(|| {
                // Extensions differ by accent but not by case.
                let extension = extension(&name).to_lowercase();
                let letters = match letters {
                    Letters::Unicode => letters,
                    _ => Letters::Default,
                };
                Name::new(&extension, letters)
            }),
            name: Name::new(&name, letters),
        }
    });
    if reverse {
        items.reverse();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(names: &[&str], order: Order, letters: Letters) -> Vec<String> {
        let mut items: Vec<_> = names
            .iter()
            .map(|name| Listed {
                path: name.trim_end_matches('/').into(),
                is_dir: name.ends_with('/'),
                modified: None,
                nested: vec![],
            })
            .collect();
        sort(&mut items, order, letters, false);
        items.iter().map(|item| text(&item.path)).collect()
    }

    // The expected order comes from Intl.Collator in the bundled Node.js.
    #[test]
    fn names_sort_like_the_collator_of_the_original() {
        let expected = [
            "_test",
            ".gitignore",
            "(1)",
            "[x]",
            "~t",
            "$a",
            "1",
            "01",
            "2",
            "10",
            "a",
            "A",
            "a b",
            "a_b",
            "a-b",
            "a.b",
            "a1b",
            "a9",
            "a09",
            "A9",
            "a10",
            "ab",
            "aB",
            "AB",
            "b",
            "B",
            "ea",
            "éa",
            "èa",
            "eb",
            "file (2).txt",
            "file.txt",
            "File1.txt",
            "file2.txt",
            "file10.txt",
            "ø1",
            "o2",
            "Readme",
            "README.md",
            "readme.txt",
            "src",
            "ss",
            "ß",
            "zoo",
            "Zoo",
            "привет",
            "Привет",
            "日本",
        ];
        let mut mixed = expected;
        mixed.reverse();
        assert_eq!(sorted(&mixed, Order::Default, Letters::Default), expected);
    }

    #[test]
    fn case_groups_and_unicode_order() {
        let names = ["b", "B", "a", "A", "_x", "1", "日本", "Z"];
        for (letters, expected) in [
            (Letters::Upper, ["_x", "1", "A", "B", "Z", "a", "b", "日本"]),
            (Letters::Lower, ["_x", "1", "a", "b", "A", "B", "Z", "日本"]),
            (
                Letters::Unicode,
                ["1", "A", "B", "Z", "_x", "a", "b", "日本"],
            ),
        ] {
            assert_eq!(sorted(&names, Order::Default, letters), expected);
        }
    }

    #[test]
    fn folders_and_types_group_before_names() {
        let names = ["b.ts", "a.rs", "c/", "A.TS", ".env", "a/", "Makefile"];
        for (order, expected) in [
            (
                Order::Default,
                ["a", "c", ".env", "a.rs", "A.TS", "b.ts", "Makefile"],
            ),
            (
                Order::Mixed,
                [".env", "a", "a.rs", "A.TS", "b.ts", "c", "Makefile"],
            ),
            (
                Order::FilesFirst,
                [".env", "a.rs", "A.TS", "b.ts", "Makefile", "a", "c"],
            ),
            (
                Order::Type,
                ["a", "c", ".env", "Makefile", "a.rs", "A.TS", "b.ts"],
            ),
        ] {
            assert_eq!(sorted(&names, order, Letters::Default), expected);
        }
    }

    #[test]
    fn newest_files_come_first_and_everything_can_turn_around() {
        let day =
            |n: u64| Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(n * 86_400));
        let mut items: Vec<_> = [("old", 1), ("new", 3), ("same", 3), ("lib", 2)]
            .into_iter()
            .map(|(name, n)| Listed {
                path: name.into(),
                is_dir: name == "lib",
                modified: day(n),
                nested: vec![],
            })
            .collect();
        let names = |items: &[Listed]| items.iter().map(|i| text(&i.path)).collect::<Vec<_>>();
        sort(&mut items, Order::Modified, Letters::Default, false);
        assert_eq!(names(&items), ["lib", "new", "same", "old"]);
        sort(&mut items, Order::Modified, Letters::Default, true);
        assert_eq!(names(&items), ["old", "same", "new", "lib"]);
    }
}
