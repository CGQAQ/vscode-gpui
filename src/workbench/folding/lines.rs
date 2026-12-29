//! Parts of a text that fold by their indentation, and between the markers
//! that a language has for regions, as Code - OSS finds them.
use super::Ranges;
use crate::{host::PatternSource, workbench::auto_indent};
use gpui_kit::component::input::FoldRange;
use std::collections::BTreeMap;

/// What a language says about its lines.
#[derive(Clone, Debug, Default, PartialEq)]
pub(in crate::workbench) struct Rules {
    /// Empty lines after a block stay when it folds.
    pub off_side: bool,
    /// The first and the last line of a region.
    pub region: Option<[PatternSource; 2]>,
    /// How a comment of several lines starts.
    pub comment: Option<String>,
}

struct Part {
    /// `REGION` for one that waits for its first line.
    indent: isize,
    /// The first line after it.
    end: usize,
    line: usize,
}

const REGION: isize = -2;

/// The columns before the text of a line that has any.
fn indent(line: &str, size: usize) -> Option<usize> {
    let mut width = 0;
    for byte in line.bytes() {
        match byte {
            b' ' => width += 1,
            b'\t' => width += size - width % size,
            b'\r' => {}
            _ => return Some(width),
        }
    }
    None
}

pub(super) fn ranges(text: &str, size: usize, limit: usize, rules: &Rules) -> Ranges {
    let lines: Vec<_> = text.split('\n').collect();
    let patterns = rules
        .region
        .as_ref()
        .and_then(|[start, end]| Some((auto_indent::pattern(start)?, auto_indent::pattern(end)?)));
    let mut found = vec![];
    // Upwards from the last line, so the end of a part is known at its start.
    let mut open = vec![Part {
        indent: -1,
        end: lines.len(),
        line: lines.len(),
    }];
    for (line, content) in lines.iter().enumerate().rev() {
        let Some(indent) = indent(content, size) else {
            if rules.off_side {
                open.last_mut().unwrap().end = line;
            }
            continue;
        };
        let mut kind = None;
        if let Some((start, end)) = &patterns {
            let content = content.trim_end_matches('\r');
            if start.test(content) {
                kind = Some("region");
                if let Some(at) = open.iter().rposition(|part| part.indent == REGION) {
                    open.truncate(at + 1);
                    let part = &mut open[at];
                    found.push((line, part.line + 1, indent, kind));
                    *part = Part {
                        indent: indent as isize,
                        end: line,
                        line,
                    };
                    continue;
                }
            } else if end.test(content) {
                open.push(Part {
                    indent: REGION,
                    end: line,
                    line,
                });
                continue;
            }
        }
        let width = indent as isize;
        if open.last().unwrap().indent > width {
            while open.last().unwrap().indent > width {
                open.pop();
            }
            let end = open.last().unwrap().end;
            if end > line + 1 {
                let comment = rules.comment.as_deref();
                if comment.is_some_and(|start| content.trim_start().starts_with(start)) {
                    kind = Some("comment");
                }
                found.push((line, end, indent, kind));
            }
        }
        let last = open.last_mut().unwrap();
        if last.indent == width {
            last.end = line;
        } else {
            open.push(Part {
                indent: width,
                end: line,
                line,
            });
        }
    }
    found.reverse();
    if found.len() > limit {
        // The outer parts of a long text matter most.
        let mut widths: Vec<_> = found.iter().map(|&(_, _, indent, _)| indent).collect();
        widths.sort_unstable();
        let most = widths[limit];
        let mut left = limit - widths.partition_point(|&indent| indent < most);
        found.retain(|&(_, _, indent, _)| {
            indent < most
                || (indent == most && left > 0 && {
                    left -= 1;
                    true
                })
        });
    }
    let mut ranges = Ranges::default();
    for (start, end, _, kind) in found {
        ranges.folds.push(FoldRange::new(start, end));
        if let Some(kind) = kind {
            ranges.kinds.insert(start, kind.into());
        }
    }
    ranges
}

/// The folds that start with a comment or a region, according to their text.
pub(super) fn starts(
    text: &str,
    folds: &[FoldRange],
    rules: &Rules,
    kind: &str,
) -> BTreeMap<usize, String> {
    let region = rules.region.as_ref().filter(|_| kind == "region");
    let region = region.and_then(|[start, _]| auto_indent::pattern(start));
    let comment = rules.comment.as_deref().filter(|_| kind == "comment");
    let is_start = |line: &str| {
        comment.is_some_and(|start| line.trim_start().starts_with(start))
            || region.as_ref().is_some_and(|start| start.test(line))
    };
    let mut folds = folds.iter().map(|fold| fold.start_line).peekable();
    let lines = text.split('\n').enumerate();
    lines
        .filter(|(line, _)| folds.next_if_eq(line).is_some())
        .filter(|(_, text)| is_start(text.trim_end_matches('\r')))
        .map(|(line, _)| (line, kind.to_owned()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folds(text: &str, rules: &Rules) -> Vec<(usize, usize)> {
        let all = ranges(text, 4, 5000, rules).folds;
        all.iter()
            .map(|fold| (fold.start_line, fold.end_line))
            .collect()
    }

    fn regions(start: &str, end: &str) -> Rules {
        Rules {
            region: Some([start, end].map(|source| PatternSource::Plain(source.into()))),
            ..Default::default()
        }
    }

    #[test]
    fn the_same_lines_fold_as_in_vs_code() {
        use crate::workbench::conform;
        type Row = (String, bool, bool, usize, Vec<(usize, usize)>);
        let marked = regions(r"^\s*//\s*#?region\b", r"^\s*//\s*#?endregion\b");
        conform::same(conform::examples::<Row>("folds").into_iter().map(|row| {
            let (text, off_side, has_regions, limit, expected) = row;
            let rules = Rules {
                off_side,
                region: marked.region.clone().filter(|_| has_regions),
                ..Default::default()
            };
            let all = ranges(&text, 4, limit, &rules).folds;
            // `end_line` is the first line behind the fold.
            let own = all.iter().map(|fold| (fold.start_line, fold.end_line - 1));
            (
                format!("{text}\n{off_side} {has_regions} {limit}"),
                own.collect(),
                expected,
            )
        }));
    }

    #[test]
    fn deeper_lines_fold_and_empty_ones_follow_the_language() {
        let text = "head\n\tsub\n\t  code\n\n\tnext\n\nend\n";
        let mut rules = Rules::default();
        assert_eq!(folds(text, &rules), [(0, 6), (1, 4)]);
        assert_eq!(folds("a\r\n  b\r\n\r\n", &rules), [(0, 4)]);
        rules.off_side = true;
        assert_eq!(folds(text, &rules), [(0, 5), (1, 3)]);
        assert_eq!(folds("a\r\n  b\r\n\r\n", &rules), [(0, 2)]);
        assert!(folds("a\nb\nc", &rules).is_empty());
        assert!(folds("", &rules).is_empty());
    }

    #[test]
    fn regions_fold_with_their_last_line() {
        let rules = regions(r"^\s*#region\b", r"^\s*#endregion\b");
        let text = "#region A\na\n  b\n  #region B\n  c\n  #endregion\n#endregion\nend\n";
        assert_eq!(folds(text, &rules), [(0, 7), (1, 6), (3, 6)]);
        assert_eq!(
            ranges(text, 4, 5000, &rules)
                .kinds
                .into_keys()
                .collect::<Vec<_>>(),
            [0, 3]
        );
        // One without an end is a line like others.
        assert_eq!(folds("#region A\n  a\nb\n", &rules), [(0, 2)]);
        assert!(folds("a\n#endregion\n", &rules).is_empty());
    }

    #[test]
    fn comments_are_known_and_a_limit_keeps_the_outer_parts() {
        let rules = Rules {
            comment: Some("/*".into()),
            ..Default::default()
        };
        let text = "/**\n * a\n */\nb {\n  c {\n    d\n  }\n}\ne\n  f\n";
        let all = ranges(text, 4, 5000, &rules);
        assert_eq!(all.kinds, [(0, "comment".to_owned())].into());
        assert_eq!(folds(text, &rules), [(0, 3), (3, 7), (4, 6), (8, 11)]);
        let starts = |limit| -> Vec<_> {
            let few = ranges(text, 4, limit, &rules).folds;
            few.iter().map(|fold| fold.start_line).collect()
        };
        let text = "a {\n  /*b\n    c*/\n  d\n}\n";
        let all = ranges(text, 4, 5000, &rules).folds;
        let comments = super::starts(text, &all, &rules, "comment");
        assert_eq!(comments, [(1, "comment".to_owned())].into());
        assert!(super::starts(text, &all, &rules, "region").is_empty());
        assert_eq!(starts(3), [0, 3, 8]);
        assert_eq!(starts(2), [0, 3]);
    }
}
