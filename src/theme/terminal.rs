//! Resolve terminal colors once per theme. Selection and Find tints are
//! composited over each cell so that colored output remains visible.
use super::{ColorTheme, Palette, foreground, over, rgba};
use vt100::Color;

const NAMES: [&str; 16] = [
    "Black",
    "Red",
    "Green",
    "Yellow",
    "Blue",
    "Magenta",
    "Cyan",
    "White",
    "BrightBlack",
    "BrightRed",
    "BrightGreen",
    "BrightYellow",
    "BrightBlue",
    "BrightMagenta",
    "BrightCyan",
    "BrightWhite",
];

// Indices and defaults follow the pinned Code - OSS terminal color registry.
const DARK: [u32; 16] = [
    0x000000, 0xcd3131, 0x0dbc79, 0xe5e510, 0x2472c8, 0xbc3fbc, 0x11a8cd, 0xe5e5e5, 0x666666,
    0xf14c4c, 0x23d18b, 0xf5f543, 0x3b8eea, 0xd670d6, 0x29b8db, 0xe5e5e5,
];
const LIGHT: [u32; 16] = [
    0x000000, 0xcd3131, 0x107c10, 0x949800, 0x0451a5, 0xbc05bc, 0x0598bc, 0x555555, 0x666666,
    0xf14c4c, 0x14ce14, 0xb5ba00, 0x3b8eea, 0xd670d6, 0x29b8db, 0xa5a5a5,
];
const HC_DARK: [u32; 16] = [
    0, 0xcd0000, 0x00cd00, 0xcdcd00, 0x0000ee, 0xcd00cd, 0x00cdcd, 0xe5e5e5, 0x7f7f7f, 0xff0000,
    0x00ff00, 0xffff00, 0x5c5cff, 0xff00ff, 0x00ffff, 0xffffff,
];
const HC_LIGHT: [u32; 16] = [
    0x292929, 0xcd3131, 0x136c13, 0x949800, 0x0451a5, 0xbc05bc, 0x0598bc, 0x555555, 0x666666,
    0xcd3131, 0x00bc00, 0xb5ba00, 0x0451a5, 0xbc05bc, 0x0598bc, 0xa5a5a5,
];

#[derive(Clone, Copy)]
pub struct Colors {
    pub bg: u32,
    pub fg: u32,
    pub cursor: (u32, u32),
    ansi: [u32; 16],
    selection: u32,
    inactive: u32,
    selected_text: Option<u32>,
    current_match: u32,
    other_match: u32,
}

impl Colors {
    pub(super) fn new(theme: &ColorTheme, palette: Palette) -> Self {
        let (defaults, text, selected) = match theme.kind.as_str() {
            "hcDark" => (HC_DARK, 0xffffff, Some(0x000000ff)),
            "hcLight" => (HC_LIGHT, 0x292929, Some(0xffffffff)),
            "light" => (LIGHT, 0x333333, None),
            _ => (DARK, 0xcccccc, None),
        };
        let bg = theme.color("terminal.background", palette.panel, palette.panel);
        let fg = theme.color("terminal.foreground", foreground(text, bg), bg);
        let ansi = std::array::from_fn(|i| {
            theme.color(&format!("terminal.ansi{}", NAMES[i]), defaults[i], bg)
        });
        let cursor = theme.color("terminalCursor.foreground", fg, bg);
        let tint = |key: &str| theme.colors.get(key).and_then(|s| rgba(s));
        let selection = tint("terminal.selectionBackground")
            .or_else(|| tint("editor.selectionBackground"))
            .unwrap_or((palette.selection << 8) | 255);
        let opacity = if theme.kind == "hcDark" { 70 } else { 50 };
        let inactive = (selection & !255) | (((selection & 255) * opacity + 50) / 100);
        Self {
            bg,
            fg,
            ansi,
            selection,
            cursor: (theme.color("terminalCursor.background", bg, cursor), cursor),
            inactive: tint("terminal.inactiveSelectionBackground").unwrap_or(inactive),
            selected_text: tint("terminal.selectionForeground").or(selected),
            current_match: tint("terminal.findMatchBackground")
                .or_else(|| tint("editor.findMatchBackground"))
                .unwrap_or(if theme.light() {
                    0xa8ac94ff
                } else {
                    0x9e5100ff
                }),
            other_match: tint("terminal.findMatchHighlightBackground")
                .or_else(|| tint("editor.findMatchHighlightBackground"))
                .unwrap_or(0xea5c0055),
        }
    }

    pub(super) fn defaults(&self) -> impl Iterator<Item = (String, u32)> {
        NAMES
            .into_iter()
            .zip(self.ansi)
            .map(|(name, color)| (format!("terminal.ansi{name}"), color))
            .chain([
                ("terminal.background".into(), self.bg),
                ("terminal.foreground".into(), self.fg),
                ("terminalCursor.foreground".into(), self.cursor.1),
                ("terminalCursor.background".into(), self.cursor.0),
            ])
    }

    pub fn resolve(&self, value: Color, default: u32, bright: bool) -> u32 {
        match value {
            Color::Default => default,
            Color::Rgb(r, g, b) => u32::from_be_bytes([0, r, g, b]),
            Color::Idx(n @ 0..=7) if bright => self.ansi[usize::from(n) + 8],
            Color::Idx(n @ 0..=15) => self.ansi[usize::from(n)],
            Color::Idx(n @ 16..=231) => {
                let i = n - 16;
                let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
                u32::from_be_bytes([0, level(i / 36), level(i / 6 % 6), level(i % 6)])
            }
            Color::Idx(n) => (8 + 10 * u32::from(n - 232)) * 0x010101,
        }
    }

    pub fn selection(&self, fg: u32, bg: u32, focused: bool) -> (u32, u32) {
        let bg = over(
            if focused {
                self.selection
            } else {
                self.inactive
            },
            bg,
        );
        (self.selected_text.map_or(fg, |value| over(value, bg)), bg)
    }

    pub fn highlight(&self, fg: u32, bg: u32, current: bool) -> (u32, u32) {
        let bg = over(
            if current {
                self.current_match
            } else {
                self.other_match
            },
            bg,
        );
        (foreground(fg, bg), bg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::builtins;

    #[test]
    fn palette_variants_and_bold_use_ansi_slots_only() {
        let mut theme = builtins().remove(0);
        for (kind, green) in [
            ("dark", 0x0dbc79),
            ("light", 0x107c10),
            ("hcDark", 0x00cd00),
            ("hcLight", 0x136c13),
        ] {
            theme.kind = kind.into();
            let colors = Colors::new(&theme, theme.palette());
            assert_eq!(colors.resolve(Color::Idx(2), 0, false), green);
        }
        theme
            .colors
            .insert("terminal.ansiBrightGreen".into(), "#135742".into());
        let colors = Colors::new(&theme, theme.palette());
        assert_eq!(colors.resolve(Color::Idx(2), 0, true), 0x135742);
        assert_eq!(colors.resolve(Color::Idx(10), 0, false), 0x135742);
        assert_eq!(colors.resolve(Color::Idx(196), 0, true), 0xff0000);
        assert_eq!(colors.resolve(Color::Idx(255), 0, true), 0xeeeeee);
        assert_eq!(colors.resolve(Color::Rgb(1, 2, 3), 0, true), 0x010203);
    }

    #[test]
    fn terminal_overlays_preserve_cell_backgrounds_and_cursor_contrast() {
        let mut theme = builtins().remove(0);
        for (key, value) in [
            ("terminal.background", "#fff"),
            ("terminal.selectionBackground", "#0000ff80"),
            ("terminal.inactiveSelectionBackground", "#f00"),
            ("terminal.selectionForeground", "#123"),
            ("terminalCursor.foreground", "#123456"),
            ("terminalCursor.background", "#fedcba"),
            ("terminal.findMatchBackground", "#fafafa"),
            ("terminal.findMatchHighlightBackground", "#abcdef"),
        ] {
            theme.colors.insert(key.into(), value.into());
        }
        let colors = Colors::new(&theme, theme.palette());
        assert_eq!(colors.cursor, (0xfedcba, 0x123456));
        assert_eq!(colors.fg, 0x171717);
        assert_eq!(colors.selection(0, 0xff0000, true), (0x112233, 0x7f0080));
        assert_eq!(colors.selection(0, 0, false), (0x112233, 0xff0000));
        assert_eq!(colors.highlight(0xffffff, 0, true), (0x171717, 0xfafafa));
        assert_eq!(colors.highlight(0, 0, false), (0, 0xabcdef));
    }
}
