use super::Action::*;
use super::*;

fn defaults() -> Options {
    Options {
        space: true,
        ignore_empty: true,
        step: 4,
    }
}

fn run(lang: &str, action: Action, text: &str, ranges: Ranges) -> (String, Ranges) {
    let syntaxes = vec![Some(&BUILTINS[lang]); ranges.len()];
    action
        .transform(text, &ranges, &syntaxes, defaults())
        .unwrap()
}

#[test]
fn selection_end_at_column_one_excludes_that_row_and_preserves_direction() {
    let text = "\talpha\n    β\n\n\t\tγ\nlast";
    let end = text.find("last").unwrap();
    let original = vec![(0..end, true)];
    let (next, ranges) = run("javascript", Toggle, text, original.clone());
    assert_eq!(next, "\t// alpha\n    // β\n\n\t// \tγ\nlast");
    assert_eq!(ranges, vec![(0..end + 9, true)]);
    assert_eq!(
        run("javascript", Toggle, &next, ranges),
        (text.into(), original)
    );
}

#[test]
fn per_selection_toggling_deduplicates_shared_rows_without_reordering_cursors() {
    let text = "// abc\n😀 z\n// def";
    let original = vec![(7..11, true), caret(4), caret(6), (17..20, false)];
    let (next, ranges) = run("rust", Toggle, text, original.clone());
    assert_eq!(next, "abc\n// 😀 z\ndef");
    assert_eq!(
        ranges,
        vec![(7..11, true), caret(1), caret(3), (14..17, false)]
    );
    assert_eq!(run("rust", Toggle, &next, ranges), (text.into(), original));
    assert_eq!(
        run("go", Toggle, "a\nb", vec![(0..2, false), caret(2)]),
        ("// a\n// b".into(), vec![(3..5, false), caret(8)])
    );
}

#[test]
fn add_stacks_remove_skips_unmarked_lines_and_toggle_uses_one_decision_per_range() {
    let text = "x\n-- y\n";
    let all = vec![(0..text.len(), false)];
    assert_eq!(run("sql", Remove, text, all.clone()).0, "x\ny\n");
    for action in [Toggle, Add] {
        let (next, selections) = run("sql", action, text, all.clone());
        assert_eq!(next, "-- x\n-- -- y\n");
        assert_eq!(
            run("sql", Remove, &next, selections),
            (text.into(), all.clone())
        );
    }
    assert_eq!(
        run("bat", Remove, "@rem example", vec![caret(0)]).0,
        "example"
    );
}

#[test]
fn empty_lines_options_and_column_one_comments() {
    assert_eq!(
        run("python", Toggle, "", vec![caret(0)]),
        ("# ".into(), vec![caret(2)])
    );
    assert_eq!(
        run("python", Add, "", vec![caret(0)]),
        ("".into(), vec![caret(0)])
    );
    assert_eq!(
        run("makefile", Toggle, "\tbuild", vec![caret(1)]),
        ("# \tbuild".into(), vec![caret(3)])
    );
    let text = "  x\n\n    y";
    let settings = || Options {
        space: false,
        ignore_empty: false,
        step: 2,
    };
    let (next, ranges) = Add
        .transform(
            text,
            &vec![(0..text.len(), false)],
            &[Some(&BUILTINS["python"])],
            settings(),
        )
        .unwrap();
    assert_eq!(next, "#  x\n#\n#    y");
    assert_eq!(
        Toggle
            .transform(&next, &ranges, &[Some(&BUILTINS["python"])], settings())
            .unwrap()
            .0,
        text
    );
}

#[test]
fn block_only_modes_wrap_complete_lines_for_a_line_command() {
    let text = "  <a>♥</a>\n  <p/>\n";
    let ranges = vec![(2..text.len(), false)];
    let (next, selected) = run("html", Toggle, text, ranges.clone());
    assert_eq!(next, "  <!-- <a>♥</a>\n  <p/> -->\n");
    assert_eq!(run("html", Toggle, &next, selected), (text.into(), ranges));
    assert_eq!(
        run("css", Toggle, " x{}", vec![caret(1)]),
        (" /* x{} */".into(), vec![caret(4)])
    );
    assert_eq!(run("css", Remove, " x{}", vec![caret(1)]).0, " x{}");
}

#[test]
fn block_edits_track_exact_ranges_empty_carets_and_separate_comments() {
    let text = "a😀x";
    let ranges = vec![(1..5, false), (0..1, false), caret(6)];
    let (next, selected) = run("rust", Block, text, ranges.clone());
    assert_eq!(next, "/* a *//* 😀 */x/*  */");
    assert_eq!(selected, vec![(10..14, false), (3..4, false), caret(21)]);
    assert_eq!(run("rust", Block, &next, selected), (text.into(), ranges));
    assert_eq!(
        run("rust", Block, "/* xyz */", vec![caret(4), caret(5)]),
        ("xyz".into(), vec![(0..3, false), caret(2)])
    );
    assert_eq!(
        run("rust", Block, "a/*b*/c", vec![(1..6, true)]),
        ("abc".into(), vec![(1..2, false)])
    );
    assert_eq!(
        run("python", Block, "\"\"\"xyz\"\"\"", vec![caret(6)]).0,
        "xyz"
    );
}

#[test]
fn unsupported_modes_and_invalid_ranges_do_not_edit() {
    assert!(
        Block
            .transform("a", &vec![caret(0)], &[Some(&BUILTINS["yaml"])], defaults())
            .is_none()
    );
    assert!(
        Toggle
            .transform(
                "😀",
                &vec![caret(1)],
                &[Some(&BUILTINS["yaml"])],
                defaults()
            )
            .is_none()
    );
    assert!(!BUILTINS.contains_key("plaintext"));
    let syntax: CommentSyntax =
        serde_json::from_value(json!({"line":"λ!","noIndent":true,"block":["«","»"]})).unwrap();
    let (next, ranges) = Toggle
        .transform("  😀", &vec![caret(2)], &[Some(&syntax)], defaults())
        .unwrap();
    assert_eq!(next, "λ!   😀");
    assert_eq!(ranges, vec![caret(6)]);
    assert_eq!(
        Block
            .transform("😀", &vec![(0..4, true)], &[Some(&syntax)], defaults())
            .unwrap(),
        ("« 😀 »".into(), vec![(3..7, false)])
    );
}

#[test]
fn repeated_comment_commands_remain_on_utf8_boundaries() {
    for action in [Toggle, Add, Remove, Block] {
        for lang in ["rust", "html", "python"] {
            for text in [
                "",
                "a\n",
                "\t\n  \n",
                "😀β\n/* ô */\n京",
                "/*x*/\n/*y*/",
                "\n<!-- → -->",
            ] {
                let offsets = || text.char_indices().map(|(i, _)| i).chain([text.len()]);
                for a in offsets() {
                    for b in offsets() {
                        let original = vec![(a.min(b)..a.max(b), a > b)];
                        let (next, ranges) = run(lang, action, text, original);
                        assert!(next.get(ranges[0].0.clone()).is_some());
                    }
                }
            }
        }
    }
}
