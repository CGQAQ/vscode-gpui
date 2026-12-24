use super::*;

fn transform(text: &str, ranges: &Ranges, op: Op, auto_save: bool) -> Option<(String, Ranges)> {
    let separators = cursor_motion::words::DEFAULT_SEPARATORS;
    let options = lines::Options {
        auto_save,
        separators,
    };
    lines::transform(text, ranges, op, &options)
}

fn run(text: &str, ranges: Ranges, op: Op) -> (String, Ranges) {
    transform(text, &ranges, op, false).unwrap()
}

#[test]
fn all_transforms_are_in_the_palette_and_host() {
    let ids: Vec<_> = COMMANDS
        .iter()
        .filter(|(id, _, _)| is_command(id))
        .collect();
    assert_eq!(ids.len(), 31);
    assert_eq!(
        ids.iter()
            .filter(|(id, _, _)| brackets::Action::parse(id).is_some())
            .count(),
        3
    );
    let host = include_str!("../../../host/src/host.mjs");
    for (id, _, _) in ids {
        assert!(host.contains(&format!("'{id}'")), "{id}");
    }
}

#[test]
fn multiline_move_carries_direction_excludes_end_column_zero_and_coalesces_adjacent_rows() {
    let text = "😀\na\nb\nc";
    let selection = vec![(5..9, true)];
    let (changed, ranges) = run(text, selection, Up);
    assert_eq!(changed, "a\nb\n😀\nc");
    assert_eq!(ranges, vec![(0..4, true)]);
    assert_eq!(
        run(&changed, ranges, Down),
        (text.into(), vec![(5..9, true)])
    );
    let (changed, ranges) = run(text, vec![caret(8), caret(6)], Down);
    assert_eq!(changed, "😀\nc\na\nb");
    assert_eq!(ranges, vec![caret(10), caret(8)]);
    assert_eq!(
        run("a\nb", vec![caret(0)], Up),
        ("a\nb".into(), vec![caret(0)])
    );
}

#[test]
fn copy_duplicate_and_insert_follow_the_original_active_end() {
    assert_eq!(
        run("α\nxyz", vec![caret(2)], CopyUp),
        ("α\nα\nxyz".into(), vec![caret(2)])
    );
    assert_eq!(
        run("α\nxyz", vec![caret(2)], CopyDown),
        ("α\nα\nxyz".into(), vec![caret(5)])
    );
    assert_eq!(
        run("α\nxyz", vec![caret(2)], Duplicate),
        ("α\nα\nxyz".into(), vec![caret(5)])
    );
    assert_eq!(
        run("ab cde", vec![(3..5, true), (0..2, false)], Duplicate),
        ("abab cdcde".into(), vec![(7..9, false), (2..4, false)])
    );
}

#[test]
fn deleting_lines_preserves_utf16_columns_and_clips_at_eof() {
    assert_eq!(
        run("😀x\nabcdef", vec![caret(4)], Delete),
        ("abcdef".into(), vec![caret(2)])
    );
    assert_eq!(
        run("😀x\nabcdef", vec![caret(7)], Delete),
        ("😀x".into(), vec![caret(0)])
    );
    assert_eq!(
        run("a\nb\nc\nd", vec![caret(6), caret(0)], Delete),
        ("b\nc".into(), vec![caret(2), caret(0)])
    );
    assert_eq!(
        run("a\nb\nc\nd", vec![(0..7, true)], Delete),
        ("".into(), vec![caret(0)])
    );
    assert_eq!(
        run("a\nb", vec![caret(2)], Left),
        ("ab".into(), vec![caret(1)])
    );
    assert_eq!(
        run("a\nb", vec![caret(1)], Right),
        ("ab".into(), vec![caret(1)])
    );
    assert_eq!(run("abcdef", vec![(2..4, true)], Left).0, "ef");
    assert_eq!(run("abcdef", vec![(2..4, true)], Right).0, "abef");
}

#[test]
fn join_collapses_the_seam_and_leaves_blank_rows_out() {
    assert_eq!(
        run("ab\t  \n  cd", vec![caret(1)], Join),
        ("ab cd".into(), vec![caret(3)])
    );
    assert_eq!(
        run("ab\n  cd", vec![caret(1)], Join),
        ("ab cd".into(), vec![caret(2)])
    );
    assert_eq!(
        run("ab\n \n  cd\nef", vec![(1..8, true)], Join),
        ("ab cd\nef".into(), vec![(1..4, false)])
    );
    assert_eq!(
        run("ab\ncd\nef\ngh", vec![caret(6), caret(0)], Join),
        ("ab cd\nef gh".into(), vec![caret(8), caret(2)])
    );
    assert_eq!(
        run("ab\ncd", vec![caret(3)], Join),
        ("ab\ncd".into(), vec![caret(5)])
    );
}

#[test]
fn ordering_handles_whole_files_scopes_final_newlines_and_primary_cursor() {
    let text = "y\nΖ\nb\na\nb\nc\n";
    assert_eq!(
        run(text, vec![(5..11, true)], Ascending),
        ("y\nΖ\na\nb\nb\nc\n".into(), vec![(5..11, true)])
    );
    assert_eq!(
        run(text, vec![(5..11, false)], Descending).0,
        "y\nΖ\nb\nb\na\nc\n"
    );
    assert_eq!(
        run(text, vec![(5..11, true)], Unique),
        ("y\nΖ\nb\na\nc\n".into(), vec![(5..10, false)])
    );
    assert_eq!(
        run("ccc\na\nb\n", vec![caret(2)], Ascending),
        ("a\nb\nccc\n".into(), vec![(0..8, false)])
    );
    assert_eq!(
        run("ccc\na\nb\n", vec![caret(2)], Reverse),
        ("b\na\nccc\n".into(), vec![caret(6)])
    );
    assert_eq!(
        run("ccc\na\nb\n", vec![(1..5, false)], Reverse),
        ("a\nccc\nb\n".into(), vec![(1..3, true)])
    );
    assert_eq!(
        run("a\nb\na\n", vec![caret(5)], Unique),
        ("a\nb\n".into(), vec![caret(4)])
    );
}

#[test]
fn trim_honors_autosave_protected_columns_and_maps_positions() {
    let text = "ab   \n😀\t\n ";
    let cursors = vec![caret(11), caret(4)];
    assert_eq!(
        run(text, cursors.clone(), Trim),
        ("ab\n😀\n".into(), vec![caret(7), caret(2)])
    );
    assert_eq!(
        transform(text, &cursors, Trim, true).unwrap(),
        ("ab  \n😀\t\n".into(), vec![caret(10), caret(4)])
    );
}

#[test]
fn case_styles_follow_acronyms_multiline_and_unicode_case_expansion() {
    for (op, input, expected) in [
        (Upper, "straße", "STRASSE"),
        (Lower, "ÄΒΓ", "äβγ"),
        (Title, "don't 'stop' 42foo", "Don't 'Stop' 42foo"),
        (
            Snake,
            "readHTTPResponse2XXValue",
            "read_http_response2xx_value",
        ),
        (
            Kebab,
            "read_HTTPResponse2XXValue",
            "read-http-response2xx-value",
        ),
        (Camel, "My favorite-ID", "myFavoriteID"),
        (Camel, "My text\nA_NAME", "my text\nANAME"),
        (Pascal, "my.NAME_x-test", "My.NameXTest"),
    ] {
        assert_eq!(case::transform(input, op), expected);
    }
    let (text, ranges) = run("ıß! абв", vec![(6..12, true), caret(4)], Upper);
    assert_eq!(text, "ISS! АБВ");
    assert_eq!(ranges, vec![(5..11, true), caret(3)]);
    let (text, ranges) = run("ß ß", vec![(3..5, true), (0..2, false)], Upper);
    assert_eq!(text, "SS SS");
    assert_eq!(ranges, vec![(3..5, true), (0..2, false)]);
}

#[test]
fn transpose_swaps_graphemes_or_a_newline_and_never_splits_a_cluster() {
    let emoji = "👩‍💻";
    let text = format!("e\u{301}{emoji}z");
    assert_eq!(
        run(&text, vec![caret(3)], Transpose),
        (format!("{emoji}e\u{301}z"), vec![caret(3 + emoji.len())])
    );
    assert_eq!(
        run(&text, vec![caret(1)], Transpose),
        (text, vec![caret(1)])
    );
    assert_eq!(
        run("α\nb", vec![caret(2)], Transpose),
        ("\nαb".into(), vec![caret(3)])
    );
    assert_eq!(
        run("abc", vec![caret(3)], Transpose),
        ("abc".into(), vec![caret(3)])
    );
}

#[test]
fn every_command_returns_valid_byte_ranges_at_unicode_and_empty_boundaries() {
    for (id, _, _) in COMMANDS {
        let Some(op) = Op::parse(id) else {
            continue;
        };
        for text in ["", "\n", "\n\n", "α😀\nß\n\n", " \t漢\nß!\na\u{301}\n"] {
            for a in text.char_indices().map(|(i, _)| i).chain([text.len()]) {
                for b in text.char_indices().map(|(i, _)| i).chain([text.len()]) {
                    let mut entries = vec![vec![(a.min(b)..a.max(b), a > b)]];
                    if a < b {
                        entries.push(vec![caret(b), caret(a)]);
                    }
                    for cursors in entries {
                        let (next, result) = run(text, cursors.clone(), op);
                        // What they change together leaves them one cursor.
                        let meets = matches!(op, Join | Delete | Left | Right);
                        let fewer = meets && result.len() == 1;
                        assert!(fewer || result.len() == cursors.len(), "{op:?} {text:?}");
                        for (range, _) in result {
                            assert!(
                                next.get(range.clone()).is_some(),
                                "{op:?} {text:?} {cursors:?} {next:?} {range:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
