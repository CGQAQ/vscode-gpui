//! Most cases come from Code OSS's indentation, cursor and moved line tests.
use super::*;

pub(super) const PLAIN: &str = "a-language-without-rules";
const RULES: &str = "a-language-with-rules";
const ELECTRIC: &str = "a-language-with-brackets";

fn languages() -> Languages {
    let mut languages = Languages::default();
    let rules = json!({"indent": {
        "decrease": r"^\s*((?!\S.*\/[*]).*[*]\/\s*)?[})\]]|^\s*(case\b.*|default):\s*(\/\/.*|\/[*].*[*]\/\s*)?$",
        "increase": r#"^((?!\/\/).)*(\{[^}"'`]*|\([^)"']*|\[[^\]"']*|^\s*(\{\}|\(\)|\[\]|(case\b.*|default):))\s*(\/\/.*|\/[*].*[*]\/\s*)?$"#,
        "next": r"^\s*(for|while|if|else)\b(?!.*[;{}]\s*(\/\/.*|\/[*].*[*]\/\s*)?$)",
        "ignore": r#"^(?!.*([;{}]|\S:)\s*(\/\/.*|\/[*].*[*]\/\s*)?$)(?!.*(\{[^}"']*|\([^)"']*|\[[^\]"']*|^\s*(\{\}|\(\)|\[\]|(case\b.*|default):))\s*(\/\/.*|\/[*].*[*]\/\s*)?$)(?!^\s*((?!\S.*\/[*]).*[*]\/\s*)?[})\]]|^\s*(case\b.*|default):\s*(\/\/.*|\/[*].*[*]\/\s*)?$)(?!^\s*(for|while|if|else)\b(?!.*[;{}]\s*(\/\/.*|\/[*].*[*]\/\s*)?$))"#,
    }});
    languages.change(RULES.into(), serde_json::from_value(rules).unwrap());
    let brackets = json!({"brackets": [["{", "}"], ["[", "]"], ["(", ")"]]});
    languages.change(ELECTRIC.into(), serde_json::from_value(brackets).unwrap());
    languages
}

#[test]
fn a_pair_for_comments_comes_after_the_brackets() {
    let mut languages = languages();
    let doc = json!({"brackets": [["{", "}"]], "doc": ["/**", " */"]});
    languages.change(ELECTRIC.into(), serde_json::from_value(doc).unwrap());
    let rules = languages.get(ELECTRIC);
    let pairs = rules.pairs.iter().map(|pair| [&*pair.open, &*pair.close]);
    assert_eq!(pairs.collect::<Vec<_>>(), [["{", "}"], ["/**", " */"]]);
}

pub(super) fn indent(insert_spaces: bool, tab_size: usize) -> Indent {
    Indent {
        tab_size,
        insert_spaces,
        indent_size: None,
    }
}

/// Selections are written as "‹" and "›", carets as "|".
pub(super) fn parse(marked: &str) -> (String, Ranges) {
    let mut text = String::new();
    let mut ranges = Vec::new();
    let mut start = 0;
    for c in marked.chars() {
        match c {
            '|' => ranges.push((text.len()..text.len(), false)),
            '‹' => start = text.len(),
            '›' => ranges.push((start..text.len(), false)),
            c => text.push(c),
        }
    }
    (text, ranges)
}

pub(super) fn mark(text: &str, ranges: &Ranges) -> String {
    let mut marks = Vec::new();
    for (range, _) in ranges {
        if range.is_empty() {
            marks.push((range.start, '|'));
        } else {
            marks.push((range.start, '‹'));
            marks.push((range.end, '›'));
        }
    }
    marks.sort();
    let mut text = text.to_owned();
    for (at, c) in marks.into_iter().rev() {
        text.insert(at, c);
    }
    text
}

pub(super) fn with<T>(
    language: &str,
    indent: Indent,
    text: &str,
    run: impl FnOnce(&Model, &Source, &Rules) -> T,
) -> T {
    let rules = languages().get(language);
    let source = Source {
        text,
        language,
        comments: line_commands::comment_syntax(language),
        tree: OnceCell::new(),
    };
    run(&Model::new(text, &rules, indent, &source), &source, &rules)
}

fn enter_as(language: &str, strategy: Strategy, indent: Indent, before: &str) -> String {
    let (text, ranges) = parse(before);
    let change = with(language, indent, &text, |model, _, _| {
        join(
            ranges
                .iter()
                .map(|(range, _)| model.enter(strategy, range.clone()))
                .collect(),
            false,
        )
    });
    let (text, ranges) = change.apply(&text);
    mark(&text, &ranges)
}

#[track_caller]
fn enter(language: &str, tabs: bool, before: &str, after: &str) {
    let result = enter_as(language, Strategy::Full, indent(!tabs, 4), before);
    assert_eq!(result, after, "after Enter in {before:?}");
}

fn typed_as(language: &str, strategy: Strategy, before: &str, typed: char) -> String {
    let (old, ranges) = parse(before);
    let style = indent(true, 4);
    let mut new = old.clone();
    let mut carets = Vec::new();
    let mut shift = 0;
    for (range, _) in &ranges {
        let start = (range.start as isize + shift) as usize;
        new.replace_range(start..start + range.len(), typed.encode_utf8(&mut [0; 4]));
        let end = start + typed.len_utf8();
        carets.push((end..end, false));
        shift += typed.len_utf8() as isize - range.len() as isize;
    }
    assert!(replaced(&old, &ranges, typed, &new, &carets, 0));
    let rules = languages().get(language);
    let change = may_indent(&rules, &new, &carets, typed)
        .then(|| {
            with(language, style, &old, |model, _, _| {
                typed_edits(model, strategy, &ranges, typed)
            })
        })
        .flatten()
        .map(|indents| {
            with(language, style, &new, |model, _, _| {
                typed_rows(model, indents, &carets)
            })
        })
        .or_else(|| {
            let close = closing_bracket(&rules, &new, &carets)?;
            with(language, style, &new, |model, source, rules| {
                bracket_row(model, strategy, source, rules, close, &carets)
            })
        });
    match change {
        Some(change) => {
            let (text, ranges) = change.apply(&new);
            mark(&text, &ranges)
        }
        None => mark(&new, &carets),
    }
}

#[track_caller]
fn typed(language: &str, before: &str, typed: char, after: &str) {
    let result = typed_as(language, Strategy::Full, before, typed);
    assert_eq!(result, after, "after {typed:?} in {before:?}");
}

#[test]
fn enter_follows_typescript() {
    let ts = |before, after| enter("typescript", false, before, after);
    ts("const add1 = (n) =>|", "const add1 = (n) =>\n    |");
    ts(
        "const array = [1];\narray.map(\n    v =>|",
        "const array = [1];\narray.map(\n    v =>\n        |",
    );
    ts(
        "const add1 = (n) =>\n    n + 1;|",
        "const add1 = (n) =>\n    n + 1;\n|",
    );
    ts(
        "function f() {\n    const one = 1;\n|    const two = 2;\n}",
        "function f() {\n    const one = 1;\n\n|    const two = 2;\n}",
    );
    ts("array.map(_|)", "array.map(_\n    |\n)");
    ts("function f() {|}", "function f() {\n    |\n}");
    ts(
        "function f() {\n    if (a)|\n}",
        "function f() {\n    if (a)\n        |\n}",
    );
    ts(
        "function f() {\n    if (a)\n        return;|\n}",
        "function f() {\n    if (a)\n        return;\n    |\n}",
    );
    ts(
        "/**\nindentation done for {|\n*/",
        "/**\nindentation done for {\n|\n*/",
    );
    ts("call('{');|", "call('{');\n|");
    ts("/**| */\nf();", "/**\n * |\n */\nf();");
    ts("/**\n * a|\n */", "/**\n * a\n * |\n */");
    ts("  // some| words", "  // some\n  // | words");
    ts("a|\r", "a\n|\r");
}

#[test]
fn enter_follows_the_patterns_of_other_languages() {
    enter("python", false, "def f(a):|", "def f(a):\n    |");
    enter("python", false, "if a:\n    b()|", "if a:\n    b()\n    |");
    enter("ruby", false, "def foo|", "def foo\n    |");
    enter("shellscript", false, "  a {|}", "  a {\n    |\n  }");
    enter("shellscript", false, "  a {|}", "  a {\n    |\n  }");
    enter(
        "json",
        false,
        "{\n    \"a {\"|\n}",
        "{\n    \"a {\"\n    |\n}",
    );
    enter("rust", false, "fn a() {|}", "fn a() {\n    |\n}");
    enter(
        "rust",
        false,
        "    let a = '{';|",
        "    let a = '{';\n    |",
    );
    enter("markdown", false, "- a|", "- a\n|");
    enter("lua", false, "function a()|", "function a()\n    |");
    enter("html", false, "<div>|</div>", "<div>\n    |\n</div>");
    enter("vb", false, "If True Then|", "If True Then\n    |");
    enter("plaintext", false, "  a (|)", "  a (\n    |\n  )");
    enter(PLAIN, false, "  a|", "  a\n  |");
}

#[test]
fn enter_follows_indentation_rules() {
    let tabs = |before, after| enter(RULES, true, before, after);
    let spaces = |before, after| enter(RULES, false, before, after);
    tabs(
        "if (true) {|\n\tif (true) {",
        "if (true) {\n\t|\n\tif (true) {",
    );
    tabs(
        "if (true) {\n\tif (true) {|",
        "if (true) {\n\tif (true) {\n\t\t|",
    );
    tabs(
        "if (true) {\n\t\t\treturn true|",
        "if (true) {\n\t\t\treturn true\n\t|",
    );
    tabs("if (true)\n\treturn true;|", "if (true)\n\treturn true;\n|");
    tabs("if (true)\n\tif (true)|", "if (true)\n\tif (true)\n\t\t|");
    tabs(
        "if (true)\n\tif (true)\n\t\tlog();|",
        "if (true)\n\tif (true)\n\t\tlog();\n|",
    );
    spaces(
        "if (true) {\n\tif (true) {\nreturn true;|\n}}",
        "if (true) {\n\tif (true) {\nreturn true;\n|\n}}",
    );
    tabs(
        "if (true) {\n\tif (true) {\n\t\treturn true;\n\t}‹a›}",
        "if (true) {\n\tif (true) {\n\t\treturn true;\n\t}\n|}",
    );
    tabs(
        "if (true) {\n\tif (true) ‹{›",
        "if (true) {\n\tif (true) \n\t\t|",
    );
    spaces(
        "if (true) {\n\tif (true) {|",
        "if (true) {\n\tif (true) {\n        |",
    );
    tabs(
        "\tif (true) {\n\t\tswitch(true) {\n\t\t\tcase true:\n\t\t\t\tbreak;\n\t\t}|\n\t}",
        "\tif (true) {\n\t\tswitch(true) {\n\t\t\tcase true:\n\t\t\t\tbreak;\n\t\t}\n\t\t|\n\t}",
    );
    tabs(
        "if (true) {\n\tif (true) {\n\t\treturn| true;",
        "if (true) {\n\tif (true) {\n\t\treturn\n\t\t| true;",
    );
    tabs(
        "function baz() {\n\tvar x =‹ 1;\n\t\t\t\t\t\t\t›return x;\n}",
        "function baz() {\n\tvar x =\n\t|return x;\n}",
    );
}

#[test]
fn a_caret_in_front_of_the_text_keeps_its_column() {
    let tabs = |before, after| enter(RULES, true, before, after);
    tabs(
        "if (true) {\n\tif (true) {\n\t|\treturn true;\n\t}a}",
        "if (true) {\n\tif (true) {\n\t\n\t|\treturn true;\n\t}a}",
    );
    tabs(
        "\tif (true) {\n\t\tif (true) {\n\t  |  \treturn true;",
        "\tif (true) {\n\t\tif (true) {\n\t  \n\t\t|\treturn true;",
    );
    enter(
        RULES,
        false,
        "if (true) {\n  if (true) {\n |   return true;\n}a}",
        "if (true) {\n  if (true) {\n \n |   return true;\n}a}",
    );
    let two = |before| enter_as(RULES, Strategy::Full, indent(true, 2), before);
    assert_eq!(
        two("if (true) {\n  if (true) {\n\t |  return true;\n}a}"),
        "if (true) {\n  if (true) {\n\t \n   | return true;\n}a}"
    );
    assert_eq!(
        two("if (true) {\n  if (true) {\n    ‹return true;\n  ›  return true;\n"),
        "if (true) {\n  if (true) {\n    \n  |  return true;\n"
    );
}

#[test]
fn several_cursors_break_their_lines_together() {
    enter(
        RULES,
        true,
        "    let a,| b,| c;",
        "    let a,\n\t| b,\n\t| c;",
    );
    enter(PLAIN, false, "  a|b|c", "  a\n  |b\n  |c");
}

#[test]
fn line_breaks_can_leave_the_caret_or_go_to_another_line() {
    let run = |before: &str, change: fn(&Model, &Ranges) -> Change| {
        let (text, ranges) = parse(before);
        let change = with("typescript", indent(true, 2), &text, |model, _, _| {
            change(model, &ranges)
        });
        let (text, ranges) = change.apply(&text);
        mark(&text, &ranges)
    };
    let stay = |model: &Model, ranges: &Ranges| {
        let breaks = ranges
            .iter()
            .map(|(range, _)| model.enter(Strategy::Full, range.clone()))
            .collect();
        join(breaks, true)
    };
    assert_eq!(run("  ab|cd", stay), "  ab|\n  cd");
    assert_eq!(run("a‹b›c d|", stay), "a|\nc d|\n");
    assert_eq!(run("f(|)", stay), "f(|\n  \n)");
    let above = |model: &Model, ranges: &Ranges| insert_lines(model, Strategy::Full, ranges, false);
    assert_eq!(run("  a|\nb", above), "|\n  a\nb");
    assert_eq!(
        run("if (a) {\n  b‹();\n}›", above),
        "if (a) {\n  b();\n  |\n}"
    );
    assert_eq!(run("if (a) {\nb|", above), "if (a) {\n  |\nb");
    let below = |model: &Model, ranges: &Ranges| insert_lines(model, Strategy::Full, ranges, true);
    assert_eq!(
        run("if |(a)| {\nb();|", below),
        "if (a) {\n  |\n  |\nb();\n|"
    );
}

#[test]
fn the_strategy_limits_what_enter_does() {
    let run = |strategy| enter_as("typescript", strategy, indent(true, 4), "  if (a) {|}");
    assert_eq!(run(Strategy::None), "  if (a) {\n|}");
    assert_eq!(run(Strategy::Keep), "  if (a) {\n  |}");
    assert_eq!(run(Strategy::Brackets), "  if (a) {\n    |\n  }");
    let run = |strategy| enter_as("typescript", strategy, indent(true, 4), "/** a|");
    assert_eq!(run(Strategy::Brackets), "/** a\n|");
    assert_eq!(run(Strategy::Advanced), "/** a\n * |");
    let run = |strategy| enter_as("typescript", strategy, indent(true, 4), "a =>|");
    assert_eq!(run(Strategy::Advanced), "a =>\n|");
    assert_eq!(run(Strategy::Full), "a =>\n    |");
    let parse = |value: &str| Strategy::parse(&json!(value));
    assert_eq!(parse("keep"), Strategy::Keep);
    assert_eq!(parse("unknown"), Strategy::Full);
}

#[test]
fn typed_characters_take_the_indentation_of_their_block() {
    typed(RULES, "if (true) {\n\t|", '}', "if (true) {\n}|");
    typed(
        RULES,
        "if (true) {\n\t// {\n\t\t|",
        '}',
        "if (true) {\n\t// {\n}|",
    );
    typed(
        RULES,
        "\tif (true) {\n\t} else if {\n\t}|",
        'e',
        "\tif (true) {\n\t} else if {\n\t}e|",
    );
    typed(
        RULES,
        "\tif (true &&\n\t |) {\n\t}",
        ' ',
        "\tif (true &&\n\t  |) {\n\t}",
    );
    let outer = "function outer() {\n    if (cond) {\n        if (a)\n            doSomething();\n        doMore();\n";
    typed(
        "typescript",
        &format!("{outer}        |"),
        '}',
        &format!("{outer}    }}|"),
    );
    // Code OSS puts the caret in front of the closing bracket it adds.
    typed(
        "typescript",
        "if (/*condition*/)\n    |",
        '{',
        "if (/*condition*/)\n{|",
    );
    typed("typescript", "if (a)\n  |", '{', "if (a)\n  {|");
    typed("typescript", "if (a)\n    b|", '{', "if (a)\n    b{|");
    typed(
        "typescript",
        "const fn = () =>\n    ‹doSomething()›",
        '{',
        "const fn = () =>\n    {|",
    );
    typed(
        "vb",
        "If True Then\n    Some code\n    End I|",
        'f',
        "If True Then\n    Some code\nEnd If|",
    );
    typed("ruby", "def foo\n        i|", 'n', "def foo\n        in|");
    typed("ruby", "def foo\n        in|", ' ', "def foo\nin |");
    typed("ruby", "  # in|", ' ', "  # in |");
    typed("latex", "\\end|", '{', "\\end{|");
}

#[test]
fn closing_brackets_line_up_with_the_line_that_opened_them() {
    let electric = |before, c, after| typed(ELECTRIC, before, c, after);
    electric("  if (a) {\n|", '*', "  if (a) {\n*|");
    electric("  if (a) {\n|", '}', "  if (a) {\n  }|");
    electric("  if (a) {\n    |", '}', "  if (a) {\n  }|");
    electric(
        "  if (a) {\n    if (b) {\n    }\n|    ",
        '}',
        "  if (a) {\n    if (b) {\n    }\n  }|    ",
    );
    electric(
        "  if (a) {\n    if (b) {\n    }\n  }  |",
        '}',
        "  if (a) {\n    if (b) {\n    }\n  }  }|",
    );
    electric("  if (a) {\n|// hello", '}', "  if (a) {\n  }|// hello");
    electric("  if (a) {\n  |", '}', "  if (a) {\n  }|");
    electric("  if (a) {\na|", '}', "  if (a) {\na}|");
    electric(
        "foo(() => {\n  ( 1 + 2 ) |\n})",
        '*',
        "foo(() => {\n  ( 1 + 2 ) *|\n})",
    );
    electric("  }\n    |", '}', "  }\n    }|");
    for language in ["plaintext", PLAIN, ELECTRIC] {
        for (open, close) in [('{', '}'), ('(', ')')] {
            for (strategy, indent) in [
                (Strategy::None, "  "),
                (Strategy::Keep, "  "),
                (Strategy::Brackets, ""),
                (Strategy::Advanced, ""),
                (Strategy::Full, ""),
            ] {
                assert_eq!(
                    typed_as(language, strategy, &format!("foo {open}\n  |"), close),
                    format!("foo {open}\n{indent}{close}|"),
                    "{language} {strategy:?}"
                );
            }
        }
    }
}

#[test]
fn tab_on_a_blank_line_goes_to_the_indentation_of_its_block() {
    let tab = |language, strategy, before: &str| {
        let (text, ranges) = parse(before);
        with(language, indent(false, 4), &text, |model, _, _| {
            let shifting = shift::Shifting {
                model,
                strategy,
                stops: true,
            };
            let change = shifting.change(&ranges, Shift::Tab);
            let (text, ranges) = change.apply(&text);
            mark(&text, &ranges)
        })
    };
    let full = |before: &str| tab(RULES, Strategy::Full, before);
    let inside = |line: &str| {
        format!("\tfunction baz() {{\n\t\tfunction hello() {{ // here\n\t\t\n{line}\n\t\t}}\n\t}}")
    };
    for before in ["\t|", "|    ", "|"] {
        assert_eq!(full(&inside(before)), inside("\t\t\t|"));
    }
    // From there it goes on to the next stop.
    assert_eq!(full(&inside("\t\t|\t")), inside("\t\t\t|\t"));
    assert_eq!(full(&inside("|a")), inside("\t|a"));
    assert_eq!(full("|\n"), "\t|\n");
    assert_eq!(full("a = {\n|\n|\n}"), "a = {\n\t|\n\t|\n}");
    let advanced = tab(ELECTRIC, Strategy::Advanced, "a {\n\n  |\n}");
    assert_eq!(advanced, "a {\n\n\t|\n}");
    let keep = tab(ELECTRIC, Strategy::Keep, "\t\ta {\n|\n}");
    assert_eq!(keep, "\t\ta {\n\t|\n}");
}

#[test]
fn backspace_goes_back_one_indentation_stop() {
    let run = |indent: Indent, before: &str| {
        let (text, ranges) = parse(before);
        with(PLAIN, indent, &text, |model, _, _| {
            back(model, &text, &ranges)
        })
        .map(|change| {
            let (text, ranges) = change.apply(&text);
            mark(&text, &ranges)
        })
    };
    let four = |before| run(indent(true, 4), before);
    assert_eq!(four("a\n        |b").as_deref(), Some("a\n    |b"));
    assert_eq!(four("      |  b").as_deref(), Some("    |  b"));
    assert_eq!(four("  |").as_deref(), Some("|"));
    assert_eq!(four("  \t|a").as_deref(), Some("|a"));
    assert_eq!(four("\t\t|a").as_deref(), Some("\t|a"));
    assert_eq!(four("    |a\n     |b").as_deref(), Some("|a\n    |b"));
    assert_eq!(four("|  a"), None);
    assert_eq!(four("a  |"), None);
    // Each cursor for itself.
    assert_eq!(four("    |a\nbc|").as_deref(), Some("|a\nb|"));
    assert_eq!(four("  |a\n|  b\n‹c›d").as_deref(), Some("|a|  b\n|d"));
    assert_eq!(four("  |  |").as_deref(), Some("||"));
    assert_eq!(four("a |\n‹    ›b"), None);
    let mixed = Indent {
        indent_size: Some(2),
        ..indent(false, 8)
    };
    assert_eq!(run(mixed, "\t|a").as_deref(), Some("|a"));
    assert_eq!(run(mixed, "\t |a").as_deref(), Some("\t|a"));
    assert_eq!(run(mixed, "\t  |a").as_deref(), Some("\t|a"));
}

#[test]
fn only_one_typed_character_counts_as_typing() {
    let with = |added| {
        move |old: &str, typed, new: &str| {
            let (old, ranges) = parse(old);
            let (new, carets) = parse(new);
            replaced(&old, &ranges, typed, &new, &carets, added)
        }
    };
    let check = with(0);
    assert!(check("a|b", 'x', "ax|b"));
    assert!(!check("a|b", '(', "a(|)b"));
    assert!(with(1)("a|b", '(', "a(|)b"));
    assert!(with(1)("a|\n|b", '(', "a(|)\n(|)b"));
    assert!(!with(1)("a|\n|b", '(', "a(|)\n(|b"));
    assert!(check("a‹b›c‹d›", 'é', "aé|cé|"));
    assert!(!check("a|b", 'x', "axx|b"));
    assert!(!check("a|b", 'x', "ay|b"));
    assert!(!check("ax|b", 'x', "ax|b"));
    assert!(!check("a|b|", 'x', "ax|b"));
    assert!(!check("a|b", 'x', "ax|"));
}

fn moved(language: &str, before: &str, rows: Range<usize>) -> String {
    let (text, ranges) = parse(before);
    let change = with(language, indent(true, 4), &text, |model, _, _| {
        indent_rows(model, model.moved(rows), &ranges, Pull::Column)
    });
    let (text, ranges) = change.apply(&text);
    mark(&text, &ranges)
}

#[test]
fn moved_lines_take_the_indentation_of_their_new_block() {
    assert_eq!(
        moved(RULES, "foo: {\n‹foo;\n\n›}", 1..3),
        "foo: {\n    ‹foo;\n    \n›}"
    );
    assert_eq!(
        moved(RULES, "    ‹foo;\n  ›  bar;\nif (true) {\n}", 0..2),
        "‹foo;\n›bar;\nif (true) {\n}"
    );
    assert_eq!(
        moved(RULES, "|\tz = 2\nclass X {\n}", 0..1),
        "|z = 2\nclass X {\n}"
    );
    assert_eq!(
        moved(RULES, "const a = [\n|const b = 2;\n    {\n    }\n];", 1..2),
        "const a = [\n    |const b = 2;\n    {\n    }\n];"
    );
    // Also if the first of them is empty.
    assert_eq!(
        moved(RULES, "foo: {\n‹\nfoo;›\n}", 1..3),
        "foo: {\n‹    \n    foo;›\n}"
    );
    let same = "if (true) {\n|        var work = 1234;\n    var task = 1;\n}";
    assert_eq!(moved(PLAIN, same, 1..2), same);
    // A line does not become part of the comment above it.
    let same = "/**\n * a\n */\n|b();";
    assert_eq!(moved("typescript", same, 3..4), same);
}

#[test]
fn a_selection_keeps_its_last_line_without_the_indentation() {
    let go = |before: &str| {
        let (text, ranges) = parse(before);
        let change = with(PLAIN, indent(true, 4), &text, |model, _, _| {
            let rows = vec![(1, String::new())];
            let mut change = indent_rows(model, rows, &ranges, Pull::Column);
            keep_last_lines(&mut change, &ranges, &text);
            change
        });
        let (text, ranges) = change.apply(&text);
        mark(&text, &ranges)
    };
    assert_eq!(go("‹a\n  ›  ßb\n"), "‹a\nß›b\n");
    assert_eq!(go("‹a\n    ›b\n"), "‹a\nb›\n");
    assert_eq!(go("‹a\n  ›\n"), "‹a\n›\n");
    assert_eq!(go("a\n‹  ›  b\n"), "a\n|b\n");
    assert_eq!(go("‹a\n›    b\n"), "‹a\n›b\n");
}

#[test]
fn cursors_in_an_indentation_go_to_the_text_or_keep_their_column() {
    let go = |before: &str, pull| {
        let (text, ranges) = parse(before);
        let change = with(PLAIN, indent(true, 4), &text, |model, _, _| {
            indent_rows(model, vec![(0, "  ".into())], &ranges, pull)
        });
        let (text, ranges) = change.apply(&text);
        mark(&text, &ranges)
    };
    assert_eq!(go(" |   a", Pull::Text), " | a");
    assert_eq!(go("   | a", Pull::Text), "  |a");
    assert_eq!(go(" |   a", Pull::Behind), "  |a");
    assert_eq!(go("    a|", Pull::Behind), "  a|");
    assert_eq!(go("|", Pull::Text), "  |");
    assert_eq!(go("|", Pull::Column), "|  ");
}

fn reindented(language: &str, tabs: bool, text: &str) -> String {
    let (text, ranges) = parse(text);
    let change = with(language, indent(!tabs, 4), &text, |model, _, _| {
        let last = model.row(text.len());
        indent_rows(model, model.reindent(0..last + 1), &ranges, Pull::Behind)
    });
    let (text, ranges) = change.apply(&text);
    mark(&text, &ranges)
}

#[test]
fn reindent_starts_at_the_first_line_with_rules() {
    assert_eq!(
        reindented(
            "typescript",
            false,
            "function f() {\nif (a) {\n|b();\n}\n  else\nc();\nd();\n\n}\n"
        ),
        "function f() {\n    if (a) {\n        |b();\n    }\n    else\n        c();\n    d();\n    \n}\n"
    );
    assert_eq!(
        reindented("typescript", true, "a = {\n  b: [\n1,\n]\n};"),
        "a = {\n\tb: [\n\t\t1,\n\t]\n};"
    );
    // The lines inside a string are its text.
    assert_eq!(
        reindented("typescript", false, "if (a) {\nb = `\n {\n`;\nc();\n}"),
        "if (a) {\n    b = `\n {\n`;\n    c();\n}"
    );
    assert_eq!(reindented(PLAIN, false, "a {\nb\n}"), "a {\nb\n}");
}

#[test]
fn rules_from_an_extension_replace_the_built_in_ones_by_key() {
    let mut languages = Languages::default();
    let builtin = languages.get("ruby");
    assert!(builtin.indents());
    let custom = json!({
        "enter": [{"before": "^x$", "action": "outdent", "append": "- ", "remove": 1}],
        "surround": [["<", ">"]],
    });
    languages.change("ruby".into(), serde_json::from_value(custom).unwrap());
    let rules = languages.get("ruby");
    assert!(rules.indents());
    assert_eq!(rules.closing_for('<'), Some(">"));
    assert_eq!(rules.closing_for('('), None);
    assert_eq!(rules.pairs.len(), builtin.pairs.len());
    let action = rules.enter(Strategy::Full, "", "x", "").unwrap();
    assert_eq!((action.kind, action.remove), (rules::Kind::Outdent, 1));
    languages.change("ruby".into(), None);
    assert_eq!(languages.get("ruby").closing_for('('), Some(")"));
}

#[test]
fn every_built_in_language_has_usable_rules() {
    let languages = Languages::default();
    let mut count = 0;
    for name in languages.names() {
        let rules = languages.get(name);
        assert!(
            !rules.pairs.is_empty() || !rules.brackets.is_empty(),
            "{name}"
        );
        assert!(rules.token.is_some() || rules.brackets.is_empty(), "{name}");
        count += 1;
    }
    assert!(count > 60, "{count} languages");
}

fn pasted(language: &str, before: &str, new: &str, strings: bool) -> String {
    let (text, ranges) = parse(before);
    let start = ranges[0].0.start;
    let change = editor_commands::edits::insert(vec![(ranges[0].0.clone(), new.into())], true);
    let (text, ranges) = change.apply(&text);
    let indent = || indent(true, 4);
    let rows = pasted_rows(&text, &(start..start + new.len()), strings, |text, run| {
        with(language, indent(), text, |model, source, _| {
            run(model, source)
        })
    });
    let change = with(language, indent(), &text, |model, _, _| {
        indent_rows(model, rows.unwrap_or_default(), &ranges, Pull::Column)
    });
    let (text, ranges) = change.apply(&text);
    mark(&text, &ranges)
}

#[test]
fn pasted_lines_take_the_indentation_of_their_new_place() {
    let ts = |before: &str, new: &str| pasted("typescript", before, new, true);
    let code = "if (a) {\n    b();\n\n}\n";
    assert_eq!(
        ts("function f() {\n|\n}", code),
        "function f() {\n    if (a) {\n        b();\n    \n    }\n|    \n}"
    );
    // The line behind the text keeps its place.
    assert_eq!(
        ts("function f() {\n    |c();\n}", code),
        "function f() {\n    if (a) {\n        b();\n    \n    }\n    |c();\n}"
    );
    // Text in front of it decides about the first line, not about the others.
    assert_eq!(
        ts("function f() {\n    const x = |;\n}", "{\ny: 1,\nz: 2,\n}"),
        "function f() {\n    const x = {\n        y: 1,\n        z: 2,\n        }|;\n}"
    );
    for text in [
        "/**\n * JSDoc\n */\nfunction a() {}",
        "\nexport type A =\n    | B\n    | C;\n\nexport const enum D {\n    E,\n    F,\n}",
        "/*----------------\n *  Copyright (c) \n *  Licensed under ...\n *-----------------*/",
    ] {
        assert_eq!(ts("|", text), format!("{text}|"));
    }
    let lines = "const handler = new Class(a, b, c,\n    d|)";
    assert_eq!(ts(lines, ", null"), lines.replace('|', ", null|"));
    let lines = "class A {\n    /**\n     * a\n     */\n    private b: ‹C›[];\n}";
    assert_eq!(ts(lines, "D"), lines.replace("‹C›", "D|"));
}

#[test]
fn text_pasted_into_a_string_can_keep_its_indentation() {
    let before = "function f() {\n    const a = `\n|\n`;\n}";
    let run = |strings| pasted("typescript", before, "b {\nc\n}", strings);
    assert_eq!(run(false), before.replace('|', "b {\nc\n}|"));
    assert_ne!(run(true), run(false));
}
