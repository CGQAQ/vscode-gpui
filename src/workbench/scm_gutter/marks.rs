//! Lines that differ from the version in source control, and what the settings
//! say about showing them.
use super::*;
use document::Tracked;
use gpui::App;
use gpui_kit::component::input::{Rope, RopeExt};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(in crate::workbench) enum Kind {
    Added,
    Modified,
    Deleted,
}

impl Kind {
    pub fn title(self) -> &'static str {
        match self {
            Self::Added => "Added lines",
            Self::Modified => "Changed lines",
            Self::Deleted => "Removed lines",
        }
    }

    fn pick<T>(self, [added, modified, deleted]: [T; 3]) -> T {
        match self {
            Self::Added => added,
            Self::Modified => modified,
            Self::Deleted => deleted,
        }
    }

    /// The color beside the text.
    pub fn color(self, cx: &App) -> u32 {
        let (key, dark, light) = self.pick([
            ("editorGutter.addedBackground", 0x2ea043ff, 0x2ea043ff),
            ("editorGutter.modifiedBackground", 0x0078d4ff, 0x005fb8ff),
            ("editorGutter.deletedBackground", 0xf85149ff, 0xf85149ff),
        ]);
        theme::ink(cx, key, dark, light)
    }

    /// The color beside the scroll bar.
    pub(super) fn overview(self, cx: &App) -> u32 {
        let color = self.color(cx);
        let alpha = (f64::from(color & 0xff) * 0.6).round() as u32;
        let faint = color & !0xff | alpha;
        let key = self.pick([
            "editorOverviewRuler.addedForeground",
            "editorOverviewRuler.modifiedForeground",
            "editorOverviewRuler.deletedForeground",
        ]);
        theme::ink(cx, key, faint, faint)
    }

    pub(super) fn minimap(self, cx: &App) -> u32 {
        let color = self.color(cx);
        let key = self.pick([
            "minimapGutter.addedBackground",
            "minimapGutter.modifiedBackground",
            "minimapGutter.deletedBackground",
        ]);
        theme::ink(cx, key, color, color)
    }
}

/// One change. All lines count from zero.
#[derive(Clone, Debug, PartialEq)]
pub(in crate::workbench) struct Mark {
    pub kind: Kind,
    /// Lines of the original, and what has replaced them.
    pub old: Range<usize>,
    pub new: Range<usize>,
    /// The lines of the text, or the one after removed lines.
    pub rows: Range<usize>,
    /// The last changed line. Removed lines mark the one before them.
    pub line: usize,
    pub(super) bytes: Range<usize>,
}

impl Mark {
    /// The opposite of `from_lines`.
    pub(super) fn lines(&self) -> [usize; 4] {
        let Self { old, new, .. } = self;
        [old.start, old.end, new.start, new.end].map(|line| line + 1)
    }

    // Code - OSS supplies one-based, half-open line ranges. An empty range
    // is a boundary at the deletion, including at the end of the text.
    pub(in crate::workbench) fn from_lines([a, b, c, d]: [usize; 4], text: &Rope) -> Option<Self> {
        let lines = text.lines_len();
        if a == 0 || c == 0 || b < a || d < c || (a == b && c == d) || d > lines + 1 {
            return None;
        }
        let kind = if c == d {
            Kind::Deleted
        } else if a == b {
            Kind::Added
        } else {
            Kind::Modified
        };
        let offset = |n| {
            if n > lines {
                text.len()
            } else {
                text.line_start_offset(n - 1)
            }
        };
        Some(Self {
            kind,
            old: a - 1..b - 1,
            new: c - 1..d - 1,
            rows: rows(&(c - 1..d - 1), text),
            line: d.saturating_sub(2),
            bytes: offset(c)..offset(d),
        })
    }

    /// The same change after an edit, until it is compared again. Nothing if
    /// the edit has removed it.
    pub(super) fn follow(&self, edits: &Tracked, text: &Rope) -> Option<Self> {
        let start = edits.place(self.bytes.start, true).min(text.len());
        let end = edits.place(self.bytes.end, true).clamp(start, text.len());
        let first = text.offset_to_point(start).row;
        let (new, line) = if self.kind == Kind::Deleted {
            // The lines were in front of a line, or after the last one.
            let is_after = self.new.start > self.rows.start;
            let is_start = !is_after && text.line_start_offset(first) == start;
            let next = first + usize::from(!is_start);
            (next..next, next.saturating_sub(1))
        } else if start == end && !self.bytes.is_empty() {
            return None;
        } else {
            let last = text.offset_to_point(end).row;
            let is_start = last > first && text.line_start_offset(last) == end;
            let last = last - usize::from(is_start);
            (first..last + 1, last)
        };
        Some(Self {
            kind: self.kind,
            old: self.old.clone(),
            rows: rows(&new, text),
            new,
            line,
            bytes: start..end,
        })
    }

    /// Lines were removed from the start of the text.
    pub fn is_top(&self) -> bool {
        self.kind == Kind::Deleted && self.new.start == 0
    }

    /// Whether a line shows the mark.
    pub fn covers(&self, line: usize) -> bool {
        match self.kind {
            Kind::Deleted => line == self.line,
            _ => self.rows.contains(&line),
        }
    }

    /// The first line, or the one before removed lines.
    pub fn first(&self) -> usize {
        match self.kind {
            Kind::Deleted => self.line,
            _ => self.rows.start,
        }
    }
}

fn rows(new: &Range<usize>, text: &Rope) -> Range<usize> {
    let start = new.start.min(text.lines_len() - 1);
    start..new.end.max(start + 1)
}

/// The change to go to from a line, which is not the one of that line.
pub(super) fn destination(marks: &[Mark], line: usize, previous: bool) -> Option<usize> {
    let target = if previous {
        marks
            .iter()
            .rev()
            .find(|m| m.rows.end <= line)
            .or_else(|| marks.last())
    } else {
        marks
            .iter()
            .find(|m| m.rows.start > line)
            .or_else(|| marks.first())
    };
    target.map(|m| m.rows.start)
}

fn trimmed(text: &str) -> String {
    let lines: Vec<_> = text.split('\n').map(str::trim).collect();
    lines.join("\n")
}

/// Compare lines as Code - OSS counts them: a text that ends with a line break
/// has an empty last line.
pub(in crate::workbench) fn compare(before: &str, after: &str, trims: bool) -> Vec<[usize; 4]> {
    let ready = |text: &str| {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut text = if trims { trimmed(&text) } else { text };
        text.push('\n');
        text
    };
    diff::line_changes(ready(before), ready(after))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    All,
    Gutter,
    Minimap,
    Overview,
}

fn mode(value: &Value) -> Option<Mode> {
    match value.as_str() {
        Some("none") => None,
        Some("minimap") => Some(Mode::Minimap),
        Some("gutter") => Some(Mode::Gutter),
        Some("overview") => Some(Mode::Overview),
        _ if value == false => None,
        _ => Some(Mode::All),
    }
}

/// Where and how the marks of a file are shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) struct Look {
    mode: Mode,
    /// Of the marks beside the text, in pixels.
    pub width: f32,
    /// Show them only while the mouse is beside the text.
    pub on_hover: bool,
    /// A click compares the lines.
    pub opens: bool,
    /// Whether added and changed lines have a pattern.
    pattern: [bool; 2],
    /// Leave out lines that differ only in the space around them.
    pub(super) trims: bool,
}

impl Look {
    pub(super) fn read(settings: &settings::Settings, path: &Path, language: &str) -> Option<Self> {
        let get = |key: &str| settings.at(Some(path), key, language);
        let pattern = settings.merged(Some(path), "scm.diffDecorationsGutterPattern");
        let has = |key: &str, usual| pattern.get(key).and_then(Value::as_bool).unwrap_or(usual);
        Some(Self {
            mode: mode(get("scm.diffDecorations"))?,
            width: get("scm.diffDecorationsGutterWidth")
                .as_f64()
                .filter(|width| *width > 0. && *width <= 5.)
                .unwrap_or(3.) as f32,
            on_hover: get("scm.diffDecorationsGutterVisibility") == "hover",
            opens: get("scm.diffDecorationsGutterAction") != "none",
            pattern: [has("added", false), has("modified", true)],
            trims: match get("scm.diffDecorationsIgnoreTrimWhitespace") {
                Value::String(value) if value == "inherit" => {
                    get("diffEditor.ignoreTrimWhitespace") != false
                }
                value => value == "true" || value == true,
            },
        })
    }

    pub fn has_gutter(&self) -> bool {
        matches!(self.mode, Mode::All | Mode::Gutter)
    }

    pub(super) fn has_overview(&self) -> bool {
        matches!(self.mode, Mode::All | Mode::Overview)
    }

    pub(super) fn has_minimap(&self) -> bool {
        matches!(self.mode, Mode::All | Mode::Minimap)
    }

    pub fn has_pattern(&self, kind: Kind) -> bool {
        kind.pick([self.pattern[0], self.pattern[1], false])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marks(before: &str, after: &str) -> Vec<Mark> {
        let text = Rope::from(after);
        compare(before, after, false)
            .into_iter()
            .map(|lines| Mark::from_lines(lines, &text).unwrap())
            .collect()
    }

    #[test]
    fn line_changes_preserve_utf8_empty_lines_and_deletion_boundaries() {
        let text = Rope::from("😀\n\nend");
        let added = Mark::from_lines([1, 1, 1, 3], &text).unwrap();
        assert_eq!(added.kind, Kind::Added);
        assert_eq!((added.bytes.clone(), added.line), (0..6, 1));
        assert!(added.covers(0) && added.covers(1) && !added.covers(2));
        let middle = Mark::from_lines([1, 2, 2, 3], &text).unwrap();
        assert_eq!(middle.kind, Kind::Modified);
        assert_eq!(
            (added.lines(), middle.lines()),
            ([1, 1, 1, 3], [1, 2, 2, 3])
        );
        assert_eq!((middle.bytes, middle.line, middle.old), (5..6, 1, 0..1));
        for (row, offset, line) in [(1, 0, 0), (3, 6, 1), (4, 9, 2)] {
            let removed = Mark::from_lines([1, 2, row, row], &text).unwrap();
            assert_eq!(removed.kind, Kind::Deleted);
            assert_eq!(removed.lines(), [1, 2, row, row]);
            assert_eq!(
                (removed.bytes.clone(), removed.line),
                (offset..offset, line)
            );
            assert_eq!(removed.is_top(), row == 1);
            assert!(removed.covers(line) && !removed.covers(line + 1));
        }
        assert!(Mark::from_lines([0, 1, 2, 2], &text).is_none());
        assert!(Mark::from_lines([1, 2, 3, usize::MAX], &text).is_none());
    }

    #[test]
    fn git_hunks_wrap_and_skip_the_current_changed_block() {
        let marks = marks(
            "before\nstable\noriginal\nend\nremoved\n",
            "before\nadded\nstable\nmodified\nmore\nend\n",
        );
        assert_eq!(
            marks.iter().map(|m| m.kind).collect::<Vec<_>>(),
            [Kind::Added, Kind::Modified, Kind::Deleted]
        );
        assert_eq!(marks.iter().map(|m| m.line).collect::<Vec<_>>(), [1, 4, 5]);
        assert_eq!(destination(&marks, 4, true), Some(1));
        assert_eq!(destination(&marks, 4, false), Some(6));
        assert_eq!(destination(&marks, 6, false), Some(1));
        assert_eq!(destination(&marks, 1, true), Some(6));
        assert_eq!(destination(&[], 0, false), None);
    }

    #[test]
    fn a_missing_line_break_at_the_end_is_an_empty_line_less() {
        assert_eq!(compare("a\n", "a", false), [[2, 3, 2, 2]]);
        assert_eq!(compare("a", "a\n", false), [[2, 2, 2, 3]]);
        assert!(compare("a\r\nb\r\n", "a\nb\n", false).is_empty());
    }

    #[test]
    fn space_around_lines_can_be_left_out() {
        let (before, after) = ("a\n  b\nc\r\n", "a\n\tb \nd\n");
        assert_eq!(compare(before, after, false), [[2, 4, 2, 4]]);
        assert_eq!(compare(before, after, true), [[3, 4, 3, 4]]);
    }

    #[test]
    fn marks_move_with_the_text_until_it_is_compared_again() {
        let (before, after) = ("a\nb\nc\nd\ne\n", "a\nB\nc\ne\nf\n");
        let old = marks(before, after);
        let lines = |marks: &[Mark]| {
            let lines = marks.iter().map(|mark| (mark.rows.clone(), mark.line));
            lines.collect::<Vec<_>>()
        };
        assert_eq!(lines(&old), [(1..2, 1), (3..4, 2), (4..5, 4)]);
        let follow = |new: &str| {
            let edits = Tracked::between(after, new);
            let text = Rope::from(new);
            let marks = old.iter().filter_map(|mark| mark.follow(&edits, &text));
            marks.collect::<Vec<_>>()
        };
        let new = follow("x\ny\na\nB\nB2\nc\ne\nf\n");
        assert_eq!(new[0].rows.start, 3);
        assert_eq!(lines(&new[1..]), [(6..7, 5), (7..8, 7)]);
        // Changed lines that are gone have no mark any more.
        assert_eq!(lines(&follow("a\nc\ne\nf\n")), [(2..3, 1), (3..4, 3)]);
    }

    #[test]
    fn settings_choose_where_and_how_marks_are_shown() {
        let mut settings = settings::Settings::default();
        let look = |settings: &settings::Settings| Look::read(settings, Path::new("a.rs"), "rust");
        let usual = look(&settings).unwrap();
        assert_eq!((usual.mode, usual.width), (Mode::All, 3.));
        assert!(!usual.on_hover && usual.opens && !usual.trims);
        assert!(!usual.has_pattern(Kind::Added) && usual.has_pattern(Kind::Modified));
        assert!(!usual.has_pattern(Kind::Deleted));

        settings.user = json!({
            "scm.diffDecorations": "gutter", "scm.diffDecorationsGutterWidth": 5,
            "scm.diffDecorationsGutterVisibility": "hover", "scm.diffDecorationsGutterAction": "none",
            "scm.diffDecorationsGutterPattern": {"added": true},
            "scm.diffDecorationsIgnoreTrimWhitespace": "inherit"
        });
        let other = look(&settings).unwrap();
        assert!(other.has_gutter() && !other.has_overview() && !other.has_minimap());
        assert_eq!(other.width, 5.);
        assert!(other.on_hover && !other.opens && other.trims);
        assert!(other.has_pattern(Kind::Added) && other.has_pattern(Kind::Modified));
        settings.user["diffEditor.ignoreTrimWhitespace"] = json!(false);
        assert!(!look(&settings).unwrap().trims);
        settings.user["scm.diffDecorationsGutterWidth"] = json!(9);
        assert_eq!(look(&settings).unwrap().width, 3.);
        settings.user["scm.diffDecorations"] = json!("none");
        assert_eq!(look(&settings), None);

        assert_eq!(mode(&json!("overview")), Some(Mode::Overview));
        assert_eq!(mode(&json!("minimap")), Some(Mode::Minimap));
        assert_eq!(mode(&json!(false)), None);
    }
}
