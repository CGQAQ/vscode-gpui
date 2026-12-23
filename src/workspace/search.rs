//! A search result is also a replace preview. Only exact, still-current byte
//! ranges can be applied. The caller commits all changes through workspace_edit.
use super::{Excludes, Project, search_files};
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
    collections::HashMap,
    ops::Range,
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 16 * 1024 * 1024;
const MAX_EDIT_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_MATCHES: usize = 5_000;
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
    pub replace: Option<String>,
    pub editor: Option<EditorOptions>,
}

#[derive(Clone, Default, PartialEq)]
pub struct EditorOptions {
    pub context: usize,
    pub only_open: bool,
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

impl Match {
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
}

// Bound both memory and the size of a saved .code-search snapshot. Exceeding
// the bound still leaves the normal clipped, navigable matches available.
fn collect_lines(
    result: &mut Results,
    first: usize,
    text: &str,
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
    for (number, line) in text.split('\n').enumerate() {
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
            if lines.len() >= 100_000 {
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

fn globs(root: &Path, field: &str) -> Result<Gitignore> {
    let mut builder = GitignoreBuilder::new(root);
    builder.allow_unclosed_class(false);
    for glob in split_patterns(field) {
        let line = if let Some(anchored) = glob.strip_prefix("./") {
            format!("/{anchored}")
        } else if glob.starts_with(['!', '#']) {
            format!("\\{glob}")
        } else {
            glob.to_owned()
        };
        builder.add_line(None, &line)?;
    }
    builder.build().map_err(Into::into)
}

// Bound each expansion before appending. A large capture repeated in a small
// template can otherwise allocate many times the size of the source file.
fn expand(
    template: &str,
    regex: Option<&Regex>,
    captures: &Captures<'_>,
    budget: &mut usize,
) -> Result<String> {
    let mut result = String::new();
    let mut append = |s: &str| -> Result<()> {
        *budget = budget
            .checked_sub(s.len())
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
    let mut parts = text.split('\n');
    pos.character += parts.next().unwrap().encode_utf16().count();
    for line in parts {
        pos.line += 1;
        pos.character = line.encode_utf16().count();
    }
}

#[cfg(test)]
pub fn find(
    root: &Path,
    query: &Query,
    buffers: &Buffers,
    cancelled: impl Fn() -> bool,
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

pub fn find_all(
    project: &Project,
    exclusions: &Excludes,
    query: &Query,
    buffers: &Buffers,
    fallback: impl Fn(&Path) -> Encoding,
    cancelled: impl Fn() -> bool,
) -> Result<Results> {
    let mut result = Results::default();
    if query.term.is_empty() {
        return Ok(result);
    }
    let mut pattern = if query.regex {
        query.term.clone()
    } else {
        regex::escape(&query.term)
    };
    if query.word {
        pattern = format!(r"\b(?:{pattern})\b");
    }
    let regex = RegexBuilder::new(&pattern)
        .case_insensitive(!query.case)
        .multi_line(true)
        .build()?;
    let mut budget = MAX_EDIT_BYTES;
    let mut snapshot_budget = MAX_BYTES as usize;
    let options = query.editor.as_ref();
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
    for (root, folder) in scopes {
        let include = globs(&root, &query.include)?;
        let exclude = globs(&root, &query.exclude)?;
        let paths: Box<dyn Iterator<Item = PathBuf> + '_> =
            if folder.is_none() || options.is_some_and(|o| o.only_open) {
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
                    Some(MAX_BYTES),
                    query.ignore_excludes,
                    &cancelled,
                ))
            };
        for path in paths {
            // Rerunning a saved search must never recursively include its own results.
            if options.and_then(|o| o.path.as_ref()) == Some(&path) {
                continue;
            }
            if cancelled() {
                return Ok(result);
            }
            if (!include.is_empty()
                && !include
                    .matched_path_or_any_parents(&path, false)
                    .is_ignore())
                || exclude
                    .matched_path_or_any_parents(&path, false)
                    .is_ignore()
            {
                continue;
            }
            let (version, text, saved) = if let Some((v, text)) = buffers.get(&path) {
                (Some(*v), text.clone(), None)
            } else {
                let Ok(file) = document::read_as(&path, None, fallback(&path)) else {
                    continue;
                };
                (None, file.text, Some((file.encoding, file.original)))
            };
            let first = result.hits.len();
            let mut digest = None;
            let mut pos = Pos::default();
            let mut previous = 0;
            for captures in regex.captures_iter(&text) {
                if cancelled() {
                    return Ok(result);
                }
                if result.hits.len() == MAX_MATCHES {
                    result.truncated = true;
                    break;
                }
                let (digest, disk) = *digest.get_or_insert_with(|| {
                    result.files += 1;
                    // A search can become stale even if only the BOM or line
                    // endings changed. The normalized hash also allows opening
                    // a closed result before applying a replacement.
                    let disk = saved
                        .as_ref()
                        .map(|(encoding, raw)| (*encoding, Sha256::digest(raw.as_bytes()).into()));
                    (Sha256::digest(text.as_bytes()).into(), disk)
                });
                let bytes = captures.get(0).unwrap().range();
                advance(&mut pos, &text[previous..bytes.start]);
                let start = pos;
                advance(&mut pos, &text[bytes.clone()]);
                previous = bytes.end;
                // Clip the context before copying, including for minified files.
                let leading = &text[..bytes.start];
                let offset = leading
                    .char_indices()
                    .rev()
                    .take(32)
                    .take_while(|(_, c)| *c != '\n')
                    .last()
                    .map_or(bytes.start, |(i, _)| i);
                let mut snippet = text[offset..bytes.start].to_owned();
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
                            .take(80)
                            .take_while(|c| *c != '\n'),
                    );
                }
                let replacement = query
                    .replace
                    .as_ref()
                    .map(|r| expand(r, query.regex.then_some(&regex), &captures, &mut budget))
                    .transpose()?;
                result.hits.push(Match {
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
            }
            if let Some(options) = options {
                collect_lines(
                    &mut result,
                    first,
                    &text,
                    options.context,
                    &mut snapshot_budget,
                    &cancelled,
                );
            }
            if result.truncated {
                return Ok(result);
            }
        }
    }
    Ok(result)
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
            total <= MAX_EDIT_BYTES && changes.len() < 100,
            "Narrow the search to replace up to 100 files and 64 MiB at a time."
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
        assert!(expand("$&$&", Some(&re), &re.captures("abc").unwrap(), &mut 5).is_err());
    }
}
