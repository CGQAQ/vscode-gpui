//! The options of ripgrep 15, as far as they mean something here.
use ignore::types::{Types, TypesBuilder};
use std::ffi::OsString;
use std::io::Read as _;
use std::path::PathBuf;

/// What to print.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Mode {
    #[default]
    Lines,
    Json,
    Paths,
    PathsWithout,
    Count,
    CountMatches,
    Files,
    Types,
    Version,
    Help,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Case {
    #[default]
    Sensitive,
    Insensitive,
    Smart,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Engine {
    #[default]
    Fast,
    /// With lookaround and references to groups.
    Look,
    Auto,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sort {
    #[default]
    None,
    Path,
    Modified,
    Accessed,
    Created,
}

#[derive(Debug)]
enum Kind {
    Select(String),
    Negate(String),
    Clear(String),
    Add(String),
}

#[derive(Debug, Default)]
pub struct Options {
    pub mode: Mode,
    /// None until an option brings one. Then the first plain word is a path.
    given: Option<Vec<String>>,
    pub patterns: Vec<String>,
    pub paths: Vec<PathBuf>,
    /// The list of patterns came from the standard input.
    pub stdin_is_read: bool,
    no_config: bool,

    pub case: Case,
    pub engine: Engine,
    pub fixed: bool,
    pub word: bool,
    pub line: bool,
    pub invert: bool,
    pub multiline: bool,
    pub dot_all: bool,
    pub crlf: bool,
    pub null_data: bool,
    pub no_unicode: bool,
    pub regex_size: Option<u64>,
    pub dfa_size: Option<u64>,
    pub encoding: Option<String>,
    pub max_count: Option<u64>,
    pub stop_on_nonmatch: bool,
    pub text: bool,
    pub binary: bool,
    pub threads: usize,
    pub pre: Option<String>,
    pub pre_globs: Vec<String>,
    pub search_zip: bool,

    /// Whether letter case counts goes with each of them.
    pub globs: Vec<(String, bool)>,
    pub globs_ignore_case: bool,
    pub hidden: bool,
    pub follow: bool,
    pub ignore_files: Vec<PathBuf>,
    pub ignore_files_any_case: bool,
    pub max_depth: Option<usize>,
    pub max_filesize: Option<u64>,
    pub no_ignore_dot: bool,
    pub no_ignore_exclude: bool,
    pub no_ignore_files: bool,
    pub no_ignore_global: bool,
    pub no_ignore_parent: bool,
    pub no_ignore_vcs: bool,
    pub no_require_git: bool,
    pub one_file_system: bool,
    kinds: Vec<Kind>,

    pub before: Option<usize>,
    pub after: Option<usize>,
    pub around: Option<usize>,
    pub passthru: bool,
    pub byte_offset: bool,
    /// None depends on whether somebody looks at the output.
    pub color: Option<bool>,
    pub colors: Vec<String>,
    pub column: Option<bool>,
    pub context_separator: Option<Vec<u8>>,
    pub no_context_separator: bool,
    pub field_context_separator: Option<Vec<u8>>,
    pub field_match_separator: Option<Vec<u8>>,
    pub heading: Option<bool>,
    pub include_zero: bool,
    pub line_number: Option<bool>,
    pub max_columns: Option<usize>,
    pub max_columns_preview: bool,
    pub null: bool,
    pub only_matching: bool,
    pub path_separator: Option<u8>,
    pub quiet: bool,
    pub replace: Option<String>,
    pub sort: Sort,
    pub reverse: bool,
    pub trim: bool,
    pub vimgrep: bool,
    pub with_filename: Option<bool>,
    pub no_messages: bool,
    pub no_ignore_messages: bool,
    pub stats: bool,
}

/// The long and the short name of each option.
const SWITCHES: &[(&str, char)] = &[
    ("auto-hybrid-regex", ' '),
    ("binary", ' '),
    ("block-buffered", ' '),
    ("byte-offset", 'b'),
    ("case-sensitive", 's'),
    ("column", ' '),
    ("count", 'c'),
    ("count-matches", ' '),
    ("crlf", ' '),
    ("debug", ' '),
    ("files", ' '),
    ("files-with-matches", 'l'),
    ("files-without-match", ' '),
    ("fixed-strings", 'F'),
    ("follow", 'L'),
    ("glob-case-insensitive", ' '),
    ("heading", ' '),
    ("help", 'h'),
    ("hidden", '.'),
    ("ignore-case", 'i'),
    ("ignore-file-case-insensitive", ' '),
    ("include-zero", ' '),
    ("invert-match", 'v'),
    ("json", ' '),
    ("line-buffered", ' '),
    ("line-number", 'n'),
    ("line-regexp", 'x'),
    ("max-columns-preview", ' '),
    ("mmap", ' '),
    ("multiline", 'U'),
    ("multiline-dotall", ' '),
    ("no-config", ' '),
    ("no-filename", 'I'),
    ("no-ignore", ' '),
    ("no-ignore-dot", ' '),
    ("no-ignore-exclude", ' '),
    ("no-ignore-files", ' '),
    ("no-ignore-global", ' '),
    ("no-ignore-messages", ' '),
    ("no-ignore-parent", ' '),
    ("no-ignore-vcs", ' '),
    ("no-line-number", 'N'),
    ("no-messages", ' '),
    ("no-pcre2-unicode", ' '),
    ("no-require-git", ' '),
    ("no-unicode", ' '),
    ("null", '0'),
    ("null-data", ' '),
    ("one-file-system", ' '),
    ("only-matching", 'o'),
    ("passthru", ' '),
    ("pcre2", 'P'),
    ("pcre2-version", ' '),
    ("pretty", 'p'),
    ("quiet", 'q'),
    ("search-zip", 'z'),
    ("smart-case", 'S'),
    ("sort-files", ' '),
    ("stats", ' '),
    ("stop-on-nonmatch", ' '),
    ("text", 'a'),
    ("trace", ' '),
    ("trim", ' '),
    ("type-list", ' '),
    ("unrestricted", 'u'),
    ("version", 'V'),
    ("vimgrep", ' '),
    ("with-filename", 'H'),
    ("word-regexp", 'w'),
];

/// Those that a value follows.
const VALUES: &[(&str, char)] = &[
    ("after-context", 'A'),
    ("before-context", 'B'),
    ("color", ' '),
    ("colors", ' '),
    ("context", 'C'),
    ("context-separator", ' '),
    ("dfa-size-limit", ' '),
    ("encoding", 'E'),
    ("engine", ' '),
    ("field-context-separator", ' '),
    ("field-match-separator", ' '),
    ("file", 'f'),
    ("generate", ' '),
    ("glob", 'g'),
    ("hostname-bin", ' '),
    ("hyperlink-format", ' '),
    ("iglob", ' '),
    ("ignore-file", ' '),
    ("max-columns", 'M'),
    ("max-count", 'm'),
    ("max-depth", 'd'),
    ("max-filesize", ' '),
    ("path-separator", ' '),
    ("pre", ' '),
    ("pre-glob", ' '),
    ("regexp", 'e'),
    ("regex-size-limit", ' '),
    ("replace", 'r'),
    ("sort", ' '),
    ("sortr", ' '),
    ("threads", 'j'),
    ("type", 't'),
    ("type-add", ' '),
    ("type-clear", ' '),
    ("type-not", 'T'),
];

/// The name of an option, whether a value follows, and whether it is on.
fn find(name: &str) -> Option<(&'static str, bool, bool)> {
    let name = match name {
        "passthrough" => "passthru",
        "maxdepth" => "max-depth",
        "auto-hybrid-regexp" => "auto-hybrid-regex",
        _ => name,
    };
    let known = |name: &str| {
        let in_list =
            |list: &[(&'static str, char)]| Some(list.iter().find(|row| row.0 == name)?.0);
        let switch = in_list(SWITCHES).map(|name| (name, false));
        switch.or_else(|| in_list(VALUES).map(|name| (name, true)))
    };
    if let Some((name, takes)) = known(name) {
        return Some((name, takes, true));
    }
    let other = match name.strip_prefix("no-") {
        Some(rest) => known(rest)?,
        None => known(&format!("no-{name}"))?,
    };
    Some((other.0, false, false))
}

fn number<T: std::str::FromStr<Err = std::num::ParseIntError>>(text: &str) -> Result<T, String> {
    let number = text.parse();
    number.map_err(|error| format!("value is not a valid number: {error}"))
}

/// A number of bytes, such as `10M`.
fn size(text: &str) -> Result<u64, String> {
    let digits = text.trim_end_matches(['K', 'M', 'G']);
    let factor = match &text[digits.len()..] {
        "" => 1,
        "K" => 1 << 10,
        "M" => 1 << 20,
        "G" => 1 << 30,
        _ => return Err(format!("invalid format for size '{text}'")),
    };
    let count: u64 = (digits.parse()).map_err(|_| format!("invalid format for size '{text}'"))?;
    (count.checked_mul(factor)).ok_or_else(|| format!("size too big in '{text}'"))
}

/// Text with escapes such as `\t` and `\x00`.
fn unescape(text: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        let found = match (c, rest.chars().next()) {
            ('\\', Some('n')) => Some((b'\n', 1)),
            ('\\', Some('r')) => Some((b'\r', 1)),
            ('\\', Some('t')) => Some((b'\t', 1)),
            ('\\', Some('0')) => Some((0, 1)),
            ('\\', Some('\\')) => Some((b'\\', 1)),
            ('\\', Some('x')) => (rest.get(1..3))
                .and_then(|digits| u8::from_str_radix(digits, 16).ok())
                .map(|byte| (byte, 3)),
            _ => None,
        };
        match found {
            Some((byte, length)) => {
                bytes.push(byte);
                rest = &rest[length..];
            }
            None => bytes.extend(c.encode_utf8(&mut [0; 4]).bytes()),
        }
    }
    bytes
}

impl Options {
    /// The options of a command line and of the file that `RIPGREP_CONFIG_PATH`
    /// names.
    pub fn read(args: Vec<OsString>) -> Result<Self, String> {
        let config = std::env::var_os("RIPGREP_CONFIG_PATH").filter(|path| !path.is_empty());
        let off = args.iter().take_while(|arg| *arg != "--");
        let config = config.filter(|_| !off.clone().any(|arg| arg == "--no-config"));
        let Some(config) = config else {
            return Self::parse(args);
        };
        let text = match std::fs::read_to_string(&config) {
            Ok(text) => text,
            Err(error) => {
                eprintln!(
                    "rg: failed to read the file specified in RIPGREP_CONFIG_PATH: {}: {error}",
                    config.display()
                );
                return Self::parse(args);
            }
        };
        let lines = text.lines().map(str::trim);
        let lines = lines.filter(|line| !line.is_empty() && !line.starts_with('#'));
        Self::parse(lines.map(OsString::from).chain(args).collect())
    }

    pub fn parse(args: Vec<OsString>) -> Result<Self, String> {
        let mut options = Self::default();
        let mut words = Vec::new();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            let text = arg.to_string_lossy();
            if text == "--" {
                words.extend(args);
                break;
            }
            if text == "-" || !text.starts_with('-') {
                words.push(arg);
                continue;
            }
            let mut value_of = |flag: &str, value: Option<&str>| match value {
                Some(value) => Ok(value.to_owned()),
                None => (args.next())
                    .map(|value| value.to_string_lossy().into_owned())
                    .ok_or_else(|| {
                        format!(
                            "missing value for flag {flag}: missing argument for option '{flag}'"
                        )
                    }),
            };
            if let Some(long) = text.strip_prefix("--") {
                let (name, value) = match long.split_once('=') {
                    Some((name, value)) => (name, Some(value)),
                    None => (long, None),
                };
                let (name, takes, on) =
                    find(name).ok_or_else(|| format!("unrecognized flag --{name}"))?;
                if takes {
                    let flag = format!("--{name}");
                    let value = value_of(&flag, value)?;
                    options
                        .set_value(name, &value)
                        .map_err(|error| wrong(&flag, &error))?;
                } else if value.is_some() {
                    return Err(format!("unexpected argument for option '--{name}'"));
                } else {
                    options.switch(name, on)?;
                }
                continue;
            }
            let mut rest = &text[1..];
            while let Some(short) = rest.chars().next() {
                rest = &rest[short.len_utf8()..];
                if let Some((name, _)) = SWITCHES.iter().find(|row| row.1 == short) {
                    options.switch(name, true)?;
                } else if let Some((name, _)) = VALUES.iter().find(|row| row.1 == short) {
                    let own = (!rest.is_empty()).then(|| rest.strip_prefix('=').unwrap_or(rest));
                    let flag = format!("-{short}");
                    let value = value_of(&flag, own)?;
                    options
                        .set_value(name, &value)
                        .map_err(|error| wrong(&flag, &error))?;
                    break;
                } else {
                    return Err(format!("unrecognized flag -{short}"));
                }
            }
        }
        options.finish(words)?;
        Ok(options)
    }

    /// Tell patterns from paths.
    fn finish(&mut self, words: Vec<OsString>) -> Result<(), String> {
        let mut words = words.into_iter();
        let searches = !matches!(
            self.mode,
            Mode::Files | Mode::Types | Mode::Version | Mode::Help
        );
        if let Some(given) = self.given.take() {
            self.patterns = given;
        } else if searches {
            let pattern = words
                .next()
                .ok_or("ripgrep requires at least one pattern to execute a search")?;
            let pattern = pattern.into_string();
            let pattern = pattern.map_err(|_| "the given pattern is not valid UTF-8")?;
            self.patterns.push(pattern);
        }
        self.paths = words.map(PathBuf::from).collect();
        match self.mode {
            Mode::Count if self.only_matching && !self.invert => self.mode = Mode::CountMatches,
            Mode::CountMatches if self.invert => self.mode = Mode::Count,
            _ => {}
        }
        Ok(())
    }

    fn switch(&mut self, name: &str, on: bool) -> Result<(), String> {
        // The last one of these counts.
        let mode = |mode, now| match on {
            true => mode,
            false if now == mode => Mode::Lines,
            false => now,
        };
        match name {
            "auto-hybrid-regex" => self.engine = if on { Engine::Auto } else { Engine::Fast },
            "binary" => (self.binary, self.text) = (on, self.text && !on),
            "byte-offset" => self.byte_offset = on,
            "case-sensitive" => self.case = Case::Sensitive,
            "column" => self.column = Some(on),
            "count" => self.set_mode(Mode::Count),
            "count-matches" => self.set_mode(Mode::CountMatches),
            "crlf" => (self.crlf, self.null_data) = (on, self.null_data && !on),
            "files" => self.set_mode(Mode::Files),
            "files-with-matches" => self.set_mode(Mode::Paths),
            "files-without-match" => self.set_mode(Mode::PathsWithout),
            "fixed-strings" => self.fixed = on,
            "follow" => self.follow = on,
            "glob-case-insensitive" => self.globs_ignore_case = on,
            "heading" => self.heading = Some(on),
            "help" => self.mode = Mode::Help,
            "hidden" => self.hidden = on,
            "ignore-case" => self.case = Case::Insensitive,
            "ignore-file-case-insensitive" => self.ignore_files_any_case = on,
            "include-zero" => self.include_zero = on,
            "invert-match" => self.invert = on,
            "json" => self.mode = mode(Mode::Json, self.mode),
            "line-number" => self.line_number = Some(on),
            "line-regexp" => (self.line, self.word) = (on, false),
            "max-columns-preview" => self.max_columns_preview = on,
            "multiline" => self.multiline = on,
            "multiline-dotall" => self.dot_all = on,
            "no-config" => self.no_config = on,
            "no-filename" => self.with_filename = Some(!on),
            "no-ignore" => self.no_ignore(on),
            "no-ignore-dot" => self.no_ignore_dot = on,
            "no-ignore-exclude" => self.no_ignore_exclude = on,
            "no-ignore-files" => self.no_ignore_files = on,
            "no-ignore-global" => self.no_ignore_global = on,
            "no-ignore-messages" => self.no_ignore_messages = on,
            "no-ignore-parent" => self.no_ignore_parent = on,
            "no-ignore-vcs" => self.no_ignore_vcs = on,
            "no-line-number" => self.line_number = Some(!on),
            "no-messages" => self.no_messages = on,
            "no-pcre2-unicode" | "no-unicode" => self.no_unicode = on,
            "no-require-git" => self.no_require_git = on,
            "null" => self.null = on,
            "null-data" => (self.null_data, self.crlf) = (on, self.crlf && !on),
            "one-file-system" => self.one_file_system = on,
            "only-matching" => self.only_matching = on,
            "passthru" => {
                self.passthru = on;
                (self.before, self.after, self.around) = (None, None, None);
            }
            "pcre2" => self.engine = if on { Engine::Look } else { Engine::Fast },
            "pcre2-version" => {
                return Err("PCRE2 is not available in this build of ripgrep.".into());
            }
            "pretty" => {
                self.color = Some(true);
                self.heading = Some(true);
                self.line_number = Some(true);
            }
            "quiet" => self.quiet = on,
            "search-zip" => self.search_zip = on,
            "smart-case" => self.case = Case::Smart,
            "sort-files" => self.sort = if on { Sort::Path } else { Sort::None },
            "stats" => self.stats = on,
            "stop-on-nonmatch" => self.stop_on_nonmatch = on,
            "text" => (self.text, self.binary) = (on, self.binary && !on),
            "trim" => self.trim = on,
            "type-list" => self.set_mode(Mode::Types),
            // Each one more leaves out one more filter.
            "unrestricted" if self.hidden && self.no_ignore_vcs => self.binary = true,
            "unrestricted" if self.no_ignore_vcs => self.hidden = true,
            "unrestricted" => self.no_ignore(true),
            "version" => self.mode = Mode::Version,
            "vimgrep" => self.vimgrep = on,
            "with-filename" => self.with_filename = Some(on),
            "word-regexp" => (self.word, self.line) = (on, false),
            // The value of an option goes away again.
            "context-separator" => self.no_context_separator = true,
            "encoding" => self.encoding = None,
            "ignore-file" => self.ignore_files.clear(),
            "pre" => self.pre = None,
            // About speed and logs.
            _ => {}
        }
        Ok(())
    }

    /// `--files` and the like stay, whatever comes after them.
    fn set_mode(&mut self, mode: Mode) {
        let stays = matches!(
            self.mode,
            Mode::Files | Mode::Types | Mode::Version | Mode::Help
        );
        if !stays || matches!(mode, Mode::Files | Mode::Types) {
            self.mode = mode;
        }
    }

    fn no_ignore(&mut self, on: bool) {
        self.no_ignore_dot = on;
        self.no_ignore_exclude = on;
        self.no_ignore_global = on;
        self.no_ignore_parent = on;
        self.no_ignore_vcs = on;
    }

    fn set_value(&mut self, name: &str, value: &str) -> Result<(), String> {
        let unknown = || Err(format!("choice '{value}' is unrecognized"));
        match name {
            "after-context" => (self.after, self.passthru) = (Some(number(value)?), false),
            "before-context" => (self.before, self.passthru) = (Some(number(value)?), false),
            "context" => (self.around, self.passthru) = (Some(number(value)?), false),
            "color" => {
                self.color = match value {
                    "never" => Some(false),
                    "auto" => None,
                    "always" | "ansi" => Some(true),
                    _ => return unknown(),
                }
            }
            "colors" => self.colors.push(value.to_owned()),
            "context-separator" => {
                self.context_separator = Some(unescape(value));
                self.no_context_separator = false;
            }
            "dfa-size-limit" => self.dfa_size = Some(size(value)?),
            "encoding" => self.encoding = (value != "auto").then(|| value.to_owned()),
            "engine" => {
                self.engine = match value {
                    "default" => Engine::Fast,
                    "pcre2" => Engine::Look,
                    "auto" => Engine::Auto,
                    _ => return unknown(),
                }
            }
            "field-context-separator" => self.field_context_separator = Some(unescape(value)),
            "field-match-separator" => self.field_match_separator = Some(unescape(value)),
            "file" => {
                let text = if value == "-" {
                    self.stdin_is_read = true;
                    let mut text = String::new();
                    std::io::stdin().read_to_string(&mut text).map(|_| text)
                } else {
                    std::fs::read_to_string(value)
                };
                let text = text.map_err(|error| format!("{value}: {error}"))?;
                let list = self.given.get_or_insert_default();
                list.extend(text.lines().map(str::to_owned));
            }
            "generate" => return Err("this build of ripgrep has no manual to generate".into()),
            "glob" => self.globs.push((value.to_owned(), false)),
            "iglob" => self.globs.push((value.to_owned(), true)),
            "ignore-file" => self.ignore_files.push(value.into()),
            "max-columns" => self.max_columns = Some(number(value)?).filter(|&max| max > 0),
            "max-count" => self.max_count = Some(number(value)?),
            "max-depth" => self.max_depth = Some(number(value)?),
            "max-filesize" => self.max_filesize = Some(size(value)?),
            "path-separator" => {
                self.path_separator = match *unescape(value) {
                    [] => None,
                    [byte] => Some(byte),
                    _ => return Err("A path separator must be exactly one byte".into()),
                }
            }
            "pre" => self.pre = Some(value.to_owned()).filter(|program| !program.is_empty()),
            "pre-glob" => self.pre_globs.push(value.to_owned()),
            "regexp" => self.given.get_or_insert_default().push(value.to_owned()),
            "regex-size-limit" => self.regex_size = Some(size(value)?),
            "replace" => self.replace = Some(value.to_owned()),
            "sort" | "sortr" => {
                self.reverse = name == "sortr";
                self.sort = match value {
                    "none" => Sort::None,
                    "path" => Sort::Path,
                    "modified" => Sort::Modified,
                    "accessed" => Sort::Accessed,
                    "created" => Sort::Created,
                    _ => return unknown(),
                }
            }
            "threads" => self.threads = number(value)?,
            "type" => self.kinds.push(Kind::Select(value.to_owned())),
            "type-add" => self.kinds.push(Kind::Add(value.to_owned())),
            "type-clear" => self.kinds.push(Kind::Clear(value.to_owned())),
            "type-not" => self.kinds.push(Kind::Negate(value.to_owned())),
            // About links in terminals.
            _ => {}
        }
        Ok(())
    }

    /// The kinds of files to search.
    pub fn types(&self) -> Result<Types, String> {
        let mut types = TypesBuilder::new();
        types.add_defaults();
        for kind in &self.kinds {
            match kind {
                Kind::Select(name) => _ = types.select(name),
                Kind::Negate(name) => _ = types.negate(name),
                Kind::Clear(name) => _ = types.clear(name),
                Kind::Add(rule) => types.add_def(rule).map_err(|error| error.to_string())?,
            }
        }
        types.build().map_err(|error| error.to_string())
    }

    /// How many lines to show before and after a match.
    pub fn context(&self) -> (usize, usize) {
        let around = self.around.unwrap_or(0);
        (self.before.unwrap_or(around), self.after.unwrap_or(around))
    }

    /// What ends a line.
    pub fn end(&self) -> u8 {
        if self.null_data { 0 } else { b'\n' }
    }

    /// The same for what is printed.
    pub fn line_end(&self) -> &'static [u8] {
        match self {
            Self { crlf: true, .. } => b"\r\n",
            Self {
                null_data: true, ..
            } => b"\0",
            _ => b"\n",
        }
    }
}

fn wrong(flag: &str, error: &str) -> String {
    format!("error parsing flag {flag}: {error}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Options, String> {
        Options::parse(args.iter().map(OsString::from).collect())
    }

    #[test]
    fn options_and_words_can_have_any_order() {
        let options = parse(&[
            "-inC2", "a b", "-g=*.rs", "src", "--glob", "!x", "-", "--", "-v",
        ]);
        let options = options.unwrap();
        assert_eq!(options.patterns, ["a b"]);
        assert_eq!(options.paths, ["src", "-", "-v"].map(PathBuf::from));
        assert_eq!(
            options.globs,
            [("*.rs".into(), false), ("!x".into(), false)]
        );
        assert_eq!(
            (options.case, options.line_number),
            (Case::Insensitive, Some(true))
        );
        assert_eq!((options.context(), options.invert), ((2, 2), false));

        let options =
            parse(&["-A1", "--context=3", "-e", "-x", "-ey", "p", "--no-heading"]).unwrap();
        assert_eq!((options.context(), options.heading), ((3, 1), Some(false)));
        assert_eq!(
            (options.patterns, options.paths),
            (vec!["-x".into(), "y".into()], vec!["p".into()])
        );
        assert_eq!(parse(&["--files", "src", "-l"]).unwrap().mode, Mode::Files);
        assert_eq!(
            parse(&["x", "--json", "--no-json"]).unwrap().mode,
            Mode::Lines
        );
    }

    #[test]
    fn each_u_leaves_out_one_more_filter() {
        let levels = ["-u", "-uu", "-uuu"].map(|flag| {
            let options = parse(&[flag, "x"]).unwrap();
            (options.no_ignore_dot, options.hidden, options.binary)
        });
        assert_eq!(
            levels,
            [
                (true, false, false),
                (true, true, false),
                (true, true, true)
            ]
        );
        assert!(!parse(&["-u", "--ignore", "x"]).unwrap().no_ignore_vcs);
        assert!(
            !parse(&["--no-ignore-vcs", "--ignore-vcs", "x"])
                .unwrap()
                .no_ignore_vcs
        );
    }

    #[test]
    fn mistakes_have_a_reason() {
        let error = |args: &[&str]| parse(args).unwrap_err();
        assert_eq!(error(&["--nope", "x"]), "unrecognized flag --nope");
        assert_eq!(error(&["-Z", "x"]), "unrecognized flag -Z");
        assert!(error(&["x", "-m"]).starts_with("missing value for flag -m"));
        assert!(error(&["-m", "two", "x"]).starts_with("error parsing flag -m: "));
        assert!(error(&[]).contains("at least one pattern"));
        assert!(error(&["--max-filesize", "1T", "x"]).contains("invalid format"));
        assert_eq!(
            parse(&["--max-filesize", "2K", "x"]).unwrap().max_filesize,
            Some(2048)
        );
        assert_eq!(unescape(r"a\t\x00\q"), b"a\t\0\\q");
    }
}
