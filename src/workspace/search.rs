//! A search result is also a replace preview. Only exact, still-current byte
//! ranges can be applied. The caller commits all changes through workspace_edit.
use super::{Excludes, Project, project, search_files};
use crate::{
    document::{self, Encoding, Pos},
    host::Change,
};
use anyhow::{Context as _, Result, ensure};
use gpui::SharedString;
use ignore::gitignore::{Gitignore, GitignoreBuilder};
use regex::{Captures, Regex, RegexBuilder};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::SystemTime,
};

mod letter_case;
mod pieces;
pub use letter_case::preserve as preserve_case;

/// A replacement must leave a text that the editor can open.
const MAX_BYTES: u64 = crate::document::MOST as u64;
const MAX_SNAPSHOTS: usize = 16 * 1024 * 1024;
const MAX_LINES: usize = 100_000;
const MAX_EDIT_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_MATCHES: usize = 20_000;
pub type Buffers = HashMap<PathBuf, (u64, SharedString)>;

#[derive(Clone, Default, PartialEq)]
pub struct Query {
    pub term: String,
    pub regex: bool,
    pub case: bool,
    pub word: bool,
    pub include: String,
    pub exclude: String,
    pub ignore_excludes: bool,
    pub only_open: bool,
    pub replace: Option<String>,
    pub preserve_case: bool,
    pub editor: Option<EditorOptions>,
    pub rules: Rules,
}

/// What settings add to the fields of a search.
#[derive(Clone, PartialEq)]
pub struct Rules {
    pub smart_case: bool,
    pub limit: usize,
    /// Zero leaves the choice to the app.
    pub threads: usize,
    /// Ask for the times at which files changed.
    pub modified: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            smart_case: false,
            limit: MAX_MATCHES,
            threads: 0,
            modified: false,
        }
    }
}

impl Query {
    fn matches_case(&self) -> bool {
        if self.case || !self.rules.smart_case {
            return self.case;
        }
        // `\W` is not an upper case letter to look for.
        let mut escaped = false;
        let letters: String = (self.term.chars())
            .filter(|c| {
                let skip = self.regex && (escaped || *c == '\\');
                escaped = !escaped && *c == '\\';
                !skip
            })
            .collect();
        letters.to_lowercase() != letters
    }

    fn pattern(&self) -> Result<Regex> {
        let mut pattern = if self.regex {
            self.term.clone()
        } else {
            regex::escape(&self.term)
        };
        if self.word {
            // Only a letter or digit has a word edge next to it.
            let edge = |c: Option<char>| match c {
                Some(c) if !self.regex && !c.is_alphanumeric() && c != '_' => "",
                _ => r"\b",
            };
            let (first, last) = (self.term.chars().next(), self.term.chars().last());
            pattern = format!("{}(?:{pattern}){}", edge(first), edge(last));
        }
        let mut regex = RegexBuilder::new(&pattern);
        regex
            .case_insensitive(!self.matches_case())
            .multi_line(true);
        Ok(regex.build()?)
    }

    /// Without a line break in the pattern, `\s` or `[^a]` stay in one line.
    fn spans_lines(&self) -> bool {
        let mut chars = self.term.chars();
        while let Some(c) = chars.next() {
            match c {
                '\n' => return true,
                '\\' if self.regex => {
                    if matches!(chars.next(), Some('n' | 'r' | 'W')) {
                        return true;
                    }
                }
                _ => {}
            }
        }
        false
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct EditorOptions {
    pub context: usize,
    pub path: Option<PathBuf>,
}

/// One complete source line captured in the worker, against exactly the same
/// text as the match. A shared line with many hits is copied only once.
#[derive(Debug)]
pub struct SourceLine {
    pub file: usize,
    pub number: usize,
    pub matched: bool,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct Match {
    pub path: PathBuf,
    pub start: Pos,
    pub end: Pos,
    pub text: String,
    pub highlight: Range<usize>,
    pub replacement: Option<SharedString>,
    pub replacement_lines: usize,
    bytes: Range<usize>,
    digest: [u8; 32],
    version: Option<u64>,
    disk: Option<(Encoding, [u8; 32])>,
}

/// Stands for the bytes of a file that no editor opens.
const UNREAD: [u8; 32] = [0; 32];

impl Match {
    /// The file can't be changed here, because an editor doesn't open it.
    pub fn fixed(&self) -> bool {
        self.digest == UNREAD
    }

    /// The source may have changed since the results were captured.
    pub fn matches_text(&self, text: &str) -> bool {
        self.digest == <[u8; 32]>::from(Sha256::digest(text.as_bytes()))
    }
}

#[derive(Default, Debug)]
pub struct Results {
    pub hits: Vec<Match>,
    pub truncated: bool,
    pub files: usize,
    pub lines: Option<Vec<SourceLine>>,
    pub modified: HashMap<PathBuf, SystemTime>,
}

// Bound both memory and the size of a saved .code-search snapshot. Exceeding
// the bound still leaves the normal clipped, navigable matches available.
fn collect_lines<'t>(
    result: &mut Results,
    first: usize,
    text: impl Iterator<Item = (usize, &'t str)>,
    context: usize,
    budget: &mut usize,
    cancelled: &impl Fn() -> bool,
) {
    if first == result.hits.len() {
        return;
    }
    let Some(lines) = &mut result.lines else {
        return;
    };
    let mut cursor = first;
    for (number, line) in text {
        if number.is_multiple_of(1024) && cancelled() {
            return;
        }
        while result.hits.get(cursor).is_some_and(|m| m.end.line < number) {
            cursor += 1;
        }
        let next = result.hits.get(cursor);
        let before =
            cursor > first && result.hits[cursor - 1].end.line.saturating_add(context) >= number;
        if !before && next.is_none() {
            break;
        }
        if before || next.is_some_and(|m| m.start.line <= number.saturating_add(context)) {
            let Some(remaining) = budget.checked_sub(line.len() + 24) else {
                result.lines = None;
                return;
            };
            if lines.len() >= MAX_LINES {
                result.lines = None;
                return;
            }
            *budget = remaining;
            lines.push(SourceLine {
                file: first,
                number,
                matched: next.is_some_and(|m| m.start.line <= number),
                text: line.into(),
            });
        }
    }
}

// Split the filter field without breaking brace groups such as *.{ts,tsx}.
pub(crate) fn split_patterns(field: &str) -> impl Iterator<Item = &str> {
    let mut depth = 0usize;
    let mut escaped = false;
    field
        .split(move |c| {
            if std::mem::take(&mut escaped) {
                return false;
            }
            match c {
                '\\' => escaped = true,
                '{' | '[' => depth += 1,
                '}' | ']' => depth = depth.saturating_sub(1),
                ',' => return depth == 0,
                _ => {}
            }
            false
        })
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// The paths of one root that a field names.
struct Filter {
    globs: Gitignore,
    empty: bool,
}

impl Filter {
    fn new(
        project: &Project,
        folder: Option<&project::Folder>,
        root: &Path,
        field: &str,
    ) -> Result<Self> {
        let mut builder = GitignoreBuilder::new(root);
        builder.allow_unclosed_class(false);
        let mut empty = true;
        for glob in split_patterns(field) {
            empty = false;
            if let Some(line) = glob_line(project, folder, root, glob) {
                builder.add_line(None, &line)?;
            }
        }
        let globs = builder.build()?;
        Ok(Self { globs, empty })
    }

    fn names(&self, path: &Path) -> bool {
        (self.globs.matched_path_or_any_parents(path, false)).is_ignore()
    }
}

/// A pattern as a line of a `.gitignore` file in this root, or nothing if it
/// names a place outside of it.
fn glob_line(
    project: &Project,
    folder: Option<&project::Folder>,
    root: &Path,
    glob: &str,
) -> Option<String> {
    const EVERYTHING: &str = "/**";
    if glob == "." {
        return Some(EVERYTHING.to_owned());
    }
    if let Some(inside) = glob.strip_prefix("./") {
        if !project.multi() {
            return Some(format!("/{inside}"));
        }
        // With several roots, the first part is the name of one of them.
        let (name, rest) = inside.split_once('/').unwrap_or((inside, ""));
        let named = |folder: &project::Folder| project::escape_glob(&folder.name) == name;
        if !project.folders.iter().any(named) {
            return Some(format!("/{inside}"));
        }
        folder.filter(|folder| named(folder))?;
        return Some(match rest {
            "" => EVERYTHING.to_owned(),
            rest => format!("/{rest}"),
        });
    }
    if Path::new(glob).is_absolute() {
        let slashes = |text: &str| match cfg!(windows) {
            true => text.replace('\\', "/"),
            false => text.to_owned(),
        };
        let (glob, root) = (slashes(glob), slashes(&root.to_string_lossy()));
        let (glob, root) = (glob.trim_end_matches('/'), project::escape_glob(&root));
        let inside = |path: &str, folder: &str| {
            let rest = path.strip_prefix(folder)?;
            (rest.is_empty() || rest.starts_with('/')).then(|| rest.to_owned())
        };
        if inside(&root, glob).is_some() {
            return Some(EVERYTHING.to_owned());
        }
        return inside(glob, &root);
    }
    Some(match glob.starts_with(['!', '#']) {
        true => format!("\\{glob}"),
        false => glob.to_owned(),
    })
}

// Bound each expansion before appending. A large capture repeated in a small
// template can otherwise allocate many times the size of the source file.
fn expand(
    template: &str,
    regex: Option<&Regex>,
    captures: &Captures<'_>,
    budget: &AtomicUsize,
) -> Result<String> {
    let mut result = String::new();
    let mut append = |s: &str| -> Result<()> {
        let take = |left: usize| left.checked_sub(s.len());
        budget
            .try_update(Ordering::Relaxed, Ordering::Relaxed, take)
            .ok()
            .context("Replacement preview exceeds 64 MiB")?;
        result.push_str(s);
        Ok(())
    };
    let Some(regex) = regex else {
        append(template)?;
        return Ok(result);
    };
    let mut rest = template;
    while let Some(i) = rest.find(['$', '\\']) {
        append(&rest[..i])?;
        let (sigil, mut tail) = rest[i..].split_at(1);
        match (sigil, tail.as_bytes().first()) {
            ("\\", Some(b'n')) => append("\n")?,
            ("\\", Some(b't')) => append("\t")?,
            ("\\", Some(b'r')) => append("\r")?,
            ("\\", Some(b'\\')) | ("$", Some(b'$')) => append(sigil)?,
            ("$", Some(b'&')) => append(&captures[0])?,
            ("$", Some(b'0'..=b'9')) => {
                let len = tail.bytes().take_while(u8::is_ascii_digit).count();
                let index = tail[..len].parse::<usize>()?;
                ensure!(index < captures.len(), "No capture group ${index}");
                if let Some(m) = captures.get(index) {
                    append(m.as_str())?
                }
                tail = &tail[len - 1..];
            }
            ("$", Some(b'{')) if tail.contains('}') => {
                let n = tail.find('}').unwrap();
                let name = &tail[1..n];
                let group = match name.parse::<usize>() {
                    Ok(index) => {
                        ensure!(index < captures.len(), "No capture group ${index}");
                        captures.get(index)
                    }
                    Err(_) => {
                        ensure!(
                            regex.capture_names().flatten().any(|id| id == name),
                            "No capture group named {name}"
                        );
                        captures.name(name)
                    }
                };
                if let Some(m) = group {
                    append(m.as_str())?
                }
                tail = &tail[n..];
            }
            _ => {
                append(sigil)?;
                rest = tail;
                continue;
            }
        }
        rest = &tail[1..];
    }
    append(rest)?;
    Ok(result)
}

fn advance(pos: &mut Pos, text: &str) {
    let width = |text: &str| text.encode_utf16().count();
    match text.rfind('\n') {
        None => pos.character += width(text),
        Some(ix) => {
            pos.line += text.bytes().filter(|byte| *byte == b'\n').count();
            pos.character = width(&text[ix + 1..]);
        }
    }
}

#[cfg(test)]
pub fn find(
    root: &Path,
    query: &Query,
    buffers: &Buffers,
    cancelled: impl Fn() -> bool + Sync,
) -> Result<Results> {
    find_all(
        &Project::open(vec![root.to_owned()])?,
        &Excludes::default(),
        query,
        buffers,
        |_| Encoding::Utf8,
        cancelled,
    )
}

/// Show enough before a match to recognize it, but keep the match in sight.
fn context_before(leading: &str) -> String {
    const LENGTH: usize = 26;
    let line = leading.rsplit('\n').next().unwrap_or_default();
    let mut chars = line.char_indices().rev();
    let Some((cut, _)) = chars.nth(LENGTH - 1) else {
        return line.trim_start().to_owned();
    };
    let all = |text: &str| text.chars().all(char::is_whitespace);
    if chars.take(1_000).all(|(_, c)| c.is_whitespace()) {
        return line[cut..].trim_start().to_owned();
    }
    let shown = &line[cut..];
    // Begin with a whole word if one begins here.
    let mut previous = line[..cut].chars().next_back();
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let start = shown.char_indices().find_map(|(ix, c)| {
        let begins = word(c) && !previous.is_some_and(word);
        previous = Some(c);
        begins.then_some(ix)
    });
    let shown = start.map_or(shown, |start| &shown[start..]);
    if all(shown) {
        return shown.trim_start().to_owned();
    }
    format!("…{}", shown.trim_start())
}

/// What a match shows: some text before it, its own text and some after it.
fn snippet(text: &str, bytes: Range<usize>) -> (String, Range<usize>) {
    // Clip the context before copying, including for minified files.
    let mut snippet = context_before(&text[..bytes.start]);
    let from = snippet.len();
    let clipped = text[bytes.clone()].chars().nth(128).is_some();
    snippet.extend(
        text[bytes.clone()]
            .chars()
            .take(128)
            .map(|c| if c == '\n' { '↵' } else { c }),
    );
    let highlight = from..snippet.len();
    if clipped {
        snippet.push('…');
    } else {
        snippet.extend(
            text[bytes.end..]
                .chars()
                .take(200)
                .take_while(|c| *c != '\n'),
        );
    }
    (snippet, highlight)
}

/// Where the lines of a Search Editor come from.
enum Source {
    Whole(SharedString),
    Lines(pieces::Lines),
}

/// Matches of one file, found by one of the threads.
struct Scanned {
    hits: Vec<Match>,
    source: Source,
    modified: Option<SystemTime>,
}

/// What stays the same for all files of a search.
struct Scan<'a> {
    query: &'a Query,
    regex: Regex,
    across: bool,
    buffers: &'a Buffers,
    limit: usize,
    /// For the text of all replacements together.
    budget: AtomicUsize,
}

impl<'a> Scan<'a> {
    fn new(query: &'a Query, buffers: &'a Buffers) -> Result<Self> {
        Ok(Self {
            query,
            regex: query.pattern()?,
            across: query.spans_lines(),
            buffers,
            limit: query.rules.limit,
            budget: AtomicUsize::new(MAX_EDIT_BYTES),
        })
    }

    /// Each match with the place where its text begins.
    fn each<'t>(
        &self,
        text: &'t str,
        mut visit: impl FnMut(usize, Captures<'t>) -> Result<bool>,
    ) -> Result<()> {
        if self.across {
            for captures in self.regex.captures_iter(text) {
                if !visit(0, captures)? {
                    break;
                }
            }
            return Ok(());
        }
        let mut next = 0;
        while next <= text.len()
            && let Some(found) = self.regex.find_at(text, next)
        {
            // Find the lines that can match, then match each on its own.
            let start = text[..found.start()].rfind('\n').map_or(0, |ix| ix + 1);
            let end = text[found.start()..].find('\n');
            let end = end.map_or(text.len(), |ix| found.start() + ix);
            for captures in self.regex.captures_iter(&text[start..end]) {
                if !visit(start, captures)? {
                    return Ok(());
                }
            }
            next = end + 1;
        }
        Ok(())
    }

    fn file(
        &self,
        path: PathBuf,
        fallback: &impl Fn(&Path) -> Encoding,
        stopped: &impl Fn() -> bool,
    ) -> Result<Option<Scanned>> {
        let (version, text, saved) = if let Some((v, text)) = self.buffers.get(&path) {
            (Some(*v), text.clone(), None)
        } else {
            let fallback = fallback(&path);
            let Ok(file) = document::read_as(&path, None, fallback) else {
                return self.pieces(&path, fallback, stopped);
            };
            (None, file.text, Some((file.encoding, file.original)))
        };
        let mut hits = Vec::new();
        let mut digests = None;
        let mut pos = Pos::default();
        let mut previous = 0;
        let mut cancelled = false;
        self.each(&text, |base, captures| {
            cancelled = stopped();
            // One more than fits says that something is missing.
            if cancelled || hits.len() > self.limit {
                return Ok(false);
            }
            let (digest, disk) = *digests.get_or_insert_with(|| {
                // A search can become stale even if only the BOM or line
                // endings changed. The normalized hash also allows opening
                // a closed result before applying a replacement.
                let disk = saved
                    .as_ref()
                    .map(|(encoding, raw)| (*encoding, Sha256::digest(raw.as_bytes()).into()));
                (Sha256::digest(text.as_bytes()).into(), disk)
            });
            let bytes = captures.get(0).unwrap().range();
            let bytes = base + bytes.start..base + bytes.end;
            advance(&mut pos, &text[previous..bytes.start]);
            let start = pos;
            advance(&mut pos, &text[bytes.clone()]);
            previous = bytes.end;
            let (snippet, highlight) = snippet(&text, bytes.clone());
            let expand = |template: &String| {
                let regex = self.query.regex.then_some(&self.regex);
                let text = expand(template, regex, &captures, &self.budget)?;
                Ok::<_, anyhow::Error>(if self.query.preserve_case {
                    letter_case::preserve(&captures[0], &text)
                } else {
                    text
                })
            };
            let replacement = self.query.replace.as_ref().map(expand).transpose()?;
            hits.push(Match {
                path: path.clone(),
                start,
                end: pos,
                text: snippet,
                highlight,
                replacement_lines: replacement.as_ref().map_or(0, |s| s.matches('\n').count()),
                replacement: replacement.map(Into::into),
                bytes,
                digest,
                version,
                disk,
            });
            Ok(true)
        })?;
        if cancelled || hits.is_empty() {
            return Ok(None);
        }
        let modified = self.modified(&path);
        Ok(Some(Scanned {
            hits,
            source: Source::Whole(text),
            modified,
        }))
    }

    fn modified(&self, path: &Path) -> Option<SystemTime> {
        let time = || fs::metadata(path).ok()?.modified().ok();
        self.query.rules.modified.then(time).flatten()
    }
}

pub fn find_all(
    project: &Project,
    exclusions: &Excludes,
    query: &Query,
    buffers: &Buffers,
    fallback: impl Fn(&Path) -> Encoding + Sync,
    cancelled: impl Fn() -> bool + Sync,
) -> Result<Results> {
    let mut result = Results::default();
    if query.term.is_empty() {
        return Ok(result);
    }
    let options = query.editor.as_ref();
    let limit = query.rules.limit;
    let scan = Scan::new(query, buffers)?;
    let mut snapshot_budget = MAX_SNAPSHOTS;
    result.lines = options.map(|_| Vec::new());
    let mut scopes = Vec::new();
    for folder in &project.folders {
        scopes.push((super::canonicalize(&folder.path)?, Some(folder)));
    }
    if scopes.is_empty() {
        // Without a folder, only the open files are searched.
        let drives: std::collections::BTreeSet<_> = buffers
            .keys()
            .filter_map(|p| p.ancestors().last())
            .collect();
        scopes.extend(drives.into_iter().map(|drive| (drive.to_owned(), None)));
    }
    let threads = match query.rules.threads {
        0 => std::thread::available_parallelism().map_or(4, |n| n.get().min(12)),
        count => count.min(64),
    };
    let stop = AtomicBool::new(false);
    let stopped = || stop.load(Ordering::Relaxed) || cancelled();
    for (root, folder) in scopes {
        let include = Filter::new(project, folder, &root, &query.include)?;
        let exclude = Filter::new(project, folder, &root, &query.exclude)?;
        let paths: Box<dyn Iterator<Item = PathBuf> + Send + '_> =
            if folder.is_none() || query.only_open {
                let mut open = buffers
                    .keys()
                    .filter(|p| match folder {
                        Some(_) => project.folder(p) == folder,
                        None => p.starts_with(&root),
                    })
                    .filter(|path| {
                        if folder.is_none() {
                            return true;
                        }
                        let rules = &exclusions.folder(&root).search;
                        query.ignore_excludes
                            || path.strip_prefix(&root).is_ok_and(|rel| {
                                rules.excepted(rel) || !rules.excluded_with_parents(&root, path)
                            })
                    })
                    .cloned()
                    .collect::<Vec<_>>();
                open.sort();
                Box::new(open.into_iter())
            } else {
                Box::new(search_files(
                    project,
                    exclusions,
                    &root,
                    query.ignore_excludes,
                    &stopped,
                ))
            };
        let paths = paths.filter(|path| {
            // Rerunning a saved search must never recursively include its own results.
            options.and_then(|o| o.path.as_ref()) != Some(path)
                && (include.empty || include.names(path))
                && !exclude.names(path)
        });
        // Walking stays on one thread at a time, reading and matching do not.
        let paths = Mutex::new(paths.enumerate());
        let (sender, receiver) = mpsc::channel();
        std::thread::scope(|scope| {
            for _ in 0..threads {
                let sender = sender.clone();
                let (paths, scan, fallback, stopped) = (&paths, &scan, &fallback, &stopped);
                scope.spawn(move || {
                    while !stopped() {
                        let Some((ix, path)) = paths.lock().unwrap().next() else {
                            break;
                        };
                        if sender
                            .send((ix, scan.file(path, fallback, stopped)))
                            .is_err()
                        {
                            break;
                        }
                    }
                });
            }
            drop(sender);
            // Files stay in the order of the walk.
            let mut waiting = BTreeMap::new();
            let mut next = 0;
            for (ix, scanned) in receiver {
                waiting.insert(ix, scanned);
                while let Some(scanned) = waiting.remove(&next) {
                    next += 1;
                    let scanned = scanned.inspect_err(|_| stop.store(true, Ordering::Relaxed))?;
                    let Some(mut scanned) = scanned.filter(|_| !result.truncated) else {
                        continue;
                    };
                    let first = result.hits.len();
                    if first + scanned.hits.len() > limit {
                        result.truncated = true;
                        stop.store(true, Ordering::Relaxed);
                        scanned.hits.truncate(limit - first);
                        if scanned.hits.is_empty() {
                            continue;
                        }
                    }
                    result.files += 1;
                    if let Some(modified) = scanned.modified {
                        let path = scanned.hits[0].path.clone();
                        result.modified.insert(path, modified);
                    }
                    result.hits.append(&mut scanned.hits);
                    if let Some(options) = options {
                        let lines: Box<dyn Iterator<Item = (usize, &str)>> = match &scanned.source {
                            Source::Whole(text) => Box::new(text.split('\n').enumerate()),
                            Source::Lines(lines) => {
                                Box::new(lines.iter().map(|(number, line)| (*number, &**line)))
                            }
                        };
                        collect_lines(
                            &mut result,
                            first,
                            lines,
                            options.context,
                            &mut snapshot_budget,
                            &cancelled,
                        );
                    }
                }
            }
            anyhow::Ok(())
        })?;
        if result.truncated || cancelled() {
            break;
        }
    }
    Ok(result)
}

/// Search files again after they changed. Files without matches are absent.
pub fn find_in(
    query: &Query,
    paths: Vec<PathBuf>,
    buffers: &Buffers,
    fallback: impl Fn(&Path) -> Encoding,
    cancelled: impl Fn() -> bool,
) -> Result<Results> {
    let mut result = Results::default();
    let scan = Scan::new(query, buffers)?;
    for path in paths {
        if let Some(mut found) = scan.file(path, &fallback, &cancelled)? {
            result.files += 1;
            if let Some(modified) = found.modified {
                result.modified.insert(found.hits[0].path.clone(), modified);
            }
            result.hits.append(&mut found.hits);
        }
    }
    Ok(result)
}

/// The whole lines of each match, for copying. A file that changed since the
/// search only has the short text that is on the screen.
pub fn full_lines(
    hits: &[Match],
    buffers: &Buffers,
    fallback: impl Fn(&Path) -> Encoding,
) -> Vec<Vec<String>> {
    const WIDTH: usize = 1_000;
    let mut result = Vec::with_capacity(hits.len());
    for group in hits.chunk_by(|a, b| a.path == b.path) {
        let path = &group[0].path;
        let text = match buffers.get(path) {
            Some((_, text)) => Some(text.clone()),
            None => (document::read_as(path, None, fallback(path)).ok()).map(|file| file.text),
        };
        let text = text.filter(|text| group[0].matches_text(text));
        let lines: Vec<&str> = text.iter().flat_map(|text| text.split('\n')).collect();
        result.extend(group.iter().map(|hit| {
            let shown = lines.get(hit.start.line..=hit.end.line).unwrap_or_default();
            if shown.is_empty() {
                return vec![hit.text.clone()];
            }
            let clip = |line: &&str| line.chars().take(WIDTH).collect();
            shown.iter().take(100).map(clip).collect()
        }));
    }
    result
}

/// The diff and the final batch use the same ordered subset of byte ranges.
/// Re-read independently for each. Displaying a diff never authorizes a write.
pub struct Preview {
    pub before: SharedString,
    pub after: String,
    version: Option<u64>,
    disk: Option<document::FileContents>,
}

pub fn preview(group: &[Match], buffers: &Buffers) -> Result<Preview> {
    let first = group.first().context("Select at least one match.")?;
    let path = &first.path;
    let disk = if let Some((codec, digest)) = first.disk {
        ensure!(
            super::canonicalize(path)? == *path,
            "File path changed. Refresh Search."
        );

        let file = document::read_as(path, None, codec)?;
        ensure!(
            file.encoding == codec
                && <[u8; 32]>::from(Sha256::digest(file.original.as_bytes())) == digest,
            "{} changed on disk. Refresh Search before replacing.",
            path.display()
        );
        Some(file)
    } else {
        None
    };
    let (version, source, disk) = if let Some((version, text)) = buffers.get(path) {
        (Some(*version), text.clone(), None)
    } else {
        let file = disk.context("Editor closed. Refresh Search.")?;
        (None, file.text.clone(), Some(file))
    };
    ensure!(
        first.version.is_none_or(|v| version == Some(v)) && first.matches_text(&source),
        "{} changed. Refresh Search before replacing.",
        path.display()
    );
    let mut text = String::new();
    let mut previous = 0;
    for hit in group {
        ensure!(
            hit.path == *path
                && hit.version == first.version
                && hit.digest == first.digest
                && hit.disk == first.disk
                && previous <= hit.bytes.start
                && source.get(hit.bytes.clone()).is_some(),
            "Inconsistent replacement selection. Refresh Search."
        );
        text.push_str(&source[previous..hit.bytes.start]);
        text.push_str(
            hit.replacement
                .as_ref()
                .context("Missing replacement preview")?,
        );
        previous = hit.bytes.end;
    }
    text.push_str(&source[previous..]);
    let text = if text.contains("\r\n") {
        text.replace("\r\n", "\n")
    } else {
        text
    };
    ensure!(
        text.len() <= MAX_BYTES as usize && !text.contains('\0'),
        "Replacement exceeds the editor size limit or contains a null character."
    );
    Ok(Preview {
        before: source,
        after: text,
        version,
        disk,
    })
}

pub fn changes(hits: &[Match], buffers: &Buffers) -> Result<Vec<Change>> {
    let mut changes = vec![];
    let mut total = 0;
    for group in hits.chunk_by(|a, b| a.path == b.path) {
        let path = &group[0].path;
        let Preview {
            before: source,
            after: text,
            version,
            disk,
        } = preview(group, buffers)?;
        if text == source.as_ref() {
            continue;
        }
        total += source.len() + text.len();
        ensure!(
            total <= MAX_EDIT_BYTES,
            "Narrow the search to replace in up to 64 MiB of text at a time."
        );
        let (original, encoding) = if let Some(file) = disk {
            (Some(file.original.to_string()), file.encoding)
        } else {
            (None, Encoding::Utf8)
        };
        changes.push(Change {
            tab_id: None,
            crlf: None,
            tabstops: Vec::new(),
            path: path.clone(),
            version,
            original,
            encoding,
            text,
            selection: None,
            spans: Vec::new(),
            format: None,
        });
    }
    Ok(changes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn run(root: &Path, query: &Query) -> Results {
        find(root, query, &Buffers::new(), || false).unwrap()
    }

    #[test]
    fn a_window_without_a_folder_searches_its_open_files_only() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = crate::workspace::canonicalize(dir.path())?;
        let project = Project::empty("a1".into());
        let (open, other, closed) = (
            root.join("open.txt"),
            root.join("other.md"),
            root.join("closed.txt"),
        );
        fs::write(&closed, "hit")?;
        let buffers = Buffers::from([
            (open.clone(), (1, "a hit".into())),
            (other.clone(), (1, "hit hit".into())),
        ]);
        let found = |query: &Query| -> Vec<PathBuf> {
            let fallback = |_: &Path| Encoding::Utf8;
            find_all(
                &project,
                &Default::default(),
                query,
                &buffers,
                fallback,
                || false,
            )
            .unwrap()
            .hits
            .into_iter()
            .map(|hit| hit.path)
            .collect()
        };
        let mut query = Query {
            term: "hit".into(),
            ..Default::default()
        };
        assert_eq!(found(&query), [open.clone(), other.clone(), other.clone()]);
        query.exclude = "*.md".into();
        assert_eq!(found(&query), [open]);
        Ok(())
    }

    #[test]
    fn encoding_defaults_keep_open_models_bom_and_raw_disk_snapshots_distinct() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = crate::workspace::canonicalize(dir.path())?;
        let project = Project::open(vec![root.clone()])?;
        let (western, japanese, unicode, active) = (
            root.join("money.txt"),
            root.join("japan.js"),
            root.join("bom.txt"),
            root.join("open.txt"),
        );
        fs::write(&western, b"\x80 hit\r\n")?;
        fs::write(&japanese, Encoding::ShiftJis.encode("東京 hit")?)?;
        fs::write(&unicode, "\u{feff}🌏 hit")?;
        fs::write(&active, "miss")?;
        fs::write(root.join("broken.js"), [0x82])?;
        let query = Query {
            term: "hit".into(),
            replace: Some("new".into()),
            ..Default::default()
        };
        let buffers = Buffers::from([(active.clone(), (3, "live hit".into()))]);
        let fallback = |p: &Path| match document::language(p) {
            "javascript" => Encoding::ShiftJis,
            _ => Encoding::Windows1252,
        };
        let hits = find_all(
            &project,
            &Default::default(),
            &query,
            &buffers,
            fallback,
            || false,
        )?
        .hits;
        assert_eq!(hits.len(), 4);
        let edits = changes(&hits, &buffers)?;
        let edit = |path: &Path| edits.iter().find(|e| e.path == path).unwrap();
        assert_eq!(edit(&active).version, Some(3));
        assert_eq!(edit(&active).text, "live new");
        assert_eq!(edit(&japanese).encoding, Encoding::ShiftJis);
        assert_eq!(edit(&japanese).text, "東京 new");
        assert_eq!(edit(&unicode).encoding, Encoding::Utf8);
        assert_eq!(edit(&unicode).text, "🌏 new");
        assert_eq!(edit(&western).original.as_deref(), Some("€ hit\r\n"));
        let saved = document::read_as(&western, None, fallback(&western))?;
        assert!(document::checked_bytes("🌏", saved.format()).is_err());
        assert_eq!(fs::read(&western)?, b"\x80 hit\r\n");
        fs::write(&western, b"\x80 hit\n")?;
        assert!(changes(&hits, &buffers).is_err());
        fs::write(&western, b"\x80 hit\r\n")?;
        fs::write(&unicode, "🌏 hit")?;
        assert!(changes(&hits, &buffers).is_err());
        document::save(&western, &edit(&western).text, &saved, false)?;
        assert_eq!(fs::read(&western)?, b"\x80 new\r\n");
        Ok(())
    }

    #[test]
    fn replace_preview_retains_utf16_byte_order_and_crlf() -> Result<()> {
        use crate::document::{self, Encoding};
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("words.txt");
        let raw = "\u{feff}🌏 cafe\r\n";
        fs::write(&path, Encoding::Utf16Be.encode(raw)?)?;
        let hits = run(
            tmp.path(),
            &Query {
                term: "cafe".into(),
                replace: Some("茶".into()),
                ..Default::default()
            },
        )
        .hits;
        assert_eq!(hits[0].start.character, 3);
        let edit = changes(&hits, &Buffers::new())?.pop().unwrap();
        let saved = document::read(&path)?;
        let original = edit.original.unwrap();
        assert!(saved.matches_original(&original, edit.encoding));
        assert!(!saved.matches_original(&original, Encoding::Utf16Le));
        document::save(&path, &edit.text, &saved, false)?;
        assert_eq!(
            fs::read(path)?.as_slice(),
            Encoding::Utf16Be.encode("\u{feff}🌏 茶\r\n")?.as_ref()
        );
        Ok(())
    }

    #[test]
    fn literal_filters_positions_and_undo_source() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("src")).unwrap();
        let original = "\u{feff}😀 Test Test test testing\r\nTest";
        for name in ["src/a.ts", "src/a.tsx", "b.js", "c.json", "d.test.ts"] {
            fs::write(root.join(name), original).unwrap();
        }
        let query = Query {
            term: "Test".into(),
            case: true,
            word: true,
            include: "**/*.{ts,tsx}, *.js".into(),
            exclude: "*.test.ts, ./b.js".into(),
            replace: Some(r"$1\n".into()),
            ..Default::default()
        };
        let found = run(root, &query);
        assert_eq!((found.files, found.hits.len()), (2, 6));
        let positions = found.hits[..3]
            .iter()
            .map(|m| (m.start.line, m.start.character))
            .collect::<Vec<_>>();
        assert_eq!(positions, [(0, 3), (0, 8), (1, 0)]);
        let edits = changes(&found.hits, &Buffers::new()).unwrap();
        for edit in edits {
            assert_eq!(edit.original.as_deref(), Some(original));
            assert_eq!(edit.text, "😀 $1\\n $1\\n test testing\n$1\\n");
            assert_eq!(fs::read_to_string(edit.path).unwrap(), original);
        }
        let edit = changes(&found.hits[1..2], &Buffers::new()).unwrap();
        assert_eq!(edit[0].text, "😀 Test $1\\n test testing\nTest");
    }

    #[test]
    fn multiline_regex_capture_expansion_and_zero_width() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::write(root.join("a"), "👋 a1\r\n😀\r\na2\r\n😀!").unwrap();
        let mut query = Query {
            term: r"(?<key>a)(\d)\n😀".into(),
            regex: true,
            replace: Some(r"$2_${key}$$\n$&".into()),
            ..Default::default()
        };
        let found = run(root, &query);
        assert_eq!(found.hits.len(), 2);
        assert_eq!(
            found.hits[0].start,
            Pos {
                line: 0,
                character: 3
            }
        );
        assert_eq!(
            found.hits[0].end,
            Pos {
                line: 1,
                character: 2
            }
        );
        assert_eq!(
            found.hits[1].end,
            Pos {
                line: 3,
                character: 2
            }
        );
        assert_eq!(found.hits[0].replacement.as_deref(), Some("1_a$\na1\n😀"));
        let edits = changes(&found.hits, &Buffers::new()).unwrap();
        assert_eq!(edits[0].text, "👋 1_a$\na1\n😀\n2_a$\na2\n😀!");
        query.term = "^".into();
        query.replace = Some("> ".into());
        let edits = changes(&run(root, &query).hits, &Buffers::new()).unwrap();
        assert_eq!(edits[0].text, "> 👋 a1\n> 😀\n> a2\n> 😀!");
    }

    #[test]
    fn stale_disk_and_dirty_documents_abort_the_transaction() {
        let root = tempfile::tempdir().unwrap();
        let a = crate::workspace::canonicalize(root.path())
            .unwrap()
            .join("a");
        let b = a.with_file_name("b");
        fs::write(&a, "saved").unwrap();
        fs::write(&b, "abc").unwrap();
        let mut buffers = Buffers::from([(a.clone(), (1, "abc abc".into()))]);
        let query = Query {
            term: "abc".into(),
            replace: Some("xyz".into()),
            ..Default::default()
        };
        let found = find(root.path(), &query, &buffers, || false).unwrap();
        let edits = changes(&found.hits, &buffers).unwrap();
        assert_eq!((found.files, found.hits.len()), (2, 3));
        assert_eq!(
            (edits[0].text.as_str(), edits[0].version),
            ("xyz xyz", Some(1))
        );
        assert!(edits[0].original.is_none());
        assert_eq!(edits[1].original.as_deref(), Some("abc"));
        fs::write(&b, "abc changed").unwrap();
        assert!(changes(&found.hits, &buffers).is_err());
        fs::write(&b, "abc").unwrap();
        buffers.insert(b.clone(), (2, "abc".into()));
        assert_eq!(changes(&found.hits, &buffers).unwrap()[1].version, Some(2));
        buffers.insert(a.clone(), (3, "abc abc".into()));
        assert!(changes(&found.hits, &buffers).is_err());
        buffers.remove(&a);
        assert!(changes(&found.hits, &buffers).is_err());
        assert_eq!(fs::read_to_string(&a).unwrap(), "saved");
    }

    fn texts(root: &Path, query: &Query) -> Vec<String> {
        (run(root, query).hits.iter())
            .map(|hit| hit.text[hit.highlight.clone()].to_owned())
            .collect()
    }

    #[test]
    fn smart_case_and_whole_words_follow_the_term() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::write(root.join("a"), "Cat cat a$cat $cat concat").unwrap();
        let mut query = Query {
            term: "cat".into(),
            ..Default::default()
        };
        query.rules.smart_case = true;
        assert_eq!(texts(root, &query).len(), 5);
        query.term = "Cat".into();
        assert_eq!(texts(root, &query), ["Cat"]);
        query.rules.smart_case = false;
        assert_eq!(texts(root, &query).len(), 5);
        // `\W` is no reason to match the case.
        query.rules.smart_case = true;
        query.regex = true;
        query.term = r"cat\W".into();
        assert_eq!(texts(root, &query).len(), 4);
        query.term = r"C\w+".into();
        assert_eq!(texts(root, &query), ["Cat"]);
        query.regex = false;
        query.word = true;
        query.term = "cat".into();
        assert_eq!(texts(root, &query).len(), 4);
        // A sign needs no word edge before it.
        query.term = "$cat".into();
        assert_eq!(texts(root, &query), ["$cat", "$cat"]);
    }

    #[test]
    fn a_pattern_without_a_line_break_stays_in_its_line() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::write(root.join("a"), "one: \n\n  two: x\nlast:").unwrap();
        let mut query = Query {
            term: r":\s*".into(),
            regex: true,
            ..Default::default()
        };
        assert_eq!(texts(root, &query), [": ", ": ", ":"]);
        query.term = r":[^x]*".into();
        assert_eq!(texts(root, &query), [": ", ": ", ":"]);
        query.term = r"^\s*$".into();
        assert_eq!(run(root, &query).hits.len(), 1);
        query.term = r":\s*\n".into();
        assert_eq!(texts(root, &query), [": ↵↵"]);
        query.term = "$".into();
        let lines = run(root, &query).hits.into_iter().map(|hit| hit.start);
        let lines: Vec<_> = lines.map(|pos| (pos.line, pos.character)).collect();
        assert_eq!(lines, [(0, 5), (1, 0), (2, 8), (3, 5)]);
    }

    #[test]
    fn previews_trim_what_is_before_a_match() {
        let long = "fn example_of_a_name(argument: usize) -> ";
        for (before, expected) in [
            ("", ""),
            ("first\n\t\tlet x = ", "let x = "),
            ("                                        x", "x"),
            (long, "…argument: usize) -> "),
            (
                "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                "…aaaaaaaaaaaaaaaaaaaaaaaaaa",
            ),
        ] {
            assert_eq!(context_before(before), expected);
        }
    }

    #[test]
    fn several_threads_keep_order_limits_and_times() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        for ix in 0..200 {
            let text = "x ".repeat(ix % 7);
            fs::write(root.join(format!("{ix:03}")), text).unwrap();
        }
        let mut query = Query {
            term: "x".into(),
            ..Default::default()
        };
        query.rules.threads = 1;
        let places = |query: &Query| {
            let found = run(root, query);
            let hits = found.hits.into_iter();
            let hits: Vec<_> = hits.map(|hit| (hit.path, hit.start)).collect();
            (hits, found.files, found.truncated, found.modified.len())
        };
        let one = places(&query);
        assert_eq!((one.0.len(), one.1, one.2, one.3), (594, 171, false, 0));
        query.rules.threads = 8;
        assert_eq!(places(&query), one);
        query.rules.modified = true;
        assert_eq!(places(&query).3, 171);
        query.rules.limit = 100;
        let (hits, _, truncated, _) = places(&query);
        assert!(truncated);
        assert_eq!(hits, one.0[..100]);
        query.rules.limit = 594;
        assert!(!places(&query).2);
        query.rules.limit = usize::MAX;
        assert_eq!(places(&query).0, one.0);
    }

    #[test]
    fn a_changed_file_is_searched_again_on_its_own() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = crate::workspace::canonicalize(tmp.path())?;
        let (open, closed, gone) = (root.join("open"), root.join("closed"), root.join("gone"));
        fs::write(&closed, "x")?;
        let query = Query {
            term: "x".into(),
            replace: Some("Y".into()),
            preserve_case: true,
            ..Default::default()
        };
        let buffers = Buffers::from([(open.clone(), (4, "a X".into()))]);
        let paths = vec![open.clone(), gone, closed.clone()];
        let found = find_in(&query, paths, &buffers, |_| Encoding::Utf8, || false)?;
        assert_eq!((found.files, found.hits.len()), (2, 2));
        assert_eq!(found.hits[0].version, Some(4));
        assert_eq!(found.hits[0].replacement.as_deref(), Some("Y"));
        assert_eq!(
            (&found.hits[1].path, found.hits[1].version),
            (&closed, None)
        );
        assert_eq!(found.hits[1].replacement.as_deref(), Some("y"));
        Ok(())
    }

    #[test]
    fn folders_of_a_workspace_can_be_named() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let base = crate::workspace::canonicalize(tmp.path())?;
        for path in [
            "app/src/a",
            "app/lib/b",
            "web/src/c",
            "web/app/d",
            "web/[x]/e",
        ] {
            let path = base.join(path);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, "x")?;
        }
        let both = Project::open(vec![base.join("app"), base.join("web")])?;
        let one = Project::open(vec![base.join("web")])?;
        let files = |project: &Project, include: &str, exclude: &str| {
            let query = Query {
                term: "x".into(),
                include: include.into(),
                exclude: exclude.into(),
                ..Default::default()
            };
            let none = Buffers::new();
            let rules = Default::default();
            let found = find_all(project, &rules, &query, &none, |_| Encoding::Utf8, || false);
            let hits = found.unwrap().hits.into_iter();
            let names = hits.map(|hit| hit.path.file_name().unwrap().to_str().unwrap().to_owned());
            names.collect::<Vec<_>>().concat()
        };
        assert_eq!(files(&both, "", ""), "baedc");
        assert_eq!(files(&both, "./app", ""), "ba");
        assert_eq!(files(&both, "./web/src, ./app/lib", ""), "bc");
        assert_eq!(files(&both, "", "./app/src"), "bedc");
        assert_eq!(files(&both, "src", ""), "ac");
        // Without a root of that name, it is a folder in each root.
        assert_eq!(files(&both, "./src", ""), "ac");
        assert_eq!(files(&one, "./app", ""), "d");
        assert_eq!(files(&one, ".", ""), files(&one, "", ""));
        let path = |name: &str| base.join(name).to_string_lossy().into_owned();
        assert_eq!(files(&both, &path("web/src"), ""), "c");
        assert_eq!(files(&both, &path(""), ""), "baedc");
        assert_eq!(files(&both, &path("web"), &path("web/app")), "ec");
        assert_eq!(files(&both, &path("other"), ""), "");
        // The patterns that commands write find what they name.
        for (project, name, expected) in [
            (&both, "web/[x]", "e"),
            (&both, "app", "ba"),
            (&one, "web/[x]", "e"),
        ] {
            assert_eq!(
                files(project, &project.search_pattern(&base.join(name)), ""),
                expected
            );
        }
        assert_eq!(both.search_pattern(&base.join("web/src")), "./web/src");
        assert_eq!(one.search_pattern(&base.join("web/src")), "./src");
        assert_eq!(one.search_pattern(&base.join("web")), "");
        Ok(())
    }

    #[test]
    fn whole_lines_can_be_copied() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let long = "let example_of_a_long_beginning = value";
        fs::write(tmp.path().join("a"), format!("one\n{long} x\ntwo x\n"))?;
        let query = Query {
            term: r"x\ntwo|x".into(),
            regex: true,
            ..Default::default()
        };
        let hits = run(tmp.path(), &query).hits;
        let lines = full_lines(&hits, &Buffers::new(), |_| Encoding::Utf8);
        let first = format!("{long} x");
        assert_eq!(lines[0], std::slice::from_ref(&first));
        assert_eq!(lines[1], [first, "two x".into()]);
        assert_eq!(lines.last().unwrap(), &["two x"]);
        fs::write(tmp.path().join("a"), "changed")?;
        let lines = full_lines(&hits[1..2], &Buffers::new(), |_| Encoding::Utf8);
        assert_eq!(lines, [[hits[1].text.clone()]]);
        Ok(())
    }

    #[test]
    fn only_open_files_can_be_searched_in_a_folder() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = crate::workspace::canonicalize(tmp.path())?;
        fs::write(root.join("closed"), "x")?;
        let open = root.join("open");
        let buffers = Buffers::from([(open.clone(), (1, "x".into()))]);
        let mut query = Query {
            term: "x".into(),
            ..Default::default()
        };
        assert_eq!(find(&root, &query, &buffers, || false)?.files, 1);
        query.only_open = true;
        let hits = find(&root, &query, &buffers, || false)?.hits;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, open);
        Ok(())
    }

    #[test]
    fn invalid_patterns_and_overflowing_previews_fail_closed() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("a"), "x".repeat(MAX_MATCHES + 1)).unwrap();
        let mut query = Query {
            term: "x".into(),
            regex: true,
            ..Default::default()
        };
        let found = run(root.path(), &query);
        assert!(found.truncated);
        assert_eq!(found.hits.len(), MAX_MATCHES);
        assert!(
            find(root.path(), &query, &Buffers::new(), || true)
                .unwrap()
                .hits
                .is_empty()
        );
        for template in ["$1", "${unknown}", "${5}"] {
            query.replace = Some(template.into());
            assert!(find(root.path(), &query, &Buffers::new(), || false).is_err());
        }
        query.replace = None;
        query.include = "[".into();
        assert!(find(root.path(), &query, &Buffers::new(), || false).is_err());
        query.include.clear();
        query.term = "(".into();
        assert!(find(root.path(), &query, &Buffers::new(), || false).is_err());
        let re = Regex::new(".*").unwrap();
        assert!(
            expand(
                "$&$&",
                Some(&re),
                &re.captures("abc").unwrap(),
                &AtomicUsize::new(5)
            )
            .is_err()
        );
    }
}
