//! Places in a text that "Go to Symbol" lists: headings, paragraphs, items of
//! lists and pieces of code.

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Symbol {
    pub name: String,
    pub line: usize,
}

fn is_item(line: &str) -> bool {
    let number = line.trim_start_matches(|c: char| c.is_ascii_digit());
    line.starts_with("- ")
        || line.starts_with("* ")
        || number.len() < line.len() && number.starts_with(". ")
}

pub(super) fn find(text: &str) -> Vec<Symbol> {
    let mut found = vec![];
    // Whether a paragraph goes on, and whether the first line of a piece of
    // code is still to come.
    let (mut goes_on, mut code) = (false, None);
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        let mut add = |name: &str| {
            found.push(Symbol {
                name: name.to_owned(),
                line: number,
            });
        };
        if line.starts_with("```") {
            code = match code {
                None => Some(true),
                Some(_) => None,
            };
            goes_on = false;
        } else if let Some(first) = &mut code {
            if *first && !line.is_empty() {
                add(line);
                *first = false;
            }
        } else if line.is_empty() {
            goes_on = false;
        } else if line.starts_with('#') {
            add(line.trim_start_matches('#').trim());
            goes_on = false;
        } else if is_item(line) || !goes_on {
            add(line);
            goes_on = true;
        }
    }
    found
}

#[test]
fn each_block_and_item_is_a_place() {
    let text = "# Editor\nThe first line.\nThe second.\n\nAnother.\n- one\n  goes on\n- two\n2. three\n```rust\n\nfn a() {}\nlet b;\n```\nEnd.";
    let found: Vec<_> = find(text).into_iter().map(|s| (s.line, s.name)).collect();
    let expected = [
        (0, "Editor"),
        (1, "The first line."),
        (4, "Another."),
        (5, "- one"),
        (7, "- two"),
        (8, "2. three"),
        (11, "fn a() {}"),
        (14, "End."),
    ];
    let expected = expected.map(|(line, name)| (line, name.to_owned()));
    assert_eq!(found, expected);
    assert_eq!(find("\n\n"), []);
}
