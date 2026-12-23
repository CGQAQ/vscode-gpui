//! Editor columns count grapheme cells, command arguments count UTF-16 units,
//! and GPUI uses UTF-8 byte offsets.
use std::ops::Range;
use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

fn advance(column: usize, grapheme: &str, tab_size: usize) -> usize {
    // Match Code OSS CursorColumns: only the first code point determines a
    // cluster's width. Its wide-character and emoji ranges are approximate.
    let width = match grapheme.chars().next().unwrap() as u32 {
        9 => tab_size - column % tab_size,
        0x2e80..=0xd7af | 0xf900..=0xfaff | 0xff01..=0xff5e | 0xffe0..=0xffe6 => 2,
        0x231a..=0x231b
        | 0x23f0
        | 0x23f3
        | 0x2600..=0x27bf
        | 0x2b50
        | 0x2b55
        | 0x1f1e6..=0x1f1ff
        | 0x1f300..=0x1f64f
        | 0x1f680..=0x1f6fc
        | 0x1f7e0..=0x1f7f0
        | 0x1f900..=0x1f9ff
        | 0x1fa70..=0x1faf6 => 2,
        _ => 1,
    };
    column.saturating_add(width)
}

pub(in crate::workbench) fn visible(text: &str, tab_size: usize) -> usize {
    text.graphemes(true)
        .fold(0, |column, g| advance(column, g, tab_size.max(1)))
}

/// Resolve to the nearest caret position. Exact ties favor the left edge.
pub(in crate::workbench) fn offset(text: &str, column: usize, tab_size: usize) -> (usize, usize) {
    let mut before = 0;
    for (start, g) in text.grapheme_indices(true) {
        let after = advance(before, g, tab_size.max(1));
        if column <= after {
            return if column - before <= after - column {
                (start, before)
            } else {
                (start + g.len(), after)
            };
        }
        before = after;
    }
    (text.len(), before)
}

// Count complete scalars in the requested direction. A UTF-16 offset in
// the middle of a surrogate pair stays on the near side of that scalar.
fn bytes_within(chars: impl Iterator<Item = char>, mut units: usize) -> usize {
    let mut bytes = 0;
    for ch in chars {
        if units < ch.len_utf16() {
            break;
        }
        units -= ch.len_utf16();
        bytes += ch.len_utf8();
    }
    bytes
}

pub(super) fn center(text: &str) -> usize {
    bytes_within(text.chars(), text.encode_utf16().count().div_ceil(2))
}

/// Where a movement is before its last step. `row` is the current visual
/// fragment in the full buffer, excluding EOL.
pub(super) fn near(
    text: &str,
    row: Range<usize>,
    head: usize,
    right: bool,
    count: usize,
    half_line: bool,
) -> usize {
    let head = text.floor_char_boundary(head);
    let Some(fragment) = text.get(row.clone()) else {
        return head;
    };
    let head = head.clamp(row.start, row.end);
    let count = if half_line {
        fragment.encode_utf16().count().div_ceil(2)
    } else {
        count
    };
    // CursorMove first clips the first N-1 UTF-16 units to the visual row.
    let units = count.saturating_sub(1);
    if right {
        head + bytes_within(text[head..row.end].chars(), units)
    } else {
        head - bytes_within(text[row.start..head].chars().rev(), units)
    }
}

/// The next cluster. Only this step may cross a wrap or a line terminator.
pub(super) fn beside(text: &str, at: usize, right: bool) -> usize {
    let mut cursor = GraphemeCursor::new(at, text.len(), true);
    let boundary = if right {
        cursor.next_boundary(text, 0)
    } else {
        cursor.prev_boundary(text, 0)
    };
    boundary.ok().flatten().unwrap_or(at)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn horizontal(
        text: &str,
        row: Range<usize>,
        head: usize,
        right: bool,
        count: usize,
        half: bool,
    ) -> usize {
        beside(text, near(text, row, head, right, count, half), right)
    }

    #[test]
    fn visual_columns_and_offsets_use_whole_clusters_and_ties_go_left() {
        let text = "A\t中e\u{301}👩‍💻";
        assert_eq!(visible(text, 4), 9);
        for (column, byte) in [0, 1, 1, 2, 2, 2, 5, 8, 8].into_iter().enumerate() {
            assert_eq!(
                offset(text, column, 4),
                (byte, visible(&text[..byte], 4)),
                "column {column}"
            );
        }
        assert_eq!(offset(text, 9, 4), (text.len(), 9));
        assert_eq!(offset(text, usize::MAX, 4), (text.len(), 9));
        assert_eq!(visible("🇸🇬👍🏽🌱", 4), 6);
        assert_eq!(visible("abc\t\t", 4), 8);
        assert_eq!(visible("\t\t", 0), 2);
        assert_eq!(offset("\t", 2, 4), (0, 0));
        assert_eq!(offset("", 5, 4), (0, 0));
    }

    #[test]
    fn grapheme_stops_round_trip_with_nonstandard_tab_sizes() {
        let text = "é\t漢👩‍🚀\tZ";
        for size in [1, 3, 4, 8] {
            for (at, _) in text.grapheme_indices(true) {
                assert_eq!(offset(text, visible(&text[..at], size), size).0, at);
            }
        }
    }

    #[test]
    fn center_rounds_in_utf16_and_never_splits_a_surrogate_pair() {
        assert_eq!(center(""), 0);
        assert_eq!(center("abcde"), 3);
        assert_eq!(center("éab"), 3);
        assert_eq!(center("a🚀b"), 1);
        assert_eq!(center("🚀abc"), 5);
    }

    #[test]
    fn horizontal_counts_are_clipped_before_the_final_step() {
        let text = "    \tMy First Line\t \n\tMy Second Line";
        let first = 0..20;
        let second = 21..text.len();
        assert_eq!(horizontal(text, first.clone(), 7, false, 3, false), 4);
        assert_eq!(horizontal(text, first.clone(), 1, true, 6, false), 7);
        assert_eq!(horizontal(text, first.clone(), 7, false, 1, true), 0);
        assert_eq!(horizontal(text, first.clone(), 3, true, 100, true), 13);
        assert_eq!(horizontal(text, first, 7, true, usize::MAX, false), 21);
        assert_eq!(horizontal(text, second, 23, false, 10, false), 20);
    }

    #[test]
    fn soft_boundaries_and_crlf_are_single_horizontal_steps() {
        let text = "text edit\r\n\n";
        assert_eq!(horizontal(text, 0..5, 4, true, 1, false), 5);
        assert_eq!(horizontal(text, 0..5, 5, true, 1, false), 6);
        assert_eq!(horizontal(text, 0..5, 0, true, 20, false), 6);
        assert_eq!(horizontal(text, 5..9, 5, false, 1, false), 4);
        assert_eq!(horizontal(text, 5..9, 9, true, 1, false), 11);
        assert_eq!(horizontal(text, 11..11, 11, false, 1, true), 9);
        assert_eq!(horizontal(text, 11..11, 11, true, 1, true), 12);
        assert_eq!(horizontal(text, 12..12, 12, true, 1, false), 12);
        assert_eq!(horizontal("", 0..0, 0, false, 1, false), 0);
    }

    #[test]
    fn horizontal_moves_cross_complex_graphemes_in_both_directions() {
        for grapheme in ["é", "e\u{301}", "🚀", "🇸🇬", "👩‍💻", "👍🏽"] {
            let text = format!("a{grapheme}b");
            let row = 0..text.len();
            let end = 1 + grapheme.len();
            assert_eq!(horizontal(&text, row.clone(), 1, true, 1, false), end);
            assert_eq!(horizontal(&text, row, end, false, 1, false), 1);
        }
        let text = "a🚀bc";
        assert_eq!(horizontal(text, 0..7, 1, true, 2, false), 5);
        assert_eq!(horizontal(text, 0..7, 5, false, 2, false), 1);
        assert_eq!(horizontal(text, 0..7, 1, true, 3, false), 6);
    }
}
