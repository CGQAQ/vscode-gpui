//! Which settings have the words of a search, and which ones come first. The
//! rules and their order are those of Code - OSS.
use super::*;
use host::Preference;
use std::collections::HashSet;

/// The letters of the search are in the name, with others between them.
const LETTERS: u16 = 1 << 2;
/// The description or the value has all words.
const TEXT: u16 = 1 << 3;
/// Words begin like those of the name, as "ed fo" for `editor.fontSize`.
const STARTS: u16 = 1 << 4;
const SOME_WORDS: u16 = 1 << 5;
/// The search is a part of the name, without any signs between the words.
const PART: u16 = 1 << 6;
const ALL_WORDS: u16 = 1 << 7;
const EXACT: u16 = 1 << 8;
const NAME: u16 = LETTERS | STARTS | SOME_WORDS | PART | ALL_WORDS;

/// `editor.fontSize` as "editor font size".
fn spaced(key: &str) -> String {
    let mut text = String::new();
    let mut last = ' ';
    for letter in key.chars() {
        let both = last.is_ascii_alphabetic() && letter.is_ascii_digit()
            || last.is_ascii_digit() && letter.is_ascii_alphabetic();
        if both || last.is_ascii_lowercase() && letter.is_ascii_uppercase() {
            text.push(' ');
        }
        last = letter;
        text.push(match letter {
            '-' | '.' | '_' => ' ',
            _ => letter,
        });
    }
    words::base(&text)
}

/// Letters and digits only.
fn plain(text: &str) -> String {
    let letters = text.chars().filter(|letter| letter.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

fn has_letters(name: &str, wanted: &str) -> bool {
    let mut name = name.chars();
    wanted
        .chars()
        .all(|letter| name.any(|other| other == letter))
}

/// What a search has besides its filters.
pub(super) fn text(query: &str) -> String {
    let filters = ["@tag:", "@ext:", "@id:", "@feature:", "@lang:"];
    let words = filters::words(query).into_iter().filter(|word| {
        !matches!(word.as_str(), "@modified" | "@stable" | "@haspolicy")
            && !filters.iter().any(|filter| word.starts_with(filter))
    });
    let words = words.collect::<Vec<_>>().join(" ").replace(['"', ':'], " ");
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How well a setting fits, and how many words its name has.
fn fit(item: &Preference, search: &str, value: &impl Fn(&Preference) -> Value) -> (u16, usize) {
    if item.key.eq_ignore_ascii_case(search) {
        return (EXACT, 0);
    }
    let words: HashSet<_> = search.split(' ').collect();
    let bases: Vec<_> = words.iter().map(|word| words::base(word)).collect();
    let count = |whole| {
        let name = spaced(&item.key);
        let found = bases
            .iter()
            .filter(|word| words::begins(word, &name, whole));
        found.count()
    };
    let (mut kind, mut score) = (0, 0);
    let known = count(true);
    if known == words.len() {
        kind |= ALL_WORDS;
    } else if known >= 2 {
        kind |= SOME_WORDS;
        score = known;
    }
    let (name, letters) = (plain(&item.key), plain(search));
    if !letters.is_empty() && name.contains(&letters) {
        kind |= PART;
    }
    if kind != 0 {
        return (kind, score);
    }
    let known = count(false);
    if known >= 2 || known == words.len() {
        kind = STARTS;
        score = known;
    } else if !letters.is_empty() && has_letters(&name, &letters) {
        kind = LETTERS;
    }
    let all = |text: &str| {
        let text = text.to_lowercase();
        words.iter().all(|word| text.contains(word))
    };
    let about = [&item.title, &item.help, &item.keywords.join(" ")];
    let about = words::base(&about.map(String::as_str).join("\n"));
    let mut choices = item.choices.iter().filter_map(Value::as_str);
    let is_value = || value(item).as_str().is_some_and(all);
    let is_told = bases.iter().all(|word| about.contains(word));
    if is_told || choices.any(all) || item.choices.is_empty() && is_value() {
        kind |= TEXT;
    }
    (kind, score)
}

/// Leaves out what doesn't fit, and puts the best first. Settings that are
/// equally good keep their order. `search` is in lowercase.
pub(super) fn sort(
    items: &mut Vec<Preference>,
    search: &str,
    value: impl Fn(&Preference) -> Value,
) {
    let found = std::mem::take(items).into_iter().map(|item| {
        let fit = fit(&item, search, &value);
        (fit, item)
    });
    let mut found: Vec<_> = found.collect();
    let best = found.iter().map(|((kind, _), _)| kind & NAME).max();
    let wanted = best.unwrap_or_default() | TEXT | EXACT;
    found.retain(|((kind, _), _)| kind & wanted != 0);
    found.sort_by_key(|(fit, _)| std::cmp::Reverse(*fit));
    items.extend(found.into_iter().map(|(_, item)| item));
}
