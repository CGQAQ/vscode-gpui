//! What a search writes, in the forms of ripgrep.
use super::options::{Mode, Options};
use super::search::{Block, Found, Sink, content, find_byte};
use base64::Engine as _;
use std::borrow::Cow;
use std::ops::{AddAssign, Range};
use std::path::Path;
use std::time::Duration;

/// What the options come to once all of them are known.
pub struct Look {
    pub color: Option<Colors>,
    pub column: bool,
    pub heading: bool,
    pub line_number: bool,
    pub with_filename: bool,
    /// Between lines that are not next to each other.
    pub gap: Option<Vec<u8>>,
    /// Paths go without the dot that nobody wrote.
    pub no_dot: bool,
}

pub struct Colors {
    path: String,
    line: String,
    column: String,
    matched: String,
}

impl Colors {
    /// The usual colors, changed by rules such as `match:fg:blue`.
    pub fn new(rules: &[String]) -> Result<Self, String> {
        // Whether it is bold, underlined, intense and so on comes first.
        let path = if cfg!(windows) { "36" } else { "35" };
        let mut all = [
            ("path", vec![], path.to_owned()),
            ("line", vec![], "32".to_owned()),
        ]
        .into_iter()
        .chain([
            ("column", vec![], String::new()),
            ("match", vec!["1"], "31".to_owned()),
        ])
        .map(|(name, styles, color)| (name, styles, color, String::new()))
        .collect::<Vec<_>>();
        for rule in rules {
            let wrong = || format!("invalid color spec format: '{rule}'");
            let parts: Vec<_> = rule.split(':').collect();
            let (name, what, value) = match parts[..] {
                [name, "none"] => (name, "none", ""),
                [name, what, value] => (name, what, value),
                _ => return Err(wrong()),
            };
            let own = all.iter_mut().find(|own| own.0 == name).ok_or_else(wrong)?;
            match (what, value) {
                ("none", _) => (own.1, own.2, own.3) = (vec![], String::new(), String::new()),
                ("fg", color) => own.2 = code(color, 30).ok_or_else(wrong)?,
                ("bg", color) => own.3 = code(color, 40).ok_or_else(wrong)?,
                ("style", style) => {
                    let (number, on) = match style {
                        "bold" => ("1", true),
                        "nobold" => ("1", false),
                        "italic" => ("3", true),
                        "noitalic" => ("3", false),
                        "underline" => ("4", true),
                        "nounderline" => ("4", false),
                        "intense" | "nointense" => continue,
                        _ => return Err(wrong()),
                    };
                    own.1.retain(|own| *own != number);
                    own.1.extend(on.then_some(number));
                }
                _ => return Err(wrong()),
            }
        }
        let mut codes = all.into_iter().map(|(_, styles, front, back)| {
            let parts = styles.into_iter().map(str::to_owned).chain([front, back]);
            let codes = parts.filter(|part| !part.is_empty());
            codes
                .map(|part| format!("\x1b[{part}m"))
                .collect::<String>()
        });
        let mut next = || codes.next().unwrap_or_default();
        Ok(Self {
            path: next(),
            line: next(),
            column: next(),
            matched: next(),
        })
    }
}

/// The number of a color in terminals. Text starts at 30, what is behind it at 40.
fn code(color: &str, base: u8) -> Option<String> {
    let names = [
        "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
    ];
    if color == "none" {
        return Some(String::new());
    }
    if let Some(index) = names.iter().position(|name| *name == color) {
        return Some((base as usize + index).to_string());
    }
    let byte = |text: &str| match text.strip_prefix("0x") {
        Some(digits) => u8::from_str_radix(digits, 16).ok(),
        None => text.parse().ok(),
    };
    let parts: Option<Vec<u8>> = color.split(',').map(byte).collect();
    match parts?[..] {
        [number] => Some(format!("{};5;{number}", base + 8)),
        [red, green, blue] => Some(format!("{};2;{red};{green};{blue}", base + 8)),
        _ => None,
    }
}

/// What all searches together came to.
#[derive(Clone, Copy, Default)]
pub struct Stats {
    pub elapsed: Duration,
    pub searches: u64,
    pub searches_with_match: u64,
    pub bytes_searched: u64,
    pub bytes_printed: u64,
    pub matched_lines: u64,
    pub matches: u64,
}

impl AddAssign for Stats {
    fn add_assign(&mut self, more: Self) {
        self.elapsed += more.elapsed;
        self.searches += more.searches;
        self.searches_with_match += more.searches_with_match;
        self.bytes_searched += more.bytes_searched;
        self.bytes_printed += more.bytes_printed;
        self.matched_lines += more.matched_lines;
        self.matches += more.matches;
    }
}

/// A path as it is printed.
pub fn path_bytes(path: &Path, look: &Look, options: &Options) -> Vec<u8> {
    let path = match look.no_dot {
        true => path.strip_prefix("./").unwrap_or(path),
        false => path,
    };
    #[cfg(unix)]
    let mut bytes = std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec();
    #[cfg(not(unix))]
    let mut bytes = path.to_string_lossy().into_owned().into_bytes();
    if let Some(separator) = options.path_separator {
        for byte in &mut bytes {
            if *byte == b'/' || cfg!(windows) && *byte == b'\\' {
                *byte = separator;
            }
        }
    }
    bytes
}

/// Writes what one file has.
pub struct Printer<'a> {
    pub options: &'a Options,
    pub look: &'a Look,
    pub path: Vec<u8>,
    pub out: Vec<u8>,
    pub stats: Stats,
    /// Where the first byte is that text does not have.
    pub binary: Option<u64>,
    /// Matches after such a byte are only told, not shown.
    pub hides_binary: bool,
    pub has_match: bool,
    /// What the number for this file is, if there is one.
    pub count: u64,
}

/// A line that is written, with its matches.
struct Row<'a> {
    bytes: &'a [u8],
    matches: &'a [Range<usize>],
    /// How many matches its whole block has.
    of: usize,
    near: bool,
}

impl Printer<'_> {
    /// Whether each match counts, not only its lines.
    pub fn needs_each(options: &Options, look: &Look) -> bool {
        match options.mode {
            Mode::Lines => {
                look.color
                    .as_ref()
                    .is_some_and(|colors| !colors.matched.is_empty())
                    || look.column
                    || options.replace.is_some()
                    || options.vimgrep
                    || options.only_matching
                    || options.stats
            }
            Mode::Json | Mode::CountMatches => true,
            Mode::Count => options.stats || options.multiline,
            _ => options.stats,
        }
    }

    fn colored(&mut self, code: impl Fn(&Colors) -> &str, text: &[u8]) {
        if let Some(code) = self.look.color.as_ref().map(code) {
            self.out.extend(b"\x1b[0m");
            self.out.extend(code.bytes());
            self.out.extend(text);
            self.out.extend(b"\x1b[0m");
        } else {
            self.out.extend(text);
        }
    }

    /// The path, on a line of its own or before others.
    pub fn path(&mut self, end: &[u8]) {
        let path = std::mem::take(&mut self.path);
        self.colored(|colors| &colors.path, &path);
        self.path = path;
        self.out.extend(if self.options.null { b"\0" } else { end });
    }

    fn end_line(&mut self) {
        self.out.extend(self.options.line_end());
    }

    /// What comes before the text of a line.
    fn prelude(&mut self, number: u64, column: Option<usize>, offset: usize, near: bool) {
        let separator = match near {
            true => self
                .options
                .field_context_separator
                .as_deref()
                .unwrap_or(b"-"),
            false => self
                .options
                .field_match_separator
                .as_deref()
                .unwrap_or(b":"),
        };
        if self.look.with_filename && !self.look.heading {
            self.path(separator);
        }
        if self.look.line_number {
            self.colored(|colors| &colors.line, number.to_string().as_bytes());
            self.out.extend(separator);
        }
        if let Some(column) = column.filter(|_| self.look.column) {
            self.colored(|colors| &colors.column, (column + 1).to_string().as_bytes());
            self.out.extend(separator);
        }
        if self.options.byte_offset {
            self.colored(|colors| &colors.column, offset.to_string().as_bytes());
            self.out.extend(separator);
        }
    }

    fn row(&mut self, row: Row) {
        let max = self.options.max_columns;
        if let Some(max) = max.filter(|&max| row.bytes.len() > max) {
            self.long_row(row, max);
            return;
        }
        let end = self.options.end();
        let mut line = content(row.bytes, &(0..row.bytes.len()), end);
        // Lines keep their end, unless there are colors in them.
        let is_plain = self.look.color.is_none() || row.matches.is_empty();
        let keeps_end = is_plain && line.end < row.bytes.len();
        if !is_plain && self.options.crlf && row.bytes[line.clone()].ends_with(b"\r") {
            line.end -= 1;
        }
        if self.options.trim {
            line.start = trimmed(row.bytes, &line);
        }
        self.text(row.bytes, line, row.matches);
        if keeps_end {
            self.out.push(end);
        } else {
            self.end_line();
        }
    }

    fn text(&mut self, bytes: &[u8], line: Range<usize>, matches: &[Range<usize>]) {
        let mut at = line.start;
        let colors = self.look.color.as_ref();
        if colors.is_some_and(|colors| !colors.matched.is_empty()) {
            // Matches beside each other look like one.
            let mut parts: Vec<Range<usize>> = Vec::new();
            for one in matches {
                let one = one.start.clamp(at, line.end)..one.end.clamp(at, line.end);
                match parts.last_mut() {
                    _ if one.is_empty() => {}
                    Some(last) if last.end == one.start => last.end = one.end,
                    _ => parts.push(one),
                }
            }
            for one in parts {
                self.out.extend(&bytes[at..one.start]);
                self.colored(|colors| &colors.matched, &bytes[one.clone()]);
                at = one.end;
            }
        }
        self.out.extend(&bytes[at..line.end]);
    }

    /// A line that is longer than the user wants to see.
    fn long_row(&mut self, row: Row, max: usize) {
        if self.options.max_columns_preview {
            let mut line = content(row.bytes, &(0..row.bytes.len()), self.options.end());
            if self.options.trim {
                line.start = trimmed(row.bytes, &line);
            }
            let whole = row.bytes.len();
            line.end = letters(&row.bytes[line.clone()], max) + line.start;
            self.text(row.bytes, line.clone(), row.matches);
            if row.matches.is_empty() {
                self.out.extend(b" [... omitted end of long line]");
            } else {
                let rest = row.matches.iter();
                let rest = rest
                    .filter(|one| one.start >= line.end && one.start < whole)
                    .count();
                let noun = if rest == 1 { "match" } else { "matches" };
                self.out
                    .extend(format!(" [... {rest} more {noun}]").bytes());
            }
        } else if row.near {
            self.out.extend(b"[Omitted long context line]");
        } else if row.of == 0 || self.options.only_matching {
            self.out.extend(b"[Omitted long matching line]");
        } else {
            self.out
                .extend(format!("[Omitted long line with {} matches]", row.of).bytes());
        }
        self.end_line();
    }

    /// Before the first line of a file.
    fn heading(&mut self) {
        if self.out.is_empty() && self.look.heading && self.look.with_filename {
            self.path(self.options.line_end());
        }
    }

    /// The lines of a match as they are.
    fn lines(&mut self, text: &[u8], block: &Block) {
        let end = self.options.end();
        let (bytes, matches) = replaced(text, block);
        let of = matches.len();
        let mut number = block.number;
        let mut start = 0;
        let offset = block.lines.start;
        let mut rows = Vec::new();
        while start < bytes.len() {
            let stop = find_byte(end, &bytes[start..]).map_or(bytes.len(), |at| start + at + 1);
            rows.push((number, start..stop));
            number += 1;
            start = stop;
        }
        if rows.is_empty() {
            rows.push((number, 0..0));
        }
        let within = |row: &Range<usize>, one: &Range<usize>| {
            one.start.clamp(row.start, row.end) - row.start
                ..one.end.clamp(row.start, row.end) - row.start
        };
        if self.options.only_matching && of > 0 {
            for one in &matches {
                for (number, row) in &rows {
                    let line = content(&bytes, row, end);
                    let part = match block.spans {
                        true => one.start.max(line.start)..one.end.min(line.end),
                        false => one.clone(),
                    };
                    if block.spans && part.start >= part.end {
                        continue;
                    }
                    self.prelude(*number, Some(one.start), offset + one.start, false);
                    let part = &bytes[part];
                    let all = 0..part.len();
                    self.row(Row {
                        bytes: part,
                        matches: std::slice::from_ref(&all),
                        of,
                        near: false,
                    });
                    if !block.spans {
                        break;
                    }
                }
            }
            return;
        }
        if self.options.vimgrep && of > 0 {
            for one in &matches {
                // Only the first line of a match.
                let row = rows.iter().find(|(_, row)| one.start < row.end);
                let Some((number, row)) = row.or(rows.last()) else {
                    continue;
                };
                let column = one.start.saturating_sub(row.start);
                self.prelude(*number, Some(column), offset + row.start, false);
                let matches = [within(row, one)];
                self.row(Row {
                    bytes: &bytes[row.clone()],
                    matches: &matches,
                    of: 1,
                    near: false,
                });
            }
            return;
        }
        let column = matches.first().map(|first| first.start);
        for (number, row) in rows {
            self.prelude(number, column, offset + row.start, false);
            let own: Vec<_> = matches.iter().map(|one| within(&row, one)).collect();
            self.row(Row {
                bytes: &bytes[row],
                matches: &own,
                of,
                near: false,
            });
        }
    }

    fn json(
        &mut self,
        kind: &str,
        text: &[u8],
        lines: &Range<usize>,
        number: u64,
        found: &[Found],
    ) {
        self.begin_json();
        let submatches: Vec<_> = (found.iter())
            .map(|one| {
                let place = one.range.start - lines.start..one.range.end - lines.start;
                let replaced = one.replaced.as_ref();
                let replaced =
                    replaced.map(|text| format!(r#""replacement":{},"#, json_text(text)));
                format!(
                    r#"{{"match":{},{}"start":{},"end":{}}}"#,
                    json_text(&text[one.range.clone()]),
                    replaced.unwrap_or_default(),
                    place.start,
                    place.end
                )
            })
            .collect();
        let line = format!(
            r#"{{"type":"{kind}","data":{{"path":{},"lines":{},"line_number":{},"absolute_offset":{},"submatches":[{}]}}}}"#,
            json_text(&self.path),
            json_text(&text[lines.clone()]),
            if self.look.line_number {
                number.to_string()
            } else {
                "null".into()
            },
            lines.start,
            submatches.join(",")
        );
        self.out.extend(line.bytes());
        self.out.push(b'\n');
    }

    /// Lines of a binary file are not for reading.
    fn is_hidden(&self) -> bool {
        self.options.mode == Mode::Lines && self.hides_binary && self.binary.is_some()
    }

    fn begin_json(&mut self) {
        if self.out.is_empty() {
            let path = json_text(&self.path);
            self.out
                .extend(format!("{{\"type\":\"begin\",\"data\":{{\"path\":{path}}}}}\n").bytes());
        }
    }

    /// After the last line of a file.
    pub fn finish(&mut self) {
        self.stats.searches = 1;
        self.stats.searches_with_match = self.has_match.into();
        let has_match = self.has_match;
        let path_and = |printer: &mut Self, text: String| {
            if printer.look.with_filename {
                printer.path(b":");
            }
            printer.out.extend(text.bytes());
        };
        match self.options.mode {
            _ if self.options.quiet => {}
            Mode::Lines => {
                if let Some(offset) = self.binary.filter(|_| has_match) {
                    let text = match self.hides_binary {
                        true => "binary file matches",
                        false => "WARNING: stopped searching binary file after match",
                    };
                    if self.look.with_filename {
                        let path = std::mem::take(&mut self.path);
                        self.colored(|colors| &colors.path, &path);
                        self.path = path;
                        self.out.extend(b": ");
                    }
                    let text = format!("{text} (found \"\\0\" byte around offset {offset})\n");
                    self.out.extend(text.bytes());
                }
            }
            Mode::Json if !self.out.is_empty() => {
                self.stats.bytes_printed = self.out.len() as u64;
                let stats = &self.stats;
                let binary = self
                    .binary
                    .map_or("null".into(), |offset| offset.to_string());
                let line = format!(
                    r#"{{"type":"end","data":{{"path":{},"binary_offset":{binary},"stats":{{"elapsed":{{"secs":{},"nanos":{},"human":"{}"}},"searches":1,"searches_with_match":{},"bytes_searched":{},"bytes_printed":{},"matched_lines":{},"matches":{}}}}}}}"#,
                    json_text(&self.path),
                    stats.elapsed.as_secs(),
                    stats.elapsed.subsec_nanos(),
                    human(stats.elapsed),
                    stats.searches_with_match,
                    stats.bytes_searched,
                    stats.bytes_printed,
                    stats.matched_lines,
                    stats.matches,
                );
                self.out.extend(line.bytes());
                self.out.push(b'\n');
                return;
            }
            Mode::Paths if has_match => self.path(self.options.line_end()),
            Mode::PathsWithout if !has_match => self.path(self.options.line_end()),
            Mode::Count | Mode::CountMatches if has_match || self.options.include_zero => {
                path_and(self, self.count.to_string());
                self.end_line();
            }
            _ => {}
        }
        if self.options.mode == Mode::Lines {
            self.stats.bytes_printed = self.out.len() as u64;
        }
    }
}

impl Sink for Printer<'_> {
    fn matched(&mut self, text: &[u8], block: &Block) -> bool {
        if self.hides_binary && self.binary.is_none() {
            let offset = find_byte(0, &text[block.lines.clone()]);
            self.binary = offset.map(|offset| (block.lines.start + offset) as u64);
        }
        self.has_match = true;
        let end = self.options.end();
        let lines = text[block.lines.clone()]
            .iter()
            .filter(|&&byte| byte == end)
            .count();
        let unended = text[block.lines.clone()]
            .last()
            .is_some_and(|&byte| byte != end);
        self.stats.matched_lines += lines as u64 + u64::from(unended);
        let mut matches = block.found.len() as u64;
        if !matches!(self.options.mode, Mode::Lines | Mode::Json) {
            // An empty match at the end of a file is in no line.
            matches = matches.max(1);
        }
        self.stats.matches += matches;
        self.count += match self.options.mode {
            Mode::Count if !block.spans => 1,
            _ => matches,
        };
        if self.is_hidden() {
            return false;
        }
        match self.options.mode {
            _ if self.options.quiet => return self.options.stats,
            Mode::Lines => {
                self.heading();
                self.lines(text, block);
            }
            Mode::Json => self.json("match", text, &block.lines, block.number, &block.found),
            Mode::Paths | Mode::PathsWithout => return self.options.stats,
            _ => {}
        }
        true
    }

    fn near(&mut self, text: &[u8], line: Range<usize>, number: u64) -> bool {
        if self.is_hidden() {
            return false;
        }
        match self.options.mode {
            _ if self.options.quiet => {}
            Mode::Json => self.json("context", text, &line, number, &[]),
            Mode::Lines => {
                self.heading();
                self.prelude(number, None, line.start, true);
                self.row(Row {
                    bytes: &text[line],
                    matches: &[],
                    of: 0,
                    near: true,
                });
            }
            _ => {}
        }
        true
    }

    fn gap(&mut self) {
        if self.options.mode == Mode::Lines
            && !self.options.quiet
            && let Some(gap) = &self.look.gap
        {
            self.out.extend(gap);
            self.end_line();
        }
    }
}

/// The lines with what comes in the place of each match, and where that is.
fn replaced<'a>(text: &'a [u8], block: &Block) -> (Cow<'a, [u8]>, Vec<Range<usize>>) {
    let lines = &block.lines;
    if block.found.iter().all(|one| one.replaced.is_none()) {
        let places = block.found.iter();
        let places = places.map(|one| one.range.start - lines.start..one.range.end - lines.start);
        return (Cow::Borrowed(&text[lines.clone()]), places.collect());
    }
    let mut bytes = Vec::new();
    let mut places = Vec::new();
    let mut at = lines.start;
    for one in &block.found {
        bytes.extend(&text[at..one.range.start]);
        let start = bytes.len();
        bytes.extend(one.replaced.as_deref().unwrap_or_default());
        places.push(start..bytes.len());
        at = one.range.end;
    }
    bytes.extend(&text[at..lines.end.max(at)]);
    (Cow::Owned(bytes), places)
}

/// Where a line starts without the spaces before it.
fn trimmed(bytes: &[u8], line: &Range<usize>) -> usize {
    let blank = |byte: &&u8| matches!(byte, b'\t' | b'\n' | 0x0b | 0x0c | b'\r' | b' ');
    line.start + bytes[line.clone()].iter().take_while(blank).count()
}

/// The length of so many letters.
fn letters(bytes: &[u8], count: usize) -> usize {
    let text = bytes.utf8_chunks().flat_map(|chunk| {
        let valid = chunk.valid().chars().map(char::len_utf8);
        valid.chain((!chunk.invalid().is_empty()).then(|| chunk.invalid().len()))
    });
    text.take(count).sum()
}

fn human(time: Duration) -> String {
    format!("{:0.6}s", time.as_secs_f64())
}

/// Text, or bytes that are none.
fn json_text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => format!(r#"{{"text":{}}}"#, serde_json::Value::from(text)),
        Err(_) => {
            let bytes = base64::engine::general_purpose::STANDARD.encode(bytes);
            format!(r#"{{"bytes":"{bytes}"}}"#)
        }
    }
}

/// The sum of all searches.
pub fn summary(stats: &Stats, total: Duration, json: bool) -> String {
    let Stats {
        searches,
        searches_with_match,
        bytes_searched,
        bytes_printed,
        matched_lines,
        matches,
        ..
    } = *stats;
    let elapsed = stats.elapsed;
    if json {
        let time = |time: Duration| {
            let (nanos, secs) = (time.subsec_nanos(), time.as_secs());
            format!(
                r#"{{"human":"{}","nanos":{nanos},"secs":{secs}}}"#,
                human(time)
            )
        };
        return format!(
            "{{\"data\":{{\"elapsed_total\":{},\"stats\":{{\"bytes_printed\":{bytes_printed},\
             \"bytes_searched\":{bytes_searched},\"elapsed\":{},\"matched_lines\":{matched_lines},\
             \"matches\":{matches},\"searches\":{searches},\
             \"searches_with_match\":{searches_with_match}}}}},\"type\":\"summary\"}}\n",
            time(total),
            time(elapsed)
        );
    }
    format!(
        "\n{matches} matches\n{matched_lines} matched lines\n\
         {searches_with_match} files contained matches\n{searches} files searched\n\
         {bytes_printed} bytes printed\n{bytes_searched} bytes searched\n\
         {:0.6} seconds spent searching\n{:0.6} seconds total\n",
        elapsed.as_secs_f64(),
        total.as_secs_f64()
    )
}
