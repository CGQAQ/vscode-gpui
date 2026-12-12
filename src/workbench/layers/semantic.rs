use super::*;
use gpui_kit::component::input::DocumentRangeSemanticTokensProvider;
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

// Input deltas count UTF-16 code units, GPUI counts Unicode scalar values.
// Decode relative to the last input and encode relative to the last *emitted*
// token, so dropping a custom type never shifts the rest of a line.
fn translate(text: &Rope, legend: &[String], data: &[u32]) -> SemanticTokens {
    let types: Vec<_> = legend.iter().map(|name| role(name)).collect();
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
        let Some(&Some(token_type)) = types.get(kind as usize) else {
            continue;
        };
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
        let range = Some((Pos::at(text, range.start), Pos::at(text, range.end)));
        let Some(rx) = self.query(|l| &mut l.tokens, range, cx) else {
            return Task::ready(Ok(SemanticTokens::default()));
        };
        let text = text.clone();
        cx.background_executor().spawn(async move {
            let (legend, data) = rx.recv().await.unwrap_or_default();
            Ok(translate(&text, &legend, &data))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
