//! What a theme says about brackets.
use super::find::Bracket;
use crate::theme;
use gpui::App;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Colors {
    /// By depth, and repeated for deeper brackets.
    pub levels: Vec<u32>,
    /// Of a line between two brackets, and of the one around the cursor.
    pub guides: Vec<[u32; 2]>,
    /// For a bracket without a partner.
    pub alone: u32,
    pub fill: u32,
    pub border: u32,
    pub matched: Option<u32>,
    pub ruler: u32,
}

fn seen(color: u32) -> Option<u32> {
    (color & 0xff != 0).then_some(color)
}

impl Colors {
    /// The color of a bracket. Each kind of them can have its own depth.
    pub fn of(&self, item: &Bracket, separate: bool) -> Option<u32> {
        let level = match separate {
            _ if item.alone => return Some(self.alone),
            true => item.own_level,
            false => item.level,
        };
        self.levels.get(level % self.levels.len().max(1)).copied()
    }

    pub fn read(cx: &App) -> Self {
        let kind = &cx.global::<theme::Active>().kind;
        let is_light = matches!(kind.as_str(), "light" | "hcLight");
        let has_contrast = kind.starts_with("hc");
        let ink = |key: &str, color| theme::ink(cx, key, color, color);
        let usual = match (is_light, has_contrast) {
            (true, _) => [0x0431faff, 0x319331ff, 0x7b3814ff],
            (_, true) => [0xffd700ff, 0xda70d6ff, 0x87cefaff],
            _ => [0xffd700ff, 0xda70d6ff, 0x179fffff],
        };
        let bracket = |number: usize| {
            let usual = usual.get(number - 1).copied().unwrap_or(0);
            ink(&format!("editorBracketHighlight.foreground{number}"), usual)
        };
        let guide = |number: usize| {
            let bracket = bracket(number);
            let idle = ink(&format!("editorBracketPairGuide.background{number}"), 0);
            let key = format!("editorBracketPairGuide.activeBackground{number}");
            let active = ink(&key, 0);
            // A line without a color of its own is a weak bracket.
            let weak = (bracket & 0xffff_ff00) | ((bracket & 0xff) * 3 / 10);
            let idle = seen(idle).or_else(|| seen(weak))?;
            Some([idle, seen(active).or_else(|| seen(bracket))?])
        };
        let alone = match (is_light, has_contrast) {
            (true, true) => 0xb5200dff,
            (false, true) => 0xff3232ff,
            _ => 0xff1212cc,
        };
        let border = match (is_light, has_contrast) {
            (_, true) => ink("contrastBorder", 0x6fc3dfff),
            (true, _) => 0xb9b9b9ff,
            _ => 0x888888ff,
        };
        let matched = ink("editorBracketMatch.foreground", 0);
        Self {
            levels: (1..=6).filter_map(|number| seen(bracket(number))).collect(),
            guides: (1..=6).filter_map(guide).collect(),
            alone: ink("editorBracketHighlight.unexpectedBracket.foreground", alone),
            fill: ink("editorBracketMatch.background", 0x0064001a),
            border: ink("editorBracketMatch.border", border),
            matched: seen(matched),
            ruler: ink("editorOverviewRuler.bracketMatchForeground", 0xa0a0a0ff),
        }
    }
}
