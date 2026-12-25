use super::*;

fn pairs(texts: &str) -> Pairs {
    let pair = |text: &str| {
        let (open, close) = text.split_once(' ').unwrap();
        [open.to_owned(), close.to_owned()]
    };
    texts
        .split(',')
        .filter(|t| !t.is_empty())
        .map(pair)
        .collect()
}

fn languages(main: &str) -> Languages {
    let language = |all: &str, colored: Option<&str>| Language {
        pairs: pairs(all),
        colored: colored.map(pairs),
        comments: None,
    };
    let known = [
        ("rust", language("{ },[ ],( )", None)),
        ("html", language("<!-- -->,{ },( )", Some(""))),
        ("css", language("{ },[ ],( )", None)),
        (
            "javascript",
            language("${ },{ },[ ],( )", Some("( ),[ ],{ },< >")),
        ),
        (
            "typescript",
            language("${ },{ },[ ],( )", Some("( ),[ ],{ },< >")),
        ),
        ("python", language("{ },[ ],( )", None)),
        (
            "lua",
            language("{ },[ ],( ),do end,if end,function end", None),
        ),
        ("markdown", language("{ },[ ],( ),< >", Some(""))),
        ("plaintext", language("( ),[ ],{ }", None)),
        ("odd", language("( ),< >", None)),
    ];
    Languages {
        main: main.into(),
        known: known
            .into_iter()
            .map(|(id, l)| (id.to_owned(), l))
            .collect(),
        tab_size: 4,
        grammars: None,
    }
}

fn read(main: &str, text: &str) -> Found {
    find(text, &languages(main)).unwrap()
}

/// Brackets with their level, or `!` for those without a partner.
fn shown(main: &str, text: &str) -> String {
    let found = read(main, text);
    let show = |item: &Bracket| {
        let level = match item.alone {
            true => "!".into(),
            false => item.level.to_string(),
        };
        format!("{}{level}", &text[item.range.clone()])
    };
    found
        .brackets
        .iter()
        .map(show)
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn nested_brackets_count_their_depth() {
    assert_eq!(shown("plaintext", "({[]}) ()"), "(0 {1 [2 ]2 }1 )0 (0 )0");
    let found = read("plaintext", "({(())})");
    let own: Vec<_> = found.brackets.iter().map(|item| item.own_level).collect();
    assert_eq!(own, [0, 0, 1, 2, 2, 1, 0, 0]);
}

#[test]
fn brackets_without_a_partner_stand_alone() {
    assert_eq!(shown("plaintext", ")("), ")! (!");
    // An outer bracket closes over an open one inside.
    assert_eq!(shown("plaintext", "({ ) }"), "(0 {! )0 }!");
    assert_eq!(shown("plaintext", "(]) [ (x)"), "(0 ]! )0 [! (1 )1");
}

#[test]
fn strings_comments_and_expressions_do_not_open_brackets() {
    assert_eq!(shown("rust", "f('(', \"[\\\"{\"); // )\n/* ( */"), "(0 )0");
    assert_eq!(shown("rust", "r#\"(\"#; ( )"), "(0 )0");
    assert_eq!(
        shown("javascript", "f(/[(]/g, `(${g(`)`)}(`)"),
        "(0 (1 )1 )0"
    );
    assert_eq!(shown("python", "f(f'({x[1]})')"), "(0 {1 [2 ]2 }1 )0");
}

#[test]
fn angle_brackets_count_around_types_only() {
    assert_eq!(
        shown("typescript", "let a: Map<X, Set<Y>> = b < c && d > e;"),
        "<0 <1 >1 >0"
    );
    // Pairs without a color, and a bracket without a partner.
    assert_eq!(shown("odd", "<(\">\")>"), "(0 )0");
    assert_eq!(shown("odd", "(<)"), "(0 <! )0");
}

#[test]
fn embedded_languages_have_brackets_of_their_own() {
    let text = "<p>( {</p>\n<script>\nif (a) { \"(\" }\n</script>\n<style>a { b: c(1) }</style>";
    // Brackets without a partner are wrong in every language.
    assert_eq!(shown("html", text), "(! {! (2 )2 {2 }2 {2 (3 )3 }2");
    assert_eq!(shown("html", "<p>(a)</p><script>[]</script>"), "[0 ]0");
    let text = "[a](b) and `(`\n\n```js\nf([1])\n```\n";
    assert_eq!(shown("markdown", text), "(0 [1 ]1 )0");
}

#[test]
fn words_open_and_close_as_whole_words() {
    let text = "function f() if ending do x() END end end";
    assert_eq!(
        shown("lua", text),
        "function0 (1 )1 if1 do2 (3 )3 END2 end1 end0"
    );
}

#[test]
fn the_pair_at_the_cursor_is_the_nearest_one() {
    let text = "a(b[c]{d}) (";
    let found = read("plaintext", text);
    let show = |pair: Option<&Pair>| {
        let pair = pair?;
        Some(&text[pair.open.start..pair.close.as_ref()?.end])
    };
    assert_eq!(show(found.touching(0)), None);
    assert_eq!(show(found.touching(1)), Some("(b[c]{d})"));
    assert_eq!(show(found.touching(2)), Some("(b[c]{d})"));
    // Between two brackets the later one counts.
    assert_eq!(show(found.touching(6)), Some("{d}"));
    assert_eq!(show(found.touching(9)), Some("(b[c]{d})"));
    // The last bracket never closes.
    assert_eq!(show(found.touching(11)), None);
    assert_eq!(show(found.enclosing(4)), Some("[c]"));
    assert_eq!(show(found.enclosing(6)), Some("(b[c]{d})"));
    assert_eq!(show(found.enclosing(10)), None);
    assert_eq!(show(found.enclosing(12)), None);
}

#[test]
fn a_place_beside_a_bracket_or_a_quote_has_text_inside() {
    let found = read("plaintext", "a(b[c]) (");
    assert_eq!(found.inside(2), Some(2..6));
    assert_eq!(found.inside(6), Some(2..6));
    assert_eq!(found.inside(4), Some(4..5));
    assert_eq!(found.inside(1), None);
    assert_eq!(found.inside(9), None);

    let inside = |language: &str, text: &str, at| {
        let range = quoted(text, &languages(language), at);
        range.map(|range| text[range].to_owned())
    };
    let text = "let a = \"it's\"; // 'no'";
    assert_eq!(inside("rust", text, 9), Some("it's".into()));
    assert_eq!(inside("rust", text, 13), Some("it's".into()));
    for at in [8, 12, 14, 20] {
        assert_eq!(inside("rust", text, at), None, "{at}");
    }
    assert_eq!(
        inside("unknown", "x = 'one two'", 5),
        Some("one two".into())
    );
    assert_eq!(inside("unknown", "x = ''", 5), None);
}

#[test]
fn pairs_on_screen_include_those_around_it() {
    let text = "{\n  (\n  )\n  [\n    x\n  ]\n}\n{\n}";
    let found = read("plaintext", text);
    let at = text.find('x').unwrap();
    let show = |range| {
        let show = |pair: &&Pair| &text[pair.open.clone()];
        let found = found.within(range);
        found.iter().map(show).collect::<String>()
    };
    assert_eq!(show(at..at + 1), "{[");
    assert_eq!(show(0..text.len()), "{([{");
    assert_eq!(show(0..5), "{(");
}

#[test]
fn guides_stand_at_the_smallest_indentation() {
    let text = "f(\n\t\ta,\n\n  b(\n c\n      ),\n    )";
    let found = read("plaintext", text);
    let indents: Vec<_> = found.pairs.iter().map(|pair| pair.indent).collect();
    assert_eq!(indents, [1, 1]);
    let one_line = read("plaintext", "    (a)");
    assert_eq!(one_line.pairs[0].indent, usize::MAX);
}

#[test]
fn a_selection_grows_from_one_pair_to_the_next() {
    let text = "if (a)\n{\n  for b {\n    c([], d);\n  }\n}";
    let found = read("plaintext", text);
    let grown = |at: &str| {
        let ranges = found.growing(text, text.find(at).unwrap());
        ranges
            .into_iter()
            .map(|range| &text[range])
            .collect::<Vec<_>>()
    };
    let block = "{\n    c([], d);\n  }";
    let whole = &text[7..];
    assert_eq!(
        grown("d"),
        [
            "[], d",
            "([], d)",
            &block[1..block.len() - 1],
            block,
            &format!("for b {block}"),
            &format!("  for b {block}"),
            &whole[1..whole.len() - 1],
            whole,
            text,
            text,
        ]
    );
    assert_eq!(grown("a)"), ["a", "(a)"]);
    assert_eq!(grown("[")[0], "[], d");
    assert_eq!(grown("]")[..2], ["", "[]"]);
    assert_eq!(grown("if"), [""; 0]);
}

#[test]
fn known_brackets_follow_an_edit() {
    let mut found = read("plaintext", "(a) [b] {c}");
    // Replace "b" with "long".
    assert!(!found.edited(5, 1, 4));
    let at = |found: &Found| {
        let start = |item: &Bracket| item.range.start;
        found.brackets.iter().map(start).collect::<Vec<_>>()
    };
    assert_eq!(at(&found), [0, 2, 4, 9, 11, 13]);
    // Remove "] ".
    assert!(found.edited(9, 2, 0));
    assert_eq!(at(&found), [0, 2, 4, 9, 11]);
    assert!(found.pairs[1].close.is_none());
    // Type in front of a bracket and after another one.
    found.edited(0, 0, 2);
    found.edited(5, 0, 1);
    assert_eq!(at(&found), [2, 4, 7, 12, 14]);
}

#[test]
fn a_missing_opening_bracket_is_noticed() {
    let text = "a )b) (c)";
    let found = read("plaintext", text);
    assert!(found.lacks_opening(0, text, ")"));
    assert!(found.lacks_opening(4, text, ")"));
    assert!(!found.lacks_opening(5, text, ")"));
    assert!(!found.lacks_opening(0, text, "]"));
}

/// With a loop over all brackets for each one, this would take many minutes.
#[test]
fn long_documents_are_read_quickly() {
    let text = "fn f(a: [u8; 2]) { g(\"(\", ')'); }\n".repeat(20_000);
    let found = read("rust", &text);
    assert_eq!(found.pairs.len(), 80_000);
    assert!(found.brackets.iter().all(|item| !item.alone));
}
