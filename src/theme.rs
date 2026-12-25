//! GPUI Kit shares its theme across application windows. Install workbench,
//! editor and webview colors together so each window observes the same switch.
mod custom;
mod marks;
mod parts;
mod registry;
pub(crate) mod roles;
pub use marks::{Marks, dashes, frame};
pub use parts::{
    Tab, TabState, color, extension_button, field, first_line, git, line, mark, named, validation,
};
pub mod status;
pub mod terminal;
use crate::webview::WebTheme;
use gpui::{App, Global, px, rgb};
use gpui_kit::component::{Theme, ThemeMode, ThemeRegistry};
use roles::ROLES;
use serde::Deserialize;
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct ColorTheme {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub source: String,
    pub colors: BTreeMap<String, String>,
    #[serde(default)]
    pub tokens: BTreeMap<String, String>,
    /// What the theme itself says where a setting has another color.
    #[serde(skip)]
    pub replaced: BTreeMap<String, Option<String>>,
}

pub const DARK: &str = "Dark 2026";
pub const LIGHT: &str = "Light 2026";
pub const CONTRAST_DARK: &str = "Default High Contrast";
pub const CONTRAST_LIGHT: &str = "Default High Contrast Light";

/// Stands for the font of code until the window names one.
const ANY_FONT: gpui::SharedString = gpui::SharedString::new_static(".SystemUIFont");

/// Starts the component library without its search for a font of code. It asks
/// for fonts that never exist, and for each of them Windows reads all of its
/// fonts again. The app finds its own font.
pub fn init(cx: &mut App) {
    let mut theme = Theme::default();
    theme.mono_font_family = ANY_FONT;
    cx.set_global(theme);
    gpui_kit::init(cx);
    let themes = ThemeRegistry::global(cx);
    let light = themes.default_light_theme().clone();
    let dark = themes.default_dark_theme().clone();
    let theme = Theme::global_mut(cx);
    (theme.light_theme, theme.dark_theme) = (light, dark);
}

static BUNDLED: LazyLock<Vec<ColorTheme>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../host/src/themes.json")).expect("bundled themes are valid")
});

/// The color themes of Code OSS.
pub fn builtins() -> Vec<ColorTheme> {
    BUNDLED.clone()
}

pub fn find(id: &str) -> Option<ColorTheme> {
    BUNDLED.iter().find(|theme| theme.id == id).cloned()
}

/// Settings may still have the name that a theme had in an earlier version.
pub fn current_id(id: &str) -> &str {
    match id {
        "Default Dark Modern" => "Dark Modern",
        "Default Light Modern" => "Light Modern",
        "Default Dark+" => "Dark+",
        "Default Light+" => "Light+",
        "Experimental Dark" | "VS Code Dark" => DARK,
        "Experimental Light" | "VS Code Light" => LIGHT,
        _ => id,
    }
}

type Resolved = BTreeMap<String, Option<u32>>;

pub struct Active {
    pub id: String,
    pub kind: String,
    palette: Palette,
    /// By name, with the opacity last. A color without a value isn't drawn.
    pub colors: Resolved,
    /// The names that the theme or a setting gives a color.
    defined: BTreeSet<String>,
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
    pub icon: u32,
    pub accent: u32,
    pub button: u32,
    pub button_text: u32,
    pub button_hover: u32,
    /// Lines have an alpha, and are 0 in themes without them.
    pub button_line: u32,
    pub hover: u32,
    pub selected: u32,
    /// Text on rows, in themes that change it there.
    pub hover_text: Option<u32>,
    pub selected_text: Option<u32>,
    /// The selection of the list that has the keyboard.
    pub picked: u32,
    pub picked_text: Option<u32>,
    /// Around the current row of that list, with an alpha.
    pub row_line: u32,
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
    pub input_text: u32,
    pub input_border: u32,
    pub command: u32,
    pub modified: u32,
    pub added: u32,
    /// How many things something has.
    pub count: u32,
    pub count_text: u32,
    /// An option of a box that is on. The line has an alpha.
    pub option: u32,
    pub option_text: u32,
    pub option_line: u32,
    pub option_hover: u32,
    /// A button below the pointer, and a pressed one, with an alpha.
    pub tool: u32,
    pub tool_down: u32,
    /// The edge that sizes a part, below the pointer.
    pub sash: u32,
    /// Below what floats, with an alpha.
    pub shadow: u32,
    /// Around a row that is chosen or below the mouse, in high contrast.
    pub outline: u32,
    /// Around badges and other small parts, in high contrast.
    pub edge: u32,
}

pub fn palette(cx: &App) -> Palette {
    cx.global::<Active>().palette
}

/// A color of the theme on a surface, if it has one.
pub fn named_color(cx: &App, name: &str, background: u32) -> Option<u32> {
    let color = (*cx.global::<Active>().colors.get(name)?)?;
    Some(over(color, background))
}

/// Whether the theme or a setting has a color of its own.
pub fn defines(cx: &App, name: &str) -> bool {
    cx.global::<Active>().defined.contains(name)
}

/// An opaque color of the theme, or the usual one for its kind.
pub(crate) fn tint(cx: &App, key: &str, dark: u32, light: u32) -> u32 {
    let active = cx.global::<Active>();
    match active.colors.get(key) {
        Some(Some(color)) => over(*color, active.palette.editor),
        _ if active.is_light() => light,
        _ => dark,
    }
}

// Keep alpha until the destination surface is known.
pub(crate) fn ink(cx: &App, key: &str, dark: u32, light: u32) -> u32 {
    let active = cx.global::<Active>();
    match active.colors.get(key) {
        Some(color) => color.unwrap_or(0),
        None if active.is_light() => light,
        None => dark,
    }
}

impl Active {
    pub fn is_light(&self) -> bool {
        is_light(&self.kind)
    }
}

fn is_light(kind: &str) -> bool {
    matches!(kind, "light" | "hcLight")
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

/// The colors of a theme on their surfaces.
struct Colors<'a> {
    theme: &'a ColorTheme,
    named: &'a Resolved,
}

impl Colors<'_> {
    fn on(&self, key: &str, surface: u32) -> Option<u32> {
        self.named.get(key)?.map(|color| over(color, surface))
    }

    /// The color of letters. A theme that only has the surface may leave
    /// them unreadable.
    fn text(&self, key: &str, usual: u32, surface: u32) -> u32 {
        let color = self.on(key, surface).unwrap_or(usual);
        if self.theme.colors.contains_key(key) {
            color
        } else {
            foreground(color, surface)
        }
    }

    fn palette(&self) -> Palette {
        let by_kind = |dark, light| if self.theme.light() { light } else { dark };
        let base = by_kind(0x000000, 0xffffff);
        let editor = self.on("editor.background", base).unwrap_or(base);
        let on = |key, usual| self.on(key, editor).unwrap_or(usual);
        let chrome = on("sideBar.background", editor);
        let title = on("titleBar.activeBackground", chrome);
        let activity = on("activityBar.background", chrome);
        let status = on("statusBar.background", chrome);
        let panel = on("panel.background", editor);
        let picker = on("quickInput.background", chrome);
        let tab = on("tab.activeBackground", editor);
        let c = |key, usual| self.on(key, chrome).unwrap_or(usual);
        let text = c("foreground", by_kind(0xcccccc, 0x616161));
        let badge = self
            .on("activityBarBadge.background", activity)
            .unwrap_or(activity);
        let button = c("button.background", chrome);
        let active = self
            .on("quickInputList.focusBackground", picker)
            .unwrap_or(picker);
        let border = c("panel.border", chrome);
        let line = |key| self.named.get(key).copied().flatten().unwrap_or(0);
        let hover = c("list.hoverBackground", chrome);
        let selected = c("list.inactiveSelectionBackground", chrome);
        let picked = c("list.activeSelectionBackground", selected);
        let count = c("badge.background", badge);
        let option = c("inputOption.activeBackground", selected);
        Palette {
            chrome,
            title,
            status,
            panel,
            text,
            bright: by_kind(0xffffff, 0x1f1f1f),
            active,
            accent: c("focusBorder", text),
            editor,
            editor_text: self.on("editor.foreground", editor).unwrap_or(text),
            tab,
            title_text: self.text("titleBar.activeForeground", text, title),
            sidebar: chrome,
            sidebar_text: self.text("sideBar.foreground", text, chrome),
            activity,
            badge,
            badge_text: self.text("activityBarBadge.foreground", text, badge),
            activity_text: self.text("activityBar.foreground", text, activity),
            activity_dim: self.text("activityBar.inactiveForeground", text, activity),
            status_text: self.text("statusBar.foreground", text, status),
            border,
            dim: c("descriptionForeground", text),
            link: c("textLink.foreground", text),
            icon: c("icon.foreground", text),
            button,
            button_text: self.text("button.foreground", text, button),
            button_hover: c("button.hoverBackground", button),
            button_line: line("button.border"),
            hover,
            selected,
            hover_text: self.on("list.hoverForeground", hover),
            selected_text: self.on("list.inactiveSelectionForeground", selected),
            picked,
            picked_text: self.on("list.activeSelectionForeground", picked),
            row_line: line("list.focusOutline"),
            count,
            count_text: self.text("badge.foreground", text, count),
            option,
            option_text: self.text("inputOption.activeForeground", text, option),
            option_line: line("inputOption.activeBorder"),
            option_hover: line("inputOption.hoverBackground"),
            tool: line("toolbar.hoverBackground"),
            tool_down: line("toolbar.activeBackground"),
            sash: c("sash.hoverBorder", text),
            shadow: line("widget.shadow"),
            active_text: self.text("quickInputList.focusForeground", text, active),
            inactive_tab: on("tab.inactiveBackground", editor),
            tab_text: self.text("tab.activeForeground", text, tab),
            line_number: on("editorLineNumber.foreground", text),
            line: on("editor.lineHighlightBackground", editor),
            selection: on("editor.selectionBackground", editor),
            picker,
            input: c("input.background", editor),
            input_text: c("input.foreground", text),
            input_border: c("input.border", border),
            command: self.on("commandCenter.background", title).unwrap_or(title),
            modified: c("gitDecoration.modifiedResourceForeground", text),
            added: c("gitDecoration.untrackedResourceForeground", text),
            outline: line("contrastActiveBorder"),
            edge: line("contrastBorder"),
        }
    }
}

impl ColorTheme {
    fn light(&self) -> bool {
        is_light(&self.kind)
    }

    #[cfg(test)]
    fn palette(&self) -> Palette {
        let named = &self.resolved();
        Colors { theme: self, named }.palette()
    }

    /// The theme that a window of this kind starts with.
    fn usual_theme(&self) -> &'static Self {
        let id = match self.kind.as_str() {
            "light" => "Light+",
            "hcDark" => CONTRAST_DARK,
            "hcLight" => CONTRAST_LIGHT,
            _ => "Dark+",
        };
        BUNDLED
            .iter()
            .find(|theme| theme.id == id)
            .expect("a bundled theme")
    }

    /// The colors of the native grammars.
    fn syntax(&self, surface: u32, foreground: u32) -> serde_json::Value {
        let usual = &self.usual_theme().tokens;
        let style = |role: &str, slot: &str, other: &str| {
            let own = self.tokens.get(role).or_else(|| self.tokens.get(other));
            let text = own.or_else(|| usual.get(role))?;
            let words: Vec<_> = text.split_whitespace().collect();
            let color = words.first().and_then(|word| parse(word, surface));
            // Code in a string must not look like the string.
            let color = color.or_else(|| (role == "text.embedded").then_some(foreground));
            let color = color.map(|color| format!("#{color:06x}"));
            Some((
                // The component reads this one under another name.
                slot.replace("comment.doc", "comment_doc"),
                json!({
                    "color": color,
                    "font_style": words.contains(&"italic").then_some("italic"),
                    "font_weight": words.contains(&"bold").then_some(700),
                }),
            ))
        };
        ROLES
            .iter()
            .filter_map(|(role, slot, other)| style(role, slot, other))
            .collect()
    }

    pub fn apply(&self, cx: &mut App) {
        let resolved = self.resolved();
        let named = Colors {
            theme: self,
            named: &resolved,
        };
        let p = named.palette();
        let light = self.light();
        let code = std::mem::replace(&mut Theme::global_mut(cx).mono_font_family, ANY_FONT);
        Theme::change(
            if light {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            },
            None,
            cx,
        );
        Theme::global_mut(cx).mono_font_family = code;
        Theme::update(cx, |theme| {
            let color = |value: u32| rgb(value).into();
            let on = |key, surface, usual| rgb(named.on(key, surface).unwrap_or(usual)).into();
            let card = named.on("editorHoverWidget.background", p.editor);
            let card = card.unwrap_or(p.picker);
            let colors = &mut theme.colors;
            colors.background = color(p.editor);
            colors.foreground = color(p.text);
            colors.selection = color(p.selection);
            colors.ring = color(p.accent);
            colors.border = color(p.border);
            colors.input = color(p.input_border);
            colors.caret = color(p.text);
            colors.muted = color(p.chrome);
            colors.muted_foreground = on("input.placeholderForeground", p.input, p.dim);
            colors.link = color(p.link);
            colors.link_hover = on("textLink.activeForeground", p.editor, p.link);
            colors.link_active = colors.link_hover;
            colors.popover = color(card);
            colors.popover_foreground = on("editorHoverWidget.foreground", card, p.text);
            colors.accent = color(p.hover);
            colors.accent_foreground = color(p.text);
            colors.list = color(p.chrome);
            colors.list_hover = color(p.hover);
            colors.list_active = color(p.active);
            colors.list_active_border = color(p.accent);
            theme.mono_font_size = px(13.);
            theme.radius = px(2.);
            theme.focus_ring = false;
            let style = &mut std::sync::Arc::make_mut(&mut theme.highlight_theme).style;
            style.editor_background = Some(color(p.editor));
            style.editor_foreground = Some(color(p.editor_text));
            style.editor_gutter_background =
                Some(on("editorGutter.background", p.editor, p.editor));
            style.editor_active_line = Some(color(p.line));
            style.syntax =
                serde_json::from_value(self.syntax(p.editor, p.editor_text)).unwrap_or_default();
        });
        let terminal = terminal::Colors::new(&named, p);
        let earlier = cx.try_global::<WebTheme>();
        let earlier = |key| earlier.map(|page| page.0[key].clone());
        let (fonts, motion) = (earlier("fonts"), earlier("motion"));
        let colors: serde_json::Map<_, _> = resolved
            .iter()
            .filter_map(|(id, color)| {
                let color = (*color)?;
                let text = match color & 0xff {
                    0xff => format!("#{:06x}", color >> 8),
                    _ => format!("#{color:08x}"),
                };
                Some((id.clone(), text.into()))
            })
            .collect();
        cx.set_global(WebTheme(json!({
            "id":self.id, "label":self.label, "kind":self.kind, "colors":colors,
            "fonts":fonts, "motion":motion,
        })));
        cx.set_global(Active {
            id: self.id.clone(),
            kind: self.kind.clone(),
            palette: p,
            defined: self.colors.keys().cloned().collect(),
            colors: resolved,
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
        assert_eq!(find("Dark Modern").unwrap().palette().editor, 0x1f1f1f);
        assert_eq!(find("Light Modern").unwrap().palette().editor, 0xffffff);
        assert_eq!(find(current_id("Default Dark+")).unwrap().label, "Dark+");
        assert_eq!([DARK, LIGHT].map(|id| find(id).is_some()), [true; 2]);
    }

    #[test]
    fn high_contrast_gets_lines_instead_of_filled_rows() {
        let dark = find(CONTRAST_DARK).unwrap().palette();
        assert_eq!((dark.outline, dark.edge), (0xf38518ff, 0x6fc3dfff));
        assert_eq!((dark.active, dark.border), (dark.picker, 0x6fc3df));
        let plain = find("Monokai").unwrap().palette();
        assert_eq!((plain.outline, plain.edge), (0, 0));
    }

    #[test]
    fn a_theme_without_a_role_uses_a_similar_one() {
        let mut theme = find("Dark+").unwrap();
        let color =
            |theme: &ColorTheme, role: &str| theme.syntax(0, 0xffffff)[role]["color"].clone();
        assert_eq!(color(&theme, "keyword"), "#569cd6");
        assert_eq!(color(&theme, "tag"), "#569cd6");
        theme.tokens = [("keyword".to_owned(), "#123456 bold".to_owned())].into();
        assert_eq!(color(&theme, "tag"), "#123456");
        assert_eq!(theme.syntax(0, 0xffffff)["tag"]["font_weight"], 700);
        assert_eq!(color(&theme, "string"), "#ce9178");
    }

    #[test]
    fn every_part_of_a_text_has_a_color_name_of_its_own() {
        let slots: std::collections::BTreeSet<_> = ROLES.iter().map(|role| role.1).collect();
        assert_eq!(slots.len(), ROLES.len());
        for (name, slot, other) in ROLES {
            assert_eq!(roles::slot(name), Some(slot));
            assert_eq!(roles::name(slot), Some(name));
            assert!(matches!(other, "" | "none") || roles::slot(other).is_some());
        }
        for theme in BUNDLED.iter() {
            let names: Vec<_> = theme.tokens.keys().map(String::as_str).collect();
            let mut known = ROLES.map(|role| role.0);
            known.sort_unstable();
            assert_eq!(names, known, "{}", theme.id);
            // The component knows all of them, also those without a color.
            let syntax = theme.syntax(0, 0x123456);
            let colors: gpui_kit::component::highlighter::SyntaxColors =
                serde_json::from_value(syntax).unwrap();
            for (name, slot, _) in ROLES {
                assert!(colors.style(slot).is_some(), "{}: {name}", theme.id);
            }
        }
        // What no rule names has the color that the theme gives to all text.
        let abyss = find("Abyss").unwrap().syntax(0, 0x123456);
        assert_eq!(abyss["punctuation.delimiter"]["color"], "#6688cc");
    }
}
