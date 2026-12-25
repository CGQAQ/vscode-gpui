//! Markdown without its signs, for reading it line by line.
use markdown::{ParseOptions, mdast::Node};
use std::ops::RangeInclusive;

/// Stands before and after a piece of code, until its lines are counted.
const MARK: char = '\u{f0000}';

fn walk(nodes: &[Node], out: &mut String) {
    for node in nodes {
        one(node, out);
    }
}

/// Begin a new block below an empty line.
fn block(out: &mut String) {
    let end = out.trim_end().len();
    out.truncate(end);
    if !out.is_empty() {
        out.push_str("\n\n");
    }
}

fn one(node: &Node, out: &mut String) {
    match node {
        Node::Text(text) => out.push_str(&without_icons(&text.value)),
        Node::InlineCode(code) => out.push_str(&code.value),
        Node::Image(image) => out.push_str(&image.alt),
        Node::Link(link) => {
            let start = out.len();
            walk(&link.children, out);
            // Enter opens the address at the cursor.
            if link.url.starts_with("http") && !out[start..].contains(&link.url) {
                out.push_str(&format!(" ({})", link.url));
            }
        }
        Node::Break(_) => out.push('\n'),
        Node::Html(html) if html.value.starts_with("<br") => out.push('\n'),
        Node::Code(code) => {
            block(out);
            out.push(MARK);
            out.push_str(&code.value);
            out.push(MARK);
            block(out);
        }
        Node::List(list) => {
            block(out);
            for (index, item) in list.children.iter().enumerate() {
                let mark = match list.start {
                    Some(start) => format!("{}. ", start as usize + index),
                    None => "- ".to_owned(),
                };
                let mut text = String::new();
                walk(item.children().map_or(&[], Vec::as_slice), &mut text);
                out.push_str(&mark);
                out.push_str(text.trim_end());
                out.push('\n');
            }
            block(out);
        }
        Node::Table(table) => {
            block(out);
            for row in &table.children {
                let cells = row.children().into_iter().flatten().map(|cell| {
                    let mut text = String::new();
                    walk(cell.children().map_or(&[], Vec::as_slice), &mut text);
                    text
                });
                out.push_str(&cells.collect::<Vec<_>>().join(", "));
                out.push('\n');
            }
            block(out);
        }
        Node::Paragraph(_) | Node::Heading(_) | Node::Blockquote(_) => {
            walk(node.children().map_or(&[], Vec::as_slice), out);
            block(out);
        }
        _ => walk(node.children().map_or(&[], Vec::as_slice), out),
    }
}

/// Icons are names between `$(` and `)`. They say nothing.
fn without_icons(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("$(") {
        let name = &rest[start + 2..];
        let end = name.find(|c: char| !(c.is_ascii_alphanumeric() || "-~".contains(c)));
        let named = name.starts_with(|c: char| c.is_ascii_alphabetic());
        match end.filter(|end| named && name[*end..].starts_with(')')) {
            Some(end) => {
                out.push_str(&rest[..start]);
                rest = name[end + 1..].trim_start_matches(' ');
            }
            None => {
                out.push_str(&rest[..start + 2]);
                rest = name;
            }
        }
    }
    out + rest
}

/// A text without the marks, and the lines that are code.
pub(super) fn code_lines(text: &str) -> (String, Vec<RangeInclusive<usize>>) {
    let mut out = String::with_capacity(text.len());
    let (mut found, mut start, mut line) = (vec![], None, 0);
    for ch in text.chars() {
        if ch != MARK {
            line += usize::from(ch == '\n');
            out.push(ch);
        } else if let Some(first) = start.take() {
            found.push(first..=line);
        } else {
            start = Some(line);
        }
    }
    (out, found)
}

/// The result has marks around code, see [`code_lines`].
pub(super) fn plain(text: &str) -> String {
    let text = &text.replace(MARK, "");
    // The parser can panic on odd input. The text itself is still readable.
    let root = std::panic::catch_unwind(|| markdown::to_mdast(text, &ParseOptions::gfm()));
    let Ok(Ok(root)) = root else {
        return text.trim().to_owned();
    };
    let mut out = String::new();
    one(&root, &mut out);
    out.trim().replace('\u{a0}', " ")
}

#[test]
fn signs_go_and_texts_stay() {
    let text = "**fn** `add`&nbsp;\\*\n\n```rust\nls $(pwd)\n```\n---\n$(info) See [docs](https://x.y) and ![a cat](cat.png)\n\n- one\n- *two*\n\n3. three\n\n| a | b |\n| - | - |\n| 1 | 2 |\n";
    let expected = "fn add *\n\nls $(pwd)\n\nSee docs (https://x.y) and a cat\n\n- one\n- two\n\n3. three\n\na, b\n1, 2";
    let (found, code) = code_lines(&plain(text));
    assert_eq!(found, expected);
    assert_eq!((code.len(), &code[0]), (1, &(2..=2)));
    let (found, code) = code_lines(&plain("- a\n  ```\n  b\n  c\n  ```\n\n    d\n\ne"));
    assert_eq!(found.lines().nth(*code[0].start()), Some("b"));
    assert_eq!(found.lines().nth(*code[0].end()), Some("c"));
    assert_eq!(without_icons("cost $(5) $(x"), "cost $(5) $(x");
}
