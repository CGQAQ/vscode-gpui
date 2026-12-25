//! Where a document has strings, comments and other languages. Brackets in
//! strings and comments have no partner, as in Code OSS.
use super::{host, syntax_tokens};
use gpui_kit::component::highlighter::LanguageRegistry;
use std::{
    cell::Cell,
    ops::{ControlFlow, Range},
};
use tree_sitter::{ParseOptions, ParseState, Parser, Query, QueryCursor, StreamingIterator, Tree};

/// Enough for a few megabytes. A longer document keeps its plain brackets.
/// This counts work instead of time, because a busy computer should not change
/// what a document shows. A parser asks once for every hundred steps, which
/// take some 40 µs.
const BUDGET: usize = 40_000;
const MOST_EMBEDDED: usize = 4_096;

/// A range of one language.
#[derive(Debug, Default, PartialEq)]
pub struct Part {
    pub language: String,
    pub range: Range<usize>,
    /// Text to leave out, in document order.
    pub literals: Vec<Range<usize>>,
    /// Where `<` and `>` enclose types.
    pub angles: Vec<usize>,
    /// Nothing here can read the language.
    pub is_guess: bool,
}

/// The name that Code OSS has for the language of a code block.
fn full_name(name: &str) -> &str {
    match name {
        "js" | "mjs" | "cjs" | "node" => "javascript",
        "jsx" => "javascriptreact",
        "ts" => "typescript",
        "tsx" => "typescriptreact",
        "py" => "python",
        "rs" => "rust",
        "sh" | "bash" | "zsh" | "shell" => "shellscript",
        "yml" => "yaml",
        "c++" => "cpp",
        "golang" => "go",
        "md" => "markdown",
        "htm" => "html",
        other => other,
    }
}

/// Whether a language has blocks of others. Some have blocks for tools that
/// the editor does not have.
pub fn has_embedded(language: &str) -> bool {
    matches!(language, "html" | "markdown" | "vue" | "svelte" | "php")
}

/// Whether nothing here can read a language, but a grammar could.
pub fn needs_grammar(language: &str) -> bool {
    let known = LanguageRegistry::singleton().language(crate::document::grammar(language));
    language != "plaintext" && known.is_none_or(|config| config.language.is_none())
}

/// None means that this takes too long.
pub fn parts(language: &str, text: &str) -> Option<Vec<Part>> {
    let budget = Cell::new(BUDGET);
    let whole = 0..text.len();
    let Some((mut main, tree)) = read(language, text, whole.clone(), &budget)? else {
        return Some(vec![Part {
            language: language.into(),
            range: whole,
            is_guess: language != "plaintext",
            ..Default::default()
        }]);
    };
    let mut parts = Vec::new();
    if has_embedded(language) {
        let mut literals = Vec::new();
        for (name, range) in embedded(language, text, &tree) {
            let name = full_name(&name);
            let at = main.literals.partition_point(|l| l.end <= range.start);
            let is_literal = main.literals.get(at).is_some_and(|l| l.start < range.end);
            if range.is_empty() || is_literal {
                continue;
            }
            let Some((part, _)) = read(name, text, range, &budget)? else {
                continue;
            };
            // The text between the blocks of a document is still Markdown.
            if name == crate::document::grammars::PARAGRAPH {
                literals.extend(part.literals);
            } else {
                literals.push(part.range.clone());
                parts.push(part);
            }
        }
        main.literals.extend(literals);
        main.literals.sort_unstable_by_key(|range| range.start);
    }
    parts.push(main);
    Some(parts)
}

/// The outer None means that this takes too long, the inner one that no parser
/// knows this language.
#[allow(clippy::option_option)]
fn read(
    language: &str,
    text: &str,
    range: Range<usize>,
    budget: &Cell<usize>,
) -> Option<Option<(Part, Tree)>> {
    let name = crate::document::grammar(language);
    let grammar = LanguageRegistry::singleton().language(name);
    let Some(grammar) = grammar.and_then(|config| config.language) else {
        return Some(None);
    };
    let mut parser = Parser::new();
    if parser.set_language(&grammar).is_err() {
        return Some(None);
    }
    let mut go_on = |_: &ParseState| match budget.get().checked_sub(1) {
        Some(left) => {
            budget.set(left);
            ControlFlow::Continue(())
        }
        None => ControlFlow::Break(()),
    };
    let inner = text.get(range.clone())?;
    let options = ParseOptions::new().progress_callback(&mut go_on);
    let source = &mut |at: usize, _| &inner.as_bytes()[at..];
    let tree = parser.parse_with_options(source, None, Some(options))?;
    let mut part = Part {
        language: language.into(),
        range: range.clone(),
        ..Default::default()
    };
    walk(&tree, range.start, &mut part);
    Some(Some((part, tree)))
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Code,
    /// A string, a comment or a regular expression.
    Literal,
    /// Code inside a string, such as `${name}`.
    Hole,
    Angle,
    /// Has types between `<` and `>`.
    Types,
}

fn kind(name: &str, is_named: bool) -> Kind {
    if !is_named {
        return match name {
            "<" | ">" => Kind::Angle,
            _ => Kind::Code,
        };
    }
    match name {
        "interpolation" | "template_substitution" | "template_type" | "substitution" => Kind::Hole,
        "char_literal"
        | "character_literal"
        | "rune_literal"
        | "regex"
        | "regex_literal"
        | "regex_pattern"
        | "template_literal_type"
        | "quoted_attribute_value"
        | "attribute_value"
        | "double_quote_scalar"
        | "single_quote_scalar"
        | "block_scalar"
        | "heredoc_body"
        | "code_span" => Kind::Literal,
        _ if name.contains("comment") || name.contains("string") => Kind::Literal,
        _ if name.contains("type_arg")
            || name.contains("type_param")
            || name.contains("template_arg")
            || name.contains("template_param") =>
        {
            Kind::Types
        }
        _ => Kind::Code,
    }
}

fn walk(tree: &Tree, base: usize, part: &mut Part) {
    let language = tree.language();
    let kinds: Vec<_> = (0..language.node_kind_count())
        .map(|id| id as u16)
        .map(|id| {
            let name = language.node_kind_for_id(id).unwrap_or("");
            kind(name, language.node_kind_is_named(id))
        })
        .collect();
    let kind = |id: u16| kinds.get(usize::from(id)).copied().unwrap_or(Kind::Code);
    /// A string that is open, and code inside of it.
    struct Open {
        end: usize,
        from: usize,
        is_literal: bool,
    }
    let mut open: Vec<Open> = Vec::new();
    let mut types: Vec<usize> = Vec::new();
    let close = |open: &mut Vec<Open>, at: usize, literals: &mut Vec<Range<usize>>| {
        while let Some(last) = open.pop_if(|last| last.end <= at) {
            if last.is_literal {
                literals.push(base + last.from..base + last.end);
            } else if let Some(outer) = open.last_mut() {
                outer.from = last.end;
            }
        }
    };
    let mut cursor = tree.walk();
    let mut depth = 0;
    loop {
        let node = cursor.node();
        let range = node.byte_range();
        close(&mut open, range.start, &mut part.literals);
        while types.last().is_some_and(|level| *level >= depth) {
            types.pop();
        }
        let kind = kind(node.kind_id());
        if !range.is_empty() {
            let inside = open.last_mut().filter(|last| last.is_literal);
            match (inside, kind) {
                (Some(outer), Kind::Hole) => {
                    part.literals.push(base + outer.from..base + range.start);
                    open.push(Open {
                        end: range.end,
                        from: range.start,
                        is_literal: false,
                    });
                }
                (None, Kind::Literal) => open.push(Open {
                    end: range.end,
                    from: range.start,
                    is_literal: true,
                }),
                (None, Kind::Angle) if types.last() == Some(&(depth - 1)) => {
                    part.angles.push(base + range.start);
                }
                (None, Kind::Types) => types.push(depth),
                _ => {}
            }
        }
        if cursor.goto_first_child() {
            depth += 1;
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                close(&mut open, usize::MAX, &mut part.literals);
                part.literals.sort_unstable_by_key(|range| range.start);
                part.literals.retain(|range| !range.is_empty());
                return;
            }
            depth -= 1;
        }
    }
}

/// What a place in a document is part of.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Inside {
    #[default]
    Code,
    Comment,
    String,
}

/// The kinds of some places. None means that this takes too long.
pub fn inside(
    language: &str,
    text: &str,
    places: &[usize],
    comments: Option<&host::CommentSyntax>,
) -> Option<Vec<Inside>> {
    let budget = Cell::new(BUDGET);
    let Some((_, tree)) = read(language, text, 0..text.len(), &budget)? else {
        let literals = guess(text, comments)?;
        let kind = |at: &usize| {
            let next = literals.partition_point(|range| range.end <= *at);
            let range = literals.get(next).filter(|range| range.start <= *at);
            match range {
                Some(range) if text[range.start..].starts_with(['"', '\'', '`']) => Inside::String,
                Some(_) => Inside::Comment,
                None => Inside::Code,
            }
        };
        return Some(places.iter().map(kind).collect());
    };
    let mut kinds: Vec<_> = places.iter().map(|at| kind_at(&tree, *at)).collect();
    if has_embedded(language) {
        for (name, range) in embedded(language, text, &tree) {
            let first = places.partition_point(|at| *at < range.start);
            let last = places.partition_point(|at| *at < range.end);
            if first == last {
                continue;
            }
            let Some((_, tree)) = read(full_name(&name), text, range.clone(), &budget)? else {
                continue;
            };
            for index in first..last {
                kinds[index] = kind_at(&tree, places[index] - range.start);
            }
        }
    }
    Some(kinds)
}

fn kind_at(tree: &Tree, at: usize) -> Inside {
    let mut cursor = tree.walk();
    let mut inside = Inside::Code;
    while cursor.goto_first_child_for_byte(at).is_some() {
        let node = cursor.node();
        if node.start_byte() > at {
            break;
        }
        let name = node.kind();
        inside = match kind(name, node.is_named()) {
            Kind::Literal if name.contains("comment") => return Inside::Comment,
            Kind::Literal if !name.contains("regex") => Inside::String,
            Kind::Hole => Inside::Code,
            _ => inside,
        };
    }
    inside
}

/// JavaScript has comments of its own between tags. VS Code calls the
/// language there by this name.
pub const TAGS: &str = "jsx-tags";

/// The language at some places, unless it is that of the document. None means
/// that this takes too long.
pub fn languages_at(language: &str, text: &str, places: &[usize]) -> Option<Vec<Option<String>>> {
    let tags = matches!(
        language,
        "javascript" | "javascriptreact" | "typescriptreact"
    );
    if !tags && !has_embedded(language) {
        return Some(vec![None; places.len()]);
    }
    let Some((_, tree)) = read(language, text, 0..text.len(), &Cell::new(BUDGET))? else {
        return Some(vec![None; places.len()]);
    };
    let parts = match tags {
        true => vec![],
        false => embedded(language, text, &tree),
    };
    let names = places.iter().map(|at| {
        if tags {
            return between_tags(&tree, *at).then(|| TAGS.to_owned());
        }
        let next = parts.partition_point(|(_, range)| range.end <= *at);
        let (name, _) = parts.get(next).filter(|(_, range)| range.start <= *at)?;
        (name != "markdown_inline").then(|| full_name(name).to_owned())
    });
    Some(names.collect())
}

/// Whether a place is in an element, but neither in its attributes nor in an
/// expression.
fn between_tags(tree: &Tree, at: usize) -> bool {
    let mut cursor = tree.walk();
    let mut inside = false;
    while cursor.goto_first_child_for_byte(at).is_some() {
        let node = cursor.node();
        if node.start_byte() > at {
            break;
        }
        inside = match node.kind() {
            "jsx_element" | "jsx_fragment" => true,
            name @ ("jsx_opening_element" | "jsx_self_closing_element") => {
                let end = node.end_byte() - if name == "jsx_opening_element" { 1 } else { 2 };
                let tag = node.child_by_field_name("name");
                let start = tag.map_or(end, |tag| tag.end_byte());
                !(start..end).contains(&at)
            }
            "jsx_expression" => at == node.start_byte() || at + 1 == node.end_byte(),
            _ => inside,
        };
    }
    inside
}

fn embedded(language: &str, text: &str, tree: &Tree) -> Vec<(String, Range<usize>)> {
    let name = crate::document::grammar(language);
    let Some(config) = LanguageRegistry::singleton().language(name) else {
        return Vec::new();
    };
    let query = config.language.as_ref();
    let Some(query) = query.and_then(|language| Query::new(language, &config.injections).ok())
    else {
        return Vec::new();
    };
    let mut cursor = QueryCursor::new();
    let mut found = Vec::new();
    let mut matches = cursor.matches(&query, tree.root_node(), text.as_bytes());
    while let Some(hit) = matches.next()
        && found.len() < MOST_EMBEDDED
    {
        found.extend(syntax_tokens::injection(&query, hit, text));
    }
    // One range has one language.
    found.sort_by_key(|(_, range)| (range.start, range.end));
    found.dedup_by(|next, last| next.1.start < last.1.end);
    found
}

/// Comments and strings of a language without a parser. Most of them have
/// the same quotes.
pub fn guess(text: &str, comments: Option<&host::CommentSyntax>) -> Option<Vec<Range<usize>>> {
    let mut patterns = Vec::new();
    if let Some([open, close]) = comments.and_then(|c| c.block.as_ref()) {
        let [open, close] = [open, close].map(|text| regex::escape(text));
        patterns.push(format!(r"{open}(?s:.*?)(?:{close}|\z)"));
    }
    if let Some(line) = comments.and_then(|c| c.line.as_ref()) {
        patterns.push(format!(r"{}[^\n]*", regex::escape(line)));
    }
    for quote in ['"', '\'', '`'] {
        patterns.push(format!(r"{quote}(?:[^\\{quote}\n]|\\.)*{quote}"));
    }
    let pattern = regex::Regex::new(&patterns.join("|")).ok()?;
    Some(pattern.find_iter(text).map(|hit| hit.range()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_have_the_language_of_their_block_or_tag() {
        // The names at the marks.
        let names = |language: &str, text: &str| {
            let places: Vec<_> = text.match_indices('é').map(|(at, _)| at).collect();
            let names = languages_at(language, text, &places).unwrap();
            let names = names.into_iter().map(|name| name.unwrap_or("-".into()));
            names.collect::<Vec<_>>().join(" ")
        };
        let text = "é<p>é</p><script>é;</script><style>é{}</style>é";
        assert_eq!(names("html", text), "- - javascript css -");
        let text = "é\n```py\né\n```\né";
        assert_eq!(names("markdown", text), "- python -");
        let text = "let é = (\n  <a b={é} c=\"é\">\né <b/> {é} é</a>\n); é";
        for language in ["javascript", "typescriptreact"] {
            assert_eq!(names(language, text), "- - - jsx-tags - jsx-tags -");
        }
        let text = "  <a>\n  <b c/>\n</a>";
        let at = [0, 2, 6, 9, 11, 12, 14, 16];
        let names = languages_at("javascript", text, &at).unwrap();
        let tags = names.iter().map(Option::is_some).collect::<Vec<_>>();
        assert_eq!(tags, [false, true, true, true, false, true, true, true]);
        assert_eq!(languages_at("rust", "a", &[0]).unwrap(), [None]);
    }

    #[test]
    fn places_are_in_comments_strings_or_code() {
        let kinds = |language: &str, text: &str| {
            let places: Vec<_> = text.match_indices('é').map(|(at, _)| at).collect();
            let comments = host::CommentSyntax {
                line: Some("#".into()),
                ..Default::default()
            };
            inside(language, text, &places, Some(&comments)).unwrap()
        };
        use Inside::*;
        let text = "é; // é\n'é' + `é ${é} é` + /é/;";
        let expected = [Code, Comment, String, String, Code, String, Code];
        assert_eq!(kinds("javascript", text), expected);
        // Without a parser, quotes and the comments of the language count.
        assert_eq!(kinds("nothing", "é 'é' # é"), [Code, String, Comment]);
        let text = "<p title='é'>é</p><!-- é --><script>é; // é</script>é";
        let expected = [String, Code, Comment, Code, Comment, Code];
        assert_eq!(kinds("html", text), expected);
    }
}
