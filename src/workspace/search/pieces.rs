//! Files that an editor doesn't open, such as very long logs and texts with
//! broken letters. They are read piece by piece, and their matches are only
//! shown.
use super::*;
use std::io::Read as _;

const TEST: bool = cfg!(test);
/// Read together after the first bytes, which tell a text from other files.
const FIRST: usize = if TEST { 16 } else { 64 << 10 };
const PIECE: usize = if TEST { 64 } else { 8 << 20 };
/// A match over several lines can be this long.
const TAIL: usize = if TEST { 32 } else { 1 << 20 };
/// Longer lines are cut.
const LONGEST: usize = if TEST { 512 } else { 64 << 20 };

/// Lines of a file, with their numbers.
pub(super) type Lines = Vec<(usize, String)>;

/// Show whole lines to `visit`, with where they end if more follows. It says
/// how much of the text is done, or nothing to stop.
fn each_piece(
    path: &Path,
    fallback: Encoding,
    ahead: usize,
    stopped: &impl Fn() -> bool,
    mut visit: impl FnMut(&str, Option<usize>) -> Result<Option<usize>>,
) -> Result<()> {
    let mut file = fs::File::open(path)?;
    let mut decoder = fallback.codec().new_decoder();
    let mut page = fallback.page();
    let mut text = String::new();
    let mut size = FIRST;
    loop {
        if stopped() {
            return Ok(());
        }
        let mut bytes = Vec::with_capacity(size);
        (&mut file).take(size as u64).read_to_end(&mut bytes)?;
        let last = bytes.len() < size;
        if size == FIRST && encoding_rs::Encoding::for_bom(&bytes).is_some() {
            page = None;
        }
        if let Some(page) = page {
            bytes = page.text(&bytes).into_bytes();
        }
        size = PIECE;
        let held = text.ends_with('\r');
        let old = text.len() - usize::from(held);
        let room = decoder.max_utf8_buffer_length(bytes.len());
        text.reserve(room.context("This file is too large to search")?);
        let _ = decoder.decode_to_string(&bytes, &mut text, last);
        if text[old..].contains('\0') {
            return Ok(());
        }
        if text[old..].contains("\r\n") {
            let clean = text[old..].replace("\r\n", "\n");
            text.truncate(old);
            text.push_str(&clean);
        }
        if last {
            return visit(&text, None).map(drop);
        }
        let limit = text.floor_char_boundary(text.len().saturating_sub(ahead));
        let end = match text[..limit].rfind('\n') {
            Some(ix) => ix + 1,
            None if text.len() > LONGEST => limit,
            None => continue,
        };
        let Some(done) = visit(&text, Some(end))? else {
            return Ok(());
        };
        text.drain(..done);
    }
}

impl Scan<'_> {
    /// What VS Code finds with its search program, too.
    pub(super) fn pieces(
        &self,
        path: &Path,
        fallback: Encoding,
        stopped: &impl Fn() -> bool,
    ) -> Result<Option<Scanned>> {
        let mut hits = Vec::new();
        let mut pos = Pos::default();
        let ahead = if self.across { TAIL } else { 0 };
        let read = each_piece(path, fallback, ahead, stopped, |text, end| {
            let mut previous = 0;
            let mut go_on = true;
            let lines = match end {
                // What is behind the last line break belongs to the next piece.
                Some(end) if !self.across => {
                    &text[..end - usize::from(text[..end].ends_with('\n'))]
                }
                None if text.is_empty() && pos.character > 0 => return Ok(None),
                _ => text,
            };
            self.each(lines, |base, captures| {
                let bytes = captures.get(0).unwrap().range();
                let bytes = base + bytes.start..base + bytes.end;
                go_on = !stopped() && hits.len() <= self.limit;
                if !go_on || end.is_some_and(|end| bytes.start >= end) {
                    return Ok(false);
                }
                advance(&mut pos, &text[previous..bytes.start]);
                let start = pos;
                advance(&mut pos, &text[bytes.clone()]);
                previous = bytes.end;
                let (snippet, highlight) = snippet(text, bytes);
                hits.push(Match {
                    path: path.to_owned(),
                    cell: None,
                    start,
                    end: pos,
                    text: snippet,
                    highlight,
                    replacement: None,
                    replacement_lines: 0,
                    there: None,
                    bytes: 0..0,
                    digest: UNREAD,
                    version: None,
                    disk: Some((fallback, UNREAD)),
                });
                Ok(true)
            })?;
            let done = end.unwrap_or(text.len()).max(previous);
            advance(&mut pos, &text[previous..done]);
            Ok(go_on.then_some(done))
        });
        // Nobody can read some files, and others are gone by now.
        if read.is_err() || stopped() || hits.is_empty() {
            return Ok(None);
        }
        let lines = match &self.query.editor {
            Some(options) => around(path, fallback, &hits, options.context, stopped)?,
            None => Lines::new(),
        };
        let modified = self.modified(path);
        Ok(Some(Scanned {
            hits,
            source: Source::Lines(lines),
            modified,
        }))
    }
}

/// The lines with matches, and some before and after them.
fn around(
    path: &Path,
    fallback: Encoding,
    hits: &[Match],
    context: usize,
    stopped: &impl Fn() -> bool,
) -> Result<Lines> {
    let mut lines = Lines::new();
    let mut size = 0;
    let mut number = 0;
    let mut next = 0;
    each_piece(path, fallback, 0, stopped, |text, end| {
        let end = end.unwrap_or(text.len());
        for line in text[..end].split_inclusive('\n') {
            while hits
                .get(next)
                .is_some_and(|hit| hit.end.line + context < number)
            {
                next += 1;
            }
            let Some(hit) = hits.get(next) else {
                return Ok(None);
            };
            if hit.start.line <= number + context {
                size += line.len();
                lines.push((number, line.trim_end_matches('\n').to_owned()));
                // More than this is not kept anyway.
                if size > MAX_BYTES as usize || lines.len() > MAX_LINES {
                    return Ok(None);
                }
            }
            number += usize::from(line.ends_with('\n'));
        }
        Ok(Some(end))
    })?;
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search(root: &Path, term: &str, change: impl FnOnce(&mut Query)) -> Results {
        let mut query = Query {
            term: term.into(),
            ..Default::default()
        };
        change(&mut query);
        find(root, &query, &Buffers::new(), || false).unwrap()
    }

    fn places(found: &Results) -> Vec<(usize, usize, usize, usize)> {
        let place = |hit: &Match| {
            let (start, end) = (hit.start, hit.end);
            (start.line, start.character, end.line, end.character)
        };
        found.hits.iter().map(place).collect()
    }

    /// Texts that both ways can read have the same matches.
    #[test]
    fn pieces_find_what_a_whole_text_has() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut text = String::new();
        for line in 0..200 {
            text += &format!("{line} 🌍 größe, stone {}\r\n", "x".repeat(line % 23));
            if line % 7 == 0 {
                text += "\r\nend of\r\n";
            }
        }
        text += &"wide ".repeat(300);
        fs::write(dir.path().join("a.txt"), &text)?;
        let file = crate::workspace::canonicalize(dir.path().join("a.txt"))?;
        for (term, regex) in [
            ("stone", false),
            ("STONE", false),
            ("^$", true),
            (r"of$", true),
            (r"x+$", true),
            (r"^\d+ \W", true),
            (r"^end of\n\d+", true),
            (r"stone x*\n\n?", true),
            ("of\n", false),
        ] {
            let query = Query {
                term: term.into(),
                regex,
                ..Default::default()
            };
            let buffers = Buffers::new();
            let whole = find(dir.path(), &query, &buffers, || false)?;
            let scan = Scan::new(&query, &buffers)?;
            let found = scan.pieces(&file, Encoding::Utf8, &|| false)?;
            let pieces = Results {
                hits: found.unwrap().hits,
                ..Default::default()
            };
            assert_eq!(places(&pieces), places(&whole), "{term}");
            let texts = |found: &Results| -> Vec<_> {
                let shown = |hit: &Match| hit.text[hit.highlight.clone()].to_owned();
                found.hits.iter().map(shown).collect()
            };
            assert_eq!(texts(&pieces), texts(&whole), "{term}");
        }
        // Words in a line that is cut are found, except the ones at a cut.
        let buffers = Buffers::new();
        let query = Query {
            term: "wide".into(),
            ..Default::default()
        };
        let found = Scan::new(&query, &buffers)?.pieces(&file, Encoding::Utf8, &|| false)?;
        assert!(found.unwrap().hits.len() > 290);
        Ok(())
    }

    #[test]
    fn broken_letters_hide_nothing_and_are_never_changed() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let old = b"first\ncaf\xe9 needle\nlast\n";
        fs::write(dir.path().join("old.txt"), old)?;
        fs::write(dir.path().join("new.txt"), "a needle\n")?;
        fs::write(dir.path().join("program"), b"\x7fELF\0\xff needle\n")?;
        let found = search(dir.path(), "needle", |query| {
            query.replace = Some("pin".into());
            query.editor = Some(EditorOptions {
                context: 1,
                path: None,
            });
        });
        assert_eq!(places(&found), [(0, 2, 0, 8), (1, 5, 1, 11)]);
        let [new, old] = &found.hits[..] else {
            panic!("{:?}", found.hits);
        };
        assert!(!new.fixed() && old.fixed() && old.replacement.is_none());
        assert_eq!(old.text, "caf\u{fffd} needle");
        let lines = found.lines.as_ref().unwrap();
        let lines: Vec<_> = (lines.iter().filter(|line| line.file == 1))
            .map(|line| (line.number, line.matched(), line.text.as_str()))
            .collect();
        assert_eq!(
            lines,
            [
                (0, false, "first"),
                (1, true, "caf\u{fffd} needle"),
                (2, false, "last")
            ]
        );
        // The reason comes from the file itself.
        let error = preview(std::slice::from_ref(old), &Buffers::new());
        let error = error.err().unwrap().to_string();
        assert!(error.starts_with("Invalid UTF-8"), "{error}");
        Ok(())
    }
}
