use super::*;
use gpui::HighlightStyle;
use gpui_kit::component::input::DocumentRangeSemanticTokensProvider;
use gpui_kit::component::{
    ActiveTheme,
    highlighter::{HighlightTheme, LanguageRegistry},
    input::TextDecoration,
};
use lsp_types::{SemanticToken, SemanticTokenType, SemanticTokens, SemanticTokensLegend};

// GPUI takes its legend before it starts the asynchronous query. Map each
// extension's legend to the same theme roles used by our syntax highlighter.
const ROLES: &[&str] = &[
    "keyword", "string", "number", "function", "type", "comment", "variable", "property",
    "constant",
];

fn role(name: &str) -> Option<u32> {
    let name = match name.split('.').next()? {
        "class" | "interface" | "enum" | "struct" | "typeParameter" | "namespace" => "type",
        "method" | "macro" | "decorator" => "function",
        "event" => "property",
        "parameter" | "label" => "variable",
        "enumMember" => "constant",
        "operator" | "modifier" => "keyword",
        "regexp" => "string",
        other => other,
    };
    ROLES.iter().position(|&r| r == name).map(|i| i as u32)
}

/// What the theme says about a name. The host calls it `text` where no rule
/// fits, to hide the colors of a parser.
fn style_of(theme: &HighlightTheme, name: &str) -> Option<HighlightStyle> {
    if name == "text" {
        return Some(HighlightStyle {
            color: theme.style.editor_foreground,
            ..Default::default()
        });
    }
    theme.style.syntax.style(name)
}

/// How the text of a token looks that has this color name.
pub fn named_style(
    name: &str,
    resolve: impl Fn(&str) -> Option<gpui::HighlightStyle>,
) -> Option<gpui::HighlightStyle> {
    syntax::textmate_style(name, &resolve).or_else(|| resolve(ROLES[role(name)? as usize]))
}

// Input deltas count UTF-16 code units, GPUI counts Unicode scalar values.
// Decode relative to the last input and encode relative to the last *emitted*
// token, so dropping a custom type never shifts the rest of a line.
fn translate_with(
    text: &Rope,
    data: &[u32],
    mut classify: impl FnMut(usize, Position, Position) -> Option<u32>,
) -> SemanticTokens {
    let mut tokens = SemanticTokens::default();
    let mut previous = Position::default();
    let mut input = Position::default();
    for &[rows, columns, length, kind, flags] in data.as_chunks::<5>().0 {
        let Some(row) = input.line.checked_add(rows) else {
            break;
        };
        let base = if rows == 0 { input.character } else { 0 };
        let Some(column) = base.checked_add(columns) else {
            break;
        };
        input = Position::new(row, column);
        let Some(end) = column.checked_add(length) else {
            continue;
        };
        let (Some(start), Some(end)) = (
            render_position(text, input),
            render_position(text, Position::new(row, end)),
        ) else {
            continue;
        };
        if start >= end {
            continue;
        }
        let Some(token_type) = classify(kind as usize, start, end) else {
            continue;
        };
        tokens.data.push(SemanticToken {
            delta_line: row - previous.line,
            delta_start: if row == previous.line {
                start.character - previous.character
            } else {
                start.character
            },
            length: end.character - start.character,
            token_type,
            token_modifiers_bitset: flags,
        });
        previous = start;
    }
    tokens
}

/// The semantic tokens of a text that no editor paints. They stay the same when
/// the colors change.
#[derive(Clone, Default)]
pub(in crate::workbench) struct Spans {
    names: Vec<String>,
    /// The places in their order, each with the number of its name.
    list: Vec<(Range<usize>, usize)>,
}

impl Spans {
    /// Ask about all of a text. The answer is empty if another question or a
    /// change came between.
    pub(in crate::workbench) fn ask(
        owner: &WeakEntity<Workbench>,
        editor: &Entity<EditorState>,
        cx: &mut App,
    ) -> Option<Task<Option<Self>>> {
        let text = editor.read(cx).text().clone();
        let range = Some((Pos::default(), Pos::at(&text, text.len())));
        let id = editor.entity_id();
        let rx = query(owner, id, |layers| &mut layers.tokens, range, cx)?;
        Some(cx.background_executor().spawn(async move {
            let (names, data) = rx.recv().await.ok()?;
            Some(Self::read(&text, names, &data))
        }))
    }

    /// The same question for a copy of the text. What the editor asks for its
    /// own colors goes on.
    pub(in crate::workbench) fn ask_apart(
        app: &mut Workbench,
        editor: &Entity<EditorState>,
        cx: &App,
    ) -> Option<Task<Option<Self>>> {
        let doc = app.text_behind(editor.entity_id());
        if doc.is_some_and(|doc| doc.large) {
            return None;
        }
        let text = editor.read(cx).text().clone();
        let range = Some((Pos::default(), Pos::at(&text, text.len())));
        let rx = app.ask_layer(editor.entity_id(), |layers| &mut layers.tokens, range, true)?;
        Some(cx.background_executor().spawn(async move {
            let (names, data) = rx.recv().await.ok()?;
            Some(Self::read(&text, names, &data))
        }))
    }

    fn read(text: &Rope, names: Vec<String>, data: &[u32]) -> Self {
        let mut list = Vec::new();
        translate_with(text, data, |name, start, end| {
            let range = text.position_to_offset(&start)..text.position_to_offset(&end);
            list.push((range, name));
            None
        });
        Self { names, list }
    }

    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The names that a grammar has for the parts of some lines, with their
    /// lengths in UTF-16.
    pub(in crate::workbench) fn of_lines(
        text: &Rope,
        first: usize,
        lines: &[Vec<(usize, String)>],
    ) -> Self {
        let mut spans = Self::default();
        for (row, runs) in (first..text.lines_len()).zip(lines) {
            let mut character = 0;
            for (length, name) in runs {
                let at = |character| {
                    Pos {
                        line: row,
                        character,
                    }
                    .byte(text)
                };
                let range = at(character)..at(character + length);
                character += length;
                if range.is_empty() || name.is_empty() {
                    continue;
                }
                let known = spans.names.iter().position(|known| known == name);
                let number = known.unwrap_or_else(|| {
                    spans.names.push(name.clone());
                    spans.names.len() - 1
                });
                spans.list.push((range, number));
            }
        }
        spans
    }

    /// What the theme says about the tokens in a part of the text.
    pub(in crate::workbench) fn styles(
        &self,
        part: &Range<usize>,
        theme: &HighlightTheme,
    ) -> impl Iterator<Item = (Range<usize>, HighlightStyle)> {
        let resolve = |name: &str| style_of(theme, name);
        let first = self
            .list
            .partition_point(|(range, _)| range.end <= part.start);
        let rest = self.list[first..].iter();
        rest.take_while(|(range, _)| range.start < part.end)
            .filter_map(move |(range, name)| {
                let name = self.names.get(*name)?;
                let style = syntax::textmate_style(name, resolve)
                    .or_else(|| resolve(ROLES[role(name)? as usize]))?;
                Some((range.clone(), style))
            })
    }
}

impl DocumentRangeSemanticTokensProvider for Provider {
    fn legend(&self) -> SemanticTokensLegend {
        SemanticTokensLegend {
            token_types: ROLES
                .iter()
                .map(|name| SemanticTokenType::new(name))
                .collect(),
            token_modifiers: Vec::new(),
        }
    }

    fn semantic_tokens(
        &self,
        text: &Rope,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<SemanticTokens>> {
        let owner = &self.owner;
        let part = owner.update(cx, |app, cx| app.part_to_color(self.editor, cx));
        let range = part.ok().flatten().unwrap_or(range);
        let range = Some((Pos::at(text, range.start), Pos::at(text, range.end)));
        let is_large = self.owner.upgrade().is_some_and(|owner| {
            let doc = owner.read(cx).text_behind(self.editor);
            doc.is_some_and(|doc| doc.large)
        });
        let asked = (!is_large).then(|| self.query(|l| &mut l.tokens, range, cx));
        let Some(rx) = asked.flatten() else {
            self.syntax.clear(cx);
            return Task::ready(Ok(SemanticTokens::default()));
        };
        // GPUI 0.13 skips its semantic pass when the editor has no parser.
        // Languages without a parser need decorations for role colors too.
        let native_parser = self.owner.upgrade().is_some_and(|owner| {
            owner
                .read(cx)
                .text_behind(self.editor)
                .and_then(|doc| {
                    LanguageRegistry::singleton().language(document::grammar(doc.language()))
                })
                .is_some_and(|grammar| grammar.language.is_some())
        });
        let text = text.clone();
        let syntax = self.syntax.clone();
        let theme = cx.theme().highlight_theme.clone();
        let worker = cx.background_executor().spawn(async move {
            // Without an answer everything stays as it is.
            let (legend, data) = rx.recv().await?;
            // GPUI's fixed semantic legend has no slot for arbitrary theme
            // colors. Only those resolved spans use the decoration layer in
            // native languages. The host has already split them around
            // higher-priority semantic tokens.
            let resolve = |name: &str| style_of(&theme, name);
            let styles: Vec<_> = legend
                .iter()
                .map(|name| {
                    let role = role(name);
                    let style = syntax::textmate_style(name, resolve).or_else(|| {
                        if native_parser {
                            None
                        } else {
                            resolve(ROLES[role? as usize])
                        }
                    });
                    (role, style)
                })
                .collect();
            let mut marks = Vec::new();
            let tokens = translate_with(&text, &data, |index, start, end| {
                let &(role, style) = styles.get(index)?;
                if let Some(style) = style {
                    let range = text.position_to_offset(&start)..text.position_to_offset(&end);
                    marks.push(TextDecoration::new(range, style));
                    None
                } else {
                    role
                }
            });
            anyhow::Ok((tokens, marks))
        });
        cx.spawn(async move |cx| {
            let (tokens, marks) = worker.await?;
            cx.update(|cx| syntax.set(marks, cx));
            Ok(tokens)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn translate(text: &Rope, legend: &[String], data: &[u32]) -> SemanticTokens {
        translate_with(text, data, |i, _, _| role(legend.get(i)?))
    }

    #[test]
    fn custom_decorations_keep_the_next_semantic_delta_relative_to_the_previous_semantic_token() {
        let text = Rope::from("fn😀x");
        let mut decorations = Vec::new();
        let tokens = translate_with(
            &text,
            &[0, 0, 2, 0, 0, 0, 2, 2, 1, 0, 0, 2, 1, 2, 0],
            |i, a, b| {
                if i == 1 {
                    decorations.push(text.position_to_offset(&a)..text.position_to_offset(&b));
                    return None;
                }
                Some(i as u32)
            },
        );
        assert_eq!(decorations.len(), 1);
        assert_eq!(decorations[0], 2..6);
        assert_eq!(tokens.data.len(), 2);
        assert_eq!(tokens.data[1].delta_start, 3);
    }

    #[test]
    fn tokens_of_a_whole_text_are_found_by_their_place() {
        let text = Rope::from("a🐈bc\n猫d");
        let names = ["method", "custom"].map(str::to_string).to_vec();
        let data = [0, 0, 3, 0, 0, 0, 3, 1, 1, 0, 1, 1, 1, 0, 0];
        let spans = Spans::read(&text, names, &data);
        assert_eq!(spans.list, [(0..5, 0), (5..6, 1), (11..12, 0)]);
        let theme = HighlightTheme::default_dark();
        let places = |part: Range<usize>| -> Vec<_> {
            spans
                .styles(&part, &theme)
                .map(|(range, _)| range)
                .collect()
        };
        let one = |range: Range<usize>| Vec::from([range]);
        assert_eq!(places(0..7), one(0..5));
        assert_eq!(places(8..12), one(11..12));
        assert!(places(5..11).is_empty());
    }

    #[test]
    fn semantic_roles_and_utf16_deltas_survive_skipped_tokens() {
        let text = Rope::from("a🐈bc\n猫d");
        let names = ["parameter", "custom", "method"].map(str::to_string);
        let result = translate(
            &text,
            &names,
            &[0, 0, 3, 0, 1, 0, 3, 1, 1, 0, 0, 1, 1, 2, 0, 1, 1, 1, 2, 0],
        );
        let coords: Vec<_> = result
            .data
            .iter()
            .map(|t| {
                (
                    t.delta_line,
                    t.delta_start,
                    t.length,
                    ROLES[t.token_type as usize],
                    t.token_modifiers_bitset,
                )
            })
            .collect();
        assert_eq!(
            coords,
            [
                (0, 0, 2, "variable", 1),
                (0, 3, 1, "function", 0),
                (1, 1, 1, "function", 0)
            ]
        );
    }

    #[test]
    fn invalid_semantic_boundaries_do_not_shift_the_next_result() {
        let result = translate(
            &Rope::from("🐈abc"),
            &["class".into()],
            &[
                0,
                1,
                1,
                0,
                0,
                0,
                1,
                0,
                0,
                0,
                0,
                1,
                1,
                0,
                0,
                0,
                1,
                u32::MAX,
                0,
                0,
                0,
                u32::MAX,
                1,
                0,
                0,
            ],
        );
        assert_eq!(result.data.len(), 1);
        assert_eq!(result.data[0].delta_start, 2);
        assert_eq!(Some(result.data[0].token_type), role("type"));
    }
}
