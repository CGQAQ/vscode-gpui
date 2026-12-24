//! How extensions want ranges to look, and what stands beside them. The host
//! has read their CSS already.
use super::*;
use fonts::Letters;
use gpui::{
    BorderStyle, Corners, CursorStyle, Edges, FontStyle, FontWeight, HighlightStyle, Pixels,
    StrikethroughStyle, UnderlineStyle,
};
use serde::{Deserializer, de::Error};

/// A length on the screen, or one that depends on the letters around it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Length {
    Pixels(f32),
    Em(f32),
    Letters(f32),
    /// A part of something else.
    Part(f32),
}

impl Default for Length {
    fn default() -> Self {
        Self::Pixels(0.)
    }
}

impl<'de> Deserialize<'de> for Length {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Number(f32),
            Text(String),
        }
        let text = match Raw::deserialize(from)? {
            Raw::Number(pixels) => return Ok(Self::Pixels(pixels)),
            Raw::Text(text) => text,
        };
        let unit = text.trim_start_matches(|c: char| c.is_ascii_digit() || "+-.".contains(c));
        let number = text[..text.len() - unit.len()].parse::<f32>();
        let number = number.map_err(D::Error::custom)?;
        match unit {
            "em" => Ok(Self::Em(number)),
            "ch" => Ok(Self::Letters(number)),
            "%" => Ok(Self::Part(number / 100.)),
            _ => Err(D::Error::custom("unknown unit")),
        }
    }
}

/// What lengths are relative to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Scale {
    pub em: Pixels,
    pub letter: Pixels,
    pub whole: Pixels,
}

impl Scale {
    pub(in crate::workbench) fn new(letters: &Letters, whole: Pixels, w: &Window) -> Self {
        Self {
            em: letters.size,
            letter: letters.width('0', w),
            whole,
        }
    }

    pub fn get(self, length: Length) -> Pixels {
        match length {
            Length::Pixels(pixels) => px(pixels),
            Length::Em(times) => self.em * times,
            Length::Letters(times) => self.letter * times,
            Length::Part(part) => self.whole * part,
        }
    }

    /// Top, right, bottom and left.
    pub fn edges(self, sides: Option<[Length; 4]>) -> Edges<Pixels> {
        let [top, right, bottom, left] = sides.unwrap_or_default().map(|side| self.get(side));
        Edges {
            top,
            right,
            bottom,
            left,
        }
    }

    pub fn corners(self, corners: Option<[Length; 4]>) -> Corners<Pixels> {
        let [top_left, top_right, bottom_right, bottom_left] = corners
            .unwrap_or_default()
            .map(|corner| self.get(corner).max(px(0.)));
        Corners {
            top_left,
            top_right,
            bottom_right,
            bottom_left,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct Border {
    pub width: [Length; 4],
    pub color: Option<String>,
    #[serde(default)]
    pub dashed: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct Outline {
    pub width: Length,
    pub color: Option<String>,
    #[serde(default)]
    pub offset: Length,
    #[serde(default)]
    pub dashed: bool,
}

pub(crate) fn stroke(dashed: bool) -> BorderStyle {
    match dashed {
        true => BorderStyle::Dashed,
        false => BorderStyle::Solid,
    }
}

/// Lines under, over and through a text.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Strokes {
    pub under: bool,
    pub over: bool,
    pub through: bool,
    wavy: bool,
    color: Option<String>,
    thickness: Option<Length>,
}

/// What ranges and the texts beside them have in common.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Skin {
    pub background: Option<String>,
    pub color: Option<String>,
    pub opacity: Option<f32>,
    pub border: Option<Border>,
    pub radius: Option<[Length; 4]>,
    pub outline: Option<Outline>,
    pub(super) slant: Option<Slant>,
    pub(super) weight: Option<f32>,
    pub line: Option<Strokes>,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) enum Slant {
    Normal,
    Italic,
}

impl Skin {
    /// What the letters themselves look like.
    pub fn highlight(&self, scale: Option<Scale>, inks: &Inks) -> HighlightStyle {
        let line = self.line.as_ref();
        let ink = |line: &Strokes| line.color.as_deref().and_then(|name| inks.get(name));
        let color = self.color.as_deref().and_then(|name| inks.get(name));
        let thickness = |line: &Strokes| match (line.thickness, scale) {
            (Some(Length::Pixels(pixels)), _) => px(pixels),
            (Some(length), Some(scale)) => scale.get(length),
            _ => px(1.),
        };
        HighlightStyle {
            color,
            font_weight: self
                .weight
                .map(|weight| FontWeight(weight.clamp(1., 1000.))),
            font_style: self.slant.map(|slant| match slant {
                Slant::Normal => FontStyle::Normal,
                Slant::Italic => FontStyle::Italic,
            }),
            underline: line.filter(|line| line.under).map(|line| UnderlineStyle {
                thickness: thickness(line),
                color: ink(line).or(color),
                wavy: line.wavy,
            }),
            strikethrough: line
                .filter(|line| line.through)
                .map(|line| StrikethroughStyle {
                    thickness: thickness(line),
                    color: ink(line).or(color),
                }),
            fade_out: self.opacity.map(|opacity| 1. - opacity.clamp(0., 1.)),
            ..Default::default()
        }
    }
}

/// The colors of the theme, for the names in a style.
pub(crate) struct Inks<'a> {
    colors: &'a BTreeMap<String, Option<u32>>,
    /// What a border without a color has.
    pub text: Hsla,
}

impl<'a> Inks<'a> {
    pub fn new(cx: &'a App) -> Self {
        Self {
            colors: &cx.global::<theme::Active>().colors,
            text: gpui::rgb(theme::palette(cx).editor_text).into(),
        }
    }

    #[cfg(test)]
    pub fn with(colors: &'a BTreeMap<String, Option<u32>>, text: Hsla) -> Self {
        Self { colors, text }
    }

    pub fn get(&self, name: &str) -> Option<Hsla> {
        color(name, self.colors)
    }

    pub fn or_text(&self, name: Option<&String>) -> Hsla {
        name.and_then(|name| self.get(name)).unwrap_or(self.text)
    }
}

/// How large a picture in the gutter is.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub(crate) enum Fit {
    Named(Named),
    Length(Length),
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) enum Named {
    Auto,
    Contain,
    Cover,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub(crate) struct Badge {
    pub picture: SharedString,
    #[serde(default)]
    size: Vec<Fit>,
}

impl Badge {
    /// The size of a picture in a box, as `background-size` has it.
    pub fn size(&self, natural: Size<Pixels>, room: Size<Pixels>, letters: Scale) -> Size<Pixels> {
        let ratio = natural.width / natural.height.max(px(0.01));
        let tied = |width: Pixels| size(width, width / ratio);
        let get = |fit: Option<&Fit>, whole: Pixels| match fit {
            Some(Fit::Length(length)) => Some(Scale { whole, ..letters }.get(*length)),
            _ => None,
        };
        let (width, height) = (
            get(self.size.first(), room.width),
            get(self.size.get(1), room.height),
        );
        match (self.size.first(), width, height) {
            (Some(Fit::Named(Named::Contain)), ..) => tied(room.width.min(room.height * ratio)),
            (Some(Fit::Named(Named::Cover)), ..) => tied(room.width.max(room.height * ratio)),
            (_, Some(width), Some(height)) => size(width, height),
            (_, Some(width), None) => tied(width),
            (_, None, Some(height)) => size(height * ratio, height),
            _ => natural,
        }
    }
}

/// How the ranges of one kind look.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Look {
    #[serde(flatten)]
    pub skin: Skin,
    pub spacing: Option<Length>,
    cursor: Option<String>,
    pub overview: Option<String>,
    pub gutter: Option<Badge>,
    #[serde(flatten)]
    pub beside: Beside,
}

impl Look {
    /// Whether there is something to draw behind the text.
    pub fn has_box(&self) -> bool {
        let skin = &self.skin;
        skin.background.is_some()
            || skin.border.is_some()
            || skin.outline.is_some()
            || skin.line.as_ref().is_some_and(|line| line.over)
    }

    pub fn cursor(&self) -> Option<CursorStyle> {
        Some(match self.cursor.as_deref()? {
            "default" | "none" | "help" | "progress" | "wait" => CursorStyle::Arrow,
            "text" => CursorStyle::IBeam,
            "vertical-text" => CursorStyle::IBeamCursorForVerticalLayout,
            "pointer" => CursorStyle::PointingHand,
            "crosshair" | "cell" => CursorStyle::Crosshair,
            "grab" | "move" | "all-scroll" => CursorStyle::OpenHand,
            "grabbing" => CursorStyle::ClosedHand,
            "not-allowed" | "no-drop" => CursorStyle::OperationNotAllowed,
            "context-menu" => CursorStyle::ContextualMenu,
            "copy" => CursorStyle::DragCopy,
            "alias" => CursorStyle::DragLink,
            "col-resize" => CursorStyle::ResizeColumn,
            "row-resize" => CursorStyle::ResizeRow,
            "ew-resize" | "e-resize" | "w-resize" => CursorStyle::ResizeLeftRight,
            "ns-resize" | "n-resize" | "s-resize" => CursorStyle::ResizeUpDown,
            "nwse-resize" | "nw-resize" | "se-resize" => CursorStyle::ResizeUpLeftDownRight,
            "nesw-resize" | "ne-resize" | "sw-resize" => CursorStyle::ResizeUpRightDownLeft,
            _ => return None,
        })
    }
}

/// Texts or pictures beside a range, which are no part of the file.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Beside {
    pub before: Option<Arc<Content>>,
    pub after: Option<Arc<Content>>,
}

impl Beside {
    pub fn speaks(&self) -> bool {
        self.before.is_some() || self.after.is_some()
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct Content {
    pub text: Option<SharedString>,
    pub icon: Option<SharedString>,
    #[serde(flatten)]
    pub skin: Skin,
    pub(super) size: Option<Length>,
    pub(super) family: Option<String>,
    pub margin: Option<[Length; 4]>,
    pub padding: Option<[Length; 4]>,
    pub width: Option<Length>,
    pub height: Option<Length>,
    pub align: Option<Align>,
    /// Lies over the text and takes no room in it.
    pub floats: bool,
    pub shift: Option<[Length; 2]>,
    /// The part of an inlay hint that it is.
    #[serde(skip)]
    pub hint: Option<super::hints::Key>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub(crate) enum Align {
    Raised(Length),
    Named(String),
}

impl Content {
    /// The same as a link, and in the color of links while a click follows it.
    pub fn linked(&self, follows: bool) -> Self {
        let mut content = self.clone();
        content.skin.line = Some(Strokes {
            under: true,
            ..Default::default()
        });
        if follows {
            content.skin.color = Some("editorLink.activeForeground".into());
        }
        content
    }

    /// The letters of the text, next to those of the editor.
    pub(in crate::workbench) fn letters(&self, editor: &Letters, cx: &App) -> Letters {
        let scale = Scale {
            em: editor.size,
            letter: editor.size / 2.,
            whole: editor.size,
        };
        let mut letters = editor.clone();
        if let Some(family) = &self.family {
            let features = letters.font.features;
            letters.font = fonts::find(family, cx);
            letters.font.features = features;
        }
        if let Some(size) = self.size {
            letters.size = scale.get(size).clamp(px(1.), px(100.));
        }
        if let Some(weight) = self.skin.weight {
            letters.font.weight = FontWeight(weight.clamp(1., 1000.));
        }
        if self.skin.slant == Some(Slant::Italic) {
            letters.font.style = FontStyle::Italic;
        }
        letters
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scale() -> Scale {
        Scale {
            em: px(10.),
            letter: px(6.),
            whole: px(40.),
        }
    }

    #[test]
    fn lengths_have_the_units_of_css() {
        let read = |value| serde_json::from_value::<Length>(value).ok();
        let get = |value| read(value).map(|length| scale().get(length));
        assert_eq!(get(json!(3)), Some(px(3.)));
        assert_eq!(get(json!("1.5em")), Some(px(15.)));
        assert_eq!(get(json!("-2ch")), Some(px(-12.)));
        assert_eq!(get(json!("50%")), Some(px(20.)));
        assert_eq!(read(json!("2vh")), None);
        assert_eq!(read(json!("em")), None);
        let edges = scale().edges(Some([
            Length::Pixels(1.),
            Length::Em(1.),
            Length::default(),
            Length::Letters(1.),
        ]));
        assert_eq!(
            (edges.top, edges.right, edges.bottom, edges.left),
            (px(1.), px(10.), px(0.), px(6.))
        );
    }

    #[test]
    fn pictures_in_the_gutter_have_the_size_that_was_asked_for() {
        let at = |list: Value| {
            let badge: Badge =
                serde_json::from_value(json!({"picture": "a", "size": list})).unwrap();
            let size = badge.size(size(px(32.), px(16.)), size(px(20.), px(20.)), scale());
            (f32::from(size.width), f32::from(size.height))
        };
        assert_eq!(at(json!([])), (32., 16.));
        assert_eq!(at(json!(["auto"])), (32., 16.));
        assert_eq!(at(json!(["contain"])), (20., 10.));
        assert_eq!(at(json!(["cover"])), (40., 20.));
        assert_eq!(at(json!(["60%"])), (12., 6.));
        assert_eq!(at(json!(["auto", "50%"])), (20., 10.));
        assert_eq!(at(json!([8, 9])), (8., 9.));
    }

    #[test]
    fn looks_say_what_is_drawn_behind_and_in_the_text() {
        let look: Look = serde_json::from_value(json!({
            "color": "#ff0000", "opacity": 0.25, "slant": "normal", "weight": 700, "cursor": "pointer",
            "line": {"under": true, "wavy": true, "color": "own.color", "thickness": 2},
            "after": {"text": "x", "margin": [0, 0, 0, "3em"], "align": "middle", "size": "0.5em"}
        }))
        .unwrap();
        assert!(!look.has_box());
        assert_eq!(look.cursor(), Some(CursorStyle::PointingHand));
        let colors = [("own.color".to_owned(), Some(0x00ff00ff))].into();
        let inks = Inks {
            colors: &colors,
            text: rgba(0xffffffff).into(),
        };
        let style = look.skin.highlight(None, &inks);
        assert_eq!(style.color, Some(rgba(0xff0000ff).into()));
        assert_eq!(style.fade_out, Some(0.75));
        assert_eq!(style.font_style, Some(FontStyle::Normal));
        let line = style.underline.unwrap();
        assert_eq!((line.thickness, line.wavy), (px(2.), true));
        assert_eq!(line.color, Some(rgba(0x00ff00ff).into()));
        assert_eq!(inks.or_text(None), inks.text);
        let after = look.beside.after.unwrap();
        assert_eq!(after.margin.unwrap()[3], Length::Em(3.));
        assert_eq!(after.align, Some(Align::Named("middle".into())));

        let framed: Look = serde_json::from_value(json!({
            "border": {"width": [0, 0, 2, 0]}, "radius": [3, 3, 3, 3]
        }))
        .unwrap();
        assert!(framed.has_box() && !framed.beside.speaks());
    }
}
