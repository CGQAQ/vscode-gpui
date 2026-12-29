//! Which rows of a list fit what was typed, and which of them comes first.
//! These are the rules of the lists of VS Code: the text as it is, with `*`
//! for anything, or the first letters of the words in a name.
use crate::{
    workbench::quick_access::fuzzy::Marks,
    workspace::tree::{NameKey, file_key},
};

/// Longer names are only compared up to here, letter by letter.
const LONGEST: usize = 60;

pub struct Query {
    text: String,
    simple: Option<regex::Regex>,
    letters: Option<Vec<char>>,
}

fn first_letters(typed: &str) -> bool {
    let count = |test: fn(&char) -> bool| typed.chars().filter(test).count();
    let (upper, lower) = (
        count(char::is_ascii_uppercase),
        count(char::is_ascii_lowercase),
    );
    match (upper == 0 || lower == 0) && !typed.contains(char::is_whitespace) {
        true => typed.chars().count() <= 30,
        false => upper <= 5,
    }
}

/// Names such as `openFile` and `OPEN` have words. Paths and numbers don't.
fn has_words(name: &[char]) -> Option<bool> {
    let share = |test: fn(&char) -> bool| {
        name.iter().filter(|c| test(c)).count() as f32 / name.len().max(1) as f32
    };
    let (upper, lower) = (
        share(char::is_ascii_uppercase),
        share(char::is_ascii_lowercase),
    );
    let mixed = lower > 0.2
        && upper < 0.8
        && share(char::is_ascii_alphanumeric) > 0.6
        && share(char::is_ascii_digit) < 0.2;
    (mixed || lower == 0. && upper > 0.6).then_some(mixed)
}

fn next_word(name: &[char], start: usize) -> usize {
    (start..name.len())
        .find(|&at| {
            let c = name[at];
            c.is_ascii_uppercase()
                || c.is_ascii_digit()
                || at > 0 && !name[at - 1].is_ascii_alphanumeric()
        })
        .unwrap_or(name.len())
}

/// The places of the letters, if each follows the one before or starts a word.
fn walk(typed: &[char], name: &[char], at: usize, places: &mut Vec<usize>) -> bool {
    let Some((first, rest)) = typed.split_first() else {
        return true;
    };
    if (name.get(at)).is_none_or(|c| !c.to_lowercase().eq([*first])) {
        return false;
    }
    places.push(at);
    if walk(rest, name, at + 1, places) {
        return true;
    }
    let mut next = next_word(name, at + 1);
    while next < name.len() {
        if walk(rest, name, next, places) {
            return true;
        }
        next = next_word(name, next + 1);
    }
    places.pop();
    false
}

impl Query {
    pub fn new(typed: &str) -> Self {
        let text = typed.trim();
        let parts: Vec<_> = text.split('*').map(regex::escape).collect();
        let simple = regex::RegexBuilder::new(&parts.join(".*"))
            .case_insensitive(true)
            .build();
        let lower = || text.to_lowercase().chars().collect();
        Self {
            text: text.to_lowercase(),
            simple: simple.ok(),
            letters: (!text.is_empty() && first_letters(text)).then(lower),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Where the typed text is in this one. Nothing if it doesn't fit.
    pub fn marks(&self, text: &str) -> Option<Marks> {
        if self.is_empty() {
            return Some(vec![]);
        }
        if let Some(found) = self.simple.as_ref().and_then(|simple| simple.find(text)) {
            return Some(vec![found.range()]);
        }
        self.initials(text)
    }

    /// The same for the first letters of words only.
    pub fn initials(&self, text: &str) -> Option<Marks> {
        let typed = self.letters.as_ref()?;
        let front = text.len() - text.trim_start().len();
        let spots: Vec<_> = (text.trim().char_indices())
            .map(|(at, c)| (front + at, c))
            .take(LONGEST)
            .collect();
        let mut name: Vec<_> = spots.iter().map(|(_, c)| *c).collect();
        if !has_words(&name)? {
            name.iter_mut().for_each(|c| c.make_ascii_lowercase());
        }
        let mut places = vec![];
        let mut start = 0;
        while start < name.len() && !walk(typed, &name, start, &mut places) {
            start = next_word(&name, start + 1);
        }
        let mut marks: Marks = vec![];
        for (at, c) in places.iter().map(|place| spots[*place]) {
            let end = at + c.len_utf8();
            match marks.last_mut() {
                Some(last) if last.end == at => last.end = end,
                _ => marks.push(at..end),
            }
        }
        (!marks.is_empty()).then_some(marks)
    }

    /// The same, and the letters can be anywhere in their order.
    pub fn loose(&self, text: &str) -> Option<Marks> {
        self.marks(text).or_else(|| self.scattered(text))
    }

    /// The first place of each letter.
    pub fn scattered(&self, text: &str) -> Option<Marks> {
        let mut letters = self.text.chars().peekable();
        let mut marks: Marks = vec![];
        for (at, c) in text.char_indices() {
            let Some(next) = letters.peek() else { break };
            if c.to_lowercase().next() == Some(*next) {
                letters.next();
                let end = at + c.len_utf8();
                match marks.last_mut() {
                    Some(last) if last.end == at => last.end = end,
                    _ => marks.push(at..end),
                }
            }
        }
        letters.peek().is_none().then_some(marks)
    }

    /// Sorts the rows whose names fit. The others come last and keep their
    /// order.
    pub fn rank(&self, name: Option<&str>) -> Rank {
        let Some(name) = name.map(str::to_lowercase) else {
            return Rank(true, true, 0, true, None);
        };
        let starts = name.starts_with(&self.text);
        let length = if starts {
            name.encode_utf16().count()
        } else {
            0
        };
        let ends = name.ends_with(&self.text);
        Rank(false, !starts, length, !ends, Some(file_key(&name)))
    }
}

/// Names with the text at the start come first, short ones before long ones.
/// Then follow those with the text at the end.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
pub struct Rank(bool, bool, usize, bool, Option<NameKey>);

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(typed: &str, text: &str) -> Option<String> {
        let marks = Query::new(typed).marks(text)?;
        Some(marks.into_iter().map(|range| &text[range]).collect())
    }

    #[test]
    fn words_match_by_text_star_and_first_letters() {
        assert_eq!(marked("FILE", "Open File").as_deref(), Some("File"));
        assert_eq!(marked("op*le", "Open File").as_deref(), Some("Open File"));
        assert_eq!(marked("of", "Open File").as_deref(), Some("OF"));
        assert_eq!(marked("opfi", "openFile").as_deref(), Some("opFi"));
        assert_eq!(marked(" été ", "L'été").as_deref(), Some("été"));
        // Letters in the middle of words don't count.
        assert_eq!(marked("pn", "Open File"), None);
        assert_eq!(marked("a.b", "aXb"), None);
        assert_eq!(marked("(x)", "f(x)").as_deref(), Some("(x)"));
        assert_eq!(marked("dhc", "Dark High Contrast").as_deref(), Some("DHC"));
        assert_eq!(marked("seti", "Inspector Icons"), None);
        assert_eq!(marked("", "Light+").as_deref(), Some(""));
    }

    #[test]
    fn some_lists_also_take_letters_in_the_middle() {
        let marks = |typed, text| Query::new(typed).loose(text).unwrap_or_default();
        assert_eq!(marks("pn", "Open File"), [1..2, 3..4]);
        assert_eq!(marks("te*s", "Terminals").first(), Some(&(0..9)));
        assert_eq!(marks("outl", "Outline").first(), Some(&(0..4)));
        assert_eq!(Query::new("np").loose("Open File"), None);
    }

    #[test]
    fn the_best_name_comes_first() {
        let mut names = ["My test 10", "My test 2", "Testing", "Test", "Contest"];
        let query = Query::new("test");
        names.sort_by_cached_key(|name| query.rank(Some(name)));
        let sorted = ["Test", "Testing", "Contest", "My test 2", "My test 10"];
        assert_eq!(names, sorted);
        assert!(query.rank(None) > query.rank(Some("a")));
        assert!(query.rank(None) == query.rank(None));
    }
}
