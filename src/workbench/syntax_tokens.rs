//! Background syntax requests use the editor's registered Tree-sitter queries.
//! Keep offsets in bytes until the non-overlapping spans are converted to UTF-16.
use crate::{document::Pos, theme::roles};
use gpui_kit::component::highlighter::{GrammarConfig, LanguageRegistry};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    ops::{ControlFlow, Range},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tree_sitter::{
    ParseOptions, ParseState, Parser, Query, QueryCursor, QueryCursorOptions, QueryCursorState,
    QueryMatch, StreamingIterator,
};

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_TOKENS: usize = 50_000;
// Each paragraph of Markdown with a mark in it is one.
const MAX_LAYERS: usize = 1024;

struct Grammar {
    config: GrammarConfig,
    query: Query,
}

fn grammar(language: &str) -> Option<Arc<Grammar>> {
    // Cache queries, never document text, parse trees or theme-dependent styles.
    static CACHE: Mutex<Vec<Arc<Grammar>>> = Mutex::new(Vec::new());
    let config = LanguageRegistry::singleton().language(crate::document::grammar(language))?;
    let parser = config.language.as_ref()?;
    if let Some(found) = CACHE.lock().ok()?.iter().find(|g| g.config == config) {
        return Some(found.clone());
    }
    let source = format!("{}\n{}", config.injections, config.highlights);
    let query = Query::new(parser, &source).ok()?;
    let grammar = Arc::new(Grammar { config, query });
    let mut cache = CACHE.lock().ok()?;
    if cache.len() == 32 {
        cache.remove(0);
    }
    cache.push(grammar.clone());
    Some(grammar)
}

// The pinned StandardTokenType enum is separate from the theme color name.
// For example, a key of JSON is a string with a color of its own.
fn token_type(slot: &str, node: &str) -> u8 {
    match (roles::name(slot), node) {
        (Some("string.regex"), _) | (_, "regex" | "regex_flags" | "regex_literal") => 3,
        (Some("comment"), _) => 1,
        (Some("json.property"), _) | (_, "string" | "char_literal") => 2,
        (Some(name), _) if name.starts_with("string") => 2,
        _ => 0,
    }
}

pub(super) fn injection(
    query: &Query,
    m: &QueryMatch<'_, '_>,
    text: &str,
) -> Option<(String, Range<usize>)> {
    let mut language = query
        .property_settings(m.pattern_index)
        .iter()
        .find(|p| p.key.as_ref() == "injection.language")
        .and_then(|p| p.value.as_deref());
    let mut content = None;
    for cap in m.captures() {
        match query.capture_names()[cap.index as usize] {
            "injection.language" => language = text.get(cap.node.byte_range()),
            "injection.content" => content = Some(cap.node.byte_range()),
            _ => {}
        }
    }
    let id = language.filter(|id| id.len() <= 64)?;
    Some((id.to_ascii_lowercase(), content?))
}

struct Capture {
    range: Range<usize>,
    name: String,
    kind: u8,
}

struct Tokenizer {
    deadline: Instant,
    captures: Vec<Capture>,
}

impl Tokenizer {
    // One injected layer covers common embedded regions such as HTML scripts
    // and Markdown code fences. All layers share the same time and token caps.
    fn collect(
        &mut self,
        grammar: &Grammar,
        text: &str,
        window: Range<usize>,
        offset: Option<usize>,
    ) -> Option<()> {
        let deadline = self.deadline;
        let progress = || {
            if Instant::now() < deadline {
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        };
        let mut parser = Parser::new();
        parser
            .set_language(grammar.config.language.as_ref()?)
            .ok()?;
        let tree = parser.parse_with_options(
            &mut |i, _| &text.as_bytes()[i..],
            None,
            Some(ParseOptions::new().progress_callback(&mut |_: &ParseState| progress())),
        )?;
        let mut cursor = QueryCursor::new();
        cursor.set_match_limit(4096);
        cursor.set_byte_range(window.clone());
        let query = &grammar.query;
        let mut check = |_: &QueryCursorState| progress();
        let mut matches = cursor.matches_with_options(
            query,
            tree.root_node(),
            text.as_bytes(),
            QueryCursorOptions::new().progress_callback(&mut check),
        );
        let mut layers = Vec::new();
        let mut layer_bytes = 0;
        let mut previous = None;
        let base = offset.unwrap_or(0);
        while let Some(m) = matches.next() {
            if query.start_byte_for_pattern(m.pattern_index) < grammar.config.injections.len() {
                if offset.is_none()
                    && layers.len() < MAX_LAYERS
                    && let Some((language, range)) = injection(query, m, text)
                    && range.start < window.end
                    && range.end > window.start
                    && !range.is_empty()
                    && layer_bytes + range.len() <= 512 * 1024
                {
                    layer_bytes += range.len();
                    layers.push((language, range));
                }
                continue;
            }
            for cap in m.captures() {
                // JavaScript's slash query also matches regex delimiters.
                // Keep the enclosing literal intact, including its flags.
                if cap.node.kind() == "/"
                    && cap
                        .node
                        .parent()
                        .is_some_and(|parent| matches!(parent.kind(), "regex" | "regex_literal"))
                {
                    continue;
                }
                let raw = cap.node.byte_range();
                // GPUI keeps the first of consecutive captures for one node.
                if previous.as_ref() == Some(&raw) {
                    continue;
                }
                let range = base + raw.start.max(window.start)..base + raw.end.min(window.end);
                previous = Some(raw);
                if range.is_empty() {
                    continue;
                }
                if self.captures.len() == MAX_TOKENS {
                    return None;
                }
                let name = query.capture_names()[cap.index as usize];
                self.captures.push(Capture {
                    range,
                    name: name.into(),
                    kind: token_type(name, cap.node.kind()),
                });
            }
        }
        drop(matches);
        if cursor.did_exceed_match_limit() || progress().is_break() {
            return None;
        }
        for (lang, range) in layers {
            if let Some(child) = self::grammar(&lang) {
                let local = window.start.saturating_sub(range.start)
                    ..window.end.min(range.end) - range.start;
                self.collect(&child, text.get(range.clone())?, local, Some(range.start))?;
            }
        }
        Some(())
    }
}

pub(super) fn visit(
    language: &str,
    source: &str,
    window: Range<usize>,
    mut emit: impl FnMut(&str, &str, u8) -> Option<()>,
) -> Option<()> {
    if source.len() > MAX_BYTES || language.len() > 128 {
        return None;
    }
    let grammar = grammar(language)?;
    if window.is_empty() {
        return Some(());
    }
    let mut lexer = Tokenizer {
        deadline: Instant::now() + Duration::from_millis(500),
        captures: Vec::new(),
    };
    lexer.collect(&grammar, source, window.clone(), None)?;

    // Later captures take precedence inside enclosing ones. Resume the outer
    // style after an escape, interpolation or embedded fragment finishes.
    let mut edges = Vec::with_capacity(2 * lexer.captures.len() + 1);
    for (i, cap) in lexer.captures.iter().enumerate() {
        edges.push((cap.range.start, i, true));
        edges.push((cap.range.end, i, false));
    }
    edges.push((window.end, lexer.captures.len(), false));
    edges.sort_unstable();
    let mut active = BTreeSet::<usize>::new();
    let mut prior = window.start;
    for (pos, index, start) in edges {
        if pos > prior {
            let span = source.get(prior..pos)?;
            if let Some(&top) = active.last() {
                let cap = &lexer.captures[top];
                emit(span, &cap.name, cap.kind)?;
            } else {
                emit(span, "", 0)?;
            }
            prior = pos;
        }
        if start {
            active.insert(index);
        } else {
            active.remove(&index);
        }
    }
    Some(())
}

pub(super) fn full(language: &str, source: &str) -> Option<Vec<(usize, String)>> {
    let mut tokens = Vec::new();
    visit(language, source, 0..source.len(), |span, name, _| {
        // Code OSS emits a standalone, unstyled token for every LF.
        for part in span.split_inclusive('\n') {
            let line = part.strip_suffix('\n').unwrap_or(part);
            if !line.is_empty() {
                tokens.push((line.encode_utf16().count(), name.to_owned()));
            }
            if part.len() > line.len() {
                tokens.push((1, String::new()));
            }
            if tokens.len() > MAX_TOKENS {
                return None;
            }
        }
        Some(())
    })?;
    Some(tokens)
}

/// Strings and regular expressions, in document order. None means that the
/// text could not be tokenized completely.
pub(super) fn literals(language: &str, source: &str) -> Option<Vec<Range<usize>>> {
    if language == "plaintext" {
        return Some(Vec::new());
    }
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut at = 0;
    visit(language, source, 0..source.len(), |span, _, kind| {
        let end = at + span.len();
        if matches!(kind, 2 | 3) {
            match ranges.last_mut() {
                Some(last) if last.end == at => last.end = end,
                _ => ranges.push(at..end),
            }
        }
        at = end;
        Some(())
    })?;
    Some(ranges)
}

/// The kinds of the tokens at places in the order of the text.
pub(super) fn kinds(language: &str, source: &str, places: &[Pos]) -> Option<Vec<u8>> {
    let (first, last) = (places.first()?.line, places.last()?.line);
    let mut starts = std::iter::once(0).chain(source.match_indices('\n').map(|(at, _)| at + 1));
    let start = starts.nth(first)?;
    let end = match last.checked_sub(first)? {
        0 => starts.next(),
        lines => starts.nth(lines),
    };
    let mut kinds = vec![];
    let mut places = places.iter().peekable();
    let (mut line, mut column) = (first, 0);
    let window = start..end.unwrap_or(source.len());
    visit(language, source, window, |span, _, kind| {
        for c in span.chars() {
            while places
                .next_if(|place| (place.line, place.character) <= (line, column))
                .is_some()
            {
                kinds.push(kind);
            }
            if c == '\n' {
                (line, column) = (line + 1, 0);
            } else {
                column += c.len_utf16();
            }
        }
        Some(())
    })?;
    places.next().is_none().then_some(kinds)
}

pub(super) fn at_position(language: &str, source: &str, pos: Pos) -> Option<Value> {
    if source.len() > MAX_BYTES {
        return None;
    }
    let mut start = 0;
    for _ in 0..pos.line {
        start += source[start..].find('\n')? + 1;
    }
    let row = source[start..].split('\n').next()?;
    let end = start + row.strip_suffix('\r').unwrap_or(row).len();
    let mut token = (0, 0, 0);
    let mut column = 0;
    visit(language, source, start..end, |span, _, kind| {
        let next = column + span.encode_utf16().count();
        // Boundaries belong to the next token except at end of line.
        if column <= pos.character {
            token = (column, next, kind);
        }
        column = next;
        Some(())
    })?;
    let (from, to, kind) = token;
    (pos.character <= column).then(|| {
        json!({
            "type":kind,
            "range":{"startLineNumber":pos.line + 1,"startColumn":from + 1,
                     "endLineNumber":pos.line + 1,"endColumn":to + 1}
        })
    })
}

/// What the parser and its query say about one place.
#[derive(Debug, PartialEq)]
pub(super) struct Found {
    /// The place of the token in its line, in bytes.
    pub range: Range<usize>,
    /// The name of its color, or nothing.
    pub name: String,
    pub kind: u8,
    /// The kinds of the nodes around it, the innermost first.
    pub nodes: Vec<String>,
    /// The text of the innermost node.
    pub text: String,
}

/// The nodes at a place, also those of an embedded language.
fn nodes(grammar: &Grammar, text: &str, at: usize, embedded: bool) -> Option<Found> {
    let deadline = Instant::now() + Duration::from_millis(500);
    let mut progress = |_: &ParseState| match Instant::now() < deadline {
        true => ControlFlow::Continue(()),
        false => ControlFlow::Break(()),
    };
    let mut parser = Parser::new();
    parser
        .set_language(grammar.config.language.as_ref()?)
        .ok()?;
    let tree = parser.parse_with_options(
        &mut |i, _| &text.as_bytes()[i..],
        None,
        Some(ParseOptions::new().progress_callback(&mut progress)),
    )?;
    let next = at + text.get(at..)?.chars().next().map_or(0, char::len_utf8);
    let leaf = tree.root_node().descendant_for_byte_range(at, next)?;
    let mut nodes = vec![];
    let mut node = Some(leaf);
    while let Some(one) = node {
        nodes.push(one.kind().to_owned());
        node = one.parent();
    }
    let mut found = Found {
        range: 0..0,
        name: String::new(),
        kind: 0,
        nodes,
        text: text[leaf.byte_range()].to_owned(),
    };
    if !embedded {
        return Some(found);
    }
    let mut cursor = QueryCursor::new();
    cursor.set_match_limit(4096);
    cursor.set_byte_range(at..next.max(at + 1));
    let mut matches = cursor.matches(&grammar.query, tree.root_node(), text.as_bytes());
    while let Some(m) = matches.next() {
        if grammar.query.start_byte_for_pattern(m.pattern_index) < grammar.config.injections.len()
            && let Some((language, range)) = injection(&grammar.query, m, text)
            && range.contains(&at)
            && let Some(child) = self::grammar(&language)
            && let Some(part) = text.get(range.clone())
            && let Some(inner) = self::nodes(&child, part, at - range.start, false)
        {
            let outer = std::mem::replace(&mut found, inner);
            found.nodes.extend(outer.nodes);
            break;
        }
    }
    Some(found)
}

/// Describes the token at a byte of a text.
pub(super) fn inspect(language: &str, source: &str, at: usize) -> Option<Found> {
    let start = source.get(..at)?.rfind('\n').map_or(0, |at| at + 1);
    let end = at + source[at..].find('\n').unwrap_or(source.len() - at);
    let end = start + source[start..end].trim_end_matches('\r').len();
    // The end of a line belongs to its last token.
    let at = match at >= end && end > start {
        true => source[..end].char_indices().next_back()?.0,
        false => at,
    };
    let mut token = (0..0, String::new(), 0);
    let mut column = 0;
    visit(language, source, start..end, |span, name, kind| {
        let next = column + span.len();
        if column <= at - start {
            token = (column..next, name.to_owned(), kind);
        }
        column = next;
        Some(())
    })?;
    let mut found = nodes(&*grammar(language)?, source, at, true)?;
    (found.range, found.name, found.kind) = token;
    Some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_in_comments_and_texts_are_told_from_code() {
        let source = "let b = 0;\nlet a = '😀 a'; // a\n/* a\na */ a";
        let at = |line, character| Pos { line, character };
        let places = [at(1, 4), at(1, 12), at(1, 19), at(2, 3), at(3, 0), at(3, 5)];
        let found = kinds("javascript", source, &places);
        assert_eq!(found, Some(vec![0, 2, 1, 1, 1, 0]));
        assert_eq!(kinds("javascript", source, &[at(9, 0)]), None);
        assert_eq!(kinds("javascript", source, &[at(3, 60)]), None);
        assert_eq!(kinds("javascript", source, &[]), None);
    }

    fn slot(name: &str) -> String {
        roles::slot(name).unwrap().into()
    }

    fn check(
        language: &str,
        source: &str,
        line: usize,
        character: usize,
        kind: u8,
        range: Range<usize>,
    ) {
        assert_eq!(
            at_position(language, source, Pos { line, character }),
            Some(json!({
                "type": kind,
                "range": {
                    "startLineNumber": line + 1, "startColumn": range.start + 1,
                    "endLineNumber": line + 1, "endColumn": range.end + 1,
                }
            }))
        );
    }

    #[test]
    fn literals_cover_strings_with_escapes_and_regular_expressions() {
        let source = "a = `x\\n  \n`; // \"no\"  \nb = /c  /g;\n";
        let ranges = literals("javascript", source).unwrap();
        let found: Vec<_> = ranges.iter().map(|r| &source[r.clone()]).collect();
        assert_eq!(found, ["`x\\n  \n`", "/c  /g"]);
        assert_eq!(literals("plaintext", "'a'"), Some(vec![]));
        assert_eq!(literals("unknown language", "'a'"), None);
    }

    #[test]
    fn utf16_spans_cover_gaps_and_separate_lfs_even_within_comments() {
        let source = "const s = \"🐈\";\r\n/* a\nb */\n\n";
        let spans = full("javascript", source).unwrap();
        assert_eq!(
            spans.iter().map(|s| s.0).sum::<usize>(),
            source.encode_utf16().count()
        );
        assert!(spans.iter().all(|s| s.0 > 0));
        assert_eq!(spans[0], (5, slot("storage")));
        assert!(spans.contains(&(4, "string".into())));
        assert!(spans.windows(3).any(|s| s
            == [
                (4, "comment".into()),
                (1, String::new()),
                (4, "comment".into()),
            ]));
        assert!(spans.ends_with(&[(1, String::new()), (1, String::new())]));
    }

    #[test]
    fn nested_escapes_revert_to_the_outer_capture() {
        let spans = full("jsonc", r#""a\nb""#).unwrap();
        assert_eq!(
            spans,
            [
                (2, "string".into()),
                (2, "string.escape".into()),
                (2, "string".into()),
            ]
        );
    }

    #[test]
    fn token_boundaries_are_utf16_and_end_of_line_uses_the_last_token() {
        let source = "const s = \"🐈\"; /a+/gi;\n/* one\r\ntwo 🐈\r\n*/\n";
        check("javascriptreact", source, 0, 12, 2, 10..14);
        check("javascript", source, 0, 14, 0, 14..16);
        for column in [16, 17, 19] {
            check("javascript", source, 0, column, 3, 16..20);
        }
        check("javascript", source, 0, 21, 3, 20..22);
        check("javascript", "x / 2", 0, 2, 0, 2..3);
        check("javascript", source, 1, 0, 1, 0..6);
        check("javascript", source, 2, 6, 1, 0..6);
        check("javascript", source, 3, 1, 1, 0..2);
        check("javascript", source, 4, 0, 0, 0..0);
    }

    #[test]
    fn html_injections_use_document_offsets() {
        let source = "<script>\nconst re = /x/g;\n</script>";
        check("html", source, 1, 12, 3, 11..14);
        assert!(
            full("html", source)
                .unwrap()
                .contains(&(5, slot("storage")))
        );
    }

    #[test]
    fn a_place_has_its_token_and_the_nodes_around_it() {
        let source = "let a = 1;\nconst s = \"🐈\";\r\n";
        let found = inspect("javascript", source, source.find("const").unwrap() + 2).unwrap();
        assert_eq!((found.range, found.name), (0..5, slot("storage")));
        assert_eq!(found.nodes, ["const", "lexical_declaration", "program"]);
        assert_eq!(found.text, "const");
        // Before the end of the line is the semicolon.
        let end = inspect("javascript", source, source.len() - 2).unwrap();
        assert_eq!(end.nodes[0], ";");
        let found = inspect("javascript", source, source.find("🐈").unwrap()).unwrap();
        assert_eq!((found.name.as_str(), found.kind), ("string", 2));
        assert_eq!(inspect("gpui-unknown", source, 0), None);
        assert!(inspect("javascript", "", 0).is_some());
    }

    #[test]
    fn embedded_text_has_the_nodes_of_both_languages() {
        let source = "<p></p><script>\nconst re = /x/g;\n</script>";
        let at = source.find("const").unwrap();
        let found = inspect("html", source, at).unwrap();
        assert_eq!((found.range, found.name), (0..5, slot("storage")));
        assert_eq!(found.text, "const");
        assert_eq!(
            found.nodes[..4],
            ["const", "lexical_declaration", "program", "raw_text"]
        );
        assert_eq!(found.nodes.last().unwrap(), "document");
    }

    #[test]
    fn unsupported_or_over_budget_jobs_return_no_partial_result() {
        assert_eq!(full("javascript", ""), Some(Vec::new()));
        assert!(full("gpui-unknown", "text").is_none());
        assert!(at_position("gpui-unknown", "text", Pos::default()).is_none());
        assert!(
            at_position(
                "rust",
                "fn",
                Pos {
                    line: 0,
                    character: 3
                }
            )
            .is_none()
        );
        assert!(full("javascript", &" ".repeat(MAX_BYTES + 1)).is_none());
        assert!(full("javascript", &"\n".repeat(MAX_TOKENS + 1)).is_none());
    }

    /// The own names of the parts of a text.
    fn named(language: &str, source: &str) -> Vec<(String, &'static str)> {
        let mut all = vec![];
        visit(language, source, 0..source.len(), |span, slot, _| {
            if !span.trim().is_empty() {
                all.push((
                    span.trim().to_owned(),
                    roles::name(slot).unwrap_or_default(),
                ));
            }
            Some(())
        })
        .unwrap();
        all
    }

    #[test]
    fn parts_of_a_text_are_told_apart_like_in_code_oss() {
        let mut wrong = vec![];
        for (language, source, parts) in [
            (
                "typescriptreact",
                "// a\nfor (const a of b) { return <Box id=\"c\">{`d${this.e()}`}</Box>; }",
                "// a|comment for|keyword.control const|storage a|constant of|keyword.operator b|variable \
                 return|keyword.control Box|type.builtin id|attribute =|operator \"c\"|string `d|string \
                 ${|template this|variable.language e|function",
            ),
            (
                "javascript",
                "async function a(b) { new C({d: 1, e() {}}); } const F = () => /g/i",
                "async|storage.modifier function|storage a|function b|variable.parameter new|keyword.operator \
                 C|function d|property.key 1|number e|function F|function =>|storage /g/|string.regex i|keyword",
            ),
            (
                "css",
                "a.b:hover { color: red; --c: 1px } @media print {}",
                "a|css.selector b|css.selector hover|css.selector color|css.property red|css.value --c|css.property 1px|number \
                 @media|keyword.control print|css.value",
            ),
            (
                "yaml",
                "a: b\n'c': \"d\" # e\nf: [1, true]",
                "a|tag b|string.attribute 'c'|tag \"d\"|string # e|comment 1|number true|boolean",
            ),
            (
                "json",
                "{\"a\": [\"b\", 1, null]}",
                "\"a\"|json.property \"b\"|string 1|number null|boolean",
            ),
            (
                "python",
                "@a\ndef __init__(self, b=1):\n  if not C.d(e): print(f\"{b}\")",
                "a|function def|storage __init__|function.builtin self|variable.parameter if|keyword.control \
                 not|keyword.operator d|function print|function.builtin f|storage {|template b|variable",
            ),
            (
                "rust",
                "pub fn a<'b>() -> u8 { if self.c { d!(\"e\") } else { E::f() } }",
                "pub|storage.modifier fn|keyword a|function u8|storage if|keyword.control self|variable.language \
                 d|function \"e\"|string else|keyword.control E|type f|function",
            ),
            (
                "cpp",
                "#include <a>\n#define B(c) while (c) { d(1); }\nclass E { static int f(int g) { return this->h; } };",
                "#include|keyword.control <a>|string B|storage.modifier c|variable.parameter while|keyword.control \
                 d|function class|storage E|type static|storage.modifier int|storage f|function \
                 g|variable.parameter return|keyword.control this|variable.language h|property",
            ),
            (
                "go",
                "package a\nfunc (b C) D(e int) { return len(e) }",
                "package|keyword a|type func|keyword b|variable.parameter C|type D|function int|storage \
                 return|keyword.control len|function.builtin",
            ),
            (
                "shellscript",
                "if [ -n \"$A\" ]; then echo -e b | c; fi",
                "if|keyword.control -n|operator A|variable echo|function.builtin -e|boolean b|string c|function",
            ),
            (
                "html",
                "<a b=\"c\">&amp;</a><!-- d --><style>e { f: 0 }</style>",
                "<|tag.punctuation a|tag b|attribute c|string.attribute &amp;|boolean <!-- d -->|comment \
                 e|css.selector f|css.property 0|number",
            ),
            ("toml", "[a]\nb = 'c'", "a|type b|css.property 'c'|string"),
        ] {
            let found = named(language, source);
            let absent = |part: &&str| {
                part.split_once('|').is_some_and(|(text, name)| {
                    let has = |(all, own): &(String, &str)| *own == name && all.ends_with(text);
                    !found.iter().any(has)
                })
            };
            let absent: Vec<_> = parts.split(' ').filter(absent).collect();
            if !absent.is_empty() {
                wrong.push(format!("{language} {absent:?}: {found:?}"));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn marks_between_paragraphs_start_no_emphasis() {
        let source = "* a\n* b _c_ `d`\n\n> **e** f*\n\ng [h](i) $j$\n\n# *k*\n";
        let found = named("markdown", source);
        let expected = [
            ("*", "list"),
            ("a", ""),
            ("*", "list"),
            ("b", ""),
            ("_c_", "emphasis"),
            ("`d`", "raw"),
            (">", "quote.mark"),
            ("**e**", "emphasis.strong"),
            ("f*", "quote"),
            ("g [", ""),
            ("h", "string"),
            ("](", ""),
            ("i", "link"),
            (")", ""),
            ("$j$", "block"),
            ("#", "title"),
            ("*k*", "emphasis"),
        ];
        assert_eq!(found, expected.map(|(text, name)| (text.to_owned(), name)));
    }
}
