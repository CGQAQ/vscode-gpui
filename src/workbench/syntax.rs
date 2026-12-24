//! Use the active GPUI syntax styles for extension queries. Keep the entire
//! parse, capture conversion and DTO creation off the window thread.
use super::*;
use gpui::{
    App, FontStyle, FontWeight, HighlightStyle, StrikethroughStyle, UnderlineStyle, px, rgba,
};
use gpui_kit::component::ActiveTheme;
use std::hash::{DefaultHasher, Hash, Hasher};

// TextMate styles are resolved in the grammar worker. A font-only rule can
// keep its native role color. Both the editor and syntax API use this decoder.
fn textmate_attributes(
    name: &str,
    resolve: impl FnOnce(&str) -> Option<HighlightStyle>,
) -> Option<(Option<u32>, u8)> {
    let (bits, value) = name.strip_prefix("@tm/")?.split_once('/')?;
    if bits.len() != 1 {
        return None;
    }
    let flags = u8::from_str_radix(bits, 16).ok()?;
    let color = if value.starts_with('#') {
        Some(theme::rgba(value)?)
    } else if value.is_empty() {
        None
    } else {
        // Text without a color of its own only has a font.
        let style = resolve(value).or_else(|| (value == "text").then(HighlightStyle::default));
        style?.color.map(|c| u32::from(c.to_rgb()))
    };
    Some((color, flags))
}

pub(super) fn textmate_style(
    name: &str,
    resolve: impl FnOnce(&str) -> Option<HighlightStyle>,
) -> Option<HighlightStyle> {
    let (foreground, flags) = textmate_attributes(name, resolve)?;
    let color = foreground.map(|value| rgba(value).into());
    Some(HighlightStyle {
        color,
        font_style: (flags & 1 != 0).then_some(FontStyle::Italic),
        font_weight: (flags & 2 != 0).then_some(FontWeight::BOLD),
        underline: (flags & 4 != 0).then_some(UnderlineStyle {
            thickness: px(1.),
            color,
            wavy: false,
        }),
        strikethrough: (flags & 8 != 0).then_some(StrikethroughStyle {
            thickness: px(1.),
            color,
        }),
        ..Default::default()
    })
}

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
            // Keep the raw rule's RGBA bytes in the public palette. A round
            // trip through GPUI's HSLA can truncate a channel by one.
            let Some((color, flags)) = textmate_attributes(name, &resolve).or_else(|| {
                let style = resolve(name)?;
                Some((
                    style.color.map(|c| u32::from(c.to_rgb())),
                    font_style(&style),
                ))
            }) else {
                return (0, 0);
            };
            let index = color
                .map(|rgba| {
                    *indices.entry(rgba).or_insert_with(|| {
                        if colors.len() >= 1024 {
                            return 0;
                        }
                        colors.push(format!("#{rgba:08x}"));
                        colors.len() - 1
                    })
                })
                .unwrap_or(0);
            (index, flags)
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

/// Throws the colors of a text away and starts anew.
pub(super) const AGAIN: &str = "editor.action.forceRetokenize";

impl Workbench {
    pub(super) fn color_again(&self, cx: &mut Context<Self>) {
        let Some(doc) = self.tabs.get(self.active).and_then(Tab::text) else {
            return;
        };
        let grammar = doc.highlighter().to_owned();
        doc.editor.update(cx, |state, cx| {
            state.set_highlighter(grammar, cx);
            state.refresh(cx);
        });
    }

    pub(super) fn send_color_theme(&self, cx: &App) {
        let active = cx.global::<theme::Active>();
        let mut hash = DefaultHasher::new();
        cx.theme().highlight_theme.style.syntax.hash(&mut hash);
        let revision = format!("{:016x}", hash.finish());
        self.send(json!({"type":"colorTheme","id":active.id,"kind":active.kind,"syntaxRevision":revision}));
    }

    pub(super) fn token_kinds(
        &self,
        request_id: u64,
        language: String,
        source: String,
        places: Vec<Pos>,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = &self.host else { return };
        let sender = host.sender.clone();
        cx.background_spawn(async move {
            let value = syntax_tokens::kinds(&language, &source, &places);
            let _ = sender
                .send(json!({"type":"result","requestId":request_id,"ok":true,"value":value}));
        })
        .detach();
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
    fn textmate_api_retains_nested_foregrounds_and_explicit_font_resets() {
        let result = styled_tokens(
            vec![
                (2, "@tm/f/#22AA66".into()),
                (3, "@tm/0/#22AA66".into()),
                (1, "@tm/1/string".into()),
                (1, "@tm/2/text".into()),
                (1, "@tm/0/text".into()),
            ],
            |name| {
                (name == "string").then(|| HighlightStyle {
                    color: Some(rgba(0xfefefe80).into()),
                    ..Default::default()
                })
            },
        );
        assert_eq!(result["colorMap"], json!(["", "#22aa66ff", "#fefefe80"]));
        assert_eq!(
            result["tokens"],
            json!([
                {"length":2,"foreground":1,"fontStyle":15},
                {"length":3,"foreground":1,"fontStyle":0},
                {"length":1,"foreground":2,"fontStyle":1},
                {"length":1,"foreground":0,"fontStyle":2},
                {"length":1,"foreground":0,"fontStyle":0}
            ])
        );
        for invalid in ["@tm/10/#fff", "@tm/z/string", "@tm/1/#aabbzz", "keyword"] {
            assert!(textmate_style(invalid, |_| None).is_none());
        }
    }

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
