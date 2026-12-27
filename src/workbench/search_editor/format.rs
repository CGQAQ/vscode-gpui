//! The text of a Search Editor and of a `.code-search` file, as in
//! searchEditorSerialization.ts of Code - OSS.
use super::*;
use anyhow::{Result, bail};
use std::{fmt::Write as _, ops::Range};

/// What a file says about the search, and the results after the first empty
/// line. Other lines before it mean nothing.
pub(super) fn parse(text: &str) -> Result<(Query, String)> {
    let mut query = Query::default();
    let mut options = EditorOptions::default();
    let mut rest = text;
    while let Some((line, after)) = rest.split_once('\n') {
        rest = after;
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.is_empty() {
            query.editor = Some(options);
            return Ok((query, rest.to_owned()));
        }
        header_line(line, &mut query, &mut options)?;
    }
    header_line(rest, &mut query, &mut options)?;
    query.editor = Some(options);
    Ok((query, String::new()))
}

fn header_line(line: &str, query: &mut Query, options: &mut EditorOptions) -> Result<()> {
    let line = line
        .strip_prefix("# ")
        .and_then(|line| line.split_once(": "));
    let Some((key, value)) = line else {
        return Ok(());
    };
    match key {
        "Query" => query.term = unescape(value)?,
        "Including" => query.include = value.to_owned(),
        "Excluding" => query.exclude = value.to_owned(),
        "ContextLines" => options.context = value.trim().parse().unwrap_or(0),
        "Flags" => {
            query.regex = value.contains("RegExp");
            query.case = value.contains("CaseSensitive");
            query.word = value.contains("WordMatch");
            query.only_open = value.contains("OpenEditors");
            query.ignore_excludes = value.contains("IgnoreExcludeSettings");
        }
        _ => {}
    }
    Ok(())
}

fn unescape(value: &str) -> Result<String> {
    let mut term = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        term.push(match c {
            '\\' => match chars.next() {
                Some('n') => '\n',
                Some('\\') => '\\',
                _ => bail!(r"All backslashes in Query string must be escaped (\\)"),
            },
            c => c,
        });
    }
    Ok(term)
}

/// The first lines of a file, up to and with the empty one.
pub(super) fn header(query: &Query) -> String {
    let term = query.term.replace('\\', "\\\\").replace('\n', "\\n");
    let mut out = format!("# Query: {term}\n");
    let flags = [
        (query.case, "CaseSensitive"),
        (query.word, "WordMatch"),
        (query.regex, "RegExp"),
        (query.only_open, "OpenEditors"),
        (query.ignore_excludes, "IgnoreExcludeSettings"),
    ];
    let flags = flags.iter().filter_map(|(on, flag)| on.then_some(*flag));
    let flags = flags.collect::<Vec<_>>().join(" ");
    let context = query.editor.as_ref().map_or(0, |editor| editor.context);
    for (key, value) in [
        ("Flags", flags),
        ("Including", query.include.replace('\n', " ")),
        ("Excluding", query.exclude.replace('\n', " ")),
        (
            "ContextLines",
            match context {
                0 => String::new(),
                lines => lines.to_string(),
            },
        ),
    ] {
        if !value.is_empty() {
            let _ = writeln!(out, "# {key}: {value}");
        }
    }
    out.push('\n');
    out
}

pub(super) const PART: &str = "The result set only contains a subset of all matches. Be more specific in your search to narrow down the results.";

/// The text with the results, and where the matches are in it.
pub(super) fn results(
    matches: &[Match],
    lines: &[SourceLine],
    project: &workspace::Project,
    notes: &[&str],
) -> (String, Vec<Range<usize>>) {
    let mut marks = Vec::with_capacity(matches.len());
    let mut out = match (
        matches.len(),
        lines.chunk_by(|a, b| a.file == b.file).count(),
    ) {
        (0, _) => "No Results\n".to_owned(),
        (count, files) => format!(
            "{count} result{} - {files} file{}\n",
            if count == 1 { "" } else { "s" },
            if files == 1 { "" } else { "s" }
        ),
    };
    for note in notes {
        out.push_str(note);
        out.push('\n');
    }
    for file in lines.chunk_by(|a, b| a.file == b.file) {
        let path = &matches[file[0].file].path;
        let _ = writeln!(out, "\n{}:", project.label(path));
        // The lines of each cell in a notebook have numbers of their own.
        for (ix, text) in file.chunk_by(|a, b| a.cell == b.cell).enumerate() {
            if ix > 0 {
                out.push('\n');
            }
            write_lines(text, &mut out, &mut marks);
        }
    }
    (out, marks)
}

fn write_lines(lines: &[SourceLine], out: &mut String, marks: &mut Vec<Range<usize>>) {
    let last_match = lines.iter().rfind(|line| line.matched());
    let last_match = last_match.map_or(0, |line| line.number);
    let width = (last_match + 1).to_string().len();
    let mut previous = None;
    for line in lines {
        let matched = line.matched();
        if !matched && previous.is_some_and(|previous| line.number != previous + 1) {
            out.push('\n');
        }
        let number = line.number + 1;
        let marker = if matched { ':' } else { ' ' };
        let width = if line.number > last_match { 0 } else { width };
        let _ = write!(out, "  {number:>width$}{marker} ");
        // A match that ends with a line break adds nothing here.
        let seen = line.marks.iter().filter(|mark| mark.end > 0);
        marks.extend(seen.map(|mark| out.len() + mark.start..out.len() + mark.end));
        out.push_str(&line.text);
        out.push('\n');
        previous = Some(line.number);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::search::{Buffers, find, find_all};
    use std::fs;

    #[test]
    fn the_header_keeps_every_choice_of_a_search() {
        let first = concat!(
            "# Query: a\\\\b\\nc\n",
            "# Flags: CaseSensitive WordMatch RegExp OpenEditors IgnoreExcludeSettings\n",
            "# Including: *.{txt,md}\n# Excluding: ./private/**\n# ContextLines: 3\n\n",
        );
        let (query, text) = parse(&format!("{first}No Results\n")).unwrap();
        assert_eq!(query.term, "a\\b\nc");
        assert!(query.regex && query.word && query.case);
        assert_eq!(query.include, "*.{txt,md}");
        assert_eq!(query.exclude, "./private/**");
        assert!(query.only_open && query.ignore_excludes);
        assert_eq!(query.editor.as_ref().unwrap().context, 3);
        assert_eq!(text, "No Results\n");
        assert_eq!(header(&query), first);
        assert_eq!(header(&Query::default()), "# Query: \n\n");
    }

    #[test]
    fn a_file_that_somebody_changed_is_read_as_far_as_it_goes() {
        let read = |text| parse(text).unwrap();
        let (query, text) = read("ordinary file\n");
        assert_eq!((query.term.as_str(), text.as_str()), ("", ""));
        let (query, text) = read(concat!(
            "# Query: a\r\n# Flags: Future\r\n# ContextLines: -1\r\n",
            "note\r\n# Query: b\r\n\r\nmy own words\r\n\r\n# Query: c\r\n",
        ));
        assert_eq!(query.term, "b");
        assert_eq!(query.editor.unwrap().context, 0);
        assert_eq!(text, "my own words\r\n\r\n# Query: c\r\n");
        assert_eq!(read("# Query: a").0.term, "a");
        assert!(parse("# Query: a\\b\n\n").is_err());
    }

    #[test]
    fn captures_distinct_source_lines_groups_and_overlap_from_drafts() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = workspace::canonicalize(temp.path())?;
        let path = root.join("notes.txt");
        fs::write(&path, "unchanged on disk")?;
        let draft = "first\n😀 hit hit\nbetween\nhit\nafter\nskip\nprefix\nhit\nsuffix";
        let buffers = Buffers::from([(path.clone(), (7, draft.into()))]);
        let project = workspace::Project::single(root.clone());
        let query = Query {
            term: "hit".into(),
            editor: Some(EditorOptions {
                context: 1,
                ..Default::default()
            }),
            ..Default::default()
        };
        let result = find(&root, &query, &buffers, || false)?;
        let lines = result.lines.unwrap();
        assert_eq!(result.hits.len(), 4);
        assert_eq!(
            lines.iter().map(|line| line.number).collect::<Vec<_>>(),
            [0, 1, 2, 3, 4, 6, 7, 8]
        );
        let (text, marks) = results(&result.hits, &lines, &project, &[]);
        assert_eq!(
            text,
            concat!(
                "4 results - 1 file\n\nnotes.txt:\n",
                "  1  first\n  2: 😀 hit hit\n  3  between\n  4: hit\n  5  after\n\n",
                "  7  prefix\n  8: hit\n  9  suffix\n"
            )
        );
        assert_eq!(marks.len(), 4);
        assert!(marks.iter().all(|mark| &text[mark.clone()] == "hit"));
        let (text, _) = results(&result.hits, &lines, &project, &[PART]);
        assert!(text.starts_with("4 results - 1 file\nThe result set only contains"));
        assert!(text.contains("your search to narrow down the results.\n\nnotes.txt:\n"));
        let nothing = results(&[], &[], &project, &[]);
        assert_eq!(nothing, ("No Results\n".to_owned(), Vec::new()));
        assert_eq!(fs::read_to_string(&path)?, "unchanged on disk");
        Ok(())
    }

    #[test]
    fn multi_root_labels_open_editors_and_excluding_the_saved_search_itself() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = workspace::canonicalize(temp.path())?;
        let a = root.join("api");
        let b = root.join("web");
        fs::create_dir(&a)?;
        fs::create_dir(&b)?;
        let saved = a.join("test.code-search");
        fs::write(&saved, "# Query: item\n\nNo Results\n")?;
        for folder in [&a, &b] {
            fs::write(folder.join("same.txt"), "item")?;
        }
        let project = workspace::Project::open(vec![a.clone(), b.clone()])?;
        let mut query = Query {
            term: "item".into(),
            editor: Some(EditorOptions {
                path: Some(saved),
                ..Default::default()
            }),
            ..Default::default()
        };
        let buffers = Buffers::from([(b.join("same.txt"), (9, "item open".into()))]);
        let run = |query: &Query| {
            find_all(
                &project,
                &Default::default(),
                query,
                &buffers,
                |_| document::Encoding::Utf8,
                || false,
            )
        };
        let result = run(&query)?;
        assert_eq!(result.files, 2);
        let lines = result.lines.unwrap();
        let (text, _) = results(&result.hits, &lines, &project, &[]);
        assert!(text.contains("api • same.txt:\n  1: item\n\nweb • same.txt:\n  1: item open\n"));
        query.only_open = true;
        let open = run(&query)?;
        assert_eq!(open.files, 1);
        assert_eq!(open.hits[0].path, b.join("same.txt"));
        Ok(())
    }

    #[test]
    fn multiline_results_capture_every_line_even_with_context_off() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = workspace::canonicalize(temp.path())?;
        fs::write(root.join("word.txt"), "before\nstart _\nend\nafter")?;
        let query = Query {
            term: "_\nend".into(),
            editor: Some(Default::default()),
            ..Default::default()
        };
        let found = find(&root, &query, &Default::default(), || false)?;
        let lines = found.lines.unwrap();
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(SourceLine::matched));
        let project = workspace::Project::single(root);
        let (text, marks) = results(&found.hits, &lines, &project, &[]);
        assert_eq!(
            text,
            "1 result - 1 file\n\nword.txt:\n  2: start _\n  3: end\n"
        );
        let marked = marks.iter().map(|mark| &text[mark.clone()]);
        assert_eq!(marked.collect::<Vec<_>>(), ["_", "end"]);
        Ok(())
    }
}
