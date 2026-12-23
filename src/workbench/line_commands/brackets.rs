//! Match the active selections in a single pass over an immutable document.
//! Keep only the pending openings and cursor answers, not a pair tree for
//! the entire file. Offsets are UTF-8 until Document sends the selections.
use super::*;
use gpui_kit::component::highlighter::LanguageRegistry;
use std::{ops::ControlFlow, time::Instant};
use tree_sitter::{ParseOptions, ParseState, Parser, Tree};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Jump,
    Select,
    Remove,
}

impl Action {
    pub(super) fn parse(id: &str) -> Option<Self> {
        Some(match id {
            "editor.action.jumpToBracket" => Self::Jump,
            "editor.action.selectToBracket" => Self::Select,
            "editor.action.removeBrackets" => Self::Remove,
            _ => return None,
        })
    }

    pub(super) fn apply(
        self,
        app: &Workbench,
        text: &str,
        selections: &Ranges,
        exclude: bool,
    ) -> Option<(String, Ranges)> {
        let (language, path) = match &app.tabs[app.active] {
            Tab::Doc(doc) => (doc.language(), doc.path.as_deref()),
            Tab::Virtual(doc) => (doc.language.as_str(), None),
            _ => return None,
        };
        let settings = app.settings.at(path, "editor.language.brackets", language);
        let configured = settings
            .as_array()
            .filter(|v| v.len() <= 64)
            .and_then(|_| serde_json::from_value::<Vec<[String; 2]>>(settings.clone()).ok())
            .filter(|pairs| valid(pairs));
        let pairs = configured
            .as_ref()
            .or_else(|| app.bracket_pairs.get(language));
        let comments = app
            .comment_syntax
            .get(language)
            .or_else(|| comments::BUILTINS.get(language));
        self.transform(
            text,
            selections,
            exclude,
            language,
            pairs.map(Vec::as_slice),
            comments,
        )
    }

    fn transform(
        self,
        text: &str,
        selections: &Ranges,
        exclude: bool,
        language: &str,
        custom: Option<&[[String; 2]]>,
        comments: Option<&host::CommentSyntax>,
    ) -> Option<(String, Ranges)> {
        if selections.is_empty()
            || selections
                .iter()
                .any(|(r, _)| text.get(r.clone()).is_none())
        {
            return None;
        }
        let mut cursors = selections
            .iter()
            .enumerate()
            .map(|(i, (range, reversed))| Cursor {
                index: i,
                at: if self == Self::Remove && !reversed {
                    range.end
                } else {
                    range.start
                },
                ..Default::default()
            })
            .collect::<Vec<_>>();
        cursors.sort_unstable_by_key(|c| c.at);
        let pairs = custom.map_or_else(|| defaults(language), <[_]>::to_vec);
        if !valid(&pairs) || pairs.is_empty() {
            return None;
        }
        let tree = parse(language, text);
        let tokens = Tokens::new(&pairs, comments, tree.is_none() && language != "plaintext")?;
        scan(text, &tokens, tree.as_ref(), &mut cursors)?;
        cursors.sort_unstable_by_key(|c| c.index);

        if self == Self::Remove {
            let mut remove = cursors
                .iter()
                .filter_map(Cursor::pair)
                .flat_map(|p| [p.open.clone(), p.close.clone()])
                .collect::<Vec<_>>();
            if remove.is_empty() {
                return None;
            }
            remove.sort_unstable_by_key(|r| r.start);
            remove.dedup();
            let mut out = comments::Output::new(text, selections);
            for range in remove {
                out.replace(range, "", "")?;
            }
            return out.finish();
        }
        let mut ranges = Vec::new();
        for cursor in cursors {
            if self == Self::Jump {
                let to = if let Some(pair) = cursor.pair() {
                    if (pair.close.start..=pair.close.end).contains(&cursor.at) {
                        pair.open.start
                    } else {
                        pair.close.start
                    }
                } else {
                    cursor.next.unwrap_or(cursor.at)
                };
                ranges.push((to..to, false));
            } else if let Some(pair) = cursor.pair().or(cursor.next_pair.as_ref()) {
                let range = if exclude {
                    pair.open.end..pair.close.start
                } else {
                    pair.open.start..pair.close.end
                };
                let backwards =
                    !range.is_empty() && (pair.close.start..=pair.close.end).contains(&cursor.at);
                ranges.push((range, backwards));
            }
        }
        (!ranges.is_empty()).then(|| (text.to_string(), ranges))
    }
}

/// Find the bracket that the one at this offset closes.
pub(in crate::workbench) fn opening(
    text: &str,
    language: &str,
    pairs: &[[String; 2]],
    comments: Option<&host::CommentSyntax>,
    tree: Option<&Tree>,
    close: usize,
) -> Option<usize> {
    if !valid(pairs) || pairs.is_empty() {
        return None;
    }
    let tokens = Tokens::new(pairs, comments, tree.is_none() && language != "plaintext")?;
    let mut cursors = [Cursor {
        at: close,
        ..Default::default()
    }];
    scan(text, &tokens, tree, &mut cursors)?;
    let (_, pair) = cursors[0].direct.as_ref()?;
    (pair.close.start == close).then_some(pair.open.start)
}

fn defaults(language: &str) -> Vec<[String; 2]> {
    auto_indent::builtin_brackets(language).map_or_else(
        || {
            [["{", "}"], ["(", ")"], ["[", "]"]]
                .map(|pair| pair.map(String::from))
                .to_vec()
        },
        <[_]>::to_vec,
    )
}

pub(in crate::workbench) fn valid(pairs: &[[String; 2]]) -> bool {
    pairs.len() <= 64
        && pairs.iter().flatten().all(|token| {
            token.len() <= 128 && !token.trim().is_empty() && !token.contains(['\0', '\n', '\r'])
        })
}

// Parse only on explicit commands. On a large document, fall back to the
// language's comment delimiters and quote rules rather than blocking typing.
pub(in crate::workbench) fn parse(language: &str, text: &str) -> Option<Tree> {
    let config = LanguageRegistry::singleton().language(crate::document::grammar(language))?;
    let mut parser = Parser::new();
    parser.set_language(&config.language?).ok()?;
    let start = Instant::now();
    let mut budget = |_: &ParseState| {
        if start.elapsed() < Duration::from_millis(20) {
            ControlFlow::Continue(())
        } else {
            ControlFlow::Break(())
        }
    };
    parser.parse_with_options(
        &mut |offset, _| &text.as_bytes()[offset..],
        None,
        Some(ParseOptions::new().progress_callback(&mut budget)),
    )
}

/// Text that is not code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Literal {
    Comment,
    String,
    Pattern,
}

impl Literal {
    /// The name in a language configuration.
    pub(in crate::workbench) fn name(self) -> &'static str {
        match self {
            Self::Comment => "comment",
            Self::String => "string",
            Self::Pattern => "regex",
        }
    }
}

pub(in crate::workbench) fn in_literal(
    tree: &Tree,
    span: &Range<usize>,
    literal_comment: bool,
) -> bool {
    match literal(tree, span) {
        Some(Literal::Comment) => !literal_comment,
        kind => kind.is_some(),
    }
}

pub(in crate::workbench) fn literal(tree: &Tree, span: &Range<usize>) -> Option<Literal> {
    let mut node = tree
        .root_node()
        .descendant_for_byte_range(span.start, span.end);
    while let Some(current) = node {
        if current.is_named() {
            let kind = current.kind();
            if matches!(
                kind,
                "interpolation" | "template_substitution" | "substitution"
            ) {
                return None;
            }
            if kind.contains("comment") {
                return Some(Literal::Comment);
            }
            if kind.contains("string") || matches!(kind, "char_literal" | "character_literal") {
                return Some(Literal::String);
            }
            if matches!(kind, "regex" | "regex_pattern") {
                return Some(Literal::Pattern);
            }
        }
        node = current.parent();
    }
    None
}

#[derive(Default)]
struct Kind {
    opens: u64,
    closes: u64,
}

struct Tokens {
    pattern: regex::Regex,
    kinds: BTreeMap<String, Kind>,
    explicit_comment: Option<[String; 2]>,
}

impl Tokens {
    fn new(
        pairs: &[[String; 2]],
        comments: Option<&host::CommentSyntax>,
        fallback: bool,
    ) -> Option<Self> {
        // The same delimiter can close several kinds of pair. Each bit
        // represents a configured pair, e.g. JS braces and interpolation.
        let mut kinds = BTreeMap::<String, Kind>::new();
        for (index, [open, close]) in pairs.iter().enumerate() {
            kinds.entry(open.to_lowercase()).or_default().opens |= 1 << index;
            kinds.entry(close.to_lowercase()).or_default().closes |= 1 << index;
        }
        let explicit_comment = comments
            .and_then(|s| s.block.as_ref())
            .filter(|pair| pairs.contains(pair))
            .cloned();
        let mut tokens = kinds.keys().collect::<Vec<_>>();
        tokens.sort_by_key(|token| std::cmp::Reverse(token.len()));
        let mut patterns = Vec::new();
        if fallback {
            if let Some([open, close]) = comments.and_then(|c| c.block.as_ref())
                && explicit_comment.is_none()
            {
                patterns.push(format!(
                    r"{}(?s:.*?)(?:{}|\z)",
                    regex::escape(open),
                    regex::escape(close)
                ));
            }
            if let Some(line) = comments.and_then(|c| c.line.as_ref()) {
                patterns.push(format!(r"{}[^\n]*", regex::escape(line)));
            }
            for quote in ['"', '\'', '`'] {
                if !kinds.contains_key(&quote.to_string()) {
                    patterns.push(format!(r"{quote}(?:[^\\{quote}\n]|\\.)*{quote}"));
                }
            }
        }
        for token in tokens {
            let escaped = regex::escape(token);
            patterns.push(if token.chars().all(|c| c.is_alphanumeric() || c == '_') {
                format!(r"(?i:\b{escaped}\b)")
            } else if token.chars().any(char::is_alphabetic) {
                format!("(?i:{escaped})")
            } else {
                escaped
            });
        }
        Some(Self {
            pattern: regex::Regex::new(&patterns.join("|")).ok()?,
            kinds,
            explicit_comment,
        })
    }
}

#[derive(Clone)]
struct Pair {
    open: Range<usize>,
    close: Range<usize>,
}

#[derive(Default)]
struct Cursor {
    at: usize,
    index: usize,
    direct: Option<(usize, Pair)>,
    enclosing: Option<Pair>,
    next: Option<usize>,
    next_pair: Option<Pair>,
}

impl Cursor {
    fn pair(&self) -> Option<&Pair> {
        self.direct
            .as_ref()
            .map(|(_, p)| p)
            .or(self.enclosing.as_ref())
    }
}

struct Opening {
    span: Range<usize>,
    kinds: u64,
    ancestors: u64,
    preceding: Range<usize>,
}

fn scan(text: &str, tokens: &Tokens, tree: Option<&Tree>, cursors: &mut [Cursor]) -> Option<()> {
    let mut stack = Vec::<Opening>::new();
    let mut active = 0u64;
    let mut seen = 0;
    let mut waiting = Vec::<usize>::new();
    for found in tokens.pattern.find_iter(text) {
        let token = found.as_str();
        let Some(kind) = tokens
            .kinds
            .get(token)
            .or_else(|| tokens.kinds.get(&token.to_lowercase()))
        else {
            continue;
        };
        let span = found.range();
        let literal_comment = tokens
            .explicit_comment
            .as_ref()
            .is_some_and(|pair| pair[0] == token || pair[1] == token);
        if tree.is_some_and(|tree| in_literal(tree, &span, literal_comment)) {
            continue;
        }
        let from = seen;
        while seen < cursors.len() && cursors[seen].at <= span.start {
            cursors[seen].next = Some(span.start);
            waiting.push(seen);
            seen += 1;
        }
        if kind.closes & active != 0 {
            // Skip malformed inner openings when an outer pair still closes.
            let open = loop {
                let item = stack.pop()?;
                if item.kinds & kind.closes != 0 {
                    break item;
                }
            };
            active = open.ancestors;
            let pair = Pair {
                open: open.span,
                close: span,
            };
            for i in open.preceding {
                cursors[i].next_pair = Some(pair.clone());
            }
            // Each cursor visits the waiting list once. The first closing
            // pair around it is its innermost complete enclosing pair.
            while let Some(&i) = waiting.last()
                && cursors[i].at > pair.open.start
            {
                cursors[i].enclosing = Some(pair.clone());
                waiting.pop();
            }
            for edge in [&pair.open, &pair.close] {
                let first = cursors.partition_point(|p| p.at < edge.start);
                for c in cursors[first..].iter_mut().take_while(|p| p.at <= edge.end) {
                    // Between adjacent brackets, the token on the right wins.
                    if c.direct.as_ref().is_none_or(|(at, _)| *at < edge.start) {
                        c.direct = Some((edge.start, pair.clone()));
                    }
                }
            }
        } else if kind.opens != 0 {
            if stack.len() >= 65_536 {
                return None;
            }
            stack.push(Opening {
                span,
                kinds: kind.opens,
                ancestors: active,
                preceding: from..seen,
            });
            active |= kind.opens;
        }
    }
    Some(())
}

#[cfg(test)]
mod tests;
