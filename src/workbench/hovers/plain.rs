//! A hover as one Markdown text, for editors that show it in the popover of
//! the component. That one opens only pages, so commands do nothing there.
use super::*;
use lsp_types::{HoverContents, MarkupContent, MarkupKind};

/// Markdown that looks like this text.
fn literal(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (index, line) in text.lines().enumerate() {
        if index > 0 {
            out.push_str("  \n");
        }
        // Spaces at the start could make the line a block of code.
        let rest = line.trim_start();
        out.extend(std::iter::repeat_n('\u{a0}', line.len() - rest.len()));
        for letter in rest.chars() {
            if letter.is_ascii_punctuation() {
                out.push('\\');
            }
            out.push(letter);
        }
    }
    out
}

fn problem(problem: &Problem) -> String {
    let source = problem.source.as_deref().filter(|text| !text.is_empty());
    let code = problem.code.as_ref().map(|code| code.value.as_str());
    let code = code.filter(|code| !code.is_empty());
    let note = match (source, code) {
        (Some(source), Some(code)) => format!("{source}({code})"),
        (Some(source), None) => source.to_owned(),
        (None, Some(code)) => format!("({code})"),
        (None, None) => return literal(&problem.message),
    };
    format!("{} *{}*", literal(&problem.message), literal(&note))
}

/// Nothing if there is nothing to say.
pub fn hover(problems: &[Problem], hovers: &[Hover], text: &Rope) -> Option<lsp_types::Hover> {
    let texts = hovers.iter().flat_map(|hover| &hover.contents);
    let texts = texts.map(|text| text.value.clone());
    let texts = problems.iter().map(problem).chain(texts);
    let texts: Vec<_> = texts.filter(|text| !text.trim().is_empty()).collect();
    if texts.is_empty() {
        return None;
    }
    // Next to a problem, only the word tells when to ask again.
    let range = hovers.iter().find_map(|hover| hover.range);
    let range = range.filter(|_| problems.is_empty()).and_then(|range| {
        let at = |place| layers::render_position(text, place);
        Some(lsp_types::Range::new(at(range.start)?, at(range.end)?))
    });
    Some(lsp_types::Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value: texts.join("\n\n---\n\n"),
        }),
        range,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lsp_types::{Position, Range};

    fn text_of(hover: &lsp_types::Hover) -> &str {
        match &hover.contents {
            HoverContents::Markup(text) => &text.value,
            _ => panic!("Not Markdown"),
        }
    }

    fn told(value: &str, range: Option<Range>) -> Hover {
        let text = HoverText {
            value: value.into(),
            commands: Commands::All(false),
            icons: Default::default(),
        };
        Hover {
            contents: vec![text],
            range,
            ..Default::default()
        }
    }

    #[test]
    fn a_problem_is_not_markdown() {
        assert_eq!(literal("Use *a* [b](c)"), r"Use \*a\* \[b\]\(c\)");
        assert_eq!(literal("one\n  two"), "one  \n\u{a0}\u{a0}two");
        let problem: Problem = serde_json::from_value(json!({
            "path":"a", "line":0, "character":0, "endLine":0, "endCharacter":1,
            "severity":"error", "message":"No `x`", "source":"ts", "code":{"value":"12"},
        }))
        .unwrap();
        let text = Rope::from("x");
        let shown = hover(&[problem], &[told("number", None)], &text).unwrap();
        assert_eq!(text_of(&shown), "No \\`x\\` *ts\\(12\\)*\n\n---\n\nnumber");
    }

    #[test]
    fn a_range_counts_letters() {
        let text = Rope::from("🐈 cat");
        let range = Range::new(Position::new(0, 3), Position::new(0, 6));
        let shown = hover(&[], &[told("cat", Some(range))], &text).unwrap();
        let range = Range::new(Position::new(0, 2), Position::new(0, 5));
        assert_eq!(shown.range, Some(range));
        assert!(hover(&[], &[told(" ", None)], &text).is_none());
    }
}
