//! What extensions draw in the modified text of a comparison, line by line.
//! The rows are elements, so everything here becomes a style or an element.
use super::{colors::Colored, *};
use crate::workbench::{
    decorations::{
        Drawn, lines_of,
        look::{Border, Content, Inks, Length, Scale, Skin},
    },
    fonts::Letters,
    hovers::art,
};
use gpui::{
    AnyElement, App, HighlightStyle, Hsla, ObjectFit, Rgba, SharedString, StyledImage, StyledText,
    img,
};
use gpui_kit::component::input::Rope;

/// The space for pictures beside the line numbers.
pub(super) const ICONS: Pixels = px(15.);

/// What one line has.
#[derive(Default)]
pub(super) struct Extras {
    pub letters: Vec<Vec<Colored>>,
    /// The colors behind the whole line.
    pub behind: Vec<Hsla>,
    pub frames: Vec<(Range<usize>, Frame)>,
    pub notes: Vec<Note>,
    /// The picture beside its number.
    pub icon: Option<SharedString>,
}

/// A text or a picture at a letter.
#[derive(Clone)]
pub(super) struct Note {
    pub at: usize,
    /// Whether the cursor at this place is in front of it.
    pub after: bool,
    pub content: Arc<Content>,
}

/// The border around some letters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Frame {
    pub widths: gpui::Edges<Pixels>,
    pub radius: Pixels,
    pub color: Hsla,
    pub dashed: bool,
}

impl Frame {
    fn of(skin: &Skin, inks: &Inks) -> Option<Self> {
        let scale = Scale {
            em: px(line::TEXT),
            letter: px(line::TEXT) * 0.6,
            whole: px(LINE),
        };
        let outline = || {
            // An outline takes no space elsewhere. Here it is a border.
            skin.outline.as_ref().map(|outline| Border {
                width: [outline.width; 4],
                color: outline.color.clone(),
                dashed: outline.dashed,
            })
        };
        let border = skin.border.clone().or_else(outline)?;
        let radius = skin.radius.map_or(px(0.), |corners| scale.get(corners[0]));
        Some(Self {
            widths: scale.edges(Some(border.width)),
            radius,
            color: inks.or_text(border.color.as_ref()),
            dashed: border.dashed,
        })
    }

    /// Put it around a part of its letters, which is the first one, the last
    /// one or something between them.
    pub fn around(&self, part: AnyElement, first: bool, last: bool) -> AnyElement {
        let side = |on: bool, width: Pixels| if on { width } else { px(0.) };
        let frame = div()
            .absolute()
            .inset_0()
            .border_t(self.widths.top)
            .border_b(self.widths.bottom)
            .border_l(side(first, self.widths.left))
            .border_r(side(last, self.widths.right))
            .rounded_l(side(first, self.radius))
            .rounded_r(side(last, self.radius))
            .border_color(self.color)
            .when(self.dashed, |frame| frame.border_dashed());
        let part = div().relative().flex_shrink_0().child(part);
        part.child(frame).into_any_element()
    }
}

/// Everything in a line of the text, with places from its start.
pub(super) fn line(drawn: &Drawn, text: &Rope, line: &Range<usize>, inks: &Inks) -> Extras {
    let mut extras = Extras::default();
    let mut first = None;
    for kind in drawn.kinds.iter() {
        let skin = &kind.look.skin;
        let background = skin.background.as_deref().and_then(|name| inks.get(name));
        let style = HighlightStyle {
            background_color: background.filter(|_| !kind.whole),
            ..skin.highlight(None, inks)
        };
        let frame = Frame::of(skin, inks).filter(|_| !kind.whole);
        let mut letters = vec![];
        for span in kind.spans.within(line.clone()) {
            let range = match kind.whole {
                true => lines_of(&span.range, text),
                false => span.range.clone(),
            };
            let part = range.start.max(line.start)..range.end.min(line.end);
            if part.start > part.end {
                continue;
            }
            if let Some(badge) = &kind.look.gutter
                && first.is_none_or(|order| kind.order < order)
            {
                first = Some(kind.order);
                extras.icon = Some(badge.picture.clone());
            }
            if kind.whole {
                extras.behind.extend(background);
            }
            let part = part.start - line.start..part.end - line.start;
            if !part.is_empty() {
                letters.push((part.clone(), style));
                extras.frames.extend(frame.map(|frame| (part, frame)));
            }
        }
        if style != HighlightStyle::default() && !letters.is_empty() {
            extras.letters.push(letters);
        }
        let contents = kind.contents(text, Some(line.clone())).into_iter();
        let contents = contents.filter(|(at, ..)| line.start <= *at && *at <= line.end);
        extras
            .notes
            .extend(contents.map(|(at, after, content)| Note {
                at: at - line.start,
                after,
                content,
            }));
    }
    extras
}

/// The backgrounds of extensions in front of those of changes. Both can be
/// translucent, and both stay visible as in a file.
pub(super) fn over(styles: &[Colored], changes: &[Colored]) -> Vec<Colored> {
    let color = |style: &HighlightStyle| style.background_color.map(Rgba::from);
    let mut both = vec![];
    for (range, style) in styles {
        let Some(top) = color(style) else {
            continue;
        };
        for (at, change) in changes {
            let part = range.start.max(at.start)..range.end.min(at.end);
            let Some(below) = color(change).filter(|_| !part.is_empty()) else {
                continue;
            };
            let rest = below.a * (1. - top.a);
            let a = top.a + rest;
            let mix = |top_part: f32, part: f32| (top_part * top.a + part * rest) / a.max(0.001);
            let color = Rgba {
                r: mix(top.r, below.r),
                g: mix(top.g, below.g),
                b: mix(top.b, below.b),
                a,
            };
            let style = HighlightStyle {
                background_color: Some(color.into()),
                ..Default::default()
            };
            both.push((part, style));
        }
    }
    both
}

/// A picture beside the number of a line, after the numbers of the other text.
pub(super) fn icon(picture: &SharedString, after: Pixels) -> AnyElement {
    img(art::stored(Some(picture.clone())))
        .object_fit(ObjectFit::Contain)
        .absolute()
        .left(after + px(1.))
        .top((px(LINE) - ICONS) / 2.)
        .size(ICONS - px(1.))
        .into_any_element()
}

/// A text or a picture between the letters.
pub(super) fn chip(content: &Content, cx: &App) -> AnyElement {
    let inks = Inks::new(cx);
    let around = Letters {
        font: gpui::font(cx.theme().mono_font_family.clone()),
        size: px(line::TEXT),
    };
    let letters = content.letters(&around, cx);
    let system = cx.text_system();
    let scale = Scale {
        em: letters.size,
        letter: system.layout_width(system.resolve_font(&letters.font), letters.size, '0'),
        whole: px(LINE),
    };
    let get = |length: Length| scale.get(length);
    let skin = &content.skin;
    let mut style = skin.highlight(Some(scale), &inks);
    let color = style.color.take().unwrap_or(inks.text);
    let opacity = skin.opacity.unwrap_or(1.);
    style.fade_out = None;
    let background = skin.background.as_deref().and_then(|name| inks.get(name));
    let (margin, padding) = (scale.edges(content.margin), scale.edges(content.padding));
    let corners = scale.corners(skin.radius);
    let mut chip = div()
        .flex_shrink_0()
        .font(letters.font)
        .text_size(letters.size)
        .text_color(color)
        .opacity(opacity)
        .mt(margin.top)
        .mr(margin.right)
        .mb(margin.bottom)
        .ml(margin.left)
        .pt(padding.top)
        .pr(padding.right)
        .pb(padding.bottom)
        .pl(padding.left)
        .rounded_tl(corners.top_left)
        .rounded_tr(corners.top_right)
        .rounded_br(corners.bottom_right)
        .rounded_bl(corners.bottom_left)
        .when_some(background, |chip, color| chip.bg(color))
        .when_some(content.width, |chip, width| chip.w(get(width)))
        .when_some(content.height, |chip, height| chip.h(get(height)));
    if let Some(border) = &skin.border {
        let widths = scale.edges(Some(border.width));
        chip = chip
            .border_t(widths.top)
            .border_r(widths.right)
            .border_b(widths.bottom)
            .border_l(widths.left)
            .border_color(inks.or_text(border.color.as_ref()))
            .when(border.dashed, |chip| chip.border_dashed());
    }
    if let Some(text) = content.text.clone().filter(|text| !text.is_empty()) {
        let all = 0..text.len();
        chip = chip.child(StyledText::new(text).with_highlights([(all, style)]));
    } else if let Some(icon) = &content.icon {
        chip = chip.child(img(art::stored(Some(icon.clone()))).max_h(px(LINE)));
    }
    if !content.floats {
        return chip.into_any_element();
    }
    let [x, y] = content.shift.unwrap_or_default().map(get);
    let chip = chip.absolute().left(x).top(y);
    div()
        .relative()
        .flex_shrink_0()
        .w(px(0.))
        .h(px(LINE))
        .child(chip)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::decorations::{
        Drawing,
        spans::{Span, Spans},
    };
    use serde_json::json;

    #[test]
    fn a_change_and_an_extension_can_color_the_same_letters() {
        let ink = |color: u32| HighlightStyle {
            background_color: Some(gpui::rgba(color).into()),
            ..Default::default()
        };
        let plain = HighlightStyle::default();
        let styles = [
            (0..4, ink(0xff0000ff)),
            (4..6, plain),
            (6..9, ink(0xff000080)),
        ];
        let changes = [(2..7, ink(0x0000ffff)), (8..8, ink(0x0000ffff))];
        let both = over(&styles, &changes);
        assert_eq!(both.len(), 2);
        assert_eq!(both[0], (2..4, ink(0xff0000ff)));
        assert_eq!(both[1].0, 6..7);
        let mixed = Rgba::from(both[1].1.background_color.unwrap());
        assert!((mixed.r - 0.5).abs() < 0.01 && (mixed.b - 0.5).abs() < 0.01);
        assert!((mixed.a - 1.).abs() < 0.01);
    }

    #[test]
    fn a_line_has_the_parts_of_all_kinds_in_it() {
        let text = Rope::from("one\ntwo three\nfour");
        let kind = |order, whole, range: Range<usize>, look| Drawing {
            whole,
            order,
            light: false,
            look: Rc::new(serde_json::from_value(look).unwrap()),
            spans: Rc::new(Spans::new(vec![Span {
                range,
                own: None,
                says: None,
            }])),
            own: Rc::new([]),
        };
        let drawn = Drawn {
            kinds: Rc::new([
                kind(
                    2,
                    true,
                    5..5,
                    json!({"background": "#ff0000", "gutter": {"picture": "a.svg"},
                        "after": {"text": "note"}}),
                ),
                kind(
                    1,
                    false,
                    2..8,
                    json!({"color": "#00ff00", "border": {"width": [1, 1, 1, 1]},
                        "gutter": {"picture": "b.svg"}, "before": {"text": "x"}}),
                ),
            ]),
            rooms: Default::default(),
        };
        let colors = Default::default();
        let inks = Inks::with(&colors, gpui::white());
        let of = |range| line(&drawn, &text, &range, &inks);
        let second = of(4..13);
        assert_eq!(second.behind.len(), 1);
        assert_eq!(second.icon.as_deref(), Some("b.svg"));
        let ranges: Vec<_> = second
            .letters
            .iter()
            .flatten()
            .map(|(at, _)| at.clone())
            .collect();
        assert_eq!((ranges.len(), &ranges[0]), (1, &(0..4)));
        assert_eq!(second.frames[0].0, 0..4);
        let notes: Vec<_> = second
            .notes
            .iter()
            .map(|note| (note.at, note.after))
            .collect();
        assert_eq!(notes, [(9, true)]);
        // The other text stands where its range begins, in the first line.
        let first = of(0..3);
        let notes: Vec<_> = first
            .notes
            .iter()
            .map(|note| (note.at, note.after))
            .collect();
        assert_eq!((notes, first.behind.len()), (vec![(2, false)], 0));
        let last = of(14..18);
        assert!(last.letters.is_empty() && last.notes.is_empty() && last.icon.is_none());
    }
}
