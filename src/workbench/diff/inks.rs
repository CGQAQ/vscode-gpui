//! Colors of changed lines. In themes of high contrast they have lines
//! instead of a background.
use super::*;
use gpui::App;

/// The colors of one side. All of them can be translucent.
#[derive(Clone, Copy, Default)]
pub(super) struct Ink {
    pub line: u32,
    pub text: u32,
    pub edge: u32,
    pub gutter: u32,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Inks {
    pub removed: Ink,
    pub added: Ink,
    /// Stripes where a side has no lines.
    pub gap: u32,
    pub middle: u32,
    pub hidden: u32,
    pub hidden_text: u32,
    /// Around moved code, and around the block with the cursor.
    pub moved: u32,
    pub moving: u32,
}

impl Inks {
    pub fn of(&self, side: Side) -> Ink {
        match side {
            Side::Old => self.removed,
            Side::New => self.added,
        }
    }

    pub fn new(cx: &App) -> Self {
        let named = |name: &str| theme::ink(cx, name, 0, 0);
        let or = |color: u32, other: u32| if color == 0 { other } else { color };
        let side = |kind: &str| {
            let text = named(&format!("diffEditor.{kind}TextBackground"));
            let line = or(named(&format!("diffEditor.{kind}LineBackground")), text);
            Ink {
                line,
                text,
                edge: named(&format!("diffEditor.{kind}TextBorder")),
                gutter: or(
                    named(&format!("diffEditorGutter.{kind}LineBackground")),
                    line,
                ),
            }
        };
        let border = theme::palette(cx).border << 8 | 0xff;
        Self {
            removed: side("removed"),
            added: side("inserted"),
            gap: named("diffEditor.diagonalFill"),
            middle: or(named("diffEditor.border"), border),
            hidden: named("diffEditor.unchangedRegionBackground"),
            hidden_text: named("diffEditor.unchangedRegionForeground"),
            moved: named("diffEditor.move.border"),
            moving: named("diffEditor.moveActive.border"),
        }
    }
}
