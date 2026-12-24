//! How rows, buttons and prompts of extensions look: with icons that have a
//! name, those of files, or pictures of their own, also between the words.
use super::*;
use crate::{
    host::{StatusPart, TextIcon, TreeIcon},
    workbench::{
        empty_view::{Line, Node},
        quick_access::fuzzy::Marks,
    },
};
use gpui::{AnyElement, App};
use language_status::turning;
use quick_rows::highlighted;

/// A piece of a text with the marks in it, or an icon.
#[derive(Debug, PartialEq)]
enum Piece {
    Text(String, Marks),
    /// The place in the list of icons.
    Icon(usize),
}

fn pieces(text: &str, marks: &Marks, places: impl Iterator<Item = usize>) -> Vec<Piece> {
    let mut all = vec![];
    let mut start = 0;
    let cut = |from: usize, to: usize, all: &mut Vec<Piece>| {
        let Some(part) = text.get(from..to).filter(|part| !part.is_empty()) else {
            return;
        };
        let inside = |mark: &std::ops::Range<usize>| {
            let (a, b) = (mark.start.max(from), mark.end.min(to));
            (a < b).then(|| a - from..b - from)
        };
        let marks = marks.iter().filter_map(inside).collect();
        all.push(Piece::Text(part.to_owned(), marks));
    };
    for (ix, at) in places.enumerate() {
        cut(start, at, &mut all);
        start = start.max(at);
        all.push(Piece::Icon(ix));
    }
    cut(start, text.len(), &mut all);
    all
}

pub(super) struct Colors {
    pub text: u32,
    pub marked: u32,
}

impl Workbench {
    /// An icon by its name, which can turn.
    pub(super) fn named_icon(
        &self,
        (id, glyph, spin): (&str, char, bool),
        size: f32,
        color: u32,
    ) -> Option<gpui::Svg> {
        let art = self.product_icons.glyph(Some(id), Some(glyph))?;
        let picture = icon(&art, size, color);
        Some(if spin { turning(picture) } else { picture })
    }

    /// The picture of a row or a button. `usual` is its color without a color
    /// of its own.
    pub(in crate::workbench) fn item_picture(
        &self,
        look: &TreeIcon,
        open: bool,
        usual: u32,
        surface: u32,
        cx: &App,
    ) -> Option<AnyElement> {
        Some(match look {
            TreeIcon::Glyph {
                id,
                icon,
                color,
                spin,
            } => {
                let own = (color.as_deref()).and_then(|key| theme::named_color(cx, key, surface));
                let color = own.unwrap_or(usual);
                let glyph = self.named_icon((id, *icon, *spin), 16., color)?;
                glyph.into_any_element()
            }
            TreeIcon::File(path) => {
                (self.file_icons).file(path, crate::document::language(path), cx)
            }
            TreeIcon::Folder(path) => {
                let folder = self.file_icons.folder(path, false, open, cx)?;
                folder.into_any_element()
            }
            TreeIcon::Picture([light, dark]) => {
                let light_theme = matches!(
                    cx.global::<theme::Active>().kind.as_str(),
                    "light" | "hcLight"
                );
                gpui::img(if light_theme { light } else { dark }.clone())
                    .size(px(16.))
                    .flex_shrink_0()
                    .into_any_element()
            }
        })
    }

    /// A text on one line, with its icons and what was found in it.
    pub(super) fn icon_text(
        &self,
        text: &str,
        marks: &Marks,
        icons: &[TextIcon],
        colors: Colors,
        size: f32,
    ) -> Div {
        if icons.is_empty() {
            return (div().min_w_0().truncate()).child(highlighted(text, marks, colors.marked));
        }
        let mut line = row().min_w_0().overflow_hidden();
        for piece in pieces(text, marks, icons.iter().map(|icon| icon.at)) {
            line = match piece {
                Piece::Text(text, marks) => {
                    line.child(div().min_w_0().truncate().child(highlighted(
                        &kept_spaces(text),
                        &marks,
                        colors.marked,
                    )))
                }
                Piece::Icon(ix) => {
                    let item = &icons[ix];
                    let look = (item.icon_id.as_str(), item.icon, item.spin);
                    let picture = self.named_icon(look, size, colors.text);
                    line.children(picture.map(|picture| {
                        div()
                            .flex_shrink_0()
                            .when(item.gap, |s| s.mr(px(4.)))
                            .child(picture)
                    }))
                }
            };
        }
        line
    }
}

/// Spaces before an icon would have no width.
fn kept_spaces(text: String) -> String {
    match text.trim_end().len() {
        end if end < text.len() => {
            let spaces = text.len() - end;
            format!("{}{}", &text[..end], "\u{a0}".repeat(spaces))
        }
        _ => text,
    }
}

/// How a field without a list tells its keys. The prompt takes the first place.
const KEYS: &str = "Press 'Enter' to confirm your input or 'Escape' to cancel";

/// The prompt of a text field, which always tells its keys as well.
pub(super) fn with_keys(note: Option<&Line>) -> Line {
    let text = |text: &str| Node {
        parts: vec![StatusPart::Text { text: text.into() }],
        ..Default::default()
    };
    let Some(note) = note else {
        return Line {
            button: false,
            nodes: vec![text(say(KEYS))],
        };
    };
    let slot = '\u{1}';
    let whole = format!("{slot} (Press 'Enter' to confirm or 'Escape' to cancel)");
    let whole = phrase(&whole);
    let (before, after) = whole.split_once(slot).unwrap_or_default();
    let mut nodes = note.nodes.clone();
    if !before.is_empty() {
        nodes.insert(0, text(before));
    }
    nodes.push(text(after));
    Line {
        button: false,
        nodes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_stay_where_they_are_next_to_icons() {
        let marks = Some(2..7).into_iter().collect();
        let all = pieces("open file", &marks, [0, 5].into_iter());
        let text = |text: &str, mark: Option<std::ops::Range<usize>>| {
            Piece::Text(text.to_owned(), mark.into_iter().collect())
        };
        let (first, last) = (text("open ", Some(2..5)), text("file", Some(0..2)));
        assert_eq!(all, [Piece::Icon(0), first, Piece::Icon(1), last]);
        let end = pieces("a", &vec![], [1].into_iter());
        assert_eq!(end, [text("a", None), Piece::Icon(0)]);
    }

    #[test]
    fn a_field_tells_its_keys_behind_the_prompt() {
        let read = |line: &Line| {
            let parts = line.nodes.iter().flat_map(|node| &node.parts);
            let text = |part: &StatusPart| match part {
                StatusPart::Text { text } => text.clone(),
                StatusPart::Icon { icon, .. } => icon.to_string(),
            };
            parts.map(text).collect::<String>()
        };
        assert_eq!(read(&with_keys(None)), KEYS);
        let parts = vec![StatusPart::Text {
            text: "A name".into(),
        }];
        let node = Node {
            parts,
            ..Default::default()
        };
        let line = Line {
            button: false,
            nodes: vec![node],
        };
        let shown = "A name (Press 'Enter' to confirm or 'Escape' to cancel)";
        assert_eq!(read(&with_keys(Some(&line))), shown);
    }
}
