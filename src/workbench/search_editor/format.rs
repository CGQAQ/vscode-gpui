//! Code - OSS 1.150 searchEditorSerialization.ts. Saved body lines are
//! presentation text, never trusted file names, URIs or editor commands.
use super::*;
use anyhow::{Context as _, Result, bail, ensure};
use std::fmt::Write as _;

// The document reader normalizes the BOM and CRLF before parsing.
pub(super) fn parse(text: &str) -> Result<(Query, Vec<Row>)> {
    let (header, body) = text
        .split_once("\n\n")
        .context("Missing search header separator")?;
    ensure!(header.starts_with("# Query: "), "Missing search query");
    let mut query = Query::default();
    let mut options = EditorOptions::default();
    let mut seen = std::collections::HashSet::new();
    for line in header.lines() {
        let (key, value) = line.split_once(": ").context("Invalid search header")?;
        ensure!(seen.insert(key), "Duplicate search header {key}");
        ensure!(
            !value.contains('\r') && (key == "# Query" || !value.contains('\t')),
            "Unsupported search header whitespace"
        );
        match key {
            "# Query" => {
                let mut chars = value.chars();
                while let Some(c) = chars.next() {
                    query.term.push(if c == '\\' {
                        match chars.next() {
                            Some('n') => '\n',
                            Some('\\') => '\\',
                            _ => bail!("Invalid escape in search query"),
                        }
                    } else {
                        c
                    });
                }
            }
            "# Flags" => {
                for flag in value.split_whitespace() {
                    match flag {
                        "CaseSensitive" => query.case = true,
                        "RegExp" => query.regex = true,
                        "WordMatch" => query.word = true,
                        "OpenEditors" => query.only_open = true,
                        "IgnoreExcludeSettings" => query.ignore_excludes = true,
                        _ => bail!("Unsupported search flag {flag}"),
                    }
                }
            }
            "# Including" => query.include = value.into(),
            "# Excluding" => query.exclude = value.into(),
            "# ContextLines" => {
                options.context = value.parse().context("Invalid context line count")?
            }
            _ => bail!("Unsupported search header {key}"),
        }
    }
    query.editor = Some(options);
    let mut start = header.len() + 2;
    let mut rows = Vec::new();
    for line in body.split_terminator('\n') {
        ensure!(rows.len() < 250_000, "Too many saved result lines");
        let end = start + line.len();
        rows.push(Row::Snapshot { start, end });
        start = end + 1;
    }
    Ok((query, rows))
}

fn label(project: &workspace::Project, path: &Path) -> Result<String> {
    let root = project
        .folder(path)
        .context("The workspace changed. Run the search again.")?;
    let relative = path
        .strip_prefix(&root.path)?
        .to_str()
        .context("The path cannot be saved as text")?;
    let label = if project.folders.len() > 1 {
        format!("{} • {relative}", root.name)
    } else {
        relative.to_owned()
    };
    ensure!(
        !label.contains(['\n', '\r']),
        "A file name contains a line break"
    );
    Ok(label)
}

pub(super) fn serialize(
    query: &Query,
    matches: &[Match],
    lines: &[SourceLine],
    project: &workspace::Project,
    truncated: bool,
) -> Result<String> {
    let options = query.editor.as_ref().context("Missing editor settings")?;
    ensure!(
        !query.term.contains('\r')
            && !query.include.contains(['\n', '\r', '\t'])
            && !query.exclude.contains(['\n', '\r', '\t']),
        "Remove line breaks or tabs from the file filters before saving"
    );
    let mut out = format!(
        "# Query: {}\n",
        query.term.replace('\\', "\\\\").replace('\n', "\\n")
    );
    let flags = [
        (query.case, "CaseSensitive"),
        (query.word, "WordMatch"),
        (query.regex, "RegExp"),
        (query.only_open, "OpenEditors"),
        (query.ignore_excludes, "IgnoreExcludeSettings"),
    ]
    .into_iter()
    .filter_map(|(on, flag)| on.then_some(flag))
    .collect::<Vec<_>>();
    if !flags.is_empty() {
        writeln!(out, "# Flags: {}", flags.join(" "))?;
    }
    if !query.include.is_empty() {
        writeln!(out, "# Including: {}", query.include)?;
    }
    if !query.exclude.is_empty() {
        writeln!(out, "# Excluding: {}", query.exclude)?;
    }
    if options.context > 0 {
        writeln!(out, "# ContextLines: {}", options.context)?;
    }
    out.push('\n');
    out.push_str(&body(matches, lines, project, truncated)?.0);
    ensure!(
        out.len() <= crate::document::MOST,
        "This result set exceeds the 50 MiB editor limit"
    );
    Ok(out)
}

/// What a line of the text stands for.
#[derive(Clone, Copy)]
pub(in crate::workbench) enum Part {
    Other,
    /// The file of this match.
    File(usize),
    /// A line of a file by its number in the list, and how long the text in
    /// front of it is.
    Source(usize, usize),
}

/// The text without the search itself.
pub(in crate::workbench) fn body(
    matches: &[Match],
    lines: &[SourceLine],
    project: &workspace::Project,
    truncated: bool,
) -> Result<(String, Vec<Part>)> {
    let mut out = String::new();
    let files = lines.chunk_by(|a, b| a.file == b.file).count();
    if matches.is_empty() {
        out.push_str("No Results\n");
        return Ok((out, vec![Part::Other]));
    }
    let mut parts = vec![Part::Other];
    ensure!(files != 0, "This result set is too large to save");
    let count = matches.len();
    writeln!(
        out,
        "{count} result{} - {files} file{}",
        if count == 1 { "" } else { "s" },
        if files == 1 { "" } else { "s" }
    )?;
    if truncated {
        out.push_str("The result set only contains a subset of all matches. Be more specific in your search to narrow down the results.\n");
        parts.push(Part::Other);
    }
    let mut index = 0;
    for file in lines.chunk_by(|a, b| a.file == b.file) {
        let path = &matches[file[0].file].path;
        writeln!(out, "\n{}:", label(project, path)?)?;
        parts.extend([Part::Other, Part::File(file[0].file)]);
        let last_match = file
            .iter()
            .rev()
            .find(|line| line.matched)
            .context("Missing match line")?
            .number;
        let width = (last_match + 1).to_string().len();
        let mut previous = None;
        for line in file {
            if !line.matched && previous.is_some_and(|prev| line.number != prev + 1) {
                out.push('\n');
                parts.push(Part::Other);
            }
            let number = line.number + 1;
            let marker = if line.matched { ':' } else { ' ' };
            let width = if line.number > last_match { 0 } else { width };
            let start = out.len();
            write!(out, "  {number:>width$}{marker} ")?;
            parts.push(Part::Source(index, out.len() - start));
            writeln!(out, "{}", line.text)?;
            previous = Some(line.number);
            index += 1;
        }
        ensure!(
            out.len() <= crate::document::MOST,
            "This result set exceeds the 50 MiB editor limit"
        );
    }
    Ok((out, parts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::search::{Buffers, find, find_all};
    use std::fs;

    #[test]
    fn filters_that_cannot_be_reopened_are_rejected_before_saving() {
        let (mut query, _) = parse("# Query: needle\n\n").unwrap();
        let project = workspace::Project::single("unused".into());
        query.include = "a\tb".into();
        assert!(serialize(&query, &[], &[], &project, false).is_err());
        query.exclude = std::mem::take(&mut query.include);
        assert!(serialize(&query, &[], &[], &project, false).is_err());
    }

    #[test]
    fn header_escapes_and_preserves_every_search_flag() -> Result<()> {
        let header = concat!(
            "# Query: a\\\\b\\nc\n",
            "# Flags: CaseSensitive WordMatch RegExp OpenEditors IgnoreExcludeSettings\n",
            "# Including: *.{txt,md}\n# Excluding: ./private/**\n# ContextLines: 3\n\n",
        );
        let text = format!("{header}No Results\n");
        let (query, rows) = parse(&text)?;
        assert_eq!(query.term, "a\\b\nc");
        assert!(query.regex && query.word && query.case);
        assert_eq!(query.include, "*.{txt,md}");
        assert_eq!(query.exclude, "./private/**");
        let options = query.editor.as_ref().unwrap();
        assert!(query.only_open && query.ignore_excludes);
        assert_eq!(options.context, 3);
        assert_eq!(
            rows,
            [Row::Snapshot {
                start: header.len(),
                end: header.len() + 10
            }]
        );
        assert_eq!(
            serialize(
                &query,
                &[],
                &[],
                &workspace::Project::single("unused".into()),
                false
            )?,
            text
        );
        for invalid in [
            "ordinary file\n",
            "# Query: a\\b\n\n",
            "# Query: x\n# Flags: Future\n\n",
            "# Query: x\n# ContextLines: -1\n\n",
            "# Query: a\n# Query: b\n\n",
        ] {
            assert!(parse(invalid).is_err(), "{invalid:?}");
        }
        Ok(())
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
        let rows = result_rows(&result.hits, &lines);
        assert!(matches!(rows[0], Row::File { first: 0, count: 4 }));
        assert_eq!(next_row(&rows, None, false, false), Some(2));
        assert_eq!(next_row(&rows, Some(3), false, false), Some(5));
        let saved = serialize(&query, &result.hits, &lines, &project, false)?;
        assert_eq!(
            saved,
            concat!(
                "# Query: hit\n# ContextLines: 1\n\n4 results - 1 file\n\nnotes.txt:\n",
                "  1  first\n  2: 😀 hit hit\n  3  between\n  4: hit\n  5  after\n\n",
                "  7  prefix\n  8: hit\n  9  suffix\n"
            )
        );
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
        let text = serialize(
            &query,
            &result.hits,
            &result.lines.unwrap(),
            &project,
            false,
        )?;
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
        assert!(lines.iter().all(|l| l.matched));
        assert_eq!(lines[1].text, "end");
        Ok(())
    }
}
