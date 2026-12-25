//! The room between letters for texts and pictures of extensions. The editor
//! has only plain labels in one color there, so it gets labels of spaces, and
//! the contents are drawn over them.
use super::*;
use fonts::Letters;
use gpui::{ShapedLine, TextRun};
use gpui_kit::component::input::InputEditsEvent;
use look::{Align, Content, Inks, Scale};
use lsp_types::InlayHintKind;
use pictures::Picture;
use std::cell::RefCell;

/// More spread letters than these would only slow the editor down.
pub(super) const MOST_SPREAD: usize = 20_000;

/// Characters without ink, from which a label as wide as something else is made.
#[derive(Clone, Copy)]
pub(in crate::workbench) struct Spaces {
    wide: Pixels,
    thin: Option<(char, Pixels)>,
}

impl Spaces {
    pub fn new(letters: &Letters, w: &Window) -> Self {
        let wide = letters.width(' ', w).max(px(1.));
        let thin = ['\u{200a}', '\u{2009}', '\u{202f}', '\u{2006}', '\u{2005}'];
        let thin = thin.map(|c| (c, letters.width(c, w)));
        let thin = thin.into_iter().find(|(_, width)| {
            // Fonts without them can answer with a square.
            *width >= px(0.5) && *width < wide * 0.7
        });
        Self { wide, thin }
    }

    pub fn label(&self, width: Pixels) -> SharedString {
        if width <= px(0.) {
            return SharedString::default();
        }
        let Some((thin, narrow)) = self.thin else {
            return " ".repeat((width / self.wide).ceil() as usize).into();
        };
        let wide = (width / self.wide + 0.01).floor();
        let rest = (width - self.wide * wide).max(px(0.));
        let narrow = (rest / narrow - 0.1).ceil().max(0.) as usize;
        let mut label = " ".repeat(wide as usize);
        label.extend(std::iter::repeat_n(thin, narrow));
        label.into()
    }
}

/// Something between two letters.
#[derive(Clone, Debug)]
pub(in crate::workbench) struct Room {
    at: usize,
    /// Whether the cursor at this place is in front of it.
    after: bool,
    /// What the editor keeps the room free with. Empty for what lies over the
    /// text.
    label: SharedString,
    /// What is drawn there, and how far from its left edge.
    contents: Vec<(Pixels, Arc<Content>)>,
}

impl Room {
    pub fn new(
        at: usize,
        after: bool,
        label: SharedString,
        contents: Vec<(Pixels, Arc<Content>)>,
    ) -> Self {
        Self {
            at,
            after,
            label,
            contents,
        }
    }

    /// What the editor makes of a hint.
    pub fn of(hint: &InlayHint, text: &Rope) -> Self {
        let mut label = String::new();
        if hint.padding_left == Some(true) {
            label.push(' ');
        }
        match &hint.label {
            InlayHintLabel::String(text) => label.push_str(text),
            InlayHintLabel::LabelParts(parts) => {
                label.extend(parts.iter().map(|part| part.value.as_str()));
            }
        }
        if hint.padding_right == Some(true) {
            label.push(' ');
        }
        Self {
            at: text.position_to_offset(&hint.position),
            after: hint.kind != Some(InlayHintKind::PARAMETER),
            label: label.replace(['\n', '\r'], " ").into(),
            contents: vec![],
        }
    }
}

/// How much of a line contents need, by their addresses. They stay in it, so
/// that no other one gets the same address.
#[derive(Default)]
pub(in crate::workbench) struct Fits {
    letters: Option<(Letters, Pixels)>,
    known: HashMap<*const Content, (Arc<Content>, Pixels)>,
}

impl Fits {
    /// The same for these letters, with only what is in use.
    pub fn next(&mut self, letters: &Letters, height: Pixels) -> (Fits, Fits) {
        let now = (letters.clone(), height);
        let mut old = std::mem::take(self);
        if old.letters.as_ref() != Some(&now) {
            old.known.clear();
        }
        let next = Fits {
            letters: Some(now),
            known: HashMap::with_capacity(old.known.len()),
        };
        (old, next)
    }

    pub fn get(&self, content: &Arc<Content>) -> Option<Pixels> {
        self.known
            .get(&Arc::as_ptr(content))
            .map(|(_, width)| *width)
    }

    pub fn keep(&mut self, content: &Arc<Content>, width: Pixels) {
        let kept = (content.clone(), width);
        self.known.insert(Arc::as_ptr(content), kept);
    }
}

/// Where a content was drawn.
pub(in crate::workbench) struct Place {
    pub at: usize,
    pub bounds: Bounds<Pixels>,
    pub hint: Option<hints::Key>,
}

/// Everything between the letters of an editor, in its order.
#[derive(Default)]
pub(in crate::workbench) struct Rooms {
    list: Vec<Room>,
    pub fits: Fits,
    widths: HashMap<SharedString, Pixels>,
    letters: Option<Letters>,
    /// Pictures whose size nobody knows yet.
    pub waiting: Vec<SharedString>,
    /// Where the contents were last drawn.
    pub places: Vec<Place>,
    /// The part of an inlay hint that looks like a link, and whether a click
    /// follows it.
    pub link: Option<(hints::Key, bool)>,
    /// The letters and the height of the lines when all this was last drawn.
    seen: Option<(Letters, Pixels)>,
}

pub(in crate::workbench) type Shared = Rc<RefCell<Rooms>>;

impl Rooms {
    pub fn set(&mut self, mut list: Vec<Room>) {
        list.sort_by_key(|room| (room.at, room.after));
        self.list = list;
    }

    /// The content under the mouse.
    pub fn under(&self, mouse: Point<Pixels>) -> Option<&Place> {
        let mut places = self.places.iter().filter(|_| self.has_contents());
        places.find(|place| place.bounds.contains(&mouse))
    }

    /// A content as it looks now, which is like a link under the mouse.
    pub fn lit(&self, content: Arc<Content>) -> Arc<Content> {
        match self.link {
            Some((key, follows)) if content.hint == Some(key) => Arc::new(content.linked(follows)),
            _ => content,
        }
    }

    pub fn has_contents(&self) -> bool {
        self.list.iter().any(|room| !room.contents.is_empty())
    }

    #[cfg(feature = "smoke")]
    pub fn count(&self) -> usize {
        self.list.iter().map(|room| room.contents.len()).sum()
    }

    /// Whether the letters have changed since. Says so once.
    pub fn is_outdated(&mut self, letters: &Letters, height: Pixels) -> bool {
        let now = (letters.clone(), height);
        let old = self.seen.replace(now.clone());
        self.has_contents() && old.is_some_and(|old| old != now)
    }

    /// Move everything as the editor does it with its hints.
    pub fn edited(&mut self, event: &InputEditsEvent) {
        for (edit, _) in event.edits() {
            let old = edit.start_byte..edit.old_end_byte;
            self.adjust(old, edit.new_end_byte - edit.start_byte);
        }
    }

    fn adjust(&mut self, old: Range<usize>, length: usize) {
        self.list.retain_mut(|room| {
            if old.start < room.at && room.at < old.end {
                return false;
            }
            if room.at >= old.end && (room.at > old.start || room.after) {
                room.at = room.at - old.len() + length;
            }
            true
        });
        self.list.sort_by_key(|room| (room.at, room.after));
    }

    fn width(&mut self, label: &SharedString, letters: &Letters, w: &Window) -> Pixels {
        if self.letters.as_ref() != Some(letters) {
            self.widths.clear();
            self.letters = Some(letters.clone());
        }
        if let Some(width) = self.widths.get(label) {
            return *width;
        }
        let width = shape(label, letters, Default::default(), w).width;
        self.widths.insert(label.clone(), width);
        width
    }

    /// How wide everything is that comes after the cursor at a place.
    pub fn behind(&mut self, at: usize, letters: &Letters, w: &Window) -> Pixels {
        let first = (self.list).partition_point(|room| (room.at, room.after) < (at, true));
        let here = self.list[first..].iter().take_while(|room| room.at == at);
        let labels: Vec<_> = here.map(|room| room.label.clone()).collect();
        let widths = labels.iter().map(|label| self.width(label, letters, w));
        widths.fold(px(0.), |sum, width| sum + width)
    }

    /// The contents in a part of the text, with how far they are from the
    /// cursor at their place.
    pub fn within(
        &mut self,
        shown: Range<usize>,
        letters: &Letters,
        w: &Window,
    ) -> Vec<(usize, Pixels, Arc<Content>)> {
        let first = self.list.partition_point(|room| room.at < shown.start);
        let last = self.list.partition_point(|room| room.at <= shown.end);
        let mut found = vec![];
        let mut from = first;
        while from < last {
            let at = self.list[from].at;
            let count = self.list[from..last]
                .iter()
                .take_while(|room| room.at == at);
            let to = from + count.count();
            if self.list[from..to]
                .iter()
                .any(|room| !room.contents.is_empty())
            {
                let group = self.list[from..to].to_vec();
                let widths: Vec<_> = group
                    .iter()
                    .map(|room| self.width(&room.label, letters, w))
                    .collect();
                let before = group.iter().zip(&widths).filter(|(room, _)| !room.after);
                let mut x = before.fold(px(0.), |x, (_, width)| x - *width);
                for (room, width) in group.into_iter().zip(widths) {
                    let contents = room.contents.into_iter();
                    found.extend(contents.map(|(inset, content)| (at, x + inset, content)));
                    x += width;
                }
            }
            from = to;
        }
        found
    }
}

fn shape(
    text: &SharedString,
    letters: &Letters,
    style: gpui::HighlightStyle,
    w: &Window,
) -> ShapedLine {
    let run = TextRun {
        len: text.len(),
        font: letters.font.clone(),
        color: style.color.unwrap_or_default(),
        background_color: None,
        underline: style.underline,
        strikethrough: style.strikethrough,
    };
    w.text_system()
        .shape_line(text.clone(), letters.size, &[run], None)
}

/// The letters of a line, which others line up with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Ruler {
    pub height: Pixels,
    pub em: Pixels,
    ascent: Pixels,
    descent: Pixels,
}

impl Ruler {
    pub fn new(letters: &Letters, height: Pixels, w: &Window) -> Self {
        let line = shape(&"x".into(), letters, Default::default(), w);
        Self {
            height,
            em: letters.size,
            ascent: line.ascent,
            descent: line.descent,
        }
    }

    /// How far the letters stand below the top of the line.
    fn baseline(&self) -> Pixels {
        (self.height - self.ascent - self.descent) / 2. + self.ascent
    }
}

/// A content with all its lengths in pixels.
pub(in crate::workbench) struct Fitted {
    pub content: Arc<Content>,
    line: Option<ShapedLine>,
    picture: Option<Picture>,
    /// The letters of its own.
    ruler: Ruler,
    margin: Edges<Pixels>,
    pub border: Edges<Pixels>,
    padding: Edges<Pixels>,
    pub corners: gpui::Corners<Pixels>,
    /// With its padding and its border.
    size: Size<Pixels>,
    /// Whether it is a box, and not only a part of the line.
    is_box: bool,
    shift: Point<Pixels>,
    lift: Lift,
}

/// How a content stands in its line.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Lift {
    On(Pixels),
    Middle,
    Top,
    Bottom,
}

impl Fitted {
    pub fn new(
        content: &Arc<Content>,
        picture: Option<Picture>,
        editor: &Letters,
        height: Pixels,
        inks: &Inks,
        w: &Window,
        cx: &App,
    ) -> Self {
        let letters = content.letters(editor, cx);
        let ruler = Ruler::new(&letters, height, w);
        let scale = Scale::new(&letters, height, w);
        let mut style = content.skin.highlight(Some(scale), inks);
        style.color = Some(style.color.unwrap_or(inks.text));
        if let (Some(fade), Some(color)) = (style.fade_out, &mut style.color) {
            color.fade_out(fade);
        }
        let text = content.text.as_ref().filter(|text| !text.is_empty());
        let line = text.map(|text| shape(text, &letters, style, w));
        let border = match &content.skin.border {
            Some(border) => scale.edges(Some(border.width)),
            None => Edges::default(),
        };
        let padding = scale.edges(content.padding);
        let around = size(
            border.left + border.right + padding.left + padding.right,
            border.top + border.bottom + padding.top + padding.bottom,
        );
        let inner = match (&line, &picture) {
            (Some(line), _) => size(line.width, height),
            (_, Some(picture)) => size(picture.size.width, height.max(picture.size.height)),
            _ => size(px(0.), px(0.)),
        };
        let is_box = content.width.is_some() || content.height.is_some();
        // With a border, VS Code counts it into the size that was asked for.
        let outer = |asked: Option<look::Length>, inner: Pixels, around: Pixels| match asked {
            Some(asked) if content.skin.border.is_some() => scale.get(asked).max(around),
            Some(asked) => scale.get(asked).max(px(0.)) + around,
            None => inner + around,
        };
        let size = size(
            outer(content.width, inner.width, around.width),
            match is_box {
                true => outer(content.height, inner.height, around.height),
                false => ruler.ascent + ruler.descent + around.height,
            },
        );
        let shift = content.shift.unwrap_or_default().map(|by| scale.get(by));
        Self {
            content: content.clone(),
            line,
            picture,
            ruler,
            margin: scale.edges(content.margin),
            border,
            padding,
            corners: scale.corners(content.skin.radius),
            size,
            is_box,
            shift: point(shift[0], shift[1]),
            lift: match &content.align {
                Some(Align::Raised(by)) => Lift::On(scale.get(*by)),
                Some(Align::Named(name)) => match name.as_str() {
                    "middle" => Lift::Middle,
                    "top" | "text-top" => Lift::Top,
                    "bottom" | "text-bottom" => Lift::Bottom,
                    "super" => Lift::On(editor.size * 0.33),
                    "sub" => Lift::On(editor.size * -0.2),
                    _ => Lift::On(px(0.)),
                },
                None => Lift::On(px(0.)),
            },
        }
    }

    /// How much of the line it needs.
    pub fn room(&self) -> Pixels {
        (self.margin.left + self.size.width + self.margin.right).max(px(0.))
    }

    /// How far its letters are below its top.
    fn baseline(&self) -> Option<Pixels> {
        let above = self.border.top + self.padding.top;
        if !self.is_box {
            return Some(above + self.ruler.ascent);
        }
        let letters = self.ruler.baseline();
        match (&self.line, &self.picture) {
            (Some(_), _) => Some(above + letters),
            (_, Some(picture)) => Some(above + letters.max(picture.size.height)),
            _ => None,
        }
    }

    /// Where it is in a line of the editor, from its left edge on.
    pub fn bounds(&self, left: Pixels, top: Pixels, editor: &Ruler) -> Bounds<Pixels> {
        let line = top + editor.baseline();
        let height = self.size.height;
        let y = match self.lift {
            Lift::On(by) => {
                // An empty box stands on the line.
                let below = height + self.margin.bottom;
                line - self.baseline().unwrap_or(below) - by
            }
            // As high as the middle of a small letter.
            Lift::Middle => line - editor.em * 0.26 - height / 2.,
            Lift::Top => top + self.margin.top,
            Lift::Bottom => top + editor.height - height - self.margin.bottom,
        };
        let corner = point(left + self.margin.left, y);
        Bounds::new(corner + self.shift, self.size)
    }

    /// Draw the text or the picture into its box.
    pub fn paint(&self, bounds: Bounds<Pixels>, w: &mut Window, cx: &mut App) {
        let left = bounds.left() + self.border.left + self.padding.left;
        let Some(baseline) = self.baseline() else {
            return;
        };
        let line = bounds.top() + baseline;
        if let Some(text) = &self.line {
            let top = line - self.ruler.baseline();
            let _ = text.paint(
                point(left, top),
                self.ruler.height,
                gpui::TextAlign::Left,
                None,
                w,
                cx,
            );
        } else if let Some(Picture { image, size }) = &self.picture {
            let place = Bounds::new(point(left, line - size.height), *size);
            let _ = w.paint_image(place, place, Default::default(), image.clone(), 0, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(at: usize, after: bool, label: &str) -> Room {
        let content = (!label.is_empty()).then(|| (px(0.), Default::default()));
        Room::new(
            at,
            after,
            label.to_owned().into(),
            content.into_iter().collect(),
        )
    }

    fn places(rooms: &Rooms) -> Vec<(usize, bool)> {
        rooms
            .list
            .iter()
            .map(|room| (room.at, room.after))
            .collect()
    }

    #[test]
    fn labels_are_as_wide_as_what_they_make_room_for() {
        let spaces = Spaces {
            wide: px(8.),
            thin: Some(('\u{200a}', px(1.5))),
        };
        let label = |width| spaces.label(px(width)).to_string();
        assert_eq!(label(0.), "");
        assert_eq!(label(-3.), "");
        assert_eq!(label(16.), "  ");
        assert_eq!(label(19.), "  \u{200a}\u{200a}");
        assert_eq!(label(1.), "\u{200a}");
        let plain = Spaces {
            thin: None,
            ..spaces
        };
        assert_eq!(plain.label(px(17.)), "   ");
    }

    /// The same cases as in the tests of the editor's own hints.
    #[test]
    fn rooms_move_with_the_text_as_hints_of_the_editor_do() {
        let mut rooms = Rooms::default();
        rooms.set(vec![room(16, false, "x"), room(5, true, "i")]);
        assert_eq!(places(&rooms), [(5, true), (16, false)]);
        rooms.adjust(5..5, 1);
        rooms.adjust(17..17, 1);
        assert_eq!(places(&rooms), [(6, true), (17, false)]);
        rooms.adjust(2..6, 2);
        rooms.adjust(17..19, 0);
        assert_eq!(places(&rooms), [(4, true), (15, false)]);
        rooms.adjust(3..5, 0);
        assert_eq!(places(&rooms), [(13, false)]);
    }

    #[test]
    fn widths_are_known_as_long_as_the_letters_stay() {
        let letters = |size: f32| Letters {
            font: gpui::font("Mono"),
            size: px(size),
        };
        let (one, two) = (Arc::new(Content::default()), Arc::new(Content::default()));
        let mut fits = Fits::default();
        let (_, mut next) = fits.next(&letters(13.), px(20.));
        next.keep(&one, px(4.));
        fits = next;
        let (old, mut next) = fits.next(&letters(13.), px(20.));
        assert_eq!((old.get(&one), old.get(&two)), (Some(px(4.)), None));
        next.keep(&two, px(5.));
        fits = next;
        let (old, next) = fits.next(&letters(13.), px(20.));
        assert_eq!((old.get(&one), old.get(&two)), (None, Some(px(5.))));
        fits = next;
        fits.keep(&two, px(5.));
        let (old, _) = fits.next(&letters(15.), px(20.));
        assert_eq!(old.get(&two), None);
    }

    #[test]
    fn hints_become_the_labels_that_the_editor_draws() {
        let text = Rope::from("ab\ncd");
        let hint = InlayHint {
            position: Position::new(1, 1),
            label: InlayHintLabel::String("a\nb".into()),
            kind: Some(InlayHintKind::PARAMETER),
            padding_left: Some(true),
            padding_right: None,
            text_edits: None,
            tooltip: None,
            data: None,
        };
        let room = Room::of(&hint, &text);
        assert_eq!((room.at, room.after, &*room.label), (4, false, " a b"));
    }
}
