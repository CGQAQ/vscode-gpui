use super::{Action::*, *};

fn run(action: Action, text: &str, cursors: Ranges) -> (String, Ranges) {
    action
        .transform(text, &cursors, false, "plaintext", None, None)
        .unwrap()
}

fn selected<'a>(language: &str, text: &'a str, at: usize, inner: bool) -> &'a str {
    let (_, ranges) = Select
        .transform(
            text,
            &vec![caret(at)],
            inner,
            language,
            None,
            comments::BUILTINS.get(language),
        )
        .unwrap();
    &text[ranges[0].0.clone()]
}

#[test]
fn jump_prefers_touching_right_then_enclosing_then_next_and_preserves_order() {
    let s = "abc (ef [ghi]) rst () end";
    // Opening at 4, 8, and 19. The cursor at 13 touches both ] and ).
    assert_eq!(
        run(
            Jump,
            s,
            vec![
                caret(13),
                caret(8),
                caret(10),
                caret(6),
                caret(17),
                caret(20),
                caret(s.len())
            ]
        )
        .1,
        vec![
            caret(4),
            caret(12),
            caret(12),
            caret(13),
            caret(19),
            caret(19),
            caret(s.len())
        ]
    );
    let s = "([x])()";
    assert_eq!(
        run(Jump, s, vec![caret(1), caret(4), caret(5)]).1,
        vec![caret(3), caret(0), caret(6)]
    );
    assert_eq!(run(Jump, s, vec![(0..4, true)]).1, vec![caret(4)]);
    // A closing one without a partner is skipped.
    assert_eq!(run(Jump, "a )( b", vec![caret(0)]).1, vec![caret(3)]);
    assert_eq!(run(Jump, "a )( b", vec![caret(2)]).1, vec![caret(3)]);
}

#[test]
fn select_reverses_from_close_and_can_exclude_delimiters() {
    let s = "{  }   {   }   { }";
    assert_eq!(
        run(Select, s, vec![caret(12), caret(0), caret(14)]).1,
        vec![(7..12, true), (0..4, false), (15..18, false)]
    );
    let (_, ranges) = Select
        .transform(s, &vec![caret(12), caret(2)], true, "plaintext", None, None)
        .unwrap();
    assert_eq!(ranges, vec![(8..11, true), (1..3, false)]);
    assert_eq!(
        selected("plaintext", "(\n\nword\n\n)", 3, true),
        "\n\nword\n\n"
    );
    assert_eq!(selected("plaintext", "()", 1, true), "");
}

#[test]
fn nested_and_duplicate_removals_are_one_document_change_with_direction() {
    let s = "a(β[😀x]) z";
    let (out, ranges) = run(
        Remove,
        s,
        vec![(5..9, true), caret(1), caret(9), caret(s.len())],
    );
    assert_eq!(out, "aβ😀x z");
    assert_eq!(
        ranges,
        vec![(3..7, true), caret(1), caret(7), caret(out.len())]
    );
    assert!(
        Remove
            .transform(s, &vec![caret(0)], false, "plaintext", None, None)
            .is_none()
    );
    assert!(
        Select
            .transform(s, &vec![caret(3)], false, "plaintext", None, None)
            .is_none()
    );
}

#[test]
fn skip_literals_and_comments_but_keep_template_interpolations() {
    let js = r#"const a = call(")", /[)]/, /* ) */ 1); // ("#;
    assert_eq!(
        selected("javascript", js, js.find('(').unwrap(), false),
        r#"(")", /[)]/, /* ) */ 1)"#
    );
    let js = "const v = `skip [x] ${call(x)}`;";
    assert_eq!(
        selected("javascript", js, js.find("skip").unwrap(), false),
        "${call(x)}"
    );
    let rust = "fn f() { let c = '}'; let s = r#\"}\"#; /* } */ 2 }";
    assert_eq!(
        selected("rust", rust, rust.find("let").unwrap(), false),
        &rust[7..]
    );
    assert_eq!(
        selected("html", "<!-- hello -->", 0, false),
        "<!-- hello -->"
    );
}

#[test]
fn custom_delimiters_use_longest_token_and_whole_words() {
    let pairs = [
        ["{".into(), "}".into()],
        ["{{".into(), "}}".into()],
        ["begin".into(), "end".into()],
    ];
    let s = "beginner ENDLESS !! begin\nBEGIN {{😀}} END";
    let comment = serde_json::from_str(r#"{"line":"!!"}"#).unwrap();
    let (_, ranges) = Select
        .transform(
            s,
            &vec![caret(0), caret(s.find("😀").unwrap())],
            false,
            "custom",
            Some(&pairs),
            Some(&comment),
        )
        .unwrap();
    assert_eq!(&s[ranges[0].0.clone()], "BEGIN {{😀}} END");
    assert_eq!(&s[ranges[1].0.clone()], "{{😀}}");
    let (result, _) = Remove
        .transform(
            s,
            &vec![caret(s.find("😀").unwrap())],
            false,
            "custom",
            Some(&pairs),
            Some(&comment),
        )
        .unwrap();
    assert_eq!(result, s.replace("{{😀}}", "😀"));
    assert!(
        Select
            .transform(s, &vec![caret(0)], false, "custom", Some(&[]), None)
            .is_none()
    );
}

#[test]
fn unmatched_openings_never_block_completed_enclosing_pairs() {
    let s = "a {b ( c }";
    assert_eq!(selected("plaintext", s, 7, false), "{b ( c }");
    assert_eq!(run(Remove, s, vec![caret(7)]).0, "a b ( c ");
    assert_eq!(run(Jump, "x ]", vec![caret(0)]).1, vec![caret(0)]);
    assert!(
        Remove
            .transform("x ]", &vec![caret(2)], false, "plaintext", None, None)
            .is_none()
    );
}
