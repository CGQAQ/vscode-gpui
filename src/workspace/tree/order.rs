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
    case: Vec<u8>,
}

/// Signs in front of the arrows, behind them, and money with some of Japan.
/// Others go between.
const SIGNS: [&str; 3] = [
    "\t\n _-‐‒–—―‿〜〰・,、;:!¡?¿‽.。·'‹›\"«»()[]{}〈〉《》「」『』【】〔〕‖§¶@*/\\&#%‰†‡•‣`^°©®",
    "+±÷×<=>¬|¦~",
    "々ゝーヽ¤¢$£¥€",
];
/// The usual accents in their order: á, à, ă, â, ǎ, å, ä, ő, ã, ȧ, ø, ç, ą, ā.
const ACCENTS: &str = "\u{301}\u{300}\u{306}\u{302}\u{30c}\u{30a}\u{308}\u{30b}\u{303}\u{307}\u{338}\u{327}\u{328}\u{304}";
/// Letters that follow another one, although their code points are elsewhere.
const FOLLOWERS: &str = "ıiŋnґгђдєеѕзіийіјйљлњнћтџч";
/// Two forms of a letter. They differ as much as its two cases.
const FORMS: &str =
    "‘'’'‚'‛'“\"”\"„\"‟\"ςσךכםמןנףפץצぁあぃいぅうぇえぉおっつゃやゅゆょよゎわゕかゖけ";
const NUMBER: u32 = 0x20_0000;
const LETTERS: u32 = 0x30_0000;

/// What comes behind this character in one of the lists of pairs.
fn pair(pairs: &str, c: char) -> Option<char> {
    let mut chars = pairs.chars();
    while let (Some(one), Some(other)) = (chars.next(), chars.next()) {
        if one == c {
            return Some(other);
        }
    }
    None
}

/// The place of a letter in lower case among all of them.
fn letter(c: char) -> u32 {
    let place = |c| LETTERS + 4 * c as u32;
    match pair(FOLLOWERS, c) {
        Some(before) => letter(before) + 1,
        None if c == 'й' => place('и') + 3,
        None => place(c),
    }
}

fn sign(c: char) -> u32 {
    let listed = SIGNS.iter().zip(0..).find_map(|(signs, group)| {
        let place = signs.find(c)?;
        Some(group * 0x4_0000 + place as u32)
    });
    let group = if c < '\u{2500}' { 0x2_0000 } else { 0x6_0000 };
    listed.unwrap_or(group + c as u32)
}

/// Characters without a look of their own do not count.
fn invisible(c: char) -> bool {
    match c {
        '\t'..='\r' | '\u{85}' => false,
        '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' => true,
        '\u{2060}'..='\u{2064}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' => true,
        _ => c.is_control(),
    }
}

impl Collation {
    /// Digits next to each other can count as one number.
    fn new(text: &str, numbers: bool) -> Self {
        let mut key = Self::default();
        // Letters of another width or in a circle count as plain ones.
        let mut chars = icu_normalizer::DecomposingNormalizerBorrowed::new_nfkd()
            .normalize_iter(text.chars())
            .filter(|c| !invisible(*c))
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
                key.letter(NUMBER, 0);
                key.letters.push(number.len() as u32);
                key.letters.extend(number);
            } else if matches!(c, '\u{300}'..='\u{36f}' | '\u{3099}' | '\u{309a}') {
                key.accent(c);
            } else if let Some(plain) = pair(FORMS, c).filter(|c| !c.is_alphabetic()) {
                key.letter(sign(plain), 1);
            } else if !c.is_alphanumeric() || SIGNS[2].contains(c) {
                key.letter(sign(c), 0);
            } else {
                key.letters_of(c);
            }
        }
        key
    }

    fn letters_of(&mut self, c: char) {
        let upper = c.is_uppercase();
        for c in c.to_lowercase() {
            let (plain, accent) = match c {
                'æ' => ("ae", c),
                'œ' => ("oe", c),
                'ß' => ("ss", c),
                'ð' => ("d", c),
                'ø' => ("o", '\u{338}'),
                'ł' => ("l", '\u{335}'),
                'đ' => ("d", '\u{335}'),
                'ħ' => ("h", '\u{335}'),
                // Katakana counts as the same as Hiragana.
                'ァ'..='ヶ' => {
                    let same = char::from_u32(c as u32 - 0x60).unwrap_or(c);
                    let small = pair(FORMS, same);
                    self.letter(letter(small.unwrap_or(same)), 3 - u8::from(small.is_some()));
                    continue;
                }
                _ => {
                    let usual = pair(FORMS, c);
                    let kana = ('ぁ'..='ん').contains(&c) && usual.is_none();
                    let other = upper || kana || usual.is_some_and(|c| c < 'あ');
                    self.letter(letter(usual.unwrap_or(c)), other.into());
                    continue;
                }
            };
            for (ix, c) in plain.chars().enumerate() {
                self.letter(letter(c), upper.into());
                if ix == 0 {
                    self.accent(accent);
                }
            }
        }
    }

    fn letter(&mut self, value: u32, case: u8) {
        self.letters.push(value);
        // Accents follow the letter they belong to. A plain letter comes first.
        self.accents.push(0);
        self.case.push(case);
    }

    fn accent(&mut self, c: char) {
        match self.letters.last_mut() {
            Some(last) if c == '\u{306}' && *last == letter('и') => *last = letter('й'),
            _ => {
                let rank = ACCENTS.chars().position(|accent| accent == c);
                let rank = rank.map_or(c as u32, |rank| 1 + rank as u32);
                self.accents.push(rank);
            }
        }
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Name {
    Text(u8, Collation, usize, String),
    Unicode(Vec<u16>),
    /// Accents and case only count by their code units.
    Plain(Vec<u32>, Vec<u16>),
}

/// Sorts any names. Explorer and most other lists do it in two ways.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub struct NameKey(Name);

/// As `compareFileNamesDefault` does, for Explorer.
pub fn name_key(name: &str) -> NameKey {
    NameKey(Name::new(name, Letters::Default))
}

/// As `compareFileNames` does: `B` before `b`, but behind `a`.
pub fn file_key(name: &str) -> NameKey {
    NameKey(Name::plain(name))
}

/// As `compareFileExtensions` does. `.gitignore` is a file type here.
pub fn type_key(name: &str) -> [NameKey; 2] {
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, ""));
    [file_key(extension), file_key(stem)]
}

/// A part of a path. Files come before the folders next to them.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub enum PathKey {
    File(NameKey),
    Folder(Vec<u16>),
}

/// As `comparePaths` does.
pub fn path_key(path: &Path) -> Vec<PathKey> {
    let parts = path.iter().map(|part| part.to_string_lossy());
    let mut parts: Vec<_> = parts.collect();
    let file = parts.pop();
    let folder = |name: &std::borrow::Cow<str>| {
        let name = name.to_lowercase();
        PathKey::Folder(name.encode_utf16().collect())
    };
    let folders = parts.iter().map(folder);
    folders
        .chain(file.map(|name| PathKey::File(file_key(&name))))
        .collect()
}

/// The same, but `10` comes before `2`.
pub fn plain_key(name: &str) -> NameKey {
    let key = Collation::new(name, false);
    NameKey(Name::Text(0, key, 0, name.to_owned()))
}

/// The same without blanks, dots, dashes and other punctuation.
pub fn loose_key(name: &str) -> NameKey {
    let marks = SIGNS[0].split('`').next().unwrap_or_default();
    let kept = |c: &char| !c.is_whitespace() && !marks.contains(*c);
    let kept: String = name.chars().filter(kept).collect();
    NameKey(Name::Text(
        0,
        Collation::new(&kept, false),
        0,
        String::new(),
    ))
}

impl Name {
    fn plain(text: &str) -> Self {
        let letters = Collation::new(text, true).letters;
        Self::Plain(letters, text.encode_utf16().collect())
    }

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

    #[test]
    fn names_have_the_orders_of_the_original() {
        for (order, names) in crate::workspace::conform::examples::<(String, Vec<String>)>("names")
        {
            let (kind, letters) = match order.split_at("compareFile".len()).1 {
                rest if rest.starts_with("Names") => (Order::Mixed, &rest["Names".len()..]),
                rest => (Order::Type, &rest["Extensions".len()..]),
            };
            for pair in names.windows(2) {
                let (one, two) = (&*pair[0], &*pair[1]);
                let fits = match (kind, letters) {
                    (Order::Type, "") => type_key(one) <= type_key(two),
                    (_, "") => file_key(one) <= file_key(two),
                    _ => {
                        let letters = Letters::parse(&letters.to_lowercase());
                        sorted(&[one, two], kind, letters) == [one, two]
                    }
                };
                assert!(fits, "{order}: {one} {two}");
            }
        }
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
