//! Every bracket of a document with its pair and nesting, as Code OSS has
//! them. Runs away from the window thread. Offsets are UTF-8.
use super::{host, text_kinds};
use regex::Regex;
use std::{collections::HashMap, ops::Range};

/// Longer documents have no colored brackets, as in Code OSS.
pub const MOST_BYTES: usize = 5_000_000;
/// The kinds of pairs in one language fit into the bits of a number.
const MOST_PAIRS: usize = 64;

type Pairs = Vec<[String; 2]>;

/// What opens and closes in one language.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Language {
    pub pairs: Pairs,
    /// None colors all pairs except `<` and `>`, which are often operators.
    pub colored: Option<Pairs>,
    pub comments: Option<host::CommentSyntax>,
}

/// Bracket pairs of the main language and of those inside it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Languages {
    pub main: String,
    pub known: HashMap<String, Language>,
    /// The host can read the main language. Counts its starts.
    pub grammars: Option<usize>,
    pub tab_size: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bracket {
    pub range: Range<usize>,
    pub level: usize,
    /// Counts only pairs that open with the same text.
    pub own_level: usize,
    /// It has no partner.
    pub alone: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub open: Range<usize>,
    pub close: Option<Range<usize>>,
    pub level: usize,
    pub own_level: usize,
    /// The smallest indentation of the lines after the first one.
    pub indent: usize,
    parent: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// In document order, without pairs that keep their color.
    pub brackets: Vec<Bracket>,
    /// In the order of their opening brackets.
    pub pairs: Vec<Pair>,
}

/// A block with the text before it: `if a {` in its first line, or the line
/// above it if both have the same indentation.
fn heads(text: &str, block: Range<usize>) -> Vec<Range<usize>> {
    let mut list = vec![];
    if !text[block.clone()].contains('\n') {
        return list;
    }
    let mut add = |line: usize, letters: usize| {
        list.extend([letters..block.end, line..block.end]);
    };
    let letters = |line: Range<usize>| line.end - text[line].trim_start().len();
    let start = text[..block.start].rfind('\n').map_or(0, |at| at + 1);
    let first = letters(start..block.start);
    if first < block.start {
        add(start, first);
    }
    if let Some(end) = start.checked_sub(1) {
        let above = text[..end].rfind('\n').map_or(0, |at| at + 1);
        let first = letters(above..end);
        if first < end && first - above == block.start - start {
            add(above, first);
        }
    }
    list
}

struct Kind {
    opens: u64,
    closes: u64,
}

struct Tokens {
    pattern: Regex,
    kinds: HashMap<String, Kind>,
    colored: u64,
}

impl Tokens {
    fn new(language: &Language) -> Option<Self> {
        let mut pairs = language.pairs.clone();
        let plain = |pair: &&[String; 2]| *pair != &["<", ">"].map(String::from);
        let colored = match &language.colored {
            Some(colored) => colored.clone(),
            None => pairs.iter().filter(plain).cloned().collect(),
        };
        for pair in &colored {
            if !pairs.contains(pair) {
                pairs.push(pair.clone());
            }
        }
        pairs.retain(|pair| pair.iter().all(|text| !text.is_empty()));
        pairs.truncate(MOST_PAIRS);
        let mut kinds = HashMap::<String, Kind>::new();
        let mut mask = 0;
        for (index, pair) in pairs.iter().enumerate() {
            let [open, close] = pair.each_ref().map(|text| text.to_lowercase());
            let none = || Kind {
                opens: 0,
                closes: 0,
            };
            kinds.entry(open).or_insert_with(none).opens |= 1 << index;
            kinds.entry(close).or_insert_with(none).closes |= 1 << index;
            if colored.contains(pair) {
                mask |= 1 << index;
            }
        }
        let mut texts: Vec<_> = kinds.keys().collect();
        texts.sort_by(|a, b| b.cmp(a));
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == ' ';
        let patterns = texts.into_iter().map(|text| {
            // A word such as `end` is not a part of `ending`.
            let edge = |at_edge: bool| if at_edge { r"(?-u:\b)" } else { "" };
            let (first, last) = (text.starts_with(word), text.ends_with(word));
            format!("{}{}{}", edge(first), regex::escape(text), edge(last))
        });
        let patterns = patterns.collect::<Vec<_>>().join("|");
        if patterns.is_empty() {
            return None;
        }
        Some(Self {
            pattern: Regex::new(&format!("(?i){patterns}")).ok()?,
            kinds,
            colored: mask,
        })
    }
}

/// A piece of text in one language without strings and comments.
struct Piece {
    range: Range<usize>,
    language: usize,
}

struct Opening {
    language: usize,
    kinds: u64,
    pair: usize,
}

struct Scan<'a> {
    text: &'a str,
    tokens: Vec<Tokens>,
    pieces: Vec<Piece>,
    /// Where `<` and `>` enclose types. Elsewhere they compare values.
    angles: Vec<usize>,
}

/// The text of a string on one line, if this place is beside one of its
/// quotes, on the inner side.
pub fn quoted(text: &str, languages: &Languages, at: usize) -> Option<Range<usize>> {
    let is_quote = |c: Option<char>| matches!(c, Some('"' | '\'' | '`'));
    let before = text.get(..at)?.chars().next_back();
    let after = text[at..].chars().next();
    if !is_quote(before) && !is_quote(after) || text.len() > MOST_BYTES {
        return None;
    }
    for part in text_kinds::parts(&languages.main, text)? {
        let literals = if part.is_guess {
            let known = languages.known.get(&part.language);
            let comments = known.and_then(|known| known.comments.as_ref());
            text_kinds::guess(&text[part.range.clone()], comments)?
                .into_iter()
                .map(|r| r.start + part.range.start..r.end + part.range.start)
                .collect()
        } else {
            part.literals
        };
        for literal in literals {
            let inner = literal.start + 1..literal.end.saturating_sub(1);
            if at != inner.start && at != inner.end || inner.is_empty() {
                continue;
            }
            let value = &text[literal];
            let quote = value.chars().next();
            if is_quote(quote) && value.chars().next_back() == quote && !value.contains('\n') {
                return Some(inner);
            }
        }
    }
    None
}

/// None means that the text could not be read completely.
pub fn find(text: &str, languages: &Languages) -> Option<Found> {
    find_in(text, languages, None)
}

/// The same for a text whose strings and comments are known already.
pub fn find_in(
    text: &str,
    languages: &Languages,
    literals: Option<&[Range<usize>]>,
) -> Option<Found> {
    if text.len() > MOST_BYTES {
        return None;
    }
    let mut scan = Scan {
        text,
        tokens: Vec::new(),
        pieces: Vec::new(),
        angles: Vec::new(),
    };
    scan.read(languages, literals)?;
    let mut found = scan.pairs();
    found.color(text);
    found.measure(text, languages.tab_size.max(1));
    Some(found)
}

impl Scan<'_> {
    fn read(&mut self, languages: &Languages, literals: Option<&[Range<usize>]>) -> Option<()> {
        let mut parts = text_kinds::parts(&languages.main, self.text)?;
        // A language that nobody described has ordinary brackets.
        let none = Language {
            pairs: [["(", ")"], ["[", "]"], ["{", "}"]]
                .map(|pair| pair.map(String::from))
                .to_vec(),
            ..Default::default()
        };
        let mut ids = HashMap::new();
        for part in &mut parts {
            let id = match ids.get(&part.language) {
                Some(id) => *id,
                None => {
                    let known = languages.known.get(&part.language).unwrap_or(&none);
                    let id = Tokens::new(known).map(|tokens| {
                        self.tokens.push(tokens);
                        self.tokens.len() - 1
                    });
                    ids.insert(part.language.clone(), id);
                    id
                }
            };
            let Some(language) = id else { continue };
            if part.is_guess {
                let comments = languages.known.get(&part.language);
                let comments = comments.and_then(|known| known.comments.as_ref());
                // Such a part is always the whole text.
                part.literals = match literals {
                    Some(literals) => literals.to_vec(),
                    None => text_kinds::guess(self.text, comments)?,
                };
                // Nobody knows which ones compare values.
                if self.tokens[language].kinds.contains_key("<") {
                    let hits = self.text[part.range.clone()].match_indices(['<', '>']);
                    (part.angles).extend(hits.map(|(at, _)| at + part.range.start));
                }
            }
            let mut from = part.range.start;
            let ends = part.range.end..part.range.end;
            for literal in part.literals.iter().chain([&ends]) {
                if literal.start > from {
                    self.pieces.push(Piece {
                        range: from..literal.start,
                        language,
                    });
                }
                from = from.max(literal.end);
            }
            self.angles.append(&mut part.angles);
        }
        self.pieces.sort_unstable_by_key(|piece| piece.range.start);
        self.angles.sort_unstable();
        Some(())
    }

    fn pairs(&self) -> Found {
        let mut found = Found::default();
        let mut stack: Vec<Opening> = Vec::new();
        // How many openings of each kind wait for a partner.
        let mut waiting: HashMap<(usize, u32), usize> = HashMap::new();
        for piece in &self.pieces {
            let tokens = &self.tokens[piece.language];
            let mut from = piece.range.start;
            while let Some(hit) = tokens.pattern.find_at(&self.text[..piece.range.end], from) {
                let range = hit.range();
                from = range.end;
                let is_angle = matches!(hit.as_str(), "<" | ">");
                if is_angle && self.angles.binary_search(&range.start).is_err() {
                    continue;
                }
                let kind = tokens.kinds.get(hit.as_str());
                let kind = kind.or_else(|| tokens.kinds.get(&hit.as_str().to_lowercase()));
                let Some(kind) = kind else { continue };
                let bits = |mut mask: u64| {
                    std::iter::from_fn(move || {
                        let bit = (mask != 0).then(|| mask.trailing_zeros())?;
                        mask &= mask - 1;
                        Some(bit)
                    })
                };
                let count = |waiting: &HashMap<_, usize>, bit| {
                    waiting.get(&(piece.language, bit)).copied().unwrap_or(0)
                };
                if bits(kind.closes).any(|bit| count(&waiting, bit) > 0) {
                    // Openings without a partner in between stay alone.
                    while let Some(opening) = stack.pop() {
                        for bit in bits(opening.kinds) {
                            *waiting.entry((opening.language, bit)).or_default() -= 1;
                        }
                        let common = opening.kinds & kind.closes;
                        if opening.language == piece.language && common != 0 {
                            let pair = &mut found.pairs[opening.pair];
                            pair.close = Some(range);
                            // Remember for a moment whether it has a color.
                            pair.level = usize::from(common & tokens.colored != 0);
                            break;
                        }
                    }
                } else if kind.opens != 0 {
                    for bit in bits(kind.opens) {
                        *waiting.entry((piece.language, bit)).or_default() += 1;
                    }
                    found.pairs.push(Pair {
                        open: range,
                        close: None,
                        level: 1,
                        own_level: 0,
                        indent: 0,
                        parent: stack.last().map(|opening| opening.pair),
                    });
                    stack.push(Opening {
                        language: piece.language,
                        kinds: kind.opens,
                        pair: found.pairs.len() - 1,
                    });
                } else {
                    found.brackets.push(Bracket {
                        range,
                        level: 0,
                        own_level: 0,
                        alone: true,
                    });
                }
            }
        }
        found
    }
}

impl Found {
    /// Count the colored pairs around each pair.
    fn color(&mut self, text: &str) {
        let mut around: Vec<(usize, bool, String)> = Vec::new();
        let mut own: HashMap<String, usize> = HashMap::new();
        let mut level = 0;
        for index in 0..self.pairs.len() {
            let pair = &mut self.pairs[index];
            while let Some((_, colored, name)) =
                around.pop_if(|(last, ..)| Some(*last) != pair.parent)
            {
                if colored {
                    level -= 1;
                    *own.entry(name).or_default() -= 1;
                }
            }
            let colored = pair.level != 0;
            let name = text[pair.open.clone()].to_lowercase();
            let count = own.entry(name.clone()).or_default();
            (pair.level, pair.own_level) = (level, *count);
            around.push((index, colored, name));
            if colored {
                level += 1;
                *count += 1;
                let bracket = |range: Range<usize>| Bracket {
                    range,
                    level: pair.level,
                    own_level: pair.own_level,
                    alone: pair.close.is_none(),
                };
                self.brackets.push(bracket(pair.open.clone()));
                self.brackets.extend(pair.close.clone().map(bracket));
            }
        }
        self.brackets.sort_unstable_by_key(|item| item.range.start);
    }

    fn measure(&mut self, text: &str, tab_size: usize) {
        let starts: Vec<_> = [0]
            .into_iter()
            .chain(text.match_indices('\n').map(|(at, _)| at + 1))
            .collect();
        let count = starts.len();
        // The second half has the lines, each entry before it the smaller of two.
        let mut least = vec![usize::MAX; 2 * count];
        for (line, start) in starts.iter().enumerate() {
            let mut column = 0;
            for byte in text[*start..].bytes() {
                match byte {
                    b' ' => column += 1,
                    b'\t' => column += tab_size - column % tab_size,
                    b'\r' | b'\n' => break,
                    _ => {
                        least[count + line] = column;
                        break;
                    }
                }
            }
        }
        for at in (1..count).rev() {
            least[at] = least[2 * at].min(least[2 * at + 1]);
        }
        let line = |at: usize| starts.partition_point(|start| *start <= at) - 1;
        for pair in &mut self.pairs {
            let Some(close) = &pair.close else { continue };
            let (mut from, mut to) = (line(pair.open.start) + 1 + count, line(close.start) + 1);
            to += count;
            let mut result = usize::MAX;
            while from < to {
                if from % 2 == 1 {
                    result = result.min(least[from]);
                    from += 1;
                }
                if to % 2 == 1 {
                    to -= 1;
                    result = result.min(least[to]);
                }
                from /= 2;
                to /= 2;
            }
            pair.indent = result;
        }
    }

    /// The pair with a bracket that touches this place. The later bracket
    /// wins between two.
    pub fn touching(&self, at: usize) -> Option<&Pair> {
        let touches = |range: &Range<usize>| range.start <= at && at <= range.end;
        let place = |pair: &Pair| {
            let close = pair.close.as_ref()?;
            let open = touches(&pair.open).then_some(pair.open.start);
            open.or(touches(close).then_some(close.start))
        };
        let pairs = self.pairs.iter();
        pairs
            .filter_map(|pair| Some((place(pair)?, pair)))
            .max_by_key(|(place, _)| *place)
            .map(|(_, pair)| pair)
    }

    /// The text of the pair whose bracket has this place on its inner side.
    pub fn inside(&self, at: usize) -> Option<Range<usize>> {
        let range = |pair: &Pair| Some(pair.open.end..pair.close.as_ref()?.start);
        let ranges = || self.pairs.iter().filter_map(range);
        ranges()
            .find(|range| range.start == at)
            .or_else(|| ranges().find(|range| range.end == at))
    }

    /// What a growing selection takes: the text in each pair around a place,
    /// the pair, and with a block the line in front of it.
    pub fn growing(&self, text: &str, at: usize) -> Vec<Range<usize>> {
        let end = self.pairs.partition_point(|pair| pair.open.start < at);
        let mut list = vec![];
        for pair in self.around(end) {
            let Some(close) = &pair.close else { continue };
            if pair.open.end <= at && at <= close.start {
                let whole = pair.open.start..close.end;
                list.extend([pair.open.end..close.start, whole.clone()]);
                list.extend(heads(text, whole));
            }
        }
        list
    }

    /// The innermost complete pair around this place.
    pub fn enclosing(&self, at: usize) -> Option<&Pair> {
        let end = self.pairs.partition_point(|pair| pair.open.start < at);
        self.around(end)
            .find(|pair| pair.close.as_ref().is_some_and(|close| close.end > at))
    }

    /// The pair before this number and all around it, from the inside out.
    fn around(&self, end: usize) -> impl Iterator<Item = &Pair> {
        let mut next = end.checked_sub(1);
        std::iter::from_fn(move || {
            let pair = &self.pairs[next?];
            next = pair.parent;
            Some(pair)
        })
    }

    /// Complete pairs that share a line with a range.
    pub fn within(&self, range: Range<usize>) -> Vec<&Pair> {
        let first = self.pairs.partition_point(|p| p.open.start < range.start);
        let last = self.pairs.partition_point(|p| p.open.start < range.end);
        let mut pairs: Vec<_> = self
            .around(first)
            .filter(|p| p.close.as_ref().is_some_and(|c| c.end > range.start))
            .collect();
        pairs.reverse();
        let inside = self.pairs[first..last].iter();
        pairs.extend(inside.filter(|pair| pair.close.is_some()));
        pairs
    }

    /// Whether a bracket after this place still needs an opening one.
    pub fn lacks_opening(&self, at: usize, text: &str, closing: &str) -> bool {
        let alone = |item: &&Bracket| item.alone && item.range.start >= at;
        let same = |item: &Bracket| text.get(item.range.clone()) == Some(closing);
        self.brackets.iter().filter(alone).any(same)
    }

    /// Follow an edit until the brackets are known again. Returns whether it
    /// ended one of them.
    pub fn edited(&mut self, from: usize, removed: usize, inserted: usize) -> bool {
        let moved = |range: &mut Range<usize>| {
            let is_after = range.start >= from + removed && range.end > from;
            if is_after {
                *range = range.start - removed + inserted..range.end - removed + inserted;
            }
            // An edit inside of a bracket ends it.
            is_after || range.end <= from
        };
        let count = self.brackets.len();
        self.brackets.retain_mut(|item| moved(&mut item.range));
        for pair in &mut self.pairs {
            let open = moved(&mut pair.open);
            let close = pair.close.as_mut().is_some_and(moved);
            if !open || !close {
                pair.close = None;
            }
        }
        self.brackets.len() < count
    }
}

#[cfg(test)]
mod tests;
