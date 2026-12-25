use super::*;
use gpui::{HighlightStyle, StyledText};
use lsp_types::{Documentation, ParameterLabel};
use std::ops::Range;

// Explicit spans in VS Code count UTF-16 units. GPUI's StyledText uses bytes.
fn parameter_span(label: &str, parameter: &ParameterLabel) -> Option<Range<usize>> {
    match parameter {
        ParameterLabel::LabelOffsets([start, end]) if start < end => {
            let mut chars = label.chars();
            let (mut byte, mut units) = (0, 0);
            let mut offset = |target| {
                while units < target {
                    let ch = chars.next()?;
                    byte += ch.len_utf8();
                    units += ch.len_utf16() as u32;
                }
                (units == target).then_some(byte)
            };
            Some(offset(*start)?..offset(*end)?)
        }
        ParameterLabel::Simple(name) if !name.is_empty() => {
            let word = |c: char| c.is_alphanumeric() || c == '_';
            label.match_indices(name).find_map(|(start, part)| {
                let end = start + part.len();
                (!label[..start].ends_with(word) && !label[end..].starts_with(word))
                    .then_some(start..end)
            })
        }
        _ => None,
    }
}

// Parameter documentation is inert. Render inline formatting but never load
// images, follow command links, or turn extension HTML into a webview.
#[derive(Default)]
struct HintText {
    text: String,
    runs: Vec<(Range<usize>, HighlightStyle)>,
}

impl HintText {
    fn push(
        &mut self,
        node: &markdown::mdast::Node,
        mut style: HighlightStyle,
        code_background: u32,
    ) {
        use markdown::mdast::Node;
        match node {
            Node::Strong(_) | Node::Heading(_) => style.font_weight = Some(FontWeight::BOLD),
            Node::Emphasis(_) => style.font_style = Some(gpui::FontStyle::Italic),
            Node::InlineCode(_) | Node::Code(_) => {
                style.background_color = Some(rgb(code_background).into())
            }
            Node::Html(_) => return,
            _ => {}
        }
        if let Some(children) = node.children() {
            for (i, child) in children.iter().enumerate() {
                if i > 0
                    && matches!(
                        node,
                        Node::Root(_) | Node::List(_) | Node::ListItem(_) | Node::Blockquote(_)
                    )
                {
                    self.text.push('\n');
                }
                self.push(child, style, code_background);
            }
            return;
        }
        let start = self.text.len();
        match node {
            Node::Image(image) => self.text.push_str(&image.alt),
            Node::Break(_) => self.text.push('\n'),
            _ => self.text.push_str(&node.to_string()),
        }
        if start < self.text.len() && style != HighlightStyle::default() {
            self.runs.push((start..self.text.len(), style));
        }
    }
}

fn documentation(doc: &Documentation, colors: theme::Palette) -> StyledText {
    let content = match doc {
        Documentation::String(s) => return StyledText::new(s.clone()),
        Documentation::MarkupContent(content) => content,
    };
    inert_markdown(&content.value, colors)
}

pub(super) fn inert_markdown(source: &str, colors: theme::Palette) -> StyledText {
    let Ok(root) = markdown::to_mdast(source, &Default::default()) else {
        return StyledText::new(source.to_owned());
    };
    let mut rendered = HintText::default();
    rendered.push(&root, HighlightStyle::default(), colors.hover);
    StyledText::new(rendered.text).with_highlights(rendered.runs)
}

/// The parameter that comes next, with what is known about it.
pub(in crate::workbench) fn spoken(hint: &signatures::Hint) -> Option<String> {
    let signature = &hint.help.signatures[hint.index];
    let active = signature.active_parameter.or(hint.help.active_parameter);
    let parameters = signature.parameters.as_deref()?;
    let parameter = parameters.get(active.unwrap_or(0) as usize)?;
    let label = match &parameter.label {
        ParameterLabel::Simple(name) => name,
        ParameterLabel::LabelOffsets(_) => {
            &signature.label[parameter_span(&signature.label, &parameter.label)?]
        }
    };
    let text = |doc: &Option<Documentation>| match doc {
        Some(Documentation::String(text)) => text.clone(),
        Some(Documentation::MarkupContent(content)) => content.value.clone(),
        None => String::new(),
    };
    let (own, all) = (
        text(&parameter.documentation),
        text(&signature.documentation),
    );
    Some(super::roles::words([label, own.trim(), all.trim(), "hint"]))
}

impl Workbench {
    pub(super) fn parameter_hints(
        &self,
        hint: &signatures::Hint,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let colors = theme::palette(cx);
        let session = hint.session;
        let signature = &hint.help.signatures[hint.index];
        let count = hint.help.signatures.len();
        let index = signature
            .active_parameter
            .or(hint.help.active_parameter)
            .unwrap_or(0) as usize;
        let active = signature
            .parameters
            .as_deref()
            .and_then(|params| params.get(index));
        let mut code = StyledText::new(signature.label.clone());
        if let Some(range) = active.and_then(|p| parameter_span(&signature.label, &p.label)) {
            code = code.with_highlights([(
                range,
                HighlightStyle {
                    color: Some(rgb(colors.link).into()),
                    font_weight: Some(FontWeight::BOLD),
                    ..Default::default()
                },
            )]);
        }
        let navigation = |forward: bool, cx: &mut Context<Self>| {
            let (id, title, ch) = if forward {
                ("next-signature", "Next overload", '\u{eab4}')
            } else {
                ("prev-signature", "Previous overload", '\u{eab7}')
            };
            tool_button(id, title, cx)
                .when_some(icons::codicon(ch), |b, glyph| {
                    b.child(icon(&glyph, 15., colors.text))
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |app, _, window, cx| {
                        window.prevent_default();
                        cx.stop_propagation();
                        if app
                            .signatures
                            .visible
                            .as_ref()
                            .is_some_and(|h| h.session == session)
                        {
                            app.cycle_signature(forward, cx);
                        }
                    }),
                )
        };
        let docs = [
            active.and_then(|p| p.documentation.as_ref()),
            signature.documentation.as_ref(),
        ];
        let has_docs = docs.iter().any(|s| s.is_some());
        let header = row()
            .w_full()
            .flex_shrink_0()
            .px(px(8.))
            .py(px(5.))
            .gap(px(6.))
            .when(count > 1, |header| {
                header.child(
                    row()
                        .flex_shrink_0()
                        .text_color(rgb(colors.dim))
                        .text_size(px(12.))
                        .child(navigation(false, cx))
                        .child(format!("{}/{}", hint.index + 1, count))
                        .child(navigation(true, cx)),
                )
            })
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .font_family(fonts::mono(cx))
                    .child(code),
            );
        col()
            .id(("parameter-hints", session))
            .occlude()
            .overflow_y_scroll()
            .border_1()
            .border_color(rgb(theme::color(
                cx,
                "editorHoverWidget.border",
                colors.picker,
                colors.input_border,
            )))
            .rounded(px(4.))
            .bg(rgb(theme::color(
                cx,
                "editorHoverWidget.background",
                colors.editor,
                colors.picker,
            )))
            .raised(colors)
            .text_color(rgb(theme::color(
                cx,
                "editorHoverWidget.foreground",
                colors.picker,
                colors.text,
            )))
            .text_size(px(13.))
            .line_height(px(19.))
            .child(header)
            .when(has_docs, |card| {
                card.child(
                    col()
                        .flex_shrink_0()
                        .w_full()
                        .border_t_1()
                        .border_color(rgb(colors.border))
                        .px(px(10.))
                        .py(px(7.))
                        .gap(px(4.))
                        .children(
                            docs.into_iter()
                                .flatten()
                                .map(|doc| div().child(documentation(doc, colors))),
                        ),
                )
            })
            .on_mouse_down(MouseButton::Left, |_, w, cx| {
                w.prevent_default();
                cx.stop_propagation();
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_offsets_do_not_split_surrogates() {
        let label = "pair(😀left, right)";
        let range = parameter_span(label, &ParameterLabel::LabelOffsets([13, 18])).unwrap();
        assert_eq!(&label[range], "right");
        for span in [[6, 8], [5, 6], [13, 12], [18, 20]] {
            assert!(parameter_span(label, &ParameterLabel::LabelOffsets(span)).is_none());
        }
    }

    #[test]
    fn documentation_renders_inert_markup_and_literal_code() {
        let root = markdown::to_mdast(
            "A **pair** of `<x>`\n\n[Help](command:run) ![demo](https://example.invalid/a.png)",
            &Default::default(),
        )
        .unwrap();
        let mut rendered = HintText::default();
        rendered.push(&root, HighlightStyle::default(), 0);
        assert_eq!(rendered.text, "A pair of <x>\nHelp demo");
        assert_eq!(rendered.runs.len(), 2);
    }

    #[test]
    fn a_screen_reader_hears_the_parameter_that_comes_next() {
        let hint = |parameter: u32| signatures::Hint {
            session: 1,
            index: 0,
            help: serde_json::from_value(json!({
                "activeParameter": parameter,
                "signatures": [{
                    "label": "size(width, height)",
                    "documentation": "Changes the size.",
                    "parameters": [
                        {"label": "width", "documentation": "In pixels"},
                        {"label": [12, 18]},
                    ],
                }],
            }))
            .unwrap(),
        };
        let words = |parameter| spoken(&hint(parameter));
        assert_eq!(
            words(0).as_deref(),
            Some("width, In pixels, Changes the size., hint")
        );
        assert_eq!(words(1).as_deref(), Some("height, Changes the size., hint"));
        assert_eq!(words(2), None);
    }

    #[test]
    fn string_labels_match_whole_words() {
        let label = "textAt(text_id, text)";
        assert_eq!(
            parameter_span(label, &ParameterLabel::Simple("text".into())),
            Some(16..20)
        );
        assert!(parameter_span(label, &ParameterLabel::Simple("id".into())).is_none());
    }
}
