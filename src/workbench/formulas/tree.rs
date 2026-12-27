//! What a formula consists of. The extension host reads the source, because
//! the preview of Markdown files needs the same there.
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize)]
pub(super) struct Rule {
    pub at: usize,
    #[serde(default)]
    pub dashed: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub(super) struct Line {
    pub cells: Vec<Node>,
    /// More room below, in ems.
    #[serde(default)]
    pub gap: f32,
    pub tag: Option<Node>,
}

/// A part of a formula. A `style` is 0 in a line of its own, 1 in a text, and
/// 2 or 3 for small parts. Lengths are in ems.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "k", rename_all = "lowercase")]
pub(super) enum Node {
    Row {
        items: Vec<Node>,
    },
    Sign {
        text: String,
        #[serde(default)]
        large: bool,
        /// The height of a bracket that has one of its own.
        size: Option<f32>,
        /// As high as the brackets around it.
        #[serde(default)]
        grows: bool,
    },
    Text {
        text: String,
        font: Option<String>,
    },
    Space {
        width: f32,
    },
    Rule {
        width: f32,
        height: f32,
    },
    Frac {
        top: Box<Node>,
        bottom: Box<Node>,
        style: u8,
        bar: Option<f32>,
        #[serde(default)]
        left: String,
        #[serde(default)]
        right: String,
    },
    Root {
        body: Box<Node>,
        degree: Option<Box<Node>>,
    },
    Script {
        base: Box<Node>,
        sub: Option<Box<Node>>,
        sup: Option<Box<Node>>,
        /// Above and below instead of on the right.
        #[serde(default)]
        stacked: bool,
    },
    Accent {
        base: Box<Node>,
        mark: String,
        #[serde(default)]
        grows: bool,
        #[serde(default)]
        below: bool,
    },
    Arrow {
        mark: String,
        above: Box<Node>,
        below: Option<Box<Node>>,
    },
    Fence {
        #[serde(default)]
        left: String,
        #[serde(default)]
        right: String,
        body: Box<Node>,
    },
    Class {
        body: Box<Node>,
    },
    Style {
        style: Option<u8>,
        scale: Option<f32>,
        body: Box<Node>,
    },
    Color {
        color: Option<String>,
        back: Option<String>,
        border: Option<String>,
        body: Box<Node>,
    },
    Box {
        kind: String,
        body: Box<Node>,
    },
    Raise {
        height: f32,
        body: Box<Node>,
    },
    Phantom {
        body: Box<Node>,
        #[serde(default)]
        flat: bool,
        #[serde(default)]
        narrow: bool,
        #[serde(default)]
        shown: bool,
        #[serde(default)]
        side: String,
    },
    Table {
        kind: String,
        align: String,
        rows: Vec<Line>,
        #[serde(default)]
        bars: Vec<Rule>,
        #[serde(default)]
        lines: Vec<Rule>,
        style: u8,
    },
    Tagged {
        body: Box<Node>,
        tag: Box<Node>,
    },
}

/// The color with a name of CSS or with digits.
pub(super) fn color(text: &str) -> Option<gpui::Hsla> {
    let digits = match text {
        _ if text.starts_with('#') => &text[1..],
        "black" => "000000",
        "white" => "ffffff",
        "red" => "ff0000",
        "lime" => "00ff00",
        "green" => "008000",
        "blue" => "0000ff",
        "yellow" => "ffff00",
        "cyan" | "aqua" => "00ffff",
        "magenta" | "fuchsia" => "ff00ff",
        "gray" | "grey" => "808080",
        "lightgray" | "lightgrey" => "d3d3d3",
        "darkgray" | "darkgrey" => "a9a9a9",
        "silver" => "c0c0c0",
        "maroon" => "800000",
        "darkred" => "8b0000",
        "crimson" => "dc143c",
        "tomato" => "ff6347",
        "salmon" => "fa8072",
        "pink" => "ffc0cb",
        "orange" => "ffa500",
        "darkorange" => "ff8c00",
        "gold" => "ffd700",
        "brown" => "a52a2a",
        "olive" => "808000",
        "darkgreen" => "006400",
        "forestgreen" => "228b22",
        "limegreen" => "32cd32",
        "lightgreen" => "90ee90",
        "teal" => "008080",
        "turquoise" => "40e0d0",
        "navy" => "000080",
        "darkblue" => "00008b",
        "royalblue" => "4169e1",
        "steelblue" => "4682b4",
        "lightblue" => "add8e6",
        "skyblue" => "87ceeb",
        "purple" => "800080",
        "violet" => "ee82ee",
        "indigo" => "4b0082",
        "orchid" => "da70d6",
        _ => return None,
    };
    let twice = |digits: &str| digits.chars().flat_map(|digit| [digit, digit]).collect();
    let digits: String = match digits.len() {
        3 | 4 => twice(digits),
        6 | 8 => digits.to_owned(),
        _ => return None,
    };
    let value = u32::from_str_radix(&digits, 16).ok()?;
    let value = if digits.len() == 6 {
        value << 8 | 0xff
    } else {
        value
    };
    Some(gpui::rgba(value).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_have_names_or_digits() {
        let red = Some(gpui::rgb(0xff0000).into());
        assert_eq!([color("red"), color("#f00"), color("#ff0000")], [red; 3]);
        assert_eq!(color("#ff000080").unwrap().a, 128. / 255.);
        assert_eq!(
            [color("nocolor"), color("#12"), color("#gg0000")],
            [None; 3]
        );
    }
}
