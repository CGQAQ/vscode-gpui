//! Resolve extension colors against the current workbench at paint time.
use super::*;
use serde_json::Value;

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Color {
    Theme { id: String },
    Css(String),
}

#[derive(Debug, PartialEq)]
pub struct Style {
    pub foreground: u32,
    pub background: u32,
    pub hover: u32,
    pub hover_foreground: u32,
}

pub fn style(cx: &App, p: Palette, color: Option<&Color>, background: Option<&str>) -> Style {
    let colors = &cx.global::<WebTheme>().0["colors"];
    resolve(colors, p, color, background)
}

/// Items that stand out without being a warning.
pub fn prominent(cx: &App, p: Palette) -> Style {
    let colors = &cx.global::<WebTheme>().0["colors"];
    let named = |name: &str, surface| {
        let color = colors.get(format!("statusBarItem.{name}"))?.as_str()?;
        parse(color, surface)
    };
    let background =
        named("prominentBackground", p.status).unwrap_or_else(|| over(0x00000080, p.status));
    let foreground = named("prominentForeground", background).unwrap_or(p.status_text);
    let hover = (named("prominentHoverBackground", p.status))
        .or_else(|| named("hoverBackground", p.status))
        .unwrap_or(p.hover);
    let hover_foreground = (named("prominentHoverForeground", hover))
        .or_else(|| named("hoverForeground", hover))
        .unwrap_or(p.status_text);
    Style {
        foreground,
        background,
        hover,
        hover_foreground,
    }
}

fn resolve(colors: &Value, p: Palette, color: Option<&Color>, background: Option<&str>) -> Style {
    let named = |name: &str, surface| colors.get(name)?.as_str().and_then(|s| parse(s, surface));
    let normal_hover = named("statusBarItem.hoverBackground", p.status).unwrap_or(p.hover);
    // The API permits only these two background IDs. Both choose their own
    // matching foreground, regardless of the item's normal text color.
    let pair = match background {
        Some("statusBarItem.errorBackground") => Some(("error", 0xc72e0f)),
        Some("statusBarItem.warningBackground") => Some(("warning", 0x7a6400)),
        _ => None,
    };
    if let Some((kind, default)) = pair {
        let themed =
            |suffix: &str, surface| named(&format!("statusBarItem.{kind}{suffix}"), surface);
        let bg = themed("Background", p.status).unwrap_or(default);
        let hover = themed("HoverBackground", bg).unwrap_or_else(|| over(0xffffff20, bg));
        let text = themed("Foreground", bg).unwrap_or_else(|| foreground(0xffffff, bg));
        return Style {
            background: bg,
            foreground: text,
            hover,
            hover_foreground: themed("HoverForeground", hover).unwrap_or(text),
        };
    }
    let text = match color {
        Some(Color::Theme { id }) => named(id, p.status),
        Some(Color::Css(css)) if css.trim().starts_with('#') => parse(css.trim(), p.status),
        Some(Color::Css(css)) => css.parse::<svgtypes::Color>().ok().map(|c| {
            over(
                u32::from_be_bytes([c.red, c.green, c.blue, c.alpha]),
                p.status,
            )
        }),
        None => None,
    }
    .unwrap_or(p.status_text);
    Style {
        foreground: text,
        background: p.status,
        hover: normal_hover,
        hover_foreground: named("statusBarItem.hoverForeground", normal_hover).unwrap_or(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_css_and_theme_foregrounds_and_limits_status_backgrounds() {
        let p = builtins()[0].palette();
        let colors = json!({"custom.foreground":"#aad","statusBarItem.warningBackground":"#123456",
            "statusBarItem.warningForeground":"#abcdef","statusBarItem.warningHoverBackground":"#112233"});
        let named = Color::Theme {
            id: "custom.foreground".into(),
        };
        let plain = resolve(&colors, p, Some(&named), Some("custom.foreground"));
        assert_eq!(plain.foreground, 0xaaaadd);
        assert_eq!(plain.background, p.status);
        for (css, expected) in [
            ("lime", 0x00ff00),
            ("rgb(2,3,4)", 0x020304),
            ("#1234", over(0x11223344, p.status)),
            ("#ggg", p.status_text),
        ] {
            assert_eq!(
                resolve(&colors, p, Some(&Color::Css(css.into())), None).foreground,
                expected
            );
        }
        let warning = resolve(
            &colors,
            p,
            Some(&named),
            Some("statusBarItem.warningBackground"),
        );
        assert_eq!(warning.foreground, 0xabcdef);
        assert_eq!(warning.background, 0x123456);
        assert_eq!(warning.hover, 0x112233);
    }
}
