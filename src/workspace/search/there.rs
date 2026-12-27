//! What a search in a folder of another computer finds. Its server only sends
//! the lines with matches, so a file has to be read before something in it is
//! replaced.
use super::{
    lines::{Ready, Row},
    *,
};
use crate::{disk, remote};
use serde::Deserialize;
use std::{collections::HashSet, sync::Arc};

/// So many files are asked for their times together.
const TOGETHER: usize = 8;

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Line {
    /// Each match has eight numbers: its start and end in the file and in this
    /// text, by line and column. Long lines have gaps in the text.
    Found {
        text: String,
        found: Vec<[usize; 8]>,
    },
    /// Beside a match. This number counts from 1.
    Around { text: String, line: usize },
}

/// Everything that comes for one question.
#[derive(Default)]
pub struct Answer {
    pub files: BTreeMap<PathBuf, Vec<Line>>,
    pub names: Vec<PathBuf>,
    /// The open files that the search counts. Their texts are here.
    pub open: Vec<PathBuf>,
    pub limited: bool,
    /// Schemes that no extension can search.
    pub unable: Vec<String>,
}

impl Answer {
    /// Open files are searched together with those on this computer. Tells
    /// which count, and what is left of the answer.
    pub fn divide(mut self, buffers: &Buffers) -> (Buffers, Self) {
        let open: HashSet<_> = self.open.drain(..).collect();
        let counts = |path: &PathBuf| !remote::is(path) || open.contains(path);
        let mut buffers = buffers.clone();
        buffers.retain(|path, _| counts(path));
        buffers
            .books
            .retain(|path, book| !book.open || counts(path));
        (buffers, self)
    }
}

/// Where a line and a column of UTF-16 units are in a text.
fn offset(text: &str, pos: Pos) -> usize {
    let mut start = 0;
    for _ in 0..pos.line {
        match text[start..].find('\n') {
            Some(ix) => start += ix + 1,
            None => return text.len(),
        }
    }
    let mut units = 0;
    for (ix, c) in text[start..].char_indices() {
        if units >= pos.character || c == '\n' {
            return start + ix;
        }
        units += c.len_utf16();
    }
    text.len()
}

/// The lines around a place, without the last line break.
fn whole(text: &str, bytes: &Range<usize>) -> Range<usize> {
    let start = text[..bytes.start].rfind('\n').map_or(0, |ix| ix + 1);
    let end = text[bytes.end..].find('\n');
    start..end.map_or(text.len(), |ix| bytes.end + ix)
}

impl Match {
    /// The text looks as it did over there, as far as the results know.
    pub(super) fn is_shown_in(&self, text: &str) -> bool {
        let bytes = offset(text, self.start)..offset(text, self.end);
        bytes.start <= bytes.end
            && snippet(text, bytes) == (self.text.clone(), self.highlight.clone())
    }
}

impl Scan<'_> {
    fn there(&self, path: &Path, found: Vec<Line>) -> Result<Option<Scanned>> {
        let mut hits = vec![];
        let mut ready = Ready::new();
        for line in found {
            let (text, found) = match line {
                Line::Around { text, line } => {
                    let row = ready.entry(line.saturating_sub(1)).or_default();
                    row.text = text;
                    continue;
                }
                Line::Found { text, found } => (text, found),
            };
            let text: Arc<str> = text.replace("\r\n", "\n").into();
            let first = hits.len();
            for at in &found {
                let pos = |ix: usize| Pos {
                    line: at[ix],
                    character: at[ix + 1],
                };
                let bytes = offset(&text, pos(4))..offset(&text, pos(6));
                let bytes = bytes.start..bytes.end.max(bytes.start);
                let (snippet, highlight) = snippet(&text, bytes.clone());
                hits.push(Match {
                    path: path.to_owned(),
                    cell: None,
                    start: pos(0),
                    end: pos(2),
                    text: snippet,
                    highlight,
                    replacement: None,
                    replacement_lines: 0,
                    there: Some((text.clone(), whole(&text, &bytes))),
                    bytes,
                    digest: UNREAD,
                    version: None,
                    disk: None,
                });
            }
            self.propose(&text, &mut hits[first..])?;
            let Some(at) = found.first().filter(|_| self.query.editor.is_some()) else {
                continue;
            };
            let top = at[0].saturating_sub(at[4]);
            let mut start = 0;
            for (ix, line) in text
                .strip_suffix('\n')
                .unwrap_or(&text)
                .split('\n')
                .enumerate()
            {
                let row = ready.entry(top + ix).or_insert_with(|| Row {
                    text: line.to_owned(),
                    marks: vec![],
                });
                let end = start + line.len();
                for (ix, hit) in hits.iter().enumerate().skip(first) {
                    if hit.bytes.start <= end && hit.bytes.end >= start {
                        let from = hit.bytes.start.max(start) - start;
                        row.marks.push((ix, from..hit.bytes.end.min(end) - start));
                    }
                }
                start = end + 1;
            }
        }
        Ok((!hits.is_empty()).then_some(Scanned {
            hits,
            source: Source::Ready(ready),
            modified: None,
        }))
    }

    /// Show what would come in place of each match. The rest of the file can
    /// still change that.
    fn propose(&self, text: &str, hits: &mut [Match]) -> Result<()> {
        let Some(pattern) = &self.query.replace else {
            return Ok(());
        };
        let names: Vec<_> = self.regex.capture_names().flatten().collect();
        let names = self.query.regex.then_some(&*names);
        let mut hits = hits.iter_mut().peekable();
        self.each(text, |base, captures| {
            let bytes = captures.get(0).unwrap().range();
            let bytes = base + bytes.start..base + bytes.end;
            while hits.next_if(|hit| hit.bytes.start < bytes.start).is_some() {}
            if let Some(hit) = hits.next_if(|hit| hit.bytes == bytes) {
                let preserve = self.query.preserve_case;
                let text = replace::replacement(pattern, names, &captures, preserve, &self.budget)?;
                hit.replacement_lines = text.matches('\n').count();
                hit.replacement = Some(text.into());
            }
            Ok(hits.peek().is_some())
        })
    }
}

/// When the files changed. Each question takes its time.
fn times(paths: &[&PathBuf], stopped: &(impl Fn() -> bool + Sync)) -> HashMap<PathBuf, SystemTime> {
    let next = AtomicUsize::new(0);
    let known = Mutex::new(HashMap::new());
    std::thread::scope(|scope| {
        for _ in 0..TOGETHER.min(paths.len()) {
            scope.spawn(|| {
                while let Some(path) = paths.get(next.fetch_add(1, Ordering::Relaxed))
                    && !stopped()
                {
                    let meta = disk::metadata(path).ok();
                    if let Some(time) = meta.and_then(|meta| meta.modified) {
                        known.lock().unwrap().insert((*path).clone(), time);
                    }
                }
            });
        }
    });
    known.into_inner().unwrap()
}

/// Join what the server has found with the texts of open editors.
pub fn results(
    query: &Query,
    answer: Answer,
    buffers: &Buffers,
    stopped: impl Fn() -> bool + Sync,
) -> Result<Results> {
    let mut result = Results::new(query);
    if query.term.is_empty() {
        return Ok(result);
    }
    let scan = Scan::new(query, buffers)?;
    let found = answer.files.into_iter();
    let found = found.filter(|(path, _)| !buffers.is_known(path));
    let mut files: BTreeMap<_, _> = found.map(|(path, lines)| (path, Some(lines))).collect();
    files.extend(
        answer
            .open
            .into_iter()
            .filter(|path| buffers.is_known(path))
            .map(|path| (path, None)),
    );
    // The server knows nothing of the cells that were read there.
    let closed = buffers.books.iter().filter(|(_, book)| !book.open);
    files.extend(closed.map(|(path, _)| (path.clone(), None)));
    // Rerunning a saved search must never include its own results.
    if let Some(own) = query
        .editor
        .as_ref()
        .and_then(|editor| editor.path.as_ref())
    {
        files.remove(own);
    }
    let mut budget = MAX_SNAPSHOTS;
    for (path, lines) in files {
        if stopped() || result.truncated {
            break;
        }
        let scanned = match lines {
            Some(lines) => scan.there(&path, lines)?,
            None => scan.file(path, &|_| Encoding::Utf8, &stopped)?,
        };
        if let Some(scanned) = scanned {
            result.add(scanned, query, &mut budget, &stopped);
        }
    }
    result.truncated |= answer.limited;
    if query.rules.modified {
        let files = result.hits.chunk_by(|a, b| a.path == b.path);
        let paths = files.map(|group| &group[0].path);
        let paths: Vec<_> = paths
            .filter(|path| !result.modified.contains_key(*path))
            .collect();
        result.modified.extend(times(&paths, &stopped));
    }
    Ok(result)
}

/// Read the files of these matches if nobody has done so yet. This fails if a
/// match is gone. Files that an editor can't open only stay as `fixed`.
pub fn settle(
    query: &Query,
    hits: Vec<Match>,
    buffers: &Buffers,
    fallback: impl Fn(&Path) -> Encoding,
) -> Result<Vec<Match>> {
    if hits.iter().all(|hit| hit.there.is_none()) {
        return Ok(hits);
    }
    let mut scan = Scan::new(query, buffers)?;
    scan.limit = usize::MAX;
    let mut settled = Vec::with_capacity(hits.len());
    for group in hits.chunk_by(|a, b| a.path == b.path) {
        let path = &group[0].path;
        if group[0].there.is_none() {
            settled.extend_from_slice(group);
            continue;
        }
        let found = match buffers.get(path) {
            Some((version, text)) => {
                scan.text(path, text.clone(), Some(*version), None, &|| false)?
            }
            None => match document::read_as(path, None, fallback(path)) {
                Ok(file) => {
                    let saved = Some((file.encoding, file.original));
                    scan.text(path, file.text, None, saved, &|| false)?
                }
                Err(error) if error.is::<std::io::Error>() => return Err(error),
                Err(_) => {
                    settled.extend(group.iter().map(|hit| Match {
                        there: None,
                        replacement: None,
                        replacement_lines: 0,
                        ..hit.clone()
                    }));
                    continue;
                }
            },
        };
        let place = |hit: &Match| {
            let (start, end) = (hit.start, hit.end);
            (start.line, start.character, end.line, end.character)
        };
        let wanted: HashSet<_> = group.iter().map(place).collect();
        let found = found.into_iter().flat_map(|found| found.hits);
        let before = settled.len();
        settled.extend(found.filter(|hit| wanted.contains(&place(hit))));
        ensure!(
            settled.len() - before == group.len(),
            "{} changed. Refresh Search before replacing.",
            remote::label(path)
        );
    }
    Ok(settled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn path(name: &str) -> PathBuf {
        remote::path("test+box", &format!("/work/{name}")).unwrap()
    }

    fn query(term: &str) -> Query {
        Query {
            term: term.into(),
            regex: true,
            ..Default::default()
        }
    }

    fn answer(files: serde_json::Value, open: &[&str]) -> Answer {
        let files: BTreeMap<String, Vec<Line>> = serde_json::from_value(files).unwrap();
        Answer {
            files: files
                .into_iter()
                .map(|(name, lines)| (path(&name), lines))
                .collect(),
            open: open.iter().map(|name| path(name)).collect(),
            ..Default::default()
        }
    }

    fn shown(result: &Results) -> Vec<(String, usize, usize, String, Option<String>)> {
        let hits = result.hits.iter();
        hits.map(|hit| {
            let text = hit.text[hit.highlight.clone()].to_owned();
            let new = hit.replacement.as_ref().map(ToString::to_string);
            (
                remote::name(&hit.path),
                hit.start.line,
                hit.start.character,
                text,
                new,
            )
        })
        .collect()
    }

    #[test]
    fn lines_from_there_and_open_texts_are_one_result() -> Result<()> {
        let mut query = query(r"n(e+)dle");
        query.replace = Some("$1".into());
        let answer = answer(
            json!({
                "b.txt": [{"text": "é needle neeedle\r\n", "found":
                    [[4, 2, 4, 8, 0, 2, 0, 8], [4, 9, 4, 16, 0, 9, 0, 16]]}],
                // An editor has newer text.
                "open.txt": [{"text": "needle", "found": [[0, 0, 0, 6, 0, 0, 0, 6]]}],
            }),
            &["open.txt", "a.txt"],
        );
        let buffers = Buffers::from([
            (path("open.txt"), (3, "none".into())),
            (path("a.txt"), (1, "\nneedle".into())),
            (path("left-out.txt"), (1, "needle".into())),
        ]);
        let result = results(&query, answer, &buffers, || false)?;
        let hit = |name: &str, line, column, text: &str, new: &str| {
            (
                name.to_owned(),
                line,
                column,
                text.to_owned(),
                Some(new.to_owned()),
            )
        };
        assert_eq!(
            shown(&result),
            [
                hit("a.txt", 1, 0, "needle", "ee"),
                hit("b.txt", 4, 2, "needle", "ee"),
                hit("b.txt", 4, 9, "neeedle", "eee"),
            ]
        );
        assert_eq!((result.files, result.truncated), (2, false));
        let far = &result.hits[1];
        assert!(!far.fixed() && far.replacement_lines == 0);
        assert!(far.matches_text("\n\n\n\né needle neeedle\nmore"));
        assert!(!far.matches_text("\n\n\n\nè needle neeedle\nmore"));
        assert!(!far.matches_text(""));
        let lines = full_lines(&result.hits[1..], &Buffers::new(), |_| Encoding::Utf8);
        assert_eq!(lines, vec![vec!["é needle neeedle"]; 2]);
        Ok(())
    }

    #[test]
    fn a_search_editor_gets_the_lines_with_their_marks() -> Result<()> {
        let mut query = query(r"one\ntwo|x");
        query.editor = Some(EditorOptions {
            context: 1,
            path: Some(path("own.code-search")),
        });
        let around = |text: &str, line: usize| json!({"text": text, "line": line});
        let files = json!({
            "a.txt": [
                around("before", 1),
                {"text": "x one\ntwo x\n", "found":
                    [[1, 0, 1, 1, 0, 0, 0, 1], [1, 2, 2, 3, 0, 2, 1, 3], [2, 4, 2, 5, 1, 4, 1, 5]]},
                around("after", 4),
            ],
            "own.code-search": [{"text": "x", "found": [[0, 0, 0, 1, 0, 0, 0, 1]]}],
        });
        let result = results(&query, answer(files.clone(), &[]), &Buffers::new(), || {
            false
        })?;
        let lines = |result: &Results| -> Vec<_> {
            let lines = result.lines.iter().flatten();
            lines
                .map(|line| (line.number, line.text.clone(), line.marks.clone()))
                .collect()
        };
        let line =
            |number, text: &str, marks: &[Range<usize>]| (number, text.to_owned(), marks.to_vec());
        assert_eq!(
            lines(&result),
            [
                line(0, "before", &[]),
                line(1, "x one", &[0..1, 2..5]),
                line(2, "two x", &[0..3, 4..5]),
                line(3, "after", &[]),
            ]
        );
        assert_eq!(result.hits.len(), 3);

        // Without room for the others, their marks are gone as well.
        query.rules.limit = 1;
        let result = results(&query, answer(files, &[]), &Buffers::new(), || false)?;
        assert!(result.truncated && result.hits.len() == 1);
        let few: Vec<_> = lines(&result).iter().map(|line| line.2.len()).collect();
        assert_eq!(few, [0, 1, 0]);
        Ok(())
    }

    /// The same as for a file here, whose text the search has read.
    #[test]
    fn a_match_is_found_again_before_it_is_replaced() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = crate::workspace::canonicalize(dir.path())?.join("a.txt");
        fs::write(&file, "pin needle\r\nneedle\r\n")?;
        let mut query = query(r"needle$");
        query.replace = Some("pin".into());
        let line = json!([{"text": "needle", "found": [[1, 0, 1, 6, 0, 0, 0, 6]]}]);
        let answer = |line| Answer {
            files: BTreeMap::from([(file.clone(), serde_json::from_value(line).unwrap())]),
            ..Default::default()
        };
        let buffers = Buffers::new();
        let settle = |hits: &[Match], buffers: &Buffers| {
            settle(&query, hits.to_vec(), buffers, |_| Encoding::Utf8)
        };
        let found = results(&query, answer(line), &buffers, || false)?.hits;
        assert!(changes(&found, &buffers).is_err());
        let settled = settle(&found, &buffers)?;
        let change = changes(&settled, &buffers)?.pop().unwrap();
        assert_eq!(change.text, "pin needle\npin\n");
        assert_eq!(change.original.as_deref(), Some("pin needle\r\nneedle\r\n"));
        // An editor has opened it meanwhile.
        let open = Buffers::from([(file.clone(), (7, "\nneedle".into()))]);
        assert_eq!(changes(&settle(&found, &open)?, &open)?[0].version, Some(7));

        fs::write(&file, "needle\n")?;
        let error = settle(&found, &buffers).unwrap_err().to_string();
        assert!(
            error.ends_with("a.txt changed. Refresh Search before replacing."),
            "{error}"
        );
        fs::write(&file, b"\nneedle \xff\n")?;
        let settled = settle(&found, &buffers)?;
        assert!(settled[0].fixed() && settled[0].replacement.is_none());
        fs::remove_file(&file)?;
        assert!(settle(&found, &buffers).is_err());
        Ok(())
    }
}
