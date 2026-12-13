//! Use the active GPUI syntax styles for extension queries. Keep the entire
//! parse, capture conversion and DTO creation off the window thread.
use super::*;
use gpui::{App, FontStyle, FontWeight, HighlightStyle};
use gpui_kit::component::ActiveTheme;
use std::hash::{DefaultHasher, Hash, Hasher};

fn font_style(style: &HighlightStyle) -> u8 {
    let italic = matches!(
        style.font_style,
        Some(FontStyle::Italic | FontStyle::Oblique)
    );
    let bold = style.font_weight.is_some_and(|w| w.0 >= FontWeight::BOLD.0);
    u8::from(italic)
        | u8::from(bold) << 1
        | u8::from(style.underline.is_some()) << 2
        | u8::from(style.strikethrough.is_some()) << 3
}

fn styled_tokens(
    tokens: Vec<(usize, String)>,
    resolve: impl Fn(&str) -> Option<HighlightStyle>,
) -> Value {
    // Code OSS reserves color zero for an unstyled run. Reuse one palette
    // entry for all captures with the same foreground regardless of style.
    let mut colors = vec![String::new()];
    let mut indices = BTreeMap::new();
    let mut styles = BTreeMap::new();
    let mut result = Vec::with_capacity(tokens.len());
    for (length, name) in tokens {
        let (foreground, flags) = *styles.entry(name).or_insert_with_key(|name| {
            let Some(style) = resolve(name) else {
                return (0, 0);
            };
            let index = style
                .color
                .map(|color| {
                    let rgba = u32::from(color.to_rgb());
                    *indices.entry(rgba).or_insert_with(|| {
                        if colors.len() >= 1024 {
                            return 0;
                        }
                        colors.push(format!("#{rgba:08x}"));
                        colors.len() - 1
                    })
                })
                .unwrap_or(0);
            (index, font_style(&style))
        });
        result.push(json!({"length":length,"foreground":foreground,"fontStyle":flags}));
    }
    json!({"tokens":result,"colorMap":colors})
}

// The host returns TextMate roles in UTF-16 units. Only accept a complete
// partition, so a broken run never shifts the style of the rest of the file.
fn valid_runs(source: &str, runs: &[(usize, String)]) -> bool {
    if source.len() > 2 * 1024 * 1024 || runs.len() > 50_000 {
        return false;
    }
    let mut chars = source.chars();
    for (len, name) in runs {
        if *len == 0 || name.len() > 128 {
            return false;
        }
        let mut left = *len;
        while left > 0 {
            let Some(next) = chars.next().and_then(|ch| left.checked_sub(ch.len_utf16())) else {
                return false;
            };
            left = next;
        }
    }
    chars.next().is_none()
}

impl Workbench {
    pub(super) fn send_color_theme(&self, cx: &App) {
        let active = cx.global::<theme::Active>();
        let mut hash = DefaultHasher::new();
        cx.theme().highlight_theme.style.syntax.hash(&mut hash);
        let revision = format!("{:016x}", hash.finish());
        self.send(json!({"type":"colorTheme","id":active.id,"kind":active.kind,"syntaxRevision":revision}));
    }

    pub(super) fn syntax_tokens(
        &self,
        request_id: u64,
        language: String,
        source: String,
        position: Option<Pos>,
        runs: Option<Vec<(usize, String)>>,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        let theme = cx.theme().highlight_theme.clone();
        cx.background_spawn(async move {
            let value = if let Some(pos) = position {
                syntax_tokens::at_position(&language, &source, pos)
            } else {
                runs.filter(|runs| valid_runs(&source, runs))
                    .or_else(|| syntax_tokens::full(&language, &source))
                    .map(|runs| styled_tokens(runs, |name| theme.style.syntax.style(name)))
            };
            // Only the host that initiated the request can consume its id.
            let _ = sender
                .send(json!({"type":"result","requestId":request_id,"ok":true,"value":value}));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn textmate_runs_preserve_utf16_boundaries_and_complete_coverage() {
        let run = |n| (n, String::from("string"));
        assert!(valid_runs("a😀\r\n", &[run(1), run(2), run(2)]));
        for lengths in [[2, 3], [1, 3], [1, 5], [0, 5], [5, usize::MAX]] {
            assert!(!valid_runs("a😀\r\n", &lengths.map(run)));
        }
    }
    #[test]
    fn shared_palette_different_styles_and_plain_newline() {
        let result = styled_tokens(
            vec![(1, "a".into()), (2, "b".into()), (1, "".into())],
            |name| {
                if name.is_empty() {
                    return None;
                }
                Some(HighlightStyle {
                    color: Some(gpui::rgb(0xff0000).into()),
                    font_weight: (name == "a").then_some(FontWeight::BOLD),
                    font_style: Some(FontStyle::Italic),
                    ..Default::default()
                })
            },
        );
        assert_eq!(
            result,
            json!({"colorMap":["","#ff0000ff"],"tokens":[
                {"length":1,"foreground":1,"fontStyle":3},
                {"length":2,"foreground":1,"fontStyle":1},
                {"length":1,"foreground":0,"fontStyle":0}
            ]})
        );
    }
}
