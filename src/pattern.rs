//! JavaScript regular expressions, as language configurations write them.
//! They rely on lookaround, which the regex crate leaves out by design. This
//! matcher backtracks on its own stack and gives up after a fixed number of
//! steps, so neither a long line nor a costly pattern can stall typing.
use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

const STEPS: usize = 1_000_000;
const CODE: usize = 20_000;
const DEPTH: usize = 100;
const MULTILINE: u8 = 1;
const DOT_ALL: u8 = 2;
const IGNORE_CASE: u8 = 4;
const UNICODE: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Class {
    Digit,
    Word,
    Space,
    /// A place in PROPERTIES.
    Property(usize),
}

/// The Unicode properties that language configurations name.
static PROPERTIES: LazyLock<Vec<(&[&str], regex::Regex)>> = LazyLock::new(|| {
    let names: [&'static [&'static str]; 10] = [
        &["Alphabetic", "Alpha"],
        &["L", "Letter"],
        &["Lu", "Uppercase_Letter"],
        &["Ll", "Lowercase_Letter"],
        &["Uppercase"],
        &["Lowercase"],
        &["N", "Number"],
        &["Nd", "Decimal_Number"],
        &["M", "Mark", "Combining_Mark"],
        &["Mn", "Nonspacing_Mark"],
    ];
    names
        .into_iter()
        .map(|names| {
            let property = regex::Regex::new(&format!("\\p{{{}}}", names[0]));
            (names, property.expect("a known Unicode property"))
        })
        .collect()
});

impl Class {
    fn has(self, unit: u32) -> bool {
        let c = char::from_u32(unit);
        match self {
            Self::Digit => (48..=57).contains(&unit),
            Self::Word => c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_'),
            Self::Space => {
                matches!(unit, 9..=13 | 32 | 0xa0 | 0x1680 | 0x2000..=0x200a | 0x2028 | 0x2029
                    | 0x202f | 0x205f | 0x3000 | 0xfeff)
            }
            Self::Property(index) => {
                c.is_some_and(|c| PROPERTIES[index].1.is_match(c.encode_utf8(&mut [0; 4])))
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Set {
    not: bool,
    ranges: Vec<(u32, u32)>,
    classes: Vec<(Class, bool)>,
}

impl Set {
    fn has(&self, unit: u32, ignore_case: bool) -> bool {
        let found = |unit| {
            self.ranges.iter().any(|&(a, b)| (a..=b).contains(&unit))
                || self.classes.iter().any(|&(c, not)| c.has(unit) != not)
        };
        let mut hit = found(unit);
        if ignore_case && !hit {
            hit = char::from_u32(unit).is_some_and(|c| {
                let same = |x: char| fold(x as u32) == fold(unit) && found(x as u32);
                c.to_lowercase().chain(c.to_uppercase()).any(same)
            });
        }
        hit != self.not
    }
}

/// The spelling that two units share when case is ignored.
fn fold(unit: u32) -> u32 {
    let Some(c) = char::from_u32(unit) else {
        return unit;
    };
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(up), None) if c.is_ascii() || !up.is_ascii() => up as u32,
        _ => unit,
    }
}

#[derive(Clone, Debug)]
enum Node {
    Empty,
    Unit(u32),
    Any,
    Set(Set),
    Start,
    End,
    Word(bool),
    Back(usize),
    Named(String),
    Group(Option<usize>, Box<Node>),
    Cat(Vec<Node>),
    Alt(Vec<Node>),
    Look {
        ahead: bool,
        not: bool,
        body: Box<Node>,
    },
    Repeat {
        body: Box<Node>,
        min: usize,
        max: Option<usize>,
        lazy: bool,
        groups: Range<usize>,
    },
}

struct Parser<'a> {
    units: &'a [u32],
    at: usize,
    groups: usize,
    names: HashMap<String, usize>,
    flags: u8,
    depth: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.units.get(self.at).copied().and_then(char::from_u32)
    }

    fn eat(&mut self, text: &str) -> bool {
        let matches = text
            .chars()
            .enumerate()
            .all(|(i, c)| self.units.get(self.at + i) == Some(&(c as u32)));
        if matches {
            self.at += text.chars().count();
        }
        matches
    }

    fn alternatives(&mut self) -> Option<Node> {
        self.depth += 1;
        if self.depth > DEPTH {
            return None;
        }
        let mut options = vec![self.sequence()?];
        while self.eat("|") {
            options.push(self.sequence()?);
        }
        self.depth -= 1;
        Some(if options.len() == 1 {
            options.pop()?
        } else {
            Node::Alt(options)
        })
    }

    fn sequence(&mut self) -> Option<Node> {
        let mut nodes = Vec::new();
        while self.at < self.units.len() && !matches!(self.peek(), Some('|' | ')')) {
            let first = self.groups;
            let node = self.atom()?;
            nodes.push(self.quantified(node, first)?);
        }
        Some(match nodes.len() {
            0 => Node::Empty,
            1 => nodes.pop()?,
            _ => Node::Cat(nodes),
        })
    }

    fn quantified(&mut self, node: Node, first: usize) -> Option<Node> {
        let (min, max) = match self.peek() {
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('?') => (0, Some(1)),
            Some('{') => match self.count() {
                Some(range) => range,
                None => return Some(node),
            },
            _ => return Some(node),
        };
        self.at += 1;
        if max.is_some_and(|max| max < min) {
            return None;
        }
        let lazy = self.eat("?");
        if matches!(self.peek(), Some('*' | '+' | '?')) {
            return None;
        }
        Some(Node::Repeat {
            body: Box::new(node),
            min,
            max,
            lazy,
            groups: first..self.groups,
        })
    }

    /// Read `{2}`, `{2,}` or `{2,3}` up to its closing brace. Anything else
    /// after a brace is ordinary text.
    fn count(&mut self) -> Option<(usize, Option<usize>)> {
        let start = self.at;
        self.at += 1;
        let result = (|| {
            let min = self.number()?;
            if self.peek() == Some('}') {
                return Some((min, Some(min)));
            }
            if !self.eat(",") {
                return None;
            }
            if self.peek() == Some('}') {
                return Some((min, None));
            }
            let max = self.number()?;
            (self.peek() == Some('}')).then_some((min, Some(max)))
        })();
        if result.is_none() {
            self.at = start;
        }
        result
    }

    fn number(&mut self) -> Option<usize> {
        let mut value = None;
        while let Some(digit) = self.peek().and_then(|c| c.to_digit(10)) {
            value = Some(value.unwrap_or(0usize).saturating_mul(10) + digit as usize);
            self.at += 1;
        }
        value
    }

    fn atom(&mut self) -> Option<Node> {
        let unit = self.units[self.at];
        self.at += 1;
        Some(match char::from_u32(unit) {
            Some('.') => Node::Any,
            Some('^') => Node::Start,
            Some('$') => Node::End,
            Some('(') => return self.group(),
            Some('[') => Node::Set(self.set()?),
            Some('\\') => return self.escape(),
            Some('*' | '+' | '?') => return None,
            _ => Node::Unit(unit),
        })
    }

    fn group(&mut self) -> Option<Node> {
        let node = if self.eat("?:") {
            Node::Group(None, Box::new(self.alternatives()?))
        } else if let Some((ahead, not)) = [
            ("?=", (true, false)),
            ("?!", (true, true)),
            ("?<=", (false, false)),
            ("?<!", (false, true)),
        ]
        .into_iter()
        .find_map(|(text, kind)| self.eat(text).then_some(kind))
        {
            Node::Look {
                ahead,
                not,
                body: Box::new(self.alternatives()?),
            }
        } else {
            let name = if self.eat("?<") {
                Some(self.name()?)
            } else if self.peek() == Some('?') {
                return None;
            } else {
                None
            };
            let index = self.groups;
            self.groups += 1;
            if let Some(name) = name
                && self.names.insert(name, index).is_some()
            {
                return None;
            }
            Node::Group(Some(index), Box::new(self.alternatives()?))
        };
        self.eat(")").then_some(node)
    }

    fn name(&mut self) -> Option<String> {
        let mut name = String::new();
        loop {
            let c = self.peek()?;
            self.at += 1;
            if c == '>' {
                return (!name.is_empty()).then_some(name);
            }
            name.push(c);
        }
    }

    fn escape(&mut self) -> Option<Node> {
        let c = self.peek();
        Some(match c {
            Some('b' | 'B') => {
                self.at += 1;
                Node::Word(c == Some('b'))
            }
            Some('k') if !self.names.is_empty() || self.flags & UNICODE != 0 => {
                self.at += 1;
                if !self.eat("<") {
                    return None;
                }
                Node::Named(self.name()?)
            }
            Some('1'..='9') => Node::Back(self.number()?.checked_sub(1)?),
            _ => match self.escaped()? {
                Ok(unit) => Node::Unit(unit),
                Err(class) => Node::Set(Set {
                    classes: vec![class],
                    ..Set::default()
                }),
            },
        })
    }

    /// One escaped character, or a class such as `\d`.
    fn escaped(&mut self) -> Option<Result<u32, (Class, bool)>> {
        let unit = *self.units.get(self.at)?;
        self.at += 1;
        let hex = |units: &[u32]| {
            units.iter().try_fold(0u32, |value, &unit| {
                Some(value * 16 + char::from_u32(unit)?.to_digit(16)?)
            })
        };
        Some(Ok(match char::from_u32(unit) {
            Some('d') => return Some(Err((Class::Digit, false))),
            Some('D') => return Some(Err((Class::Digit, true))),
            Some('w') => return Some(Err((Class::Word, false))),
            Some('W') => return Some(Err((Class::Word, true))),
            Some('s') => return Some(Err((Class::Space, false))),
            Some('S') => return Some(Err((Class::Space, true))),
            Some(c @ ('p' | 'P')) if self.flags & UNICODE != 0 => {
                if !self.eat("{") {
                    return None;
                }
                let end = self.at + self.units[self.at..].iter().position(|&u| u == 125)?;
                let name = self.units[self.at..end]
                    .iter()
                    .filter_map(|&u| char::from_u32(u))
                    .collect::<String>();
                self.at = end + 1;
                let index = PROPERTIES
                    .iter()
                    .position(|(names, _)| names.contains(&name.as_str()))?;
                return Some(Err((Class::Property(index), c == 'P')));
            }
            Some('t') => 9,
            Some('n') => 10,
            Some('v') => 11,
            Some('f') => 12,
            Some('r') => 13,
            Some('0') if !self.peek().is_some_and(|c| c.is_ascii_digit()) => 0,
            Some('x') => match self.units.get(self.at..self.at + 2).and_then(hex) {
                Some(value) => {
                    self.at += 2;
                    value
                }
                None => unit,
            },
            Some('u') => {
                if self.flags & UNICODE != 0 && self.peek() == Some('{') {
                    let end = self.at + self.units[self.at..].iter().position(|&u| u == 125)?;
                    let value = hex(&self.units[self.at + 1..end])?;
                    self.at = end + 1;
                    value
                } else {
                    match self.units.get(self.at..self.at + 4).and_then(hex) {
                        Some(value) => {
                            self.at += 4;
                            value
                        }
                        None => unit,
                    }
                }
            }
            _ => unit,
        }))
    }

    fn set(&mut self) -> Option<Set> {
        let mut set = Set {
            not: self.eat("^"),
            ..Set::default()
        };
        loop {
            if self.eat("]") {
                return Some(set);
            }
            let first = self.member()?;
            let ranged =
                self.peek() == Some('-') && self.units.get(self.at + 1).is_some_and(|&u| u != 93);
            if !ranged {
                match first {
                    Ok(unit) => set.ranges.push((unit, unit)),
                    Err(class) => set.classes.push(class),
                }
                continue;
            }
            self.at += 1;
            match (first, self.member()?) {
                (Ok(a), Ok(b)) if a <= b => set.ranges.push((a, b)),
                (Ok(_), Ok(_)) => return None,
                (a, b) => {
                    set.ranges.push((45, 45));
                    for item in [a, b] {
                        match item {
                            Ok(unit) => set.ranges.push((unit, unit)),
                            Err(class) => set.classes.push(class),
                        }
                    }
                }
            }
        }
    }

    fn member(&mut self) -> Option<Result<u32, (Class, bool)>> {
        let unit = *self.units.get(self.at)?;
        self.at += 1;
        if unit != '\\' as u32 {
            return Some(Ok(unit));
        }
        if self.eat("b") {
            return Some(Ok(8));
        }
        self.escaped()
    }
}

#[derive(Debug)]
enum Op {
    Unit(u32),
    Any,
    Set(Set),
    Start,
    End,
    Word(bool),
    Back(usize),
    /// Continue at the first place, and at the second if that fails.
    Split(usize, usize),
    Jump(usize),
    Save(usize),
    /// Forget the groups of an earlier round of a loop.
    Clear(Range<usize>),
    Enter(usize),
    /// Another round of a loop has to consume something.
    Progress(usize),
    /// The body follows and ends just before the given place.
    Look {
        ahead: bool,
        not: bool,
        end: usize,
        most: Option<usize>,
    },
    Match,
}

/// The most characters that a part of a pattern can take, if there is a limit.
fn longest(node: &Node) -> Option<usize> {
    match node {
        Node::Unit(_) | Node::Any | Node::Set(_) => Some(1),
        Node::Empty | Node::Start | Node::End | Node::Word(_) | Node::Look { .. } => Some(0),
        Node::Back(_) | Node::Named(_) => None,
        Node::Group(_, body) => longest(body),
        Node::Cat(parts) => {
            (parts.iter()).try_fold(0_usize, |sum, part| sum.checked_add(longest(part)?))
        }
        Node::Alt(parts) => {
            (parts.iter()).try_fold(0, |most: usize, part| Some(most.max(longest(part)?)))
        }
        Node::Repeat { body, max, .. } => longest(body)?.checked_mul((*max)?),
    }
}

struct Compiler {
    code: Vec<Op>,
    names: HashMap<String, usize>,
    groups: usize,
    loops: usize,
}

impl Compiler {
    fn push(&mut self, op: Op) -> Option<usize> {
        self.code.push(op);
        (self.code.len() <= CODE).then_some(self.code.len() - 1)
    }

    fn node(&mut self, node: &Node) -> Option<()> {
        match node {
            Node::Empty => {}
            Node::Unit(unit) => drop(self.push(Op::Unit(*unit))?),
            Node::Any => drop(self.push(Op::Any)?),
            Node::Set(set) => drop(self.push(Op::Set(set.clone()))?),
            Node::Start => drop(self.push(Op::Start)?),
            Node::End => drop(self.push(Op::End)?),
            Node::Word(edge) => drop(self.push(Op::Word(*edge))?),
            Node::Back(group) if *group < self.groups => drop(self.push(Op::Back(*group))?),
            Node::Back(_) => return None,
            Node::Named(name) => {
                let group = *self.names.get(name)?;
                self.push(Op::Back(group))?;
            }
            Node::Group(None, body) => self.node(body)?,
            Node::Group(Some(group), body) => {
                self.push(Op::Save(group * 2))?;
                self.node(body)?;
                self.push(Op::Save(group * 2 + 1))?;
            }
            Node::Cat(nodes) => {
                for node in nodes {
                    self.node(node)?;
                }
            }
            Node::Alt(nodes) => {
                let mut ends = Vec::new();
                for (i, node) in nodes.iter().enumerate() {
                    let last = i + 1 == nodes.len();
                    let split = if last {
                        None
                    } else {
                        Some(self.push(Op::Split(0, 0))?)
                    };
                    self.node(node)?;
                    if let Some(split) = split {
                        ends.push(self.push(Op::Jump(0))?);
                        self.code[split] = Op::Split(split + 1, self.code.len());
                    }
                }
                for end in ends {
                    self.code[end] = Op::Jump(self.code.len());
                }
            }
            Node::Look { ahead, not, body } => {
                let look = self.push(Op::Match)?;
                self.node(body)?;
                self.push(Op::Match)?;
                self.code[look] = Op::Look {
                    ahead: *ahead,
                    not: *not,
                    end: self.code.len(),
                    most: longest(body),
                };
            }
            Node::Repeat {
                body,
                min,
                max,
                lazy,
                groups,
            } => {
                for _ in 0..*min {
                    self.round(body, groups)?;
                }
                let mut splits = Vec::new();
                for _ in 0..max.map_or(1, |max| max - min) {
                    let slot = self.loops;
                    self.loops += 1;
                    splits.push(self.push(Op::Split(0, 0))?);
                    self.push(Op::Enter(slot))?;
                    self.round(body, groups)?;
                    self.push(Op::Progress(slot))?;
                }
                if max.is_none() {
                    self.push(Op::Jump(splits[0]))?;
                }
                let end = self.code.len();
                for split in splits {
                    self.code[split] = if *lazy {
                        Op::Split(end, split + 1)
                    } else {
                        Op::Split(split + 1, end)
                    };
                }
            }
        }
        Some(())
    }

    fn round(&mut self, body: &Node, groups: &Range<usize>) -> Option<()> {
        if !groups.is_empty() {
            self.push(Op::Clear(groups.clone()))?;
        }
        self.node(body)
    }
}

enum Undo {
    Branch(usize, usize),
    Group(usize, usize),
    Loop(usize, usize),
    Groups(Vec<usize>),
}

struct Run<'a> {
    text: &'a [u32],
    groups: Vec<usize>,
    loops: Vec<usize>,
    steps: usize,
}

const UNSET: usize = usize::MAX;

/// A match, and where some of its groups are, in bytes.
#[derive(Debug, PartialEq)]
pub struct Found {
    pub range: Range<usize>,
    pub groups: Vec<Option<Range<usize>>>,
}

#[derive(Debug)]
pub struct Pattern {
    code: Vec<Op>,
    names: HashMap<String, usize>,
    groups: usize,
    loops: usize,
    flags: u8,
}

impl Pattern {
    /// None for a pattern that this matcher, or JavaScript, does not support.
    pub fn new(source: &str, flags: &str) -> Option<Self> {
        let mut bits = 0;
        for flag in flags.chars() {
            bits |= match flag {
                'i' => IGNORE_CASE,
                'm' => MULTILINE,
                's' => DOT_ALL,
                'u' => UNICODE,
                // These change where a search starts or what it reports.
                'd' | 'g' | 'y' => 0,
                _ => return None,
            };
        }
        let units = units(source, bits);
        let mut parser = Parser {
            units: &units,
            at: 0,
            groups: 0,
            names: HashMap::new(),
            flags: bits,
            depth: 0,
        };
        let node = parser.alternatives()?;
        if parser.at != units.len() {
            return None;
        }
        let mut compiler = Compiler {
            code: Vec::new(),
            names: parser.names,
            groups: parser.groups,
            loops: 0,
        };
        compiler.node(&node)?;
        compiler.push(Op::Match)?;
        Some(Self {
            code: compiler.code,
            names: compiler.names,
            groups: compiler.groups * 2,
            loops: compiler.loops,
            flags: bits,
        })
    }

    pub fn test(&self, text: &str) -> bool {
        self.find(&mut self.start(&units(text, self.flags)), 0)
            .is_some()
    }

    /// Whether the first match is all of a text.
    pub fn covers(&self, text: &str) -> bool {
        let units = units(text, self.flags);
        self.find(&mut self.start(&units), 0) == Some(0..units.len())
    }

    fn start<'a>(&self, text: &'a [u32]) -> Run<'a> {
        Run {
            text,
            groups: vec![UNSET; self.groups],
            loops: vec![UNSET; self.loops],
            steps: STEPS,
        }
    }

    /// The first match that starts at or after a position.
    fn find(&self, run: &mut Run, from: usize) -> Option<Range<usize>> {
        let anchored = matches!(self.code[0], Op::Start) && self.flags & MULTILINE == 0;
        let last = if anchored { 0 } else { run.text.len() };
        (from..=last).find_map(|at| {
            run.groups.fill(UNSET);
            Some(at..self.run(run, 0, at, None)?)
        })
    }

    /// Read a text for `Matches::at`. The pattern needs the flag `u`.
    pub fn matches(&self, text: &str) -> Matches<'_> {
        let ends = std::iter::once(text.len());
        Matches {
            pattern: self,
            units: units(text, self.flags | UNICODE),
            starts: (text.char_indices().map(|(at, _)| at).chain(ends)).collect(),
            gave_up: Cell::new(false),
        }
    }

    /// The matches in a text, with the places of the groups that have these
    /// names.
    pub fn search<'a>(
        &'a self,
        text: &'a str,
        groups: &'a [&str],
    ) -> impl Iterator<Item = Found> + 'a {
        let units = units(text, self.flags);
        // Where each unit starts, once somebody has to know.
        let mut starts: Option<Vec<usize>> = None;
        let mut from = 0;
        // All matches share the steps that a costly pattern may take.
        let mut steps = STEPS;
        std::iter::from_fn(move || {
            let mut run = self.start(&units);
            run.steps = steps;
            let range = self.find(&mut run, from)?;
            steps = run.steps;
            from = range.end + usize::from(range.is_empty());
            let starts = starts.get_or_insert_with(|| self.starts(text));
            let place = |range: Range<usize>| starts[range.start]..starts[range.end];
            let groups = groups.iter().map(|name| {
                let group = self.names.get(*name)? * 2;
                let (start, end) = (run.groups[group], run.groups[group + 1]);
                (start != UNSET && end != UNSET).then(|| place(start..end))
            });
            Some(Found {
                groups: groups.collect(),
                range: place(range),
            })
        })
    }

    /// The byte at which each unit starts.
    fn starts(&self, text: &str) -> Vec<usize> {
        let count = |c: char| match self.flags & UNICODE {
            0 => c.len_utf16(),
            _ => 1,
        };
        text.char_indices()
            .flat_map(|(at, c)| std::iter::repeat_n(at, count(c)))
            .chain([text.len()])
            .collect()
    }

    /// Every word of a line, in UTF-16 units.
    pub fn words(&self, line: &str) -> Vec<Range<usize>> {
        let units = units(line, self.flags);
        let columns = self.columns(&units);
        let mut run = self.start(&units);
        let mut words = Vec::new();
        let mut from = 0;
        while let Some(word) = self.find(&mut run, from) {
            from = word.end.max(word.start + 1);
            if !word.is_empty() {
                words.push(columns(word.start)..columns(word.end));
            }
        }
        words
    }

    /// The word at a column of a line, both in UTF-16 units. A column right
    /// before or after a word belongs to it.
    pub fn word_at(&self, line: &str, column: usize) -> Option<Range<usize>> {
        // As in Code OSS, look only around the column of a very long line and
        // search from a growing distance before it. Where a search starts can
        // decide which of two overlapping words wins.
        const LONG: usize = 1000;
        const WINDOW: usize = 15;
        let all: Vec<u16> = line.encode_utf16().collect();
        let cut = if all.len() > LONG {
            column.saturating_sub(LONG / 2)
        } else {
            0
        };
        let end = if all.len() > LONG {
            all.len().min(column + LONG / 2)
        } else {
            all.len()
        };
        let near = String::from_utf16_lossy(all.get(cut..end)?);
        let units = units(&near, self.flags);
        let columns = self.columns(&units);
        let at = (0..units.len())
            .find(|&at| columns(at) >= column - cut)
            .unwrap_or(units.len());
        let mut run = self.start(&units);
        let mut found = None;
        let mut searched = None;
        for round in 1.. {
            let from = at.saturating_sub(WINDOW * round);
            let next = self.around(&mut run, from, at, searched);
            if next.is_none() && found.is_some() {
                break;
            }
            found = next;
            if from == 0 {
                break;
            }
            searched = Some(from);
        }
        let word = found?;
        Some(columns(word.start) + cut..columns(word.end) + cut)
    }

    fn around(
        &self,
        run: &mut Run,
        mut from: usize,
        at: usize,
        searched: Option<usize>,
    ) -> Option<Range<usize>> {
        while let Some(word) = self.find(run, from) {
            if word.start <= at && word.end >= at {
                return Some(word);
            }
            if word.start > at || searched.is_some_and(|searched| word.start > searched) {
                return None;
            }
            from = word.end.max(word.start + 1);
        }
        None
    }

    /// Where each unit starts, counted in UTF-16 units.
    fn columns(&self, units: &[u32]) -> impl Fn(usize) -> usize + use<> {
        let mut starts = Vec::new();
        if self.flags & UNICODE != 0 && units.iter().any(|&unit| unit > 0xffff) {
            let mut at = 0;
            for &unit in units {
                starts.push(at);
                at += if unit > 0xffff { 2 } else { 1 };
            }
            starts.push(at);
        }
        move |at| starts.get(at).copied().unwrap_or(at)
    }

    /// Where a match that starts here ends.
    fn run(
        &self,
        run: &mut Run,
        mut pc: usize,
        mut at: usize,
        stop: Option<usize>,
    ) -> Option<usize> {
        let mut undo = Vec::new();
        let ignore_case = self.flags & IGNORE_CASE != 0;
        let multiline = self.flags & MULTILINE != 0;
        let newline = |unit: u32| matches!(unit, 10 | 13 | 0x2028 | 0x2029);
        loop {
            if run.steps == 0 {
                return None;
            }
            run.steps -= 1;
            let text = run.text;
            let here = text.get(at).copied();
            let one = |hit: bool| hit.then_some((pc + 1, at + 1));
            let stay = |hit: bool| hit.then_some((pc + 1, at));
            let next = match &self.code[pc] {
                Op::Unit(unit) => {
                    one(here.is_some_and(|c| c == *unit || ignore_case && fold(c) == fold(*unit)))
                }
                Op::Any => one(here.is_some_and(|c| self.flags & DOT_ALL != 0 || !newline(c))),
                Op::Set(set) => one(here.is_some_and(|c| set.has(c, ignore_case))),
                Op::Start => stay(at == 0 || multiline && newline(text[at - 1])),
                Op::End => stay(here.is_none_or(|c| multiline && newline(c))),
                Op::Word(edge) => {
                    let word = |unit: Option<u32>| unit.is_some_and(|c| Class::Word.has(c));
                    let before = at.checked_sub(1).map(|i| text[i]);
                    stay((word(before) != word(here)) == *edge)
                }
                Op::Back(group) => {
                    let (from, to) = (run.groups[group * 2], run.groups[group * 2 + 1]);
                    if from == UNSET || to == UNSET {
                        stay(true)
                    } else {
                        let length = to - from;
                        let same = text.get(at..at + length).is_some_and(|found| {
                            found
                                .iter()
                                .zip(&text[from..to])
                                .all(|(a, b)| a == b || ignore_case && fold(*a) == fold(*b))
                        });
                        same.then_some((pc + 1, at + length))
                    }
                }
                Op::Split(first, second) => {
                    undo.push(Undo::Branch(*second, at));
                    Some((*first, at))
                }
                Op::Jump(to) => Some((*to, at)),
                Op::Save(slot) => {
                    undo.push(Undo::Group(*slot, run.groups[*slot]));
                    run.groups[*slot] = at;
                    stay(true)
                }
                Op::Clear(groups) => {
                    #[allow(clippy::needless_range_loop, reason = "the undo stack keeps the slot")]
                    for slot in groups.start * 2..groups.end * 2 {
                        if run.groups[slot] != UNSET {
                            undo.push(Undo::Group(slot, run.groups[slot]));
                            run.groups[slot] = UNSET;
                        }
                    }
                    stay(true)
                }
                Op::Enter(slot) => {
                    undo.push(Undo::Loop(*slot, run.loops[*slot]));
                    run.loops[*slot] = at;
                    stay(true)
                }
                Op::Progress(slot) => stay(run.loops[*slot] != at),
                Op::Look {
                    ahead,
                    not,
                    end,
                    most,
                } => {
                    let groups = run.groups.clone();
                    let found = if *ahead {
                        self.run(run, pc + 1, at, None).is_some()
                    } else {
                        (at.saturating_sub(most.unwrap_or(at))..=at)
                            .rev()
                            .any(|from| self.run(run, pc + 1, from, Some(at)).is_some())
                    };
                    if found && !not {
                        undo.push(Undo::Groups(groups));
                    } else {
                        run.groups = groups;
                    }
                    (found != *not).then_some((*end, at))
                }
                Op::Match => {
                    if stop.is_none_or(|stop| stop == at) {
                        return Some(at);
                    }
                    None
                }
            };
            (pc, at) = match next {
                Some(next) => next,
                None => loop {
                    match undo.pop() {
                        Some(Undo::Branch(pc, at)) => break (pc, at),
                        Some(Undo::Group(slot, value)) => run.groups[slot] = value,
                        Some(Undo::Loop(slot, value)) => run.loops[slot] = value,
                        Some(Undo::Groups(groups)) => run.groups = groups,
                        None => return None,
                    }
                },
            };
        }
    }
}

/// A text to look for matches and their groups in.
pub struct Matches<'a> {
    pattern: &'a Pattern,
    units: Vec<u32>,
    starts: Vec<usize>,
    gave_up: Cell<bool>,
}

impl Matches<'_> {
    /// The first match from a byte on, followed by its groups.
    pub fn at(&self, from: usize) -> Option<Vec<Option<Range<usize>>>> {
        let from = self.starts.partition_point(|&start| start < from);
        let mut run = self.pattern.start(&self.units);
        // Every place takes a few steps, so a long text needs more of them.
        run.steps = STEPS.max(self.units.len().saturating_mul(100));
        let hit = self.pattern.find(&mut run, from);
        self.gave_up.set(self.gave_up.get() || run.steps == 0);
        let hit = hit?;
        let bytes = |range: &Range<usize>| self.starts[range.start]..self.starts[range.end];
        let groups = run.groups.as_chunks().0.iter().map(|&[start, end]| {
            let is_set = start != UNSET && end != UNSET;
            is_set.then(|| bytes(&(start..end)))
        });
        Some(std::iter::once(Some(bytes(&hit))).chain(groups).collect())
    }

    /// Whether the pattern took too many steps, so that matches can be missing.
    pub fn gave_up(&self) -> bool {
        self.gave_up.get()
    }
}

/// JavaScript counts UTF-16 units unless a pattern asks for characters.
fn units(text: &str, flags: u8) -> Vec<u32> {
    if flags & UNICODE != 0 {
        text.chars().map(|c| c as u32).collect()
    } else {
        text.encode_utf16().map(u32::from).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[test]
    fn answers_match_javascript_for_every_bundled_language_pattern() {
        // Written by host/language-rules.mjs with Node's own RegExp.
        let cases: Value = serde_json::from_str(include_str!("pattern/cases.json")).unwrap();
        let samples = cases["samples"].as_array().unwrap();
        let mut wrong = Vec::new();
        for case in cases["patterns"].as_array().unwrap() {
            let (source, flags) = match &case[0] {
                Value::Array(parts) => (parts[0].as_str().unwrap(), parts[1].as_str().unwrap()),
                source => (source.as_str().unwrap(), ""),
            };
            let Some(pattern) = Pattern::new(source, flags) else {
                wrong.push(format!("unsupported {source}"));
                continue;
            };
            for (text, expected) in samples.iter().zip(case[1].as_str().unwrap().chars()) {
                let text = text.as_str().unwrap();
                if pattern.test(text) != (expected == '1') {
                    wrong.push(format!("{source} on {text:?} should be {expected}"));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn words_are_those_javascript_finds() {
        let cases: Value = serde_json::from_str(include_str!("pattern/cases.json")).unwrap();
        let lines: Vec<String> = serde_json::from_value(cases["lines"].clone()).unwrap();
        for case in cases["words"].as_array().unwrap() {
            let (source, flags) = match &case[0] {
                Value::Array(parts) => (parts[0].as_str().unwrap(), parts[1].as_str().unwrap()),
                source => (source.as_str().unwrap(), ""),
            };
            let pattern = Pattern::new(source, flags).expect(source);
            for (line, expected) in lines.iter().zip(case[1].as_array().unwrap()) {
                let found: Vec<_> = pattern
                    .words(line)
                    .iter()
                    .flat_map(|w| [w.start, w.end])
                    .collect();
                assert_eq!(
                    &serde_json::to_value(found).unwrap(),
                    expected,
                    "{source} on {line:?}"
                );
            }
        }
    }

    #[test]
    fn a_word_includes_the_columns_at_both_of_its_ends() {
        let word = Pattern::new("(-?\\d*\\.\\d\\w*)|([^\\-.\\s]+)", "").unwrap();
        let at = |line: &str, column| word.word_at(line, column).map(|w| (w.start, w.end));
        assert_eq!(at("one two", 0), Some((0, 3)));
        assert_eq!(at("one two", 3), Some((0, 3)));
        assert_eq!(at("one two", 4), Some((4, 7)));
        assert_eq!(at("one  two", 4), None);
        assert_eq!(at("", 0), None);
        assert_eq!(at("x -1.5e3.", 6), Some((2, 8)));
        // A word longer than one search window is found whole.
        let long = "a".repeat(80);
        assert_eq!(at(&format!("b {long} c"), 60), Some((2, 82)));
        let line = format!("{} here {}", "x ".repeat(2000), "y ".repeat(2000));
        assert_eq!(at(&line, 4003), Some((4001, 4005)));
        let letters = Pattern::new("\\p{L}+", "u").unwrap();
        assert_eq!(letters.word_at("😀 é日", 4), Some(3..5));
        assert_eq!(word.word_at("😀 é日", 1), Some(0..2));
    }

    #[test]
    fn matches_tell_where_their_named_groups_are() {
        let pattern = Pattern::new(r"(?<a>é)?(?<b>\w+)", "").unwrap();
        let found = |a: Option<Range<usize>>, b: Range<usize>, range| Found {
            range,
            groups: vec![Some(b), a, None],
        };
        let all: Vec<_> = pattern.search("éx 😀y", &["b", "a", "c"]).collect();
        assert_eq!(
            all,
            [found(Some(0..2), 2..3, 0..3), found(None, 8..9, 8..9)]
        );
        let empty = Pattern::new("$", "m").unwrap();
        assert_eq!(empty.search("a\nb", &[]).count(), 2);
    }

    #[test]
    fn invalid_and_unsupported_patterns_are_refused() {
        for source in [
            "(",
            ")",
            "a)",
            "[a",
            "*a",
            "a**",
            "(?i:a)",
            "a{2,1}",
            "[b-a]",
            "\\",
            "(?<a>x)(?<a>y)",
        ] {
            assert!(Pattern::new(source, "").is_none(), "{source}");
        }
        assert!(Pattern::new("a", "v").is_none());
        assert!(Pattern::new("\\p{Script=Greek}", "u").is_none());
        assert!(Pattern::new(&"(".repeat(5000), "").is_none());
        assert!(Pattern::new("(?:a{500}){500}", "").is_none());
    }

    #[test]
    fn costly_patterns_and_long_lines_end_quickly() {
        let started = std::time::Instant::now();
        assert!(
            !Pattern::new("^(a+)+$", "")
                .unwrap()
                .test(&("a".repeat(5000) + "!"))
        );
        let line = format!("{}{{", "x ".repeat(20_000));
        assert!(Pattern::new("\\{$", "").unwrap().test(&line));
        assert!(Pattern::new("^.*\\{$", "").unwrap().test(&line));
        assert!(started.elapsed().as_secs() < 5);
    }
}
