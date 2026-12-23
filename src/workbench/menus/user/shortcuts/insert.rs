//! Finds the place for another rule in keybindings.json near the cursor.
use crate::document::{indentation::Indent, snippets::Tabstop};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Open(u8),
    Close(u8),
    Comma,
    Space,
    Other,
}

/// The next piece of JSON with comments. Each line break is one of its own.
fn token(text: &[u8], start: usize) -> Option<(Kind, usize)> {
    let rest = &text[start..];
    let until = |found: &dyn Fn(&u8) -> bool| {
        rest.iter()
            .position(found)
            .map_or(text.len(), |n| start + n)
    };
    let blank = |b: u8| matches!(b, b' ' | b'\t' | b'\r');
    Some(match rest.first()? {
        b'\n' => (Kind::Space, start + 1),
        &b if blank(b) => (Kind::Space, until(&|b| !blank(*b))),
        &b @ (b'[' | b'{') => (Kind::Open(b), start + 1),
        &b @ (b']' | b'}') => (Kind::Close(b), start + 1),
        b',' => (Kind::Comma, start + 1),
        b'"' => {
            let mut at = start + 1;
            while let Some(b) = text.get(at)
                && !matches!(b, b'"' | b'\n')
            {
                at += if *b == b'\\' { 2 } else { 1 };
            }
            let closed = text.get(at) == Some(&b'"');
            (Kind::Other, (at + usize::from(closed)).min(text.len()))
        }
        b'/' if rest.starts_with(b"//") => (Kind::Other, until(&|b| *b == b'\n')),
        b'/' if rest.starts_with(b"/*") => {
            let end = rest.windows(2).skip(2).position(|pair| pair == b"*/");
            (Kind::Other, end.map_or(text.len(), |n| start + n + 4))
        }
        b':' | b'/' => (Kind::Other, start + 1),
        _ => (
            Kind::Other,
            until(&|b| b.is_ascii_whitespace() || b"[]{},:\"/".contains(b)),
        ),
    })
}

fn object_follows(text: &[u8], mut at: usize) -> bool {
    while let Some((kind, end)) = token(text, at) {
        if kind == Kind::Open(b'{') {
            return true;
        }
        at = end;
    }
    false
}

/// Where the rule goes, and what comes before and after it.
fn place(text: &str, cursor: usize) -> (usize, &'static str, &'static str) {
    let bytes = text.as_bytes();
    let accept = |at: usize, after: bool| {
        if after {
            (at, ",", "")
        } else if object_follows(bytes, at) {
            (at, "", ",")
        } else {
            (at, "", "")
        }
    };
    let (mut lists, mut objects) = (0, 0);
    // Whether a rule ends here. Without a value no rule can start here.
    let mut state = None;
    let mut last = None;
    let mut start = 0;
    while let Some((kind, end)) = token(bytes, start) {
        let next = match kind {
            Kind::Open(b'[') => {
                lists += 1;
                Some(Some(false))
            }
            Kind::Close(b']') => {
                lists -= 1;
                Some(None)
            }
            Kind::Open(_) => {
                objects += 1;
                Some(None)
            }
            Kind::Close(_) => {
                objects -= 1;
                Some(Some(true))
            }
            Kind::Comma => Some(Some(false)),
            _ => None,
        };
        match next {
            Some(Some(after)) if lists == 1 && objects == 0 => {
                state = Some(after);
                last = Some((end, after));
            }
            Some(_) if state.take().is_some() => {
                last = last.map(|(_, after)| (start, after));
            }
            _ => {}
        }
        if end >= cursor {
            if let Some(after) = state {
                let at = if kind == Kind::Other { start } else { end };
                return accept(at, after);
            }
            if let Some((at, after)) = last {
                return accept(at, after);
            }
        }
        start = end;
    }
    (text.len(), "\n[", "]")
}

/// The text with another rule, and its fields for the command and the
/// condition.
pub(super) fn rule(text: &str, cursor: usize, key: &str, indent: Indent) -> (String, Vec<Tabstop>) {
    let (at, before, after) = place(text, cursor);
    let line = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let margin: String = (text[line..at].chars())
        .take_while(|ch| matches!(ch, ' ' | '\t'))
        .collect();
    let tab = if indent.insert_spaces {
        " ".repeat(indent.step())
    } else {
        "\t".into()
    };
    let key = serde_json::json!(key);
    let mut out = text[..at].to_owned();
    let mut stops = vec![];
    let mut field = |out: &mut String, index: usize, value: &str| {
        let start = out.encode_utf16().count();
        out.push_str(value);
        stops.push(serde_json::json!({
            "index": index, "start": start, "end": start + value.encode_utf16().count(),
        }));
    };
    for (part, index, value) in [
        (
            format!("{before}{{\n{margin}{tab}\"key\": {key},\n{margin}{tab}\"command\": \""),
            1,
            "commandId",
        ),
        (
            format!("\",\n{margin}{tab}\"when\": \""),
            2,
            "editorTextFocus",
        ),
        (format!("\"\n{margin}}}"), 0, ""),
    ] {
        out.push_str(&part);
        field(&mut out, index, value);
    }
    out.push_str(after);
    out.push_str(&text[at..]);
    let stops = (stops.into_iter())
        .filter_map(|stop| serde_json::from_value(stop).ok())
        .collect();
    (out, stops)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Lines and columns start at one, as in the tests of VS Code.
    fn offset(text: &str, (line, column): (usize, usize)) -> usize {
        let before: usize = text.split('\n').take(line - 1).map(|l| l.len() + 1).sum();
        before + column - 1
    }

    #[test]
    fn rules_go_where_vscode_puts_them() {
        type Case = ((usize, usize), (usize, usize), &'static str, &'static str);
        let cases: [(&str, &[Case]); 8] = [
            ("", &[((1, 1), (1, 1), "\n[", "]")]),
            (
                "// just some text\n",
                &[
                    ((1, 1), (2, 1), "\n[", "]"),
                    ((1, 18), (2, 1), "\n[", "]"),
                    ((2, 1), (2, 1), "\n[", "]"),
                ],
            ),
            (
                "// just some text\n[]",
                &[
                    ((1, 1), (2, 2), "", ""),
                    ((2, 1), (2, 2), "", ""),
                    ((2, 2), (2, 2), "", ""),
                    ((2, 3), (2, 2), "", ""),
                ],
            ),
            (
                "// just some text\n[\n]",
                &[
                    ((1, 1), (2, 2), "", ""),
                    ((2, 2), (2, 2), "", ""),
                    ((3, 1), (3, 1), "", ""),
                    ((3, 2), (3, 1), "", ""),
                ],
            ),
            (
                "// just some text\n[\n// just some text\n]",
                &[
                    ((2, 1), (2, 2), "", ""),
                    ((3, 1), (3, 1), "", ""),
                    ((3, 2), (3, 1), "", ""),
                    ((4, 1), (4, 1), "", ""),
                    ((4, 2), (4, 1), "", ""),
                ],
            ),
            (
                "// just some text\n[\n{}\n]",
                &[
                    ((1, 1), (2, 2), "", ","),
                    ((2, 2), (2, 2), "", ","),
                    ((3, 1), (3, 1), "", ","),
                    ((3, 2), (3, 1), "", ","),
                    ((3, 3), (3, 3), ",", ""),
                    ((4, 1), (4, 1), ",", ""),
                    ((4, 2), (4, 1), ",", ""),
                ],
            ),
            (
                "// just some text\n[\n{},\n{}\n]",
                &[
                    ((2, 2), (2, 2), "", ","),
                    ((3, 2), (3, 1), "", ","),
                    ((3, 3), (3, 3), ",", ""),
                    ((3, 4), (3, 4), "", ","),
                    ((4, 1), (4, 1), "", ","),
                    ((4, 2), (4, 1), "", ","),
                    ((4, 3), (4, 3), ",", ""),
                    ((5, 1), (5, 1), ",", ""),
                    ((5, 2), (5, 1), ",", ""),
                ],
            ),
            (
                "[\n{\"a\": \"]}\", /* { */ \"b\": [1]},\n]",
                &[((2, 9), (2, 1), "", ","), ((3, 1), (3, 1), "", "")],
            ),
        ];
        for (text, positions) in cases {
            for &(cursor, at, before, after) in positions {
                assert_eq!(
                    place(text, offset(text, cursor)),
                    (offset(text, at), before, after),
                    "{text:?} {cursor:?}"
                );
            }
        }
    }

    #[test]
    fn the_rule_uses_the_indentation_and_has_two_fields() {
        let indent = |insert_spaces| Indent {
            tab_size: 2,
            insert_spaces,
            indent_size: None,
        };
        let (text, stops) = rule("[\n]", 2, "ctrl+k ctrl+ä", indent(true));
        assert_eq!(
            text,
            "[\n{\n  \"key\": \"ctrl+k ctrl+ä\",\n  \"command\": \"commandId\",\n  \"when\": \"editorTextFocus\"\n}]"
        );
        let snippet = crate::document::snippets::Snippet::new(&text, stops).unwrap();
        let at = text.find("commandId").unwrap();
        assert_eq!(snippet.selections(), [(at..at + 9, false)]);
        let (text, _) = rule("[\n\t{}\n]", 5, "ctrl+\\", indent(false));
        assert!(
            text.starts_with("[\n\t{},{\n\t\t\"key\": \"ctrl+\\\\\",\n"),
            "{text}"
        );
    }
}
