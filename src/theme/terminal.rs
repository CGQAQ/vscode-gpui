//! Resolve terminal colors once per theme. Selection and Find tints are
//! composited over each cell so that colored output remains visible.
use super::{Palette, foreground, over};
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
    pub(super) fn new(theme: &super::Colors, palette: Palette) -> Self {
        let bg = palette.panel;
        let bg = theme.on("terminal.background", bg).unwrap_or(bg);
        let fg = theme.text("terminal.foreground", palette.text, bg);
        let ansi = NAMES.map(|name| theme.on(&format!("terminal.ansi{name}"), bg).unwrap_or(fg));
        let cursor = theme.on("terminalCursor.foreground", bg).unwrap_or(fg);
        let tint = |key: &str| theme.named.get(key).copied().flatten();
        let selection = tint("terminal.selectionBackground").unwrap_or(0);
        Self {
            bg,
            fg,
            ansi,
            selection,
            cursor: (
                theme.on("terminalCursor.background", cursor).unwrap_or(bg),
                cursor,
            ),
            inactive: tint("terminal.inactiveSelectionBackground").unwrap_or(selection),
            selected_text: tint("terminal.selectionForeground"),
            current_match: tint("terminal.findMatchBackground").unwrap_or(0),
            other_match: tint("terminal.findMatchHighlightBackground").unwrap_or(0),
        }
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
    use crate::theme::{ColorTheme, builtins};

    fn colors(theme: &ColorTheme) -> Colors {
        let named = &theme.resolved();
        let colors = crate::theme::Colors { theme, named };
        Colors::new(&colors, colors.palette())
    }

    #[test]
    fn palette_variants_and_bold_use_ansi_slots_only() {
        let mut theme = builtins().remove(0);
        theme.colors.clear();
        for (kind, green) in [
            ("dark", 0x0dbc79),
            ("light", 0x107c10),
            ("hcDark", 0x00cd00),
            ("hcLight", 0x136c13),
        ] {
            theme.kind = kind.into();
            let colors = colors(&theme);
            assert_eq!(colors.resolve(Color::Idx(2), 0, false), green);
        }
        theme
            .colors
            .insert("terminal.ansiBrightGreen".into(), "#135742".into());
        let colors = colors(&theme);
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
        let colors = colors(&theme);
        assert_eq!(colors.cursor, (0xfedcba, 0x123456));
        assert_eq!(colors.fg, 0x171717);
        assert_eq!(colors.selection(0, 0xff0000, true), (0x112233, 0x7f0080));
        assert_eq!(colors.selection(0, 0, false), (0x112233, 0xff0000));
        assert_eq!(colors.highlight(0xffffff, 0, true), (0x171717, 0xfafafa));
        assert_eq!(colors.highlight(0, 0, false), (0, 0xabcdef));
    }
}
