//! Colors that only one part of the window has, by their names in VS Code.
use super::*;
use gpui::Rgba;

/// A color of the theme on a surface, or another one.
pub fn color(cx: &App, name: &str, surface: u32, usual: u32) -> u32 {
    named_color(cx, name, surface).unwrap_or(usual)
}

/// A color of VS Code on a surface. High contrast has no value for some, which
/// then look like text.
pub fn named(cx: &App, name: &str, surface: u32) -> u32 {
    debug_assert!(cx.global::<Active>().colors.contains_key(name), "{name}");
    color(cx, name, surface, palette(cx).text)
}

/// A color that may be translucent, or invisible in themes without it.
pub fn line(cx: &App, name: &str) -> Rgba {
    gpui::rgba(ink(cx, name, 0, 0))
}

/// The first of these lines that the theme has.
pub fn first_line(cx: &App, names: &[&str]) -> Rgba {
    let all = names.iter().map(|name| ink(cx, name, 0, 0));
    gpui::rgba(all.into_iter().find(|color| color & 0xff != 0).unwrap_or(0))
}

/// The color behind marked text. Themes of high contrast have a line around it
/// instead. Text that can't have one gets a shade of that color.
pub fn mark(cx: &App, name: &str, alpha: u32) -> u32 {
    let line = name.replace("Background", "Border");
    let shade = |color: u32| color & !0xff | alpha;
    let named = |name: &str| Some(ink(cx, name, 0, 0)).filter(|color| *color != 0);
    named(name)
        .or_else(|| named(&line).map(shade))
        .or_else(|| named("contrastActiveBorder").map(shade))
        .unwrap_or(0)
}

/// The buttons of extensions. Install and Update stand out.
pub fn extension_button(cx: &App, prominent: bool) -> Palette {
    let p = palette(cx);
    let name = |part: &str| match prominent {
        true => format!("extensionButton.prominent{part}"),
        false => format!("extensionButton.{}{}", part[..1].to_lowercase(), &part[1..]),
    };
    let named = |part: &str, usual| color(cx, &name(part), p.editor, usual);
    Palette {
        button: named("Background", p.button),
        button_text: named("Foreground", p.button_text),
        button_hover: named("HoverBackground", p.button_hover),
        button_line: match prominent {
            true => p.button_line,
            false => ink(cx, "extensionButton.border", 0, 0),
        },
        ..p
    }
}

/// The background, text and border of a remark about the text of a field.
pub fn validation(cx: &App, kind: &str, surface: u32) -> [u32; 3] {
    let p = palette(cx);
    let name = |part: &str| format!("inputValidation.{kind}{part}");
    let back = color(cx, &name("Background"), surface, surface);
    let text = color(cx, &name("Foreground"), back, p.text);
    [
        back,
        text,
        color(cx, &name("Border"), surface, p.input_border),
    ]
}

/// Fields that have colors of their own, such as `settings.textInputBackground`.
pub fn field(cx: &App, prefix: &str, p: Palette) -> Palette {
    let input = color(cx, &format!("{prefix}Background"), p.editor, p.input);
    Palette {
        input,
        input_text: color(cx, &format!("{prefix}Foreground"), input, p.input_text),
        edge: ink(cx, &format!("{prefix}Border"), 0, 0),
        ..p
    }
}

/// The color of a file by the letters of its status in Git.
pub fn git(cx: &App, status: &str, surface: u32) -> Option<u32> {
    let p = palette(cx);
    let (kind, usual) = match status {
        "U" => ("untracked", p.added),
        "A" => ("added", p.added),
        "D" => ("deleted", 0xef7777),
        "R" | "C" => ("renamed", p.added),
        "!" => ("conflicting", 0xef7777),
        "" => return None,
        _ => ("modified", p.modified),
    };
    let name = format!("gitDecoration.{kind}ResourceForeground");
    Some(color(cx, &name, surface, usual))
}

/// What is special about a tab.
#[derive(Clone, Copy, Default)]
pub struct TabState {
    pub active: bool,
    /// Whether its editor group has the keyboard.
    pub focused: bool,
    /// Changed files have a line, if a setting asks for it.
    pub marked: bool,
    /// The last pinned one before others.
    pub last_pinned: bool,
}

pub struct Tab {
    pub back: u32,
    pub text: u32,
    pub hover_back: u32,
    pub hover_text: u32,
    pub top: Rgba,
    pub side: Rgba,
    pub bottom: Rgba,
    pub hover_bottom: Rgba,
}

impl Tab {
    pub fn new(cx: &App, state: TabState) -> Self {
        let p = palette(cx);
        let TabState {
            active, focused, ..
        } = state;
        // Another group has names like `tab.unfocusedActiveBackground`.
        let name = |part: &str| match focused {
            true => format!("tab.{part}"),
            false => {
                let (first, rest) = part.split_at(1);
                format!("tab.unfocused{}{rest}", first.to_uppercase())
            }
        };
        let named = |part: &str, surface, usual| color(cx, &name(part), surface, usual);
        let (back, text) = match active {
            true => ("activeBackground", "activeForeground"),
            false => ("inactiveBackground", "inactiveForeground"),
        };
        let back = named(back, p.editor, if active { p.tab } else { p.inactive_tab });
        let text = named(text, back, if active { p.tab_text } else { p.dim });
        let hover_back = match active {
            true => back,
            false => named("hoverBackground", p.editor, back),
        };
        let top = match (state.marked, active) {
            (true, true) => line(cx, &name("activeModifiedBorder")),
            (true, false) => line(cx, &name("inactiveModifiedBorder")),
            (false, true) => line(cx, &name("activeBorderTop")),
            (false, false) => Rgba::default(),
        };
        let below = "editorGroupHeader.tabsBorder";
        let bottom = match active {
            true => first_line(cx, &[&name("activeBorder"), below]),
            false => line(cx, below),
        };
        let side = match state.last_pinned {
            true => first_line(
                cx,
                &["tab.lastPinnedBorder", "tab.border", "contrastBorder"],
            ),
            false => first_line(cx, &["tab.border", "contrastBorder"]),
        };
        let hover = line(cx, &name("hoverBorder"));
        Self {
            back,
            text,
            hover_back,
            hover_text: match active {
                true => text,
                false => named("hoverForeground", hover_back, text),
            },
            top,
            side,
            bottom,
            hover_bottom: if hover.a > 0. { hover } else { bottom },
        }
    }
}
