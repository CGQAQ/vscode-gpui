//! Our own queries for the bundled grammars. Those of the grammars give many
//! parts of a text no color, or another one than Code - OSS.
use crate::theme::roles;
use gpui_kit::component::highlighter::{GrammarConfig, LanguageRegistry};
use std::sync::Once;

/// Colors one paragraph of Markdown.
pub const PARAGRAPH: &str = "markdown-inline";

/// The query for a grammar. Where two patterns name the same node, the first
/// one counts, so the parts that know a grammar better come first.
///
/// The component reads a query anew for every editor. Each node with something
/// inside of it costs time then, up to 10 ms in a large grammar. So patterns
/// for the same node are one with alternatives. A field without its node, or
/// `_` in place of a node, costs nothing. Alternatives directly inside of
/// others only work as the last one there.
macro_rules! query {
    ($($file:literal),+) => { concat!($(include_str!(concat!("queries/", $file, ".scm"))),+) };
}

fn query(name: &str) -> Option<&'static str> {
    Some(match name {
        "bash" => query!("bash"),
        "c" => query!("c"),
        "cpp" => query!("cpp", "c"),
        "css" => query!("css"),
        "go" => query!("go"),
        "html" => query!("html"),
        "javascript" => query!("jsx", "javascript", "ecma"),
        "json" => query!("json"),
        "markdown" => query!("markdown"),
        PARAGRAPH => query!("markdown-inline"),
        "python" => query!("python"),
        "rust" => query!("rust"),
        "toml" => query!("toml"),
        "tsx" => query!("jsx", "typescript", "ecma"),
        "typescript" => query!("typescript", "ecma"),
        "yaml" => query!("yaml"),
        _ => return None,
    })
}

/// Languages inside of others, where the component does not know all of them.
fn injections(name: &str) -> Option<&'static str> {
    Some(match name {
        // What a macro stands for is plain text for the grammar.
        "c" => r#"((preproc_arg) @injection.content (#set! injection.language "c"))"#,
        "cpp" => r#"((preproc_arg) @injection.content (#set! injection.language "cpp"))"#,
        "html" => query!("html.injections"),
        "javascript" | "typescript" => query!("ecma.injections"),
        "markdown" => query!("markdown.injections"),
        _ => return None,
    })
}

/// Gives the names after each `@` the ones that the component knows.
fn with_slots(query: &str) -> String {
    let mut parts = query.split('@');
    let mut text = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let end = part.find(|c: char| !matches!(c, 'a'..='z' | '.' | '_'));
        let (name, rest) = part.split_at(end.unwrap_or(part.len()));
        text.push('@');
        text.push_str(roles::slot(name).unwrap_or(name));
        text.push_str(rest);
    }
    text
}

fn adapted(name: &str, mut config: GrammarConfig) -> Option<GrammarConfig> {
    config.highlights = with_slots(query(name)?).into();
    // Its marks for local names have no color. The component takes them for
    // the color of each name in JavaScript.
    config.locals = "".into();
    if let Some(own) = injections(name) {
        config.injections = own.into();
    }
    Some(config)
}

/// Change the queries once, before the first editor uses them.
pub fn adapt() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let registry = LanguageRegistry::singleton();
        // The component joins the paragraphs of a language with its own name
        // and takes the text between them for a part of them. A star there
        // starts an emphasis, so use another name.
        if let Some(mut paragraph) = registry.language("markdown_inline") {
            paragraph.name = PARAGRAPH.into();
            registry.register(PARAGRAPH, &paragraph);
        }
        for name in registry.languages() {
            let config = registry.language(&name).filter(GrammarConfig::has_grammar);
            if let Some(config) = config.and_then(|config| adapted(&name, config)) {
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
    use gpui_kit::component::highlighter::{HighlightTheme, SyntaxColors, SyntaxHighlighter};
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
            ("tsx", "a = <b>{1}</b>", "1", "number"),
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
            let slot = roles::slot(role).unwrap();
            assert!(all.contains(&(part.into(), slot.into())), "{name}: {all:?}");
        }
    }

    #[test]
    fn every_grammar_has_a_query_with_known_names() {
        adapt();
        let registry = LanguageRegistry::singleton();
        for name in registry.languages() {
            let config = registry.language(&name).unwrap();
            let Some(language) = &config.language else {
                continue;
            };
            // That one is only the source of `PARAGRAPH`.
            let Some(own) = query(&name) else {
                assert_eq!(name, "markdown_inline");
                continue;
            };
            let names = Query::new(language, own).unwrap();
            for name in names.capture_names() {
                assert!(*name == "plain" || roles::slot(name).is_some(), "{name}");
            }
            let source = format!("{}\n{}", config.injections, config.highlights);
            Query::new(language, &source).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }

    /// The names of the colors that the component itself shows.
    fn shown(name: &str, text: &str, part: &str) -> Vec<String> {
        let names = roles::ROLES.map(|role| role.1);
        let color = |i: usize| format!("#0000{:02x}", i + 1);
        let all: serde_json::Map<_, _> = (names.iter().enumerate())
            .map(|(i, slot)| {
                let slot = slot.replace("comment.doc", "comment_doc");
                (slot, serde_json::json!({"color": color(i)}))
            })
            .collect();
        let colors: SyntaxColors = serde_json::from_value(all.into()).unwrap();
        let mut theme = (*HighlightTheme::default_dark()).clone();
        theme.style.syntax = colors;
        let mut parser = SyntaxHighlighter::new(super::super::highlighter(name));
        assert!(parser.update(None, &text.into(), None));
        let start = text.find(part).unwrap();
        let range = start..start + part.len();
        let named = |style: gpui::HighlightStyle| {
            let blue = style
                .color
                .map_or(0., |color| gpui::Rgba::from(color).b * 255.);
            let slot = names.get((blue.round() as usize).wrapping_sub(1));
            slot.and_then(|slot| roles::name(slot)).unwrap_or_default()
        };
        let styles = parser.styles(&range, &theme);
        styles
            .into_iter()
            .map(|(_, style)| named(style).into())
            .collect()
    }

    #[test]
    fn the_component_shows_the_colors_of_the_queries() {
        for (name, text, part, expected) in [
            ("javascript", "var a = b;", "b", "variable"),
            (
                "javascript",
                "function a(b) { return b(b) }",
                "b)",
                "variable.parameter",
            ),
            ("javascript", "function a() { b(c) }", "b", "function"),
            (
                "typescript",
                "function a(b, c) {}",
                "b",
                "variable.parameter",
            ),
            ("html", "<a onclick=\"b()\" c=\"b()\">", "b", "function"),
            ("html", "<a c=\"b()\">", "b", "string.attribute"),
            ("html", "<a onclick=\"b()\">", "onclick", "attribute"),
            ("c", "#define A \"b\\n\"\n", "\\n", "string.escape"),
            (
                "markdown",
                "```json\n{\"a\\n\": 1}\n```\n",
                "\\n",
                "string.escape",
            ),
            (
                "markdown",
                "```json\n{\"a\\n\": 1}\n```\n",
                "\"a",
                "json.property",
            ),
        ] {
            assert_eq!(shown(name, text, part)[0], expected, "{name}: {text}");
        }
    }

    #[test]
    fn joined_patterns_find_every_alternative() {
        /// The names of colors, and the parts of the text that have them.
        type Roles = [(&'static str, &'static str)];
        let all: &[(&str, &str, &Roles)] = &[
            (
                "typescript",
                "class a1 extends b1.c1 { #d1? = 1; #e1() {} f1?() {} constructor() {} }",
                &[
                    ("type", "b1 c1"),
                    ("variable.parameter", "#d1"),
                    ("function", "#e1 f1"),
                    ("storage", "constructor"),
                ],
            ),
            (
                "typescript",
                "a1(b1.c1(), await d1, new e1.f1(), g1!()); h1.i1 = () => { j1.k1 };",
                &[
                    ("function", "a1 c1 f1 g1"),
                    ("variable", "b1 d1 e1 h1 j1"),
                    ("property", "k1"),
                ],
            ),
            (
                "typescript",
                "function a1(b1, { c1, d1: e1, f1 = 1 }, [g1], ...h1) {}",
                &[
                    ("function", "a1"),
                    ("variable.parameter", "b1 c1 e1 f1 g1 h1"),
                ],
            ),
            (
                "javascript",
                "function a1(b1, { c1, d1: e1, f1 = 1 }, [g1], ...h1) {}",
                &[
                    ("function", "a1"),
                    ("variable.parameter", "b1 c1 e1 f1 g1 h1"),
                ],
            ),
            (
                "tsx",
                "a1 = <b1.C1 d1={1}><e1 /></b1.C1>",
                &[
                    ("type.builtin", "b1 C1"),
                    ("attribute", "d1"),
                    ("tag", "e1"),
                ],
            ),
            (
                "rust",
                "fn a1() { b1(); C1(); d1::e1(); f1.g1(); h1::<i1>(); j1!(); k1::l1!(); m1::N1 }",
                &[
                    ("function", "a1 b1 e1 g1 h1 j1 l1"),
                    ("type", "C1 d1 k1 m1"),
                ],
            ),
            (
                "cpp",
                "unsigned a1(int b1, int *c1, int **d1, int e1[]) { f1::g1(); h1.i1(); j1(); }",
                &[
                    ("storage", "unsigned"),
                    ("function", "a1 g1 i1 j1"),
                    ("variable.parameter", "b1 c1 d1 e1"),
                    ("type", "f1"),
                ],
            ),
            (
                "python",
                "@a1.b1(c1)\nclass D1(E1, f1.G1): h1 = i1.Jj() + Kk() + l1()",
                &[("function", "a1 b1 l1"), ("type", "D1 E1 G1 Jj Kk")],
            ),
            (
                "bash",
                "a1 -b1 c1 d1-1 22",
                &[
                    ("function", "a1"),
                    ("boolean", "-b1"),
                    ("string", "c1 d1 22"),
                ],
            ),
            (
                "typescript",
                "css`a1 {}`; html`<b1>`",
                &[("css.selector", "a1"), ("tag", "b1")],
            ),
        ];
        let mut wrong = vec![];
        for (name, text, roles) in all {
            for (role, parts) in *roles {
                for part in parts.split(" ") {
                    let found = shown(name, text, part).swap_remove(0);
                    if found != *role {
                        wrong.push(format!("{name}: {part} is {found}, not {role}"));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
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
