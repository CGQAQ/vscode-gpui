//! Formulas in the text of Markdown: `$…$`, `$$…$$`, blocks of code in the
//! language `math`, and environments that stand on their own. And diagrams:
//! blocks of code in the language `mermaid`, also between colons.
use super::{Wanted, diagrams};
use gpui::SharedString;
use gpui_kit::component::text::{MarkdownNode, MarkdownParseContext};
use markdown::{ParseOptions, mdast::Node};
use std::borrow::Cow;

/// A document with more than this shows its formulas as they are written.
const MOST: usize = 256 * 1024;
/// How many amounts of money and the like get a backslash.
const DOLLARS: usize = 200;

pub(super) const INLINE: &str = "formula";
pub(super) const BLOCK: &str = "formula-block";

/// Whether there can be a formula at all.
fn has_any(text: &str) -> bool {
    text.len() <= MOST
        && (text.contains('$')
            || text.contains("\\begin{")
            || text.contains("```math")
            || text.contains("~~~math"))
}

fn has_blocks(text: &str) -> bool {
    text.len() <= MOST && ["```", "~~~", ":::"].iter().any(|mark| text.contains(mark))
}

fn options() -> ParseOptions {
    let mut options = ParseOptions::gfm();
    options.constructs.math_text = true;
    options.constructs.math_flow = true;
    options
}

/// Whether a formula starts and ends at these dollars, as in the preview. So
/// `$5 and $10` has none.
fn is_formula(source: &str, start: usize, end: usize) -> bool {
    let is_word = |letter: char| letter.is_ascii_alphanumeric() || letter == '_';
    let before = source[..start].chars().next_back();
    let after = source[end..].chars().next();
    !before.is_some_and(is_word) && !after.is_some_and(is_word)
}

/// The formula of a node inside of a line, and whether it has two dollars.
fn inline(node: &Node, source: &str) -> Option<Wanted> {
    let Node::InlineMath(_) = node else {
        return None;
    };
    let place = node.position()?;
    let (start, end) = (place.start.offset, place.end.offset);
    let written = source.get(start..end)?;
    let text = written.trim_matches('$');
    let dollars = written.len() - written.trim_start_matches('$').len();
    let display = match dollars {
        1 if is_formula(source, start, end) => false,
        2 => true,
        _ => return None,
    };
    // As on GitHub, `` $`…`$ `` leaves everything between as it is.
    let bare = text
        .strip_prefix('`')
        .and_then(|text| text.strip_suffix('`'));
    let text = bare.unwrap_or(text).trim();
    (!text.is_empty()).then(|| Wanted {
        text: text.to_owned().into(),
        display,
    })
}

/// The formula of a node that takes lines of its own.
fn block(node: &Node, source: &str) -> Option<Wanted> {
    let text = match node {
        Node::Math(math) => {
            let first = math.meta.as_deref().unwrap_or("");
            format!("{first}\n{}", math.value)
        }
        Node::Code(code) if code.lang.as_deref() == Some("math") => code.value.clone(),
        Node::Paragraph(paragraph) => {
            let [only] = &paragraph.children[..] else {
                return None;
            };
            return inline(only, source).filter(|wanted| wanted.display);
        }
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| Wanted {
        text: text.to_owned().into(),
        display: true,
    })
}

pub(super) fn parse_inline(node: &Node, cx: &MarkdownParseContext) -> Option<MarkdownNode> {
    let wanted = inline(node, cx.source())?;
    let text = wanted.text.clone();
    Some(MarkdownNode::new(INLINE, wanted).text(text))
}

pub(super) fn parse_block(node: &Node, cx: &MarkdownParseContext) -> Option<MarkdownNode> {
    let wanted = block(node, cx.source())?;
    let text = wanted.text.clone();
    Some(MarkdownNode::new(BLOCK, wanted).text(text))
}

fn walk<'n>(node: &'n Node, see: &mut impl FnMut(&'n Node) -> bool) {
    if see(node) {
        return;
    }
    for child in node.children().into_iter().flatten() {
        walk(child, see);
    }
}

fn read(text: &str) -> Option<Node> {
    let parse = || markdown::to_mdast(text, &options()).ok();
    std::panic::catch_unwind(parse).ok().flatten()
}

/// All formulas and diagrams of a prepared text, in their order.
pub(super) fn all(text: &str) -> (Vec<Wanted>, Vec<SharedString>) {
    let (mut found, mut drawings) = (vec![], vec![]);
    if (has_any(text) || has_blocks(text))
        && let Some(root) = read(text)
    {
        walk(&root, &mut |node| {
            if let Some(diagram) = diagrams::find(node) {
                drawings.push(diagram);
                return true;
            }
            let wanted = block(node, text).or_else(|| inline(node, text));
            let is_one = wanted.is_some();
            found.extend(wanted);
            is_one
        });
    }
    (found, drawings)
}

/// Whether a text that nobody has prepared has formulas or diagrams.
pub(in crate::workbench) fn has_some(text: &str) -> bool {
    let (formulas, diagrams) = all(&prepared(text));
    !formulas.is_empty() || !diagrams.is_empty()
}

/// The start of a line that belongs to a quote or a list, and the rest.
fn split(line: &str) -> (&str, &str) {
    let rest = line.trim_start_matches([' ', '\t', '>']);
    line.split_at(line.len() - rest.len())
}

/// The name of the environment that starts here.
fn environment(line: &str) -> Option<&str> {
    let (name, _) = line.strip_prefix("\\begin{")?.split_once('}')?;
    let letters = name.strip_suffix('*').unwrap_or(name);
    let is_name = !letters.is_empty() && letters.chars().all(|letter| letter.is_ascii_alphabetic());
    is_name.then_some(name)
}

/// How many colons there are around the diagram that starts here.
fn colons(line: &str) -> Option<usize> {
    let rest = line.trim_start_matches(':');
    let count = line.len() - rest.len();
    let name = rest.split_whitespace().next()?;
    (count >= 3 && name.eq_ignore_ascii_case("mermaid")).then_some(count)
}

/// Every formula with lines of its own and every diagram gets the form that
/// the parser knows, and dollars that belong to no formula get a backslash.
pub(in crate::workbench) fn prepared(text: &str) -> Cow<'_, str> {
    if !has_any(text) && !text.contains(":::") || text.len() > MOST {
        return text.into();
    }
    let mut result = blocks(text);
    for _ in 0..DOLLARS {
        // One dollar changes which ones belong together after it.
        let Some(at) = stray(&result) else {
            break;
        };
        result.to_mut().insert(at, '\\');
    }
    result
}

/// The first dollar that looks like the start of a formula and is none.
fn stray(text: &str) -> Option<usize> {
    let mut found = None;
    walk(&read(text)?, &mut |node| {
        if found.is_none()
            && let Node::InlineMath(_) = node
            && let Some(place) = node.position()
            && let (start, end) = (place.start.offset, place.end.offset)
            && text[start..end].starts_with('$')
            && !text[start..end].starts_with("$$")
            && !is_formula(text, start, end)
        {
            found = Some(start);
        }
        found.is_some()
    });
    found
}

fn blocks(text: &str) -> Cow<'_, str> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut result: Vec<Cow<str>> = Vec::with_capacity(lines.len());
    let (mut code, mut changed): (Option<&str>, bool) = (None, false);
    let mut in_list = false;
    let mut ix = 0;
    while let Some(line) = lines.get(ix) {
        ix += 1;
        let (before, rest) = split(line);
        let mark = ["```", "~~~"]
            .into_iter()
            .find(|mark| rest.starts_with(mark));
        if let (Some(open), Some(mark)) = (code, mark)
            && open == mark
        {
            code = None;
        } else if code.is_none() {
            code = mark;
        }
        let is_deep = before.replace('\t', "    ").len() >= 4 && !before.contains('>');
        if !rest.is_empty() && before.is_empty() {
            let digits = rest.trim_start_matches(|letter: char| letter.is_ascii_digit());
            in_list = rest.starts_with(['-', '*', '+'])
                || digits.len() < rest.len() && digits.starts_with(['.', ')']);
        }
        if code.is_some() || mark.is_some() || is_deep && !in_list {
            result.push((*line).into());
            continue;
        }
        if let Some(count) = colons(rest) {
            let ends = |line: &&str| {
                let line = split(line).1.trim_end();
                line.len() >= count && line.bytes().all(|sign| sign == b':')
            };
            let end = lines[ix..].iter().position(ends);
            let end = end.map_or(lines.len(), |more| ix + more);
            let inner = lines[ix..end].iter().map(|line| (*line).into());
            result.push(format!("{before}~~~~~~mermaid").into());
            result.extend(inner);
            result.push(format!("{before}~~~~~~").into());
            changed = true;
            ix = end + 1;
            continue;
        }
        let end = match rest.trim_end().strip_prefix("$$") {
            Some(first) if first.ends_with("$$") => {
                (!first.trim_end_matches('$').trim().is_empty()
                    && !first[..first.len() - 2].contains("$$"))
                .then_some(ix - 1)
            }
            Some(first) if !first.contains("$$") => {
                let ends = |line: &&str| split(line).1.trim_end().ends_with("$$");
                lines[ix..].iter().position(ends).map(|more| ix + more)
            }
            _ => None,
        };
        let bare = environment(rest).and_then(|name| {
            let close = format!("\\end{{{name}}}");
            let ends = |line: &&str| line.contains(&close);
            lines[ix - 1..]
                .iter()
                .position(ends)
                .map(|more| ix - 1 + more)
        });
        let Some(end) = end.or(bare) else {
            result.push((*line).into());
            continue;
        };
        let mut inner: Vec<&str> = vec![rest];
        inner.extend(lines[ix..=end.max(ix - 1)].iter().map(|line| split(line).1));
        let inner = inner.join("\n");
        let inner = match bare {
            Some(_) if !inner.starts_with("$$") => inner.trim(),
            _ => inner
                .trim_end()
                .trim_start_matches("$$")
                .trim_end_matches("$$")
                .trim(),
        };
        // A line without words ends the paragraph before it, if there is one.
        result.push(format!("{before}$$").into());
        result.extend(inner.lines().map(|line| format!("{before}{line}").into()));
        result.push(format!("{before}$$").into());
        changed = true;
        ix = end.max(ix - 1) + 1;
    }
    if changed {
        result.join("\n").into()
    } else {
        text.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(text: &str) -> Vec<(String, bool)> {
        let wanted = all(&prepared(text)).0.into_iter();
        wanted
            .map(|wanted| (wanted.text.to_string(), wanted.display))
            .collect()
    }

    fn line(text: &str) -> (String, bool) {
        (text.into(), false)
    }

    fn own(text: &str) -> (String, bool) {
        (text.into(), true)
    }

    #[test]
    fn dollars_are_formulas_only_where_the_preview_has_one() {
        assert_eq!(found("Area $a^2$ and $`b_1`$."), [line("a^2"), line("b_1")]);
        assert_eq!(found("It costs $5 and $10, but $x$ is free."), [line("x")]);
        assert_eq!(found("a$b$ `$c$` \\$d$ $e$f $g$"), [line("g")]);
        assert_eq!(found("```\n$a$\n$$\nb\n$$\n```\n\n    $$c$$"), []);
        assert_eq!(found("no formula"), []);
    }

    #[test]
    fn formulas_on_lines_of_their_own_are_large() {
        assert_eq!(
            found("Text\n$$ a $$\nmore $$b$$ text"),
            [own("a"), own("b")]
        );
        assert_eq!(found("$$\na\nb\n$$\n\nx"), [own("a\nb")]);
        assert_eq!(found("$$ a\n+ b $$\n\n$c$"), [own("a\n+ b"), line("c")]);
        assert_eq!(found("```math\nx = 1\n```"), [own("x = 1")]);
        let align = "\\begin{align}\na &= b\n\\end{align}";
        assert_eq!(found(align), [own(align)]);
        assert_eq!(
            found(&format!("$${align}$$\n\n$d$")),
            [own(align), line("d")]
        );
        assert_eq!(
            found("- one\n  $$\n  a\n  $$\n- $b$"),
            [own("a"), line("b")]
        );
        assert_eq!(found("> $$a$$\n> text"), [own("a")]);
        assert_eq!(found("$$\nnever closed"), [own("never closed")]);
    }

    #[test]
    fn diagrams_are_blocks_of_code_or_stand_between_colons() {
        let found = |text: &str| all(&prepared(text)).1;
        assert_eq!(found("```mermaid\nA-->B\n```"), ["A-->B"]);
        assert_eq!(found("~~~Mermaid {a=b}\npie\n~~~\n\n$x$"), ["pie"]);
        assert_eq!(
            found("::: mermaid\nA-->B\n\nC\n:::\n\nText\n\n- a\n  :::mermaid\n  D\n  :::"),
            ["A-->B\n\nC", "D"]
        );
        assert_eq!(found(":::::mermaid\nA\n:::\nB"), ["A\n:::\nB"]);
        assert!(found("```js\nmermaid\n```\n\n::: note\nmermaid\n:::").is_empty());
        assert!(found("```\n:::mermaid\nA\n:::\n```\n\n```mermaid\n\n```").is_empty());
        assert!(has_some("a\n\n```mermaid\npie\n```"));
    }

    #[test]
    fn a_text_without_formulas_stays_as_it_is() {
        for text in ["# Title\n\n- a\n", "\\begin{x", "a $ b"] {
            assert!(
                matches!(prepared(text), Cow::Borrowed(same) if same == text),
                "{text}"
            );
        }
        assert_eq!(prepared("$1 $2"), "\\$1 $2");
    }
}
