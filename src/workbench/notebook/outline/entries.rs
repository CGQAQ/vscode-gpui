//! The entries of an outline: headings, cells without one, cells with code and
//! the symbols in them. They are symbols with more kinds than extensions have.
use crate::{document::Pos, host::Symbol};
use markdown::{ParseOptions, mdast::Node};

/// A heading, a Markdown cell without one, and a cell with code.
pub const HEADING: u32 = 26;
pub const TEXT: u32 = 27;
pub const CODE: u32 = 28;

/// The positions of all cells form one text. Each cell has this many lines of
/// it. The first one is the cell itself, and its text comes after that.
const LINES: usize = 1 << 24;
/// As in VS Code, headings further down in a cell do not count.
const MOST_TEXT: usize = 10_000;
const LONGEST: usize = 256;
/// The level of a cell without a heading. The levels of headings are lower.
const CELL: usize = 7;
const EMPTY: &str = "empty cell";

/// What one cell gives.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    /// Levels and texts.
    Headings(Vec<(usize, String)>),
    Text(String),
    Code(String, Vec<Symbol>),
}

pub fn at_cell(cell: usize) -> Pos {
    Pos {
        line: cell * LINES,
        character: 0,
    }
}

/// The cell of a position, and the place in its text if the position has one.
pub fn cell_at(symbol: &Symbol) -> (usize, Option<Pos>) {
    let Pos { line, character } = symbol.extent().0;
    let text = (symbol.kind < HEADING).then(|| Pos {
        line: (line % LINES).saturating_sub(1),
        character,
    });
    (line / LINES, text)
}

/// The text without marks, as it is read.
pub(in crate::workbench::notebook) fn plain(node: &Node, into: &mut String) {
    match node {
        Node::Text(text) => into.push_str(&text.value),
        Node::InlineCode(code) => into.push_str(&code.value),
        Node::Code(code) => into.push_str(&code.value),
        Node::Break(_) => into.push(' '),
        _ => {
            for child in node.children().into_iter().flatten() {
                plain(child, into);
            }
        }
    }
}

fn tidy(text: &str) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    words.chars().take(LONGEST).collect()
}

pub(in crate::workbench::notebook) fn parse(text: &str) -> Vec<Node> {
    let root = std::panic::catch_unwind(|| markdown::to_mdast(text, &ParseOptions::gfm()));
    match root {
        Ok(Ok(Node::Root(root))) => root.children,
        _ => vec![],
    }
}

/// The highest heading of a cell, where 1 is the highest. Those of HTML do not
/// start a section.
pub fn level(text: &str) -> Option<u8> {
    if !text.contains(['#', '=', '-']) {
        return None;
    }
    let headings = parse(text).into_iter().filter_map(|node| match node {
        Node::Heading(heading) => Some(heading.depth),
        _ => None,
    });
    headings.min()
}

/// The first line that is one heading of HTML.
fn html_heading(text: &str) -> Option<(usize, String)> {
    text.lines().find_map(|line| {
        let low = line.to_ascii_lowercase();
        (1..=6).find_map(|level| {
            let start = low.find(&format!("<h{level}"))?;
            let open = start + low[start..].find('>')? + 1;
            let close = open + low[open..].find(&format!("</h{level}>"))?;
            let mut inside = String::new();
            let mut in_tag = false;
            for ch in line[open..close].chars() {
                match ch {
                    '<' => in_tag = true,
                    '>' if in_tag => in_tag = false,
                    ch if !in_tag => inside.push(ch),
                    _ => {}
                }
            }
            Some((level, tidy(&inside)))
        })
    })
}

fn first_line(text: &str) -> &str {
    let mut lines = text.lines();
    lines.find(|line| !line.trim().is_empty()).unwrap_or("")
}

fn or_empty(name: String) -> String {
    match name.is_empty() {
        true => EMPTY.into(),
        false => name,
    }
}

/// What a Markdown cell gives.
pub fn read(text: &str) -> Part {
    let end = text
        .char_indices()
        .nth(MOST_TEXT)
        .map_or(text.len(), |c| c.0);
    let text = &text[..end];
    let nodes = parse(text);
    let headings = nodes.iter().filter_map(|node| match node {
        Node::Heading(heading) => {
            let mut name = String::new();
            plain(node, &mut name);
            Some((heading.depth as usize, tidy(&name)))
        }
        _ => None,
    });
    let mut headings: Vec<_> = headings.collect();
    if headings.is_empty() {
        headings.extend(html_heading(text));
    }
    if !headings.is_empty() {
        return Part::Headings(headings);
    }
    let mut name = String::new();
    for node in parse(first_line(text)) {
        plain(&node, &mut name);
    }
    Part::Text(or_empty(tidy(&name)))
}

/// What a cell with code gives.
pub fn code(text: &str, symbols: Vec<Symbol>) -> Part {
    Part::Code(or_empty(tidy(first_line(text))), symbols)
}

fn entry(name: String, kind: u32, start: Pos) -> Symbol {
    Symbol {
        // The end is known when the next entry is.
        body: Some((start, start)),
        name,
        kind,
        detail: None,
        container: None,
        start,
        end: start,
        depth: 0,
        deprecated: false,
    }
}

/// All entries in their order. A heading reaches as far as its section.
pub fn entries<'a>(parts: impl Iterator<Item = &'a Part>) -> Vec<Symbol> {
    let mut found: Vec<(usize, Symbol)> = vec![];
    let mut end = 0;
    for (cell, part) in parts.enumerate() {
        end = cell + 1;
        let start = at_cell(cell);
        match part {
            Part::Headings(headings) => {
                for (row, (level, name)) in headings.iter().enumerate() {
                    let line = start.line + row;
                    found.push((*level, entry(name.clone(), HEADING, Pos { line, ..start })));
                }
            }
            Part::Text(name) => found.push((CELL, entry(name.clone(), TEXT, start))),
            Part::Code(name, symbols) => {
                found.push((CELL, entry(name.clone(), CODE, start)));
                let shift = |at: Pos| Pos {
                    line: start.line + 1 + at.line.min(LINES - 2),
                    character: at.character,
                };
                found.extend(symbols.iter().map(|symbol| {
                    let (from, to) = symbol.extent();
                    let moved = Symbol {
                        body: Some((shift(from), shift(to))),
                        start: shift(symbol.start),
                        end: shift(symbol.end),
                        ..symbol.clone()
                    };
                    (CELL + 1 + symbol.depth, moved)
                }));
            }
        }
    }
    let end = at_cell(end);
    let mut above: Vec<usize> = vec![];
    let close = |found: &mut Vec<(usize, Symbol)>, ix: usize, next: Pos| {
        let symbol = &mut found[ix].1;
        if symbol.kind >= HEADING {
            let last = Pos {
                line: next.line - 1,
                character: usize::MAX,
            };
            symbol.body = Some((symbol.start, last));
        }
    };
    for ix in 0..found.len() {
        let next = found[ix].1.extent().0;
        while let Some(last) = above.pop_if(|last| found[*last].0 >= found[ix].0) {
            close(&mut found, last, next);
        }
        found[ix].1.depth = above.len();
        above.push(ix);
    }
    for ix in above {
        close(&mut found, ix, end);
    }
    found.into_iter().map(|(_, symbol)| symbol).collect()
}

/// The entries for Go to Symbol. Symbols take the place of their cell, or
/// only the cells are there.
pub fn listed(entries: &[Symbol], symbols: bool) -> Vec<Symbol> {
    let is_symbol = |entry: &Symbol| entry.kind < HEADING;
    let next = entries.iter().skip(1).map(Some).chain([None]);
    let shown = entries.iter().zip(next).filter(|(entry, next)| {
        if is_symbol(entry) {
            return symbols;
        }
        !(symbols && entry.kind == CODE && next.is_some_and(is_symbol))
    });
    shown.map(|(entry, _)| entry.clone()).collect()
}

/// The headings around the start of a cell, from the outside in.
pub fn headings_of(entries: &[Symbol], cell: usize) -> Vec<usize> {
    let first = entries.partition_point(|entry| entry.extent().0 < at_cell(cell));
    let Some(entry) = entries.get(first) else {
        return vec![];
    };
    let mut path = Vec::from_iter((entry.kind == HEADING).then_some(first));
    let mut depth = entry.depth;
    for ix in (0..first).rev() {
        if entries[ix].depth < depth {
            depth = entries[ix].depth;
            path.push(ix);
        }
    }
    path.reverse();
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol(name: &str, depth: usize, first: usize, last: usize) -> Symbol {
        let place = |line, character| Pos { line, character };
        Symbol {
            body: Some((place(first, 0), place(last, 9))),
            depth,
            ..entry(name.into(), 11, place(first, 4))
        }
    }

    fn sample() -> Vec<Symbol> {
        let symbols = vec![symbol("f", 0, 0, 2), symbol("g", 1, 1, 2)];
        let parts = [
            read("intro *here*"),
            read("# One\ntext\n## Two `x`"),
            code("\n  def f():", symbols),
            read("## Three"),
            code(" ", vec![]),
            read("# Four"),
        ];
        entries(parts.iter())
    }

    #[test]
    fn markdown_gives_its_headings_or_its_first_line() {
        let headings = |text| match read(text) {
            Part::Headings(found) => found,
            part => panic!("{part:?}"),
        };
        let one = |level, name: &str| vec![(level, name.to_owned())];
        assert_eq!(
            headings("# A **b** [c](d) ![e](f) `g`\n\n#no\n\nTitle\n---\n> # in\n"),
            [(1, "A b c g".to_owned()), (2, "Title".into())]
        );
        assert_eq!(
            headings("a\n<H2 id='x'>Big <b>one</b></H2>"),
            one(2, "Big one")
        );
        assert_eq!(headings("# &amp; <i>x</i>"), one(1, "& x"));
        let text = |text| match read(text) {
            Part::Text(name) => name,
            part => panic!("{part:?}"),
        };
        assert_eq!(text("\n \n- *item* one\n- two"), "item one");
        assert_eq!(text("  \n"), EMPTY);
        assert_eq!(text(""), EMPTY);
        let late = format!("{}\n\n# Late", "ä".repeat(MOST_TEXT));
        assert_eq!(text(&late).chars().count(), LONGEST);
    }

    #[test]
    fn a_cell_has_the_level_of_its_highest_heading() {
        for (text, expected) in [
            ("# Title", Some(1)),
            ("text\n\n### Three\n## Two ##", Some(2)),
            ("#hashtag", None),
            ("    # code", None),
            ("```\n# comment\n```", None),
            ("Title\n---", Some(2)),
            ("\n---\n", None),
            ("> # in\n- # in", None),
            ("<h3 id=\"x\">Three</h3>", None),
            ("#", Some(1)),
            ("", None),
        ] {
            assert_eq!(level(text), expected, "{text:?}");
        }
    }

    #[test]
    fn entries_are_a_tree_of_headings_with_cells_in_them() {
        let entries = sample();
        let line = |entry: &Symbol| (entry.depth, entry.name.clone(), cell_at(entry).0);
        let lines: Vec<_> = entries.iter().map(line).collect();
        let expected = [
            (0, "intro here", 0),
            (0, "One", 1),
            (1, "Two x", 1),
            (2, "def f():", 2),
            (3, "f", 2),
            (4, "g", 2),
            (1, "Three", 3),
            (2, EMPTY, 4),
            (0, "Four", 5),
        ];
        let expected = expected.map(|(depth, name, cell)| (depth, name.to_owned(), cell));
        assert_eq!(lines, expected);
        let place = |line, character| Some(Pos { line, character });
        assert_eq!(cell_at(&entries[5]).1, place(1, 0));
        assert_eq!(cell_at(&entries[2]).1, None);
        // One reaches up to Four, Two up to Three.
        let reach = |ix: usize| entries[ix].extent().1.line / LINES;
        assert_eq!([reach(1), reach(2), reach(3), reach(8)], [4, 2, 2, 5]);
        assert!(super::entries([].iter()).is_empty());
    }

    #[test]
    fn a_cell_has_the_headings_around_it() {
        let entries = sample();
        let names = |cell| {
            let path = headings_of(&entries, cell).into_iter();
            path.map(|ix| entries[ix].name.as_str()).collect::<Vec<_>>()
        };
        assert_eq!(names(0), Vec::<&str>::new());
        assert_eq!(names(1), ["One"]);
        assert_eq!(names(2), ["One", "Two x"]);
        assert_eq!(names(4), ["One", "Three"]);
        assert_eq!(names(5), ["Four"]);
        assert_eq!(names(6), Vec::<&str>::new());
    }

    #[test]
    fn symbols_take_the_place_of_their_cell_in_a_list() {
        let entries = sample();
        let names = |symbols| {
            let found = listed(&entries, symbols).into_iter();
            found.map(|entry| entry.name).collect::<Vec<_>>().join(", ")
        };
        assert_eq!(
            names(true),
            "intro here, One, Two x, f, g, Three, empty cell, Four"
        );
        assert_eq!(
            names(false),
            "intro here, One, Two x, def f():, Three, empty cell, Four"
        );
    }
}
