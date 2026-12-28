//! Find lines in a text, with the lines around them.
use super::matcher::{Groups, Haystack, Matcher, spans_lines};
use super::options::Options;
use std::ops::Range;

/// A match in a text, and what comes in its place.
pub struct Found {
    pub range: Range<usize>,
    pub replaced: Option<Vec<u8>>,
}

/// One or more lines that belong together, and the matches in them.
pub struct Block {
    pub lines: Range<usize>,
    pub number: u64,
    pub found: Vec<Found>,
    /// A match can have several lines.
    pub spans: bool,
}

/// What wants to know about the lines.
pub trait Sink {
    /// Whether the search goes on.
    fn matched(&mut self, text: &[u8], block: &Block) -> bool;
    /// A line near a match. The answer is the same.
    fn near(&mut self, text: &[u8], line: Range<usize>, number: u64) -> bool;
    /// Some lines are left out.
    fn gap(&mut self);
}

pub fn find_byte(byte: u8, text: &[u8]) -> Option<usize> {
    // Blocks of a fixed size let the compiler compare many bytes at once.
    let mut start = 0;
    for chunk in text.chunks(64) {
        if chunk.iter().fold(false, |any, &own| any | (own == byte)) {
            return Some(start + chunk.iter().position(|&own| own == byte)?);
        }
        start += chunk.len();
    }
    None
}

/// The end of the line that has this byte, after what ends it.
fn end_of_line(text: &[u8], at: usize, end: u8) -> usize {
    find_byte(end, &text[at..]).map_or(text.len(), |offset| at + offset + 1)
}

fn start_of_line(text: &[u8], at: usize, end: u8) -> usize {
    text[..at]
        .iter()
        .rposition(|&byte| byte == end)
        .map_or(0, |last| last + 1)
}

/// A line without what ends it.
pub fn content(text: &[u8], line: &Range<usize>, end: u8) -> Range<usize> {
    let has_end = !line.is_empty() && text[line.end - 1] == end;
    line.start..line.end - usize::from(has_end)
}

/// The lines with matches, one after the other.
struct Lines<'a> {
    text: &'a [u8],
    all: Haystack<'a>,
    matcher: &'a Matcher,
    options: &'a Options,
    /// Whether somebody needs each match, not only its lines.
    each: bool,
    /// A match can have several lines.
    spans: bool,
    /// Look at one line after the other, not for the next match in all of them.
    by_line: bool,
    end: u8,
    at: usize,
    /// The next lines are known already.
    next: Option<(Range<usize>, Vec<Found>)>,
    /// The search is over for `next`.
    over: bool,
    /// So many blocks still count.
    limit: Option<u64>,
}

impl<'a> Lines<'a> {
    fn found(&self, haystack: &Haystack, from: usize, start: usize) -> Option<Found> {
        let Some(template) = &self.options.replace else {
            let range = haystack.find(from)?;
            return Some(Found {
                range: start + range.start..start + range.end,
                replaced: None,
            });
        };
        let groups = haystack.groups(from)?;
        let range = groups[0].clone()?;
        let mut replaced = Vec::new();
        let shifted: Groups = (groups.iter())
            .map(|group| Some(start + group.as_ref()?.start..start + group.as_ref()?.end))
            .collect();
        self.matcher
            .expand(template, self.text, &shifted, &mut replaced);
        Some(Found {
            range: start + range.start..start + range.end,
            replaced: Some(replaced),
        })
    }

    /// The matches in one line. Nothing at the end of a text is there, too, although
    /// it is in no line.
    fn within(&self, whole: &Range<usize>) -> Vec<Found> {
        let mut line = content(self.text, whole, self.end);
        if self.options.crlf && self.text[line.clone()].ends_with(b"\r") {
            line.end -= 1;
        }
        let haystack = self.matcher.on(&self.text[line.clone()]);
        let mut found = Vec::new();
        let mut from = 0;
        while from <= line.len()
            && let Some(one) = self.found(&haystack, from, line.start)
        {
            from = one.range.end - line.start + usize::from(one.range.is_empty());
            // Nothing right after a match is no match of its own.
            let touches = found
                .last()
                .is_some_and(|last: &Found| last.range.end == one.range.start);
            if !(one.range.is_empty() && touches) {
                found.push(one);
            }
        }
        found
    }

    /// The next line with a match, from `at` on.
    fn line(&mut self) -> Option<(Range<usize>, Vec<Found>)> {
        while self.at < self.text.len() {
            let start = if self.by_line {
                self.at
            } else {
                let first = self.all.find(self.at)?.start;
                start_of_line(self.text, first, self.end)
            };
            if start == self.text.len() {
                return None;
            }
            let line = start..end_of_line(self.text, start, self.end);
            self.at = line.end;
            // The match can need the next line, too. Then it is none.
            let own = content(self.text, &line, self.end);
            if self.each {
                let mut found = self.within(&line);
                if !found.is_empty() {
                    found.pop_if(|last| last.range.start >= line.end);
                    return Some((line, found));
                }
            } else if self.matcher.on(&self.text[own]).find(0).is_some() {
                return Some((line, Vec::new()));
            }
        }
        None
    }

    /// The next match with all of its lines.
    fn lines(&mut self) -> Option<(Range<usize>, Found)> {
        if self.at > self.text.len() {
            return None;
        }
        let found = self.found(&self.all, self.at, 0)?;
        let Range { start, end } = found.range;
        self.at = end + usize::from(start == end);
        let first = start_of_line(self.text, start, self.end);
        let last = match end > first && self.text[end - 1] == self.end {
            true => end,
            false => end_of_line(self.text, end, self.end),
        };
        Some((first..last, found))
    }

    /// The next lines with matches. Those of several matches can touch.
    fn matched(&mut self) -> Option<(Range<usize>, Vec<Found>)> {
        if !self.spans {
            return self.line();
        }
        let (mut lines, mut found) = match self.next.take() {
            Some(next) => next,
            None => self.lines().map(|(lines, one)| (lines, vec![one]))?,
        };
        // The last block that counts has no more lines than its first match.
        let is_last = self.limit == Some(1);
        self.limit = self.limit.map(|left| left.saturating_sub(1));
        while let Some((more, one)) = self.lines() {
            let touches = match is_last {
                true => one.range.start < lines.end,
                false => more.start <= lines.end,
            };
            if !touches {
                self.next = Some((more, vec![one]));
                break;
            }
            if !is_last {
                lines.end = lines.end.max(more.end);
            }
            found.push(one);
        }
        found.pop_if(|last| last.range.start >= lines.end);
        if !self.each {
            found.clear();
        }
        Some((lines, found)).filter(|(lines, _)| !lines.is_empty())
    }
}

/// Lines from `from` on, one by one, that have no match.
struct Others<'a> {
    lines: Lines<'a>,
    from: usize,
    next: Option<Range<usize>>,
}

impl Others<'_> {
    fn next(&mut self) -> Option<Range<usize>> {
        loop {
            if self.next.is_none() && !self.lines.over {
                self.next = if self.lines.spans {
                    // The search goes on behind the lines of a match.
                    let lines = self.lines.lines().map(|(lines, _)| lines);
                    // At the end of a text there is no line left.
                    let lines = lines.filter(|lines| !lines.is_empty());
                    self.lines.at = lines.as_ref().map_or(self.lines.at, |lines| lines.end);
                    lines
                } else {
                    self.lines.matched().map(|(lines, _)| lines)
                };
                self.lines.over = self.next.is_none();
            }
            match &self.next {
                Some(matched) if matched.start <= self.from => {
                    self.from = matched.end;
                    self.next = None;
                }
                _ if self.from >= self.lines.text.len() => return None,
                _ => {
                    let end = end_of_line(self.lines.text, self.from, self.lines.end);
                    return Some(std::mem::replace(&mut self.from, end)..end);
                }
            }
        }
    }
}

/// Go through a text and tell the lines of it that count. The answer is how much of it was read.
pub fn search(
    text: &[u8],
    matcher: &Matcher,
    options: &Options,
    each: bool,
    sink: &mut dyn Sink,
) -> usize {
    let end = options.end();
    let spans = spans_lines(matcher, options);
    // The other matcher is slow, and `^` does not know lines that end with zero.
    let by_line = !spans && (options.null_data || matches!(matcher, Matcher::Look(_)));
    let lines = Lines {
        text,
        // Only searches that go over the ends of lines need all of it.
        all: matcher.on(match matcher {
            _ if by_line => &[],
            _ => text,
        }),
        spans,
        by_line,
        matcher,
        options,
        each,
        end,
        at: 0,
        next: None,
        over: false,
        limit: options.max_count,
    };
    let mut others = Others {
        lines,
        from: 0,
        next: None,
    };
    let next = |others: &mut Others| match options.invert {
        true => others.next().map(|lines| (lines, Vec::new())),
        false => others.lines.matched(),
    };
    let (before, after) = match options.passthru {
        true => (0, usize::MAX),
        false => options.context(),
    };
    // The number of the line that starts at `counted`.
    let (mut number, mut counted) = (1, 0);
    let mut number_at = |at: usize| {
        number += text[counted..at]
            .iter()
            .filter(|&&byte| byte == end)
            .count() as u64;
        counted = at;
        number
    };
    // Everything before this place is told or left out.
    let mut done = 0;
    let mut left = if options.passthru { usize::MAX } else { 0 };
    let mut told = false;
    let mut count = 0;
    // Lines after the last match were not searched.
    let mut searched = 0;
    let mut stops = false;
    // No more matches count, only the lines after the last one.
    let mut last = options.max_count == Some(0);
    loop {
        let mut block = next(&mut others).filter(|_| !(last && spans));
        if options.stop_on_nonmatch
            && !spans
            && told
            && done < text.len()
            && block.as_ref().is_none_or(|(lines, _)| lines.start > done)
        {
            stops = true;
            last = true;
            block = None;
            searched = end_of_line(text, done, end);
        }
        let until = block.as_ref().map_or(text.len(), |(lines, _)| lines.start);
        while left > 0 && done < until {
            let line = done..end_of_line(text, done, end);
            done = line.end;
            left -= 1;
            let number = number_at(line.start);
            if !sink.near(text, line, number) {
                return done;
            }
        }
        let Some((lines, found)) = block else {
            let is_all = !stops && (!last || left > 0);
            return if is_all { text.len() } else { searched };
        };
        if last && left == 0 {
            return searched;
        }
        let mut from = lines.start;
        for _ in 0..if last { 0 } else { before } {
            if from <= done {
                break;
            }
            from = start_of_line(text, from - 1, end);
        }
        if from > done && told && (before > 0 || after > 0) {
            sink.gap();
        }
        while from < lines.start {
            let line = from..end_of_line(text, from, end);
            from = line.end;
            let number = number_at(line.start);
            if !sink.near(text, line, number) {
                return done;
            }
        }
        told = true;
        done = lines.end;
        searched = done;
        count += 1;
        let number = number_at(lines.start);
        let goes_on = sink.matched(
            text,
            &Block {
                lines,
                number,
                found,
                spans,
            },
        );
        if !goes_on {
            return done;
        }
        if last {
            left -= 1;
            continue;
        }
        left = after;
        last = options.max_count.is_some_and(|max| count >= max);
        if last && left == 0 {
            return done;
        }
    }
}
