//! GPUI Kit shares its theme across application windows. Install workbench,
//! editor and webview colors together so each window observes the same switch.
mod custom;
pub mod status;
pub mod terminal;
use crate::webview::WebTheme;
use gpui::{App, Global, px, rgb};
use gpui_kit::component::{Theme, ThemeMode};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ColorTheme {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub source: String,
    pub colors: BTreeMap<String, String>,
    pub tokens: BTreeMap<String, String>,
}

pub const DARK: &str = "Default Dark Modern";
pub const LIGHT: &str = "Default Light Modern";
const BUILT_IN: &str = "Built-in";

/// Colors of the text in dark and light themes that don't have their own.
const TOKENS: [(&str, u32, u32); 9] = [
    ("keyword", 0x569cd6, 0x0000ff),
    ("string", 0xce9178, 0xa31515),
    ("number", 0xb5cea8, 0x098658),
    ("function", 0xdcdcaa, 0x795e26),
    ("type", 0x4ec9b0, 0x267f99),
    ("comment", 0x6a9955, 0x008000),
    ("variable", 0x9cdcfe, 0x001080),
    ("property", 0x9cdcfe, 0x001080),
    ("constant", 0x4fc1ff, 0x0070c1),
];

pub fn builtins() -> Vec<ColorTheme> {
    [(DARK, "dark"), (LIGHT, "light")]
        .into_iter()
        .map(|(id, kind)| ColorTheme {
            id: id.into(),
            label: id.trim_start_matches("Default ").into(),
            kind: kind.into(),
            source: BUILT_IN.into(),
            colors: Default::default(),
            tokens: Default::default(),
        })
        .collect()
}

pub struct Active {
    pub id: String,
    pub kind: String,
    palette: Palette,
    pub terminal: terminal::Colors,
}
impl Global for Active {}

#[derive(Clone, Copy, Default)]
pub struct Palette {
    pub chrome: u32,
    pub title: u32,
    pub title_text: u32,
    pub sidebar: u32,
    pub sidebar_text: u32,
    pub activity: u32,
    pub activity_text: u32,
    pub activity_dim: u32,
    pub badge: u32,
    pub badge_text: u32,
    pub panel: u32,
    pub status: u32,
    pub status_text: u32,
    pub border: u32,
    pub text: u32,
    pub dim: u32,
    pub bright: u32,
    pub link: u32,
    pub accent: u32,
    pub button: u32,
    pub button_text: u32,
    pub button_hover: u32,
    pub hover: u32,
    pub selected: u32,
    pub active: u32,
    pub active_text: u32,
    pub tab: u32,
    pub inactive_tab: u32,
    pub tab_text: u32,
    pub editor: u32,
    pub editor_text: u32,
    pub line_number: u32,
    pub line: u32,
    pub selection: u32,
    pub picker: u32,
    pub input: u32,
    pub input_border: u32,
    pub command: u32,
    pub modified: u32,
    pub added: u32,
}

pub fn palette(cx: &App) -> Palette {
    cx.global::<Active>().palette
}

pub fn named_color(cx: &App, name: &str, background: u32) -> Option<u32> {
    parse(
        cx.global::<WebTheme>().0["colors"].get(name)?.as_str()?,
        background,
    )
}

/// An opaque color of the theme, or the usual one for its kind.
pub(crate) fn tint(cx: &App, key: &str, dark: u32, light: u32) -> u32 {
    let opaque = |color: u32| color << 8 | 0xff;
    ink(cx, key, opaque(dark), opaque(light)) >> 8
}

// Keep alpha until the destination surface is known.
pub(crate) fn ink(cx: &App, key: &str, dark: u32, light: u32) -> u32 {
    let fallback = match cx.global::<Active>().kind.as_str() {
        "light" | "hcLight" => light,
        _ => dark,
    };
    cx.global::<WebTheme>().0["colors"]
        .get(key)
        .and_then(|value| value.as_str())
        .and_then(rgba)
        .unwrap_or(fallback)
}

pub(crate) fn rgba(value: &str) -> Option<u32> {
    let hex = value.strip_prefix('#')?;
    if !hex.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return None;
    }
    let n = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        3 | 4 => {
            let expanded = (0..hex.len())
                .rev()
                .fold(0, |acc, i| (acc << 8) | (((n >> (4 * i)) & 15) * 17));
            Some(if hex.len() == 3 {
                (expanded << 8) | 255
            } else {
                expanded
            })
        }
        6 => Some((n << 8) | 255),
        8 => Some(n),
        _ => None,
    }
}

pub(crate) fn over(rgba: u32, background: u32) -> u32 {
    let alpha = rgba & 255;
    let blend = |shift: u32| {
        let fg = (rgba >> (shift + 8)) & 255;
        let bg = (background >> shift) & 255;
        ((fg * alpha + bg * (255 - alpha) + 127) / 255) << shift
    };
    blend(0) | blend(8) | blend(16)
}

fn parse(value: &str, background: u32) -> Option<u32> {
    Some(over(rgba(value)?, background))
}

// A light theme may still use a dark title bar or status bar. If it omits
// the paired foreground, choose a readable fallback for that specific surface.
fn foreground(fallback: u32, surface: u32) -> u32 {
    let luminance = |rgb: u32| {
        let channel = |shift: u32| {
            let c = f64::from((rgb >> shift) & 255) / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    };
    let fg = luminance(fallback);
    let bg = luminance(surface);
    if (bg.max(fg) + 0.05) / (bg.min(fg) + 0.05) >= 3.0 {
        fallback
    } else if bg > 0.18 {
        0x171717
    } else {
        0xffffff
    }
}

impl ColorTheme {
    fn light(&self) -> bool {
        matches!(self.kind.as_str(), "light" | "hcLight")
    }
    pub fn is_builtin(&self) -> bool {
        self.source == BUILT_IN
    }
    fn token(&self, name: &str, background: u32) -> u32 {
        let own = self.tokens.get(name).and_then(|v| parse(v, background));
        own.unwrap_or_else(|| {
            let entry = TOKENS.iter().find(|(token, ..)| *token == name);
            entry.map_or(0, |&(_, dark, pale)| if self.light() { pale } else { dark })
        })
    }
    /// The color of each kind of text.
    pub fn token_colors(&self) -> BTreeMap<&'static str, String> {
        let background = self.palette().editor;
        TOKENS
            .iter()
            .map(|&(name, ..)| (name, format!("#{:06x}", self.token(name, background))))
            .collect()
    }
    fn color(&self, key: &str, fallback: u32, background: u32) -> u32 {
        self.colors
            .get(key)
            .and_then(|s| parse(s, background))
            .unwrap_or(fallback)
    }
    fn palette(&self) -> Palette {
        let defaults = |dark, light| if self.light() { light } else { dark };
        let background = defaults(0x1f1f1f, 0xffffff);
        let editor = self.color("editor.background", background, background);
        let chrome = self.color("sideBar.background", defaults(0x181818, 0xf8f8f8), editor);
        let c = |key, dark, light| self.color(key, defaults(dark, light), chrome);
        let text = c("foreground", 0xcccccc, 0x3b3b3b);
        let bright = defaults(0xf2f2f2, 0x1f1f1f);
        let title = self.color("titleBar.activeBackground", chrome, chrome);
        let activity = self.color("activityBar.background", chrome, chrome);
        let badge = self.color(
            "activityBarBadge.background",
            defaults(0x0078d4, 0x005fb8),
            activity,
        );
        let status = self.color("statusBar.background", chrome, chrome);
        let panel = self.color("panel.background", chrome, editor);
        let active = c("quickInputList.focusBackground", 0x04395e, 0x0060c0);
        let accent = c("focusBorder", 0x0078d4, 0x005fb8);
        let editor_text = self.color("editor.foreground", defaults(0xd4d4d4, 0x3b3b3b), editor);
        let tab = self.color("tab.activeBackground", editor, editor);
        Palette {
            chrome,
            title,
            status,
            panel,
            text,
            bright,
            active,
            accent,
            editor,
            editor_text,
            tab,
            title_text: self.color("titleBar.activeForeground", foreground(text, title), title),
            sidebar: chrome,
            sidebar_text: self.color("sideBar.foreground", foreground(text, chrome), chrome),
            activity,
            badge,
            badge_text: self.color(
                "activityBarBadge.foreground",
                foreground(0xffffff, badge),
                badge,
            ),
            activity_text: self.color(
                "activityBar.foreground",
                foreground(bright, activity),
                activity,
            ),
            activity_dim: self.color(
                "activityBar.inactiveForeground",
                foreground(defaults(0x929292, 0x616161), activity),
                activity,
            ),
            status_text: self.color("statusBar.foreground", foreground(text, status), status),
            border: c("panel.border", 0x2b2b2b, 0xe5e5e5),
            dim: c("descriptionForeground", 0x9d9d9d, 0x616161),
            link: c("textLink.foreground", 0x4daafc, 0x005fb8),
            button: c("button.background", 0x0078d4, 0x005fb8),
            button_text: c("button.foreground", 0xf2f2f2, 0xffffff),
            button_hover: c("button.hoverBackground", 0x026ec1, 0x0258a8),
            hover: c("list.hoverBackground", 0x2a2d2e, 0xe8e8e8),
            selected: c("list.inactiveSelectionBackground", 0x37373d, 0xe4e6f1),
            active_text: self.color(
                "quickInputList.focusForeground",
                foreground(0xffffff, active),
                active,
            ),
            inactive_tab: self.color("tab.inactiveBackground", chrome, chrome),
            tab_text: self.color("tab.activeForeground", foreground(bright, tab), tab),
            line_number: self.color(
                "editorLineNumber.foreground",
                defaults(0x858585, 0x6e7681),
                editor,
            ),
            line: self.color(
                "editor.lineHighlightBackground",
                defaults(0x262626, 0xf6f8fa),
                editor,
            ),
            selection: self.color(
                "editor.selectionBackground",
                defaults(0x264f78, 0xadd6ff),
                editor,
            ),
            picker: c("quickInput.background", 0x252526, 0xf8f8f8),
            input: c("input.background", 0x313131, 0xffffff),
            input_border: c("input.border", 0x404040, 0xcecece),
            command: c("commandCenter.background", 0x222222, 0xffffff),
            modified: c(
                "gitDecoration.modifiedResourceForeground",
                0xe2c08d,
                0x895503,
            ),
            added: c(
                "gitDecoration.untrackedResourceForeground",
                0x89d185,
                0x237a38,
            ),
        }
    }

    pub fn apply(&self, cx: &mut App) {
        let p = self.palette();
        let light = self.light();
        Theme::change(
            if light {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            },
            None,
            cx,
        );
        Theme::update(cx, |theme| {
            theme.colors.background = rgb(p.editor).into();
            theme.colors.foreground = rgb(p.text).into();
            theme.colors.selection = rgb(p.selection).into();
            theme.colors.ring = rgb(p.accent).into();
            theme.colors.border = rgb(p.border).into();
            theme.colors.muted_foreground = rgb(p.dim).into();
            theme.colors.link = rgb(p.link).into();
            theme.colors.link_hover = theme.colors.link;
            theme.colors.link_active = theme.colors.link;
            theme.mono_font_size = px(13.);
            theme.radius = px(2.);
            theme.focus_ring = false;
            let style = &mut std::sync::Arc::make_mut(&mut theme.highlight_theme).style;
            style.editor_background = Some(rgb(p.editor).into());
            style.editor_gutter_background =
                Some(rgb(self.color("editorGutter.background", p.editor, p.editor)).into());
            style.editor_active_line = Some(rgb(p.line).into());
            let token = |name: &str| {
                let color = self.token(name, p.editor);
                Some(serde_json::from_value(json!({"color":format!("#{color:06x}")})).unwrap())
            };
            let syntax = &mut style.syntax;
            syntax.keyword = token("keyword");
            syntax.string = token("string");
            syntax.number = token("number");
            syntax.function = token("function");
            syntax.type_ = token("type");
            syntax.comment = token("comment");
            syntax.variable = token("variable");
            syntax.property = token("property");
            syntax.constant = token("constant");
        });
        let terminal = terminal::Colors::new(self, p);
        let mut colors = self.colors.clone();
        for (key, value) in terminal.defaults() {
            colors.entry(key).or_insert_with(|| format!("#{value:06x}"));
        }
        for (key, value) in [
            ("statusBar.background", p.status),
            ("statusBar.foreground", p.status_text),
            ("errorForeground", if light { 0xa1260d } else { 0xf48771 }),
            (
                "editorWarning.foreground",
                if light { 0x855f00 } else { 0xcca700 },
            ),
            ("foreground", p.text),
            ("descriptionForeground", p.dim),
            (
                "editorError.foreground",
                if light { 0xe51400 } else { 0xf14c4c },
            ),
            (
                "editorInfo.foreground",
                if light { 0x1a85ff } else { 0x3794ff },
            ),
            ("gitDecoration.addedResourceForeground", p.added),
            ("gitDecoration.untrackedResourceForeground", p.added),
            ("gitDecoration.modifiedResourceForeground", p.modified),
            (
                "gitDecoration.deletedResourceForeground",
                if light { 0xad0707 } else { 0xc74e39 },
            ),
            ("gitDecoration.ignoredResourceForeground", p.dim),
            ("focusBorder", p.accent),
            ("editor.background", p.editor),
            ("editor.foreground", p.editor_text),
            (
                "editor.selectionBackground",
                match self.kind.as_str() {
                    "hcDark" => 0xf3f518,
                    "hcLight" => 0x0f4a85,
                    _ => p.selection,
                },
            ),
            ("sideBar.background", p.sidebar),
            ("panel.border", p.border),
            ("button.background", p.button),
            ("button.foreground", p.button_text),
            ("button.hoverBackground", p.button_hover),
            ("button.secondaryBackground", p.input),
            ("button.secondaryForeground", p.text),
            ("button.secondaryHoverBackground", p.hover),
            ("input.background", p.input),
            ("input.foreground", p.text),
            ("input.border", p.input_border),
            ("textLink.foreground", p.link),
            ("textLink.activeForeground", p.link),
            ("textCodeBlock.background", p.chrome),
            ("list.hoverBackground", p.hover),
            ("list.activeSelectionBackground", p.active),
            ("list.activeSelectionForeground", p.active_text),
        ] {
            colors
                .entry(key.into())
                .or_insert_with(|| format!("#{value:06x}"));
        }
        let earlier = cx.try_global::<WebTheme>();
        let earlier = |key| earlier.map(|page| page.0[key].clone());
        let (fonts, motion) = (earlier("fonts"), earlier("motion"));
        cx.set_global(WebTheme(json!({
            "id":self.id, "label":self.label, "kind":self.kind, "colors":colors,
            "fonts":fonts, "motion":motion,
        })));
        cx.set_global(Active {
            id: self.id.clone(),
            kind: self.kind.clone(),
            palette: p,
            terminal,
        });
    }
}

/// What web pages get beside the colors: variables with the editor's font in
/// `fonts`, and in `motion` whether to have fewer animations.
pub fn set_page_option(key: &str, value: serde_json::Value, cx: &mut App) {
    if let Some(page) = cx.try_global::<WebTheme>()
        && page.0[key] != value
    {
        let mut page = page.0.clone();
        page[key] = value;
        cx.set_global(WebTheme(page));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn composites_translucent_colors_and_switches_defaults() {
        assert_eq!(parse("#0000ff80", 0xff0000), Some(0x7f0080));
        assert_eq!(parse("#ffffff00", 0xabcdef), Some(0xabcdef));
        assert_eq!(parse("bogus", 0), None);
        assert_eq!(foreground(0x101010, 0x181818), 0xffffff);
        let themes = builtins();
        assert_eq!(themes[0].palette().editor, 0x1f1f1f);
        assert_eq!(themes[1].palette().editor, 0xffffff);
    }
}
