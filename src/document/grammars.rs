//! The queries of the bundled grammars give some parts of a text names that
//! no theme has a color for. Use the closest roles of Code - OSS instead.
use gpui_kit::component::highlighter::LanguageRegistry;
use std::sync::Once;

const RUST: [(&str, &str); 2] = [
    (
        "(integer_literal) @constant.builtin",
        "(integer_literal) @number",
    ),
    (
        "(float_literal) @constant.builtin",
        "(float_literal) @number",
    ),
];
const ALL: [(&str, &str); 3] = [
    // `true` and `null` look like keywords, not like constants.
    ("@constant.builtin", "@boolean"),
    ("@escape", "@string.escape"),
    ("(char_literal) @number", "(char_literal) @string"),
];

fn adapted(name: &str, highlights: &str) -> String {
    let own: &[_] = if name == "rust" { &RUST } else { &[] };
    own.iter()
        .chain(&ALL)
        .fold(highlights.to_owned(), |text, (old, new)| {
            text.replace(old, new)
        })
}

/// Change the queries once, before the first editor uses them.
pub fn adapt() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let registry = LanguageRegistry::singleton();
        for name in registry.languages() {
            let Some(mut config) = registry.language(&name).filter(|own| own.has_grammar()) else {
                continue;
            };
            let highlights = adapted(&name, &config.highlights);
            if highlights != *config.highlights {
                config.highlights = highlights.into();
                registry.register(&name, &config);
            }
        }
    });
}

/// Whether the window colors a language without the extension host.
pub fn is_native(language: &str) -> bool {
    // Both use the grammar of CSS, which knows only a part of them.
    if matches!(language, "scss" | "less") {
        return false;
    }
    let config = LanguageRegistry::singleton().language(super::grammar(language));
    config.is_some_and(|config| config.has_grammar())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tree_sitter::{Parser, Query, QueryCursor, StreamingIterator};

    fn captures(name: &str, text: &str) -> Vec<(String, String)> {
        adapt();
        let config = LanguageRegistry::singleton().language(name).unwrap();
        let language = config.language.unwrap();
        let query = Query::new(&language, &config.highlights).unwrap();
        let mut parser = Parser::new();
        parser.set_language(&language).unwrap();
        let tree = parser.parse(text, None).unwrap();
        let mut cursor = QueryCursor::new();
        let mut found = cursor.captures(&query, tree.root_node(), text.as_bytes());
        let mut all = vec![];
        while let Some((hit, at)) = found.next() {
            let capture = hit.captures()[*at];
            let part = &text[capture.node.byte_range()];
            all.push((
                part.to_owned(),
                query.capture_names()[capture.index as usize].to_owned(),
            ));
        }
        all
    }

    #[test]
    fn numbers_booleans_and_escapes_have_roles_with_a_color() {
        for (name, text, part, role) in [
            ("rust", "fn a() { 42 }", "42", "number"),
            ("rust", "fn a() { 1.5 }", "1.5", "number"),
            ("rust", "fn a() { true }", "true", "boolean"),
            ("rust", r#"fn a() { "\n" }"#, r"\n", "string.escape"),
            ("python", "a = None", "None", "boolean"),
            ("javascript", "a = null", "null", "boolean"),
            ("typescript", "a = undefined", "undefined", "boolean"),
            ("go", "package a\nvar b = nil", "nil", "boolean"),
            ("c", "char a = 'b';", "'b'", "string"),
            ("yaml", "a: null", "null", "boolean"),
        ] {
            let all = captures(name, text);
            assert!(all.contains(&(part.into(), role.into())), "{name}: {all:?}");
        }
    }

    #[test]
    fn languages_with_a_grammar_need_no_other_colors() {
        for id in ["rust", "typescriptreact", "jsonl", "cuda-cpp", "toml"] {
            assert!(is_native(id), "{id}");
        }
        for id in ["java", "scss", "less", "plaintext", "ini", "unknown"] {
            assert!(!is_native(id), "{id}");
        }
    }
}
