//! Compares typed letters with the name of a suggestion. This follows
//! `fuzzyScore` of Code - OSS, so suggestions come in the same order.

const MOST: usize = 128;

/// A text with its lower-case letters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Word {
    chars: Vec<char>,
    low: Vec<char>,
}

impl Word {
    pub fn new(text: &str) -> Self {
        text.chars().collect()
    }

    pub fn len(&self) -> usize {
        self.chars.len()
    }

    /// How many blanks are at the start.
    pub fn blanks(&self) -> usize {
        self.chars
            .iter()
            .take_while(|c| **c == ' ' || **c == '\t')
            .count()
    }

    pub fn same(&self, other: &Self) -> bool {
        self.low == other.low
    }

    fn upper(&self, at: usize) -> bool {
        self.chars[at] != self.low[at]
    }

    fn separates(&self, at: usize) -> bool {
        self.low.get(at).is_some_and(|c| separator(*c))
    }

    fn blank(&self, at: usize) -> bool {
        matches!(self.low.get(at), Some(' ' | '\t'))
    }

    /// The same letters with two neighbors in the other order.
    fn swapped(&self, at: usize) -> Option<Self> {
        if self.chars.get(at)? == self.chars.get(at + 1)? {
            return None;
        }
        let mut word = self.clone();
        word.chars.swap(at, at + 1);
        word.low.swap(at, at + 1);
        Some(word)
    }
}

impl FromIterator<char> for Word {
    fn from_iter<T: IntoIterator<Item = char>>(chars: T) -> Self {
        let chars: Vec<_> = chars.into_iter().collect();
        let low = chars
            .iter()
            .map(|c| c.to_lowercase().next().unwrap_or(*c))
            .collect();
        Self { chars, low }
    }
}

fn separator(c: char) -> bool {
    matches!(
        c,
        '_' | '-'
            | '.'
            | ' '
            | '/'
            | '\\'
            | '\''
            | '"'
            | ':'
            | '$'
            | '<'
            | '>'
            | '('
            | ')'
            | '['
            | ']'
            | '{'
            | '}'
    ) || is_emoji(c)
}

/// Most of the emoji, as in VS Code.
pub(in crate::workbench) fn is_emoji(c: char) -> bool {
    matches!(
        u32::from(c),
        0x1F1E6..=0x1F1FF
            | 8986
            | 8987
            | 9200
            | 9203
            | 9728..=10175
            | 11088
            | 11093
            | 127744..=128591
            | 128640..=128764
            | 128992..=129008
            | 129280..=129535
            | 129648..=129782
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    pub value: i32,
    /// The letters that match, counted in characters.
    pub places: Vec<usize>,
}

impl Default for Score {
    /// Nothing was compared.
    fn default() -> Self {
        Self {
            value: -100,
            places: vec![],
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Arrow {
    Diagonal,
    Left,
    LeftLeft,
}

const SIDE: usize = MOST + 1;

pub struct Scorer {
    first: [usize; MOST],
    last: [usize; MOST],
    /// The length of a match without gaps.
    run: Vec<i32>,
    table: Vec<i32>,
    arrows: Vec<Arrow>,
    /// Also accept a first letter in the middle of a word.
    pub weak: bool,
    /// Try letters in another order as well.
    pub graceful: bool,
    /// Where the name starts in each word. Places count from there.
    pub start: usize,
}

impl Scorer {
    pub fn new(weak: bool, graceful: bool) -> Self {
        Self {
            first: [0; MOST],
            last: [0; MOST],
            run: vec![0; SIDE * SIDE],
            table: vec![0; SIDE * SIDE],
            arrows: vec![Arrow::Diagonal; SIDE * SIDE],
            weak,
            graceful,
            start: 0,
        }
    }

    /// Compare `typed` from the character `from` on.
    pub fn score(&mut self, typed: &Word, from: usize, word: &Word) -> Option<Score> {
        let mut best = self.plain(typed, from, word, self.weak);
        if self.graceful && typed.len() >= 3 {
            for at in from + 1..7.min(typed.len() - 1) {
                let Some(other) = typed.swapped(at) else {
                    continue;
                };
                if let Some(mut score) = self.plain(&other, from, word, self.weak) {
                    score.value -= 3;
                    if best.as_ref().is_none_or(|best| score.value > best.value) {
                        best = Some(score);
                    }
                }
            }
        }
        best
    }

    /// The best letters to mark, also when only the end of `typed` fits.
    pub fn any(&mut self, typed: &Word, from: usize, word: &Word) -> Vec<usize> {
        (from..13.min(typed.len()))
            .find_map(|from| self.plain(typed, from, word, true))
            .map(|score| score.places)
            .unwrap_or_default()
    }

    fn plain(&mut self, typed: &Word, from: usize, word: &Word, weak: bool) -> Option<Score> {
        let count = typed.len().min(MOST);
        let start = self.start;
        let end = word.len().min(MOST);
        let length = end.saturating_sub(start);
        if from >= count || length == 0 || count - from > length {
            return None;
        }
        let mut next = from;
        for (at, low) in word.low.iter().enumerate().take(end).skip(start) {
            if next < count && typed.low[next] == *low {
                self.first[next] = at;
                next += 1;
            }
        }
        if next < count {
            return None;
        }
        for at in (start..end).rev() {
            if next > from && typed.low[next - 1] == word.low[at] {
                next -= 1;
                self.last[next] = at;
            }
        }
        let cell = |row: usize, column: usize| row * SIDE + column;
        let mut strong = false;
        for letter in from..count {
            let row = letter - from + 1;
            let (first, last) = (self.first[letter], self.last[letter]);
            let next = match letter + 1 < count {
                true => self.last[letter + 1],
                false => end,
            };
            for at in first..next {
                let column = at - start + 1;
                let here = cell(row, column);
                let before = cell(row - 1, column - 1);
                let diagonal = (at <= last)
                    .then(|| {
                        let new = self.run[before] == 0;
                        let spot = Spot { at, start, end };
                        rate(typed, letter, from, word, spot, new, &mut strong)
                    })
                    .flatten()
                    .map(|score| score + self.table[before]);
                let gap = |ix: usize, run: &[i32]| if run[ix] > 0 { -5 } else { 0 };
                let left = (at > first).then(|| self.table[here - 1] + gap(here - 1, &self.run));
                let left_left = (at > first + 1 && self.run[here - 1] > 0)
                    .then(|| self.table[here - 2] + gap(here - 2, &self.run));
                // The earlier place in the word wins.
                let (value, arrow) = match (left_left, left, diagonal) {
                    (Some(two), one, both)
                        if one.is_none_or(|v| two >= v) && both.is_none_or(|v| two >= v) =>
                    {
                        (two, Arrow::LeftLeft)
                    }
                    (_, Some(one), both) if both.is_none_or(|v| one >= v) => (one, Arrow::Left),
                    (_, _, Some(value)) => (value, Arrow::Diagonal),
                    // The first place always matches.
                    _ => return None,
                };
                self.table[here] = value;
                self.arrows[here] = arrow;
                self.run[here] = match arrow {
                    Arrow::Diagonal => self.run[before] + 1,
                    _ => 0,
                };
            }
        }
        if !strong && !weak {
            return None;
        }
        let mut row = count - from;
        let mut column = length;
        let mut value = self.table[cell(row, column)];
        let mut places = vec![];
        let mut backwards = 0;
        let mut most = 0;
        while row >= 1 {
            let mut at = column;
            while at >= 1 {
                at -= match self.arrows[cell(row, at)] {
                    Arrow::LeftLeft => 2,
                    Arrow::Left => 1,
                    Arrow::Diagonal => break,
                };
            }
            // A longer match without gaps is better than an early one.
            if backwards > 1
                && typed.low[from + row - 1] == word.low[start + column - 1]
                && !word.upper(start + at - 1)
                && backwards + 1 > self.run[cell(row, at)]
            {
                at = column;
            }
            backwards = if at == column { backwards + 1 } else { 1 };
            if most == 0 {
                most = at;
            }
            row -= 1;
            column = at - 1;
            places.push(column);
        }
        places.reverse();
        if length == count {
            value += 2;
        }
        // Skipped letters cost one each.
        value -= most as i32 - count as i32;
        Some(Score { value, places })
    }
}

/// A letter of a word, and the part of the word that counts.
struct Spot {
    at: usize,
    start: usize,
    end: usize,
}

fn rate(
    typed: &Word,
    letter: usize,
    from: usize,
    word: &Word,
    Spot { at, start, end }: Spot,
    new: bool,
    strong: &mut bool,
) -> Option<i32> {
    if typed.low[letter] != word.low[at] {
        return None;
    }
    let same = typed.chars[letter] == word.chars[at];
    let after = at > 0 && (word.separates(at - 1) || word.blank(at - 1));
    let mut score = 1;
    let mut gap = false;
    if at == letter - from {
        score = if same { 7 } else { 5 };
    } else if word.upper(at) && (at == 0 || !word.upper(at - 1)) {
        score = if same { 7 } else { 5 };
        gap = true;
    } else if word.separates(at) && (at == 0 || !word.separates(at - 1)) {
        score = 5;
    } else if after {
        score = 5;
        gap = true;
    }
    let first = letter == from;
    if score > 1 && first {
        *strong = true;
    }
    gap |= word.upper(at) || after;
    if first {
        if at > start {
            score -= if gap { 3 } else { 5 };
        }
    } else if new {
        score += if gap { 2 } else { 0 };
    } else {
        score += if gap { 0 } else { 1 };
    }
    if at + 1 == end {
        score -= if gap { 3 } else { 5 };
    }
    Some(score)
}
