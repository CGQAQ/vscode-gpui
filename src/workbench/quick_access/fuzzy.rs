//! How well names match what was typed, and where. This follows the scoring
//! of Quick Open in VS Code, so that the same file comes first.
use crate::{document::units, workspace::tree::name_key};
use icu_normalizer::DecomposingNormalizerBorrowed;
use std::{cmp::Ordering, ops::Range};

pub type Marks = Vec<Range<usize>>;

const PATH: u32 = 1 << 18;
const PREFIX: u32 = 1 << 17;
const TITLE: u32 = 1 << 16;
/// Longer texts are not worth a matrix.
const LONGEST: usize = 1_024;

/// What was typed. Words that are separated by spaces all have to match.
#[derive(Clone, Debug, Default)]
pub struct Query {
    pieces: Vec<Piece>,
    path: String,
    separator: bool,
}

#[derive(Clone, Debug)]
struct Piece {
    typed: Vec<char>,
    lower: Vec<char>,
    /// The text in quotes has to appear just like that.
    exact: bool,
}

fn lower(c: char) -> char {
    let mut chars = c.to_lowercase();
    match (chars.next(), chars.next()) {
        (Some(one), None) => one,
        _ => c,
    }
}

fn separator(c: char) -> bool {
    matches!(c, '/' | '\\')
}

/// The letters that have to be in a name. Quotes, stars and blanks only say how
/// to look for them.
pub fn cleaned(text: &str) -> String {
    let skipped = |c: &char| matches!(c, '*' | '…' | '"') || c.is_whitespace();
    let own = |c: char| match separator(c) {
        true => std::path::MAIN_SEPARATOR,
        false => c,
    };
    let mut typed: String = text.chars().filter(|c| !skipped(c)).map(own).collect();
    if typed.len() > 1 && typed.ends_with('#') {
        typed.pop();
    }
    typed
}

impl Piece {
    fn new(text: &str) -> Option<Self> {
        let exact = text.len() > 1 && text.starts_with('"') && text.ends_with('"');
        let typed: Vec<_> = cleaned(text).chars().collect();
        let lower = typed.iter().map(|c| lower(*c)).collect();
        (!typed.is_empty()).then_some(Self {
            typed,
            lower,
            exact,
        })
    }
}

impl Query {
    pub fn new(text: &str) -> Self {
        let own = std::path::MAIN_SEPARATOR;
        let text = text.replace(separator, &own.to_string());
        let mut pieces: Vec<_> = text.split(' ').filter_map(Piece::new).collect();
        if pieces.len() < 2 {
            // Quotes can be around blanks.
            pieces = Piece::new(&text).into_iter().collect();
        }
        Self {
            pieces,
            separator: text.contains(own),
            path: text,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    pub fn has_separator(&self) -> bool {
        self.separator
    }
}

/// A name, the text behind it, and its whole path if it is a file.
#[derive(Clone, Copy, Debug)]
pub struct Item<'a> {
    pub title: &'a str,
    pub detail: &'a str,
    pub path: Option<&'a str>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Score {
    value: u32,
    pub title: Marks,
    pub detail: Marks,
    /// The separator between folder and name fits too.
    between: bool,
}

/// Bonus for a character that follows this one.
fn after(c: char) -> u32 {
    match c {
        '/' | '\\' => 5,
        '_' | '-' | '.' | ' ' | '\'' | '"' | ':' => 4,
        _ => 0,
    }
}

fn bonus(typed: char, target: &[char], at: usize, run: u32) -> u32 {
    let mut score = 1 + run.min(3) * 6 + run.saturating_sub(3) * 3;
    score += u32::from(typed == target[at]);
    score += match at {
        0 => 8,
        _ => match after(target[at - 1]) {
            0 if target[at].is_ascii_uppercase() && run == 0 => 2,
            bonus => bonus,
        },
    };
    score
}

/// Reused memory for the scores of one text.
#[derive(Default)]
struct Matrix {
    scores: Vec<u32>,
    runs: Vec<u32>,
    target: Vec<char>,
    lower: Vec<char>,
}

impl Matrix {
    /// The score and the places of the characters. Scattered characters count
    /// only if `scattered` is set.
    fn score(&mut self, target: &str, piece: &Piece, scattered: bool) -> Option<(u32, Vec<usize>)> {
        let same =
            |query: char, target: char| query == target || (separator(query) && separator(target));
        // Most texts do not match at all.
        let mut rest = target.chars().map(lower);
        if !(piece.lower.iter()).all(|query| rest.any(|c| same(*query, c))) {
            return None;
        }
        self.target.clear();
        self.target.extend(target.chars().take(LONGEST));
        self.lower.clear();
        self.lower.extend(self.target.iter().map(|c| lower(*c)));
        let (rows, columns) = (piece.lower.len(), self.target.len());
        self.scores.clear();
        self.scores.resize(rows * columns, 0);
        self.runs.clear();
        self.runs.resize(rows * columns, 0);
        for row in 0..rows {
            for column in 0..columns {
                let here = row * columns + column;
                let left = if column > 0 { self.scores[here - 1] } else { 0 };
                self.scores[here] = left;
                if !same(piece.lower[row], self.lower[column]) {
                    continue;
                }
                let before = (row > 0 && column > 0).then(|| here - columns - 1);
                let (score, run) =
                    before.map_or((0, 0), |before| (self.scores[before], self.runs[before]));
                // The characters before this one have to match already.
                if row > 0 && score == 0 {
                    continue;
                }
                let score = score + bonus(piece.typed[row], &self.target, column, run);
                let whole = || {
                    let rest = &self.lower[column..];
                    rest.len() >= rows && (rest.iter().zip(&piece.lower)).all(|(a, b)| same(*b, *a))
                };
                if score >= left && (scattered || row > 0 || whole()) {
                    self.scores[here] = score;
                    self.runs[here] = run + 1;
                }
            }
        }
        let value = *self.scores.last()?;
        if value == 0 {
            return None;
        }
        let mut places = vec![];
        let (mut row, mut column) = (rows, columns);
        while row > 0 && column > 0 {
            if self.runs[(row - 1) * columns + column - 1] > 0 {
                places.push(column - 1);
                row -= 1;
            }
            column -= 1;
        }
        places.reverse();
        Some((value, places))
    }
}

/// Ranges in bytes for the places of characters, which are in order.
pub fn marks(text: &str, places: &[usize]) -> Marks {
    let mut marks: Marks = vec![];
    let mut places = places.iter().peekable();
    for (ix, (at, c)) in text.char_indices().enumerate() {
        if places.peek() != Some(&&ix) {
            continue;
        }
        places.next();
        match marks.last_mut() {
            Some(last) if last.end == at => last.end += c.len_utf8(),
            _ => marks.push(at..at + c.len_utf8()),
        }
    }
    marks
}

/// In order, and as one where they meet.
pub fn joined(mut marks: Marks) -> Marks {
    marks.sort_by_key(|mark| mark.start);
    marks.dedup_by(|next, mark| {
        let meets = next.start <= mark.end;
        if meets {
            mark.end = mark.end.max(next.end);
        }
        meets
    });
    marks
}

/// Scores many texts with the same memory.
#[derive(Default)]
pub struct Scorer(Matrix);

impl Scorer {
    pub fn score(&mut self, item: Item, query: &Query, scattered: bool) -> Option<Score> {
        if query.is_empty() || item.title.is_empty() {
            return None;
        }
        if item
            .path
            .is_some_and(|path| match cfg!(target_os = "linux") {
                true => path == query.path,
                false => {
                    path.eq_ignore_ascii_case(&query.path)
                        || !path.is_ascii() && path.to_lowercase() == query.path.to_lowercase()
                }
            })
        {
            let whole = |text: &str| match text.len() {
                0 => vec![],
                len => std::iter::once(0..len).collect(),
            };
            return Some(Score {
                value: PATH,
                title: whole(item.title),
                detail: whole(item.detail),
                between: false,
            });
        }
        let prefer_title = item.path.is_none() || !query.separator;
        let mut total = Score::default();
        for piece in &query.pieces {
            let score = self.piece(item, piece, prefer_title, scattered && !piece.exact)?;
            total.value += score.value;
            total.title.extend(score.title);
            total.detail.extend(score.detail);
            total.between |= score.between;
        }
        if query.pieces.len() > 1 {
            total.title = joined(total.title);
            total.detail = joined(total.detail);
        }
        Some(total)
    }

    fn piece(
        &mut self,
        item: Item,
        piece: &Piece,
        prefer_title: bool,
        scattered: bool,
    ) -> Option<Score> {
        let Item {
            title,
            detail,
            path,
        } = item;
        if (prefer_title || detail.is_empty())
            && let Some((value, places)) = self.0.score(title, piece, scattered)
        {
            let count = piece.lower.len();
            let prefix = self.0.lower.starts_with(&piece.lower);
            let (base, places) = if prefix {
                // A short name that starts like this is what was meant.
                let share = (count * 100 + self.0.target.len() / 2) / self.0.target.len();
                (PREFIX + share as u32, (0..count).collect())
            } else {
                (TITLE, places)
            };
            return Some(Score {
                value: base + value,
                title: marks(title, &places),
                ..Default::default()
            });
        }
        if detail.is_empty() {
            return None;
        }
        let mut text = detail.to_owned();
        if path.is_some() {
            text.push(std::path::MAIN_SEPARATOR);
        }
        let first = text.len();
        text += title;
        let (value, places) = self.0.score(&text, piece, scattered)?;
        let mut score = Score {
            value,
            ..Default::default()
        };
        for mark in marks(&text, &places) {
            score.between |= path.is_some() && mark.start < first && mark.end >= first;
            if mark.start < first && mark.start < detail.len() {
                score.detail.push(mark.start..mark.end.min(detail.len()));
            }
            if mark.end > first {
                score
                    .title
                    .push(mark.start.max(first) - first..mark.end - first);
            }
        }
        Some(score)
    }
}

fn length(text: &str, marks: &[Range<usize>]) -> Option<usize> {
    Some(units(&text[marks.first()?.start..marks.last()?.end]))
}

/// Which of two items that match comes first.
pub fn compare((a, one): (Item, &Score), (b, other): (Item, &Score), query: &Query) -> Ordering {
    let better = || other.value.cmp(&one.value);
    let identity = || (other.value == PATH).cmp(&(one.value == PATH));
    let in_title = one.value.max(other.value) > TITLE;
    let by_title = || {
        if !in_title {
            return Ordering::Equal;
        }
        let compact = || match one.value < PREFIX && other.value < PREFIX {
            true => match (length(a.title, &one.title), length(b.title, &other.title)) {
                (Some(a), Some(b)) => a.cmp(&b),
                (a, b) => b.is_some().cmp(&a.is_some()),
            },
            false => Ordering::Equal,
        };
        let shorter = || units(a.title).cmp(&units(b.title));
        better().then_with(compact).then_with(shorter)
    };
    let distance = |item: Item, score: &Score| {
        let title = score.title.last().map(|mark| {
            let detail = match score.detail.is_empty() && !score.between {
                true => 0,
                false => units(item.detail),
            };
            units(&item.title[..mark.end]) + detail
        });
        let in_detail = |at: usize| units(&item.detail[..at]);
        let folder = units(item.detail);
        let detail = score.detail.first().map(|mark| in_detail(mark.start));
        let detail = detail.or_else(|| score.between.then_some(folder));
        let title_start = || Some(units(&item.title[..score.title.first()?.start]));
        let first = detail.or_else(title_start);
        let in_folder = || match score.between {
            true => Some(folder + 1),
            false => Some(in_detail(score.detail.last()?.end)),
        };
        let end = title.or_else(in_folder);
        end.zip(first).map(|(end, first)| end - first)
    };
    let distances = || match (distance(a, one), distance(b, other)) {
        (Some(a), Some(b)) => a.cmp(&b),
        _ => Ordering::Equal,
    };
    identity()
        .then_with(by_title)
        .then_with(better)
        .then_with(|| one.title.is_empty().cmp(&other.title.is_empty()))
        .then_with(distances)
        .then_with(|| fallback(a, b, query))
}

/// Short names first, then those that start or end like the text.
fn fallback(a: Item, b: Item, query: &Query) -> Ordering {
    let length = |item: Item| units(item.title) + units(item.detail);
    let path = |item: Item| units(item.path.unwrap_or_default());
    let typed: String = query.pieces.iter().flat_map(|piece| &piece.lower).collect();
    let text = |one: &str, other: &str| {
        let (one, other) = (one.to_lowercase(), other.to_lowercase());
        let start = |text: &str| !text.starts_with(&typed);
        let end = |text: &str| !text.ends_with(&typed);
        (start(&one).cmp(&start(&other)))
            .then_with(|| end(&one).cmp(&end(&other)))
            .then_with(|| name_key(&one).cmp(&name_key(&other)))
    };
    (length(a).cmp(&length(b)))
        .then_with(|| path(a).cmp(&path(b)))
        .then_with(|| text(a.title, b.title))
        .then_with(|| text(a.detail, b.detail))
}

/// The best matches in order, with their places in the list.
pub fn best<'a>(
    items: impl Iterator<Item = Item<'a>>,
    query: &Query,
    scattered: bool,
    limit: usize,
    stopped: impl Fn() -> bool,
) -> Vec<(usize, Score)> {
    let mut scorer = Scorer::default();
    let mut found: Vec<(usize, Item, Score)> = vec![];
    for (ix, item) in items.enumerate() {
        if ix % 1_024 == 0 && stopped() {
            return vec![];
        }
        if let Some(score) = scorer.score(item, query, scattered) {
            found.push((ix, item, score));
        }
    }
    let order = |a: &(usize, Item, Score), b: &(usize, Item, Score)| {
        compare((a.1, &a.2), (b.1, &b.2), query).then(a.0.cmp(&b.0))
    };
    if found.len() > limit && limit > 0 {
        found.select_nth_unstable_by(limit - 1, order);
        found.truncate(limit);
    }
    found.sort_by(order);
    found
        .into_iter()
        .map(|(ix, _, score)| (ix, score))
        .collect()
}

fn breaks(c: char) -> bool {
    c.is_whitespace() || "()[]{}<>`'\"-/;:,.?!".contains(c)
}

struct Words<'a> {
    typed: &'a [char],
    text: &'a [char],
    places: Vec<usize>,
    /// Characters that cannot be at a place, so that no way is tried twice.
    failed: std::collections::HashSet<(usize, usize)>,
}

impl Words<'_> {
    fn next(&self, start: usize) -> usize {
        let begins = |ix: usize| breaks(self.text[ix]) || (ix > 0 && breaks(self.text[ix - 1]));
        (start..self.text.len())
            .find(|ix| begins(*ix))
            .unwrap_or(self.text.len())
    }

    /// Whether the rest of the typed text fits from this place on.
    fn fits(&mut self, at: usize) -> bool {
        let row = self.places.len();
        let Some(&typed) = self.typed.get(row) else {
            return true;
        };
        let Some(&here) = self.text.get(at) else {
            return false;
        };
        let same = typed == here || (breaks(typed) && breaks(here));
        if !same || self.failed.contains(&(row, at)) {
            return false;
        }
        self.places.push(at);
        let mut next = at + 1;
        while !self.fits(next) {
            next = self.next(next + 1);
            if next >= self.text.len() {
                self.places.pop();
                self.failed.insert((row, at));
                return false;
            }
        }
        true
    }
}

/// Lower-case letters without accents, if that keeps their number.
fn plain(text: &str) -> Vec<char> {
    let accent = |c: &char| matches!(c, '\u{300}'..='\u{36f}');
    let mut chars: Vec<_> = text.chars().collect();
    if !text.is_ascii() {
        let parts = DecomposingNormalizerBorrowed::new_nfd().normalize(text);
        let bases: Vec<_> = parts.chars().filter(|c| !accent(c)).collect();
        if bases.len() == chars.len() {
            chars = bases;
        }
    }
    chars.iter_mut().for_each(|c| *c = lower(*c));
    chars
}

/// Finds the typed text as it is, or its letters at the beginnings of words.
pub fn words(typed: &str, target: &str) -> Option<Marks> {
    let (typed, text) = (plain(typed), plain(target));
    if typed.is_empty() {
        return Some(vec![]);
    }
    if typed.len() > text.len().min(LONGEST) {
        return None;
    }
    if let Some(at) = text.windows(typed.len()).position(|part| part == typed) {
        let places: Vec<_> = (at..at + typed.len()).collect();
        return Some(marks(target, &places));
    }
    let mut words = Words {
        typed: &typed,
        text: &text,
        places: vec![],
        failed: Default::default(),
    };
    let mut start = 0;
    while start < text.len() {
        if words.fits(start) {
            let places = words.places.iter().zip(&typed);
            let places = places.filter(|(at, c)| text[**at] == **c);
            let places: Vec<_> = places.map(|(at, _)| *at).collect();
            return Some(marks(target, &places));
        }
        start = words.next(start + 1);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item<'a>(title: &'a str, detail: &'a str, path: &'a str) -> Item<'a> {
        Item {
            title,
            detail,
            path: Some(path),
        }
    }

    fn order(query: &str, paths: &[&str]) -> Vec<String> {
        let own = std::path::MAIN_SEPARATOR.to_string();
        let paths: Vec<_> = paths.iter().map(|path| path.replace('/', &own)).collect();
        let items = paths.iter().map(|path| {
            let (detail, title) = path.rsplit_once(&own).unwrap_or(("", path));
            item(title, detail, path)
        });
        let found = best(items, &Query::new(query), true, 100, || false);
        let path = |(ix, _): &(usize, Score)| paths[*ix].replace(&own, "/");
        found.iter().map(path).collect()
    }

    #[test]
    fn names_win_over_folders_and_short_ones_come_first() {
        assert_eq!(
            order(
                "window",
                &[
                    "windowActions.ts",
                    "src/window.ts",
                    "window/other.ts",
                    "my.ts"
                ]
            ),
            ["src/window.ts", "windowActions.ts", "window/other.ts"]
        );
        // Letters at the beginnings of words count more than scattered ones.
        assert_eq!(
            order("fb", &["src/xfxb.rs", "src/fooBar.rs", "src/foo_bar.rs"]),
            ["src/foo_bar.rs", "src/fooBar.rs", "src/xfxb.rs"]
        );
        assert_eq!(
            order(
                "src/main",
                &["src/main.rs", "main/src.rs", "a/src/x/main.rs"]
            ),
            ["src/main.rs", "a/src/x/main.rs"]
        );
        assert_eq!(order("a/b.rs", &["a/b.rs.txt", "a/b.rs"])[0], "a/b.rs");
        assert_eq!(order("zzz", &["a.rs"]), [""; 0]);
    }

    #[test]
    fn words_have_to_match_all_and_quotes_forbid_gaps() {
        let files = ["src/view/tree.rs", "src/tree.rs", "docs/tree.md"];
        assert_eq!(order("tree view", &files), ["src/view/tree.rs"]);
        assert_eq!(order("\"te\"", &["tree.rs", "test.rs"]), ["test.rs"]);
        assert_eq!(order("te", &["tree.rs", "test.rs"]), ["test.rs", "tree.rs"]);
    }

    fn one(range: std::ops::Range<usize>) -> Vec<std::ops::Range<usize>> {
        std::iter::once(range).collect()
    }

    #[test]
    fn marks_are_bytes_of_the_title_and_the_detail() {
        let own = std::path::MAIN_SEPARATOR;
        let path = format!("ä{own}öx.rs");
        let mut scorer = Scorer::default();
        let score = scorer.score(item("öx.rs", "ä", &path), &Query::new("Öx"), true);
        assert_eq!(score.unwrap().title, one(0..3));
        let score = scorer.score(item("öx.rs", "ä", &path), &Query::new("ä/öx"), true);
        let score = score.unwrap();
        assert_eq!((score.title, score.detail), (one(0..3), one(0..2)));
        let whole = scorer.score(item("öx.rs", "ä", &path), &Query::new(&path), true);
        assert_eq!(whole.unwrap().value, PATH);
    }

    #[test]
    fn commands_match_by_words() {
        let title = "Preferences: Open Settings";
        assert_eq!(words("open set", title), Some(one(13..21)));
        assert_eq!(words("pos", title), Some(vec![0..1, 13..14, 18..19]));
        assert_eq!(words("prefset", title), Some(vec![0..4, 18..21]));
        assert_eq!(words("eferz", title), None);
        assert_eq!(words("oset", "Reopen Settings"), None);
        let long = "a.".repeat(400);
        assert_eq!(words(&format!("{}z", ".".repeat(60)), &long), None);
    }
}
