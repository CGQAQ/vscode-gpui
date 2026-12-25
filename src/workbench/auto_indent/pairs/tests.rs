//! Most cases come from Code OSS's tests for closing brackets.
use super::*;
use crate::workbench::auto_indent::tests::{mark, parse};

type Settings<'a> = &'a [(&'static str, &'static str)];

fn with<T>(
    rules: &Rules,
    language: &str,
    settings: Settings,
    text: &str,
    run: impl FnOnce(&Pairing, &Source) -> T,
) -> T {
    let setting = |key: &'static str| {
        let value = settings.iter().find(|(name, _)| *name == key);
        value.map_or("", |(_, value)| value)
    };
    let comments = line_commands::comment_syntax(language);
    let source = Source {
        text,
        language,
        comments,
        tree: OnceCell::new(),
    };
    let block = comments.and_then(|comments| comments.block.as_ref());
    let pairing = Pairing {
        rules,
        comment: block.map(|[open, _]| open.as_str()),
        separators: cursor_motion::words::DEFAULT_SEPARATORS,
        setting: &setting,
    };
    run(&pairing, &source)
}

/// The text after a key, with the closing characters if there are any.
fn typed_with(
    rules: &Rules,
    language: &str,
    settings: Settings,
    before: &str,
    typed: char,
) -> String {
    let (mut text, mut carets) = parse(before);
    let closing = with(rules, language, settings, &text, |pairing, source| {
        pairing.closing(source, &carets, typed, |_, _| false)
    });
    let close = closing.map(|(_, close)| close).unwrap_or_default();
    let added = format!("{typed}{close}");
    for (i, (range, _)) in carets.iter_mut().enumerate() {
        let at = range.start + i * added.len();
        text.insert_str(at, &added);
        *range = at + typed.len_utf8()..at + typed.len_utf8();
    }
    mark(&text, &carets)
}

#[test]
fn a_pair_can_depend_on_the_line_before_it() {
    let mut languages = Languages::default();
    let pairs = json!({"pairs": [["begin", "end", "", "^\\s*BEGIN$", "i"], ["(", ")"]]});
    languages.change("own".into(), serde_json::from_value(pairs).unwrap());
    let rules = languages.get("own");
    let typed = |before, typed| typed_with(&rules, "own", &[], before, typed);
    assert_eq!(typed("x\n  begi|", 'n'), "x\n  begin|end");
    assert_eq!(typed("x begi|", 'n'), "x begin|");
    assert_eq!(typed("begi|\nx begi|", 'n'), "begin|\nx begin|");
    assert_eq!(typed("x |", '('), "x (|)");
}

fn typed(language: &str, before: &str, typed: char) -> String {
    let rules = Languages::default().get(language);
    typed_with(&rules, language, &[], before, typed)
}

#[test]
fn every_cursor_gets_the_other_half() {
    assert_eq!(typed("rust", "a|\nb|", '('), "a(|)\nb(|)");
    assert_eq!(typed("rust", "|\n|;\n| x", '['), "[|]\n[|];\n[|] x");
    // They all do, or none of them does.
    assert_eq!(typed("rust", "|\n|a", '('), "(|\n(|a");
    assert_eq!(typed("rust", "|", 'x'), "x|");
    assert_eq!(typed("rust", "(|)", '('), "((|))");
    // A language without rules, and one with a list of its own.
    assert_eq!(typed("nobody-knows-this", "|", '"'), "\"|\"");
    assert_eq!(typed("markdown", "|", '"'), "\"|");
    assert_eq!(typed("markdown", "|", '<'), "<|>");
}

#[test]
fn what_follows_decides() {
    assert_eq!(typed("rust", "x = |\"\"", '('), "x = (|)\"\"");
    assert_eq!(typed("rust", "|\"\"", '"'), "\"|\"\"");
    // JavaScript has a list of its own, without quotes.
    assert_eq!(typed("javascript", "|\"\"", '('), "(|\"\"");
    assert_eq!(typed("javascript", "`$|`", '{'), "`${|}`");
}

#[test]
fn quotes_need_a_reason() {
    assert_eq!(typed("javascript", "don|", '\''), "don'|");
    assert_eq!(typed("javascript", "x = |", '\''), "x = '|'");
    assert_eq!(typed("javascript", "x = \"abc|", '"'), "x = \"abc\"|");
    assert_eq!(typed("javascript", "x = \"abc|\"", '\''), "x = \"abc'|\"");
    assert_eq!(typed("javascript", "f(\"a\", |", '"'), "f(\"a\", \"|\"");
    assert_eq!(typed("javascript", "\"\"|", '"'), "\"\"\"|");
    assert_eq!(typed("javascript", "// |", '\''), "// '|");
    assert_eq!(typed("javascript", "/* a\n|\n*/", '\''), "/* a\n'|\n*/");
    // The letter in front belongs to the string.
    assert_eq!(typed("python", "x = f|", '"'), "x = f\"|\"");
    assert_eq!(typed("python", "x = g|", '"'), "x = g\"|");
    let always = &[(QUOTES, ALWAYS)];
    let rules = Languages::default().get("rust");
    assert_eq!(typed_with(&rules, "rust", always, "a|b", '"'), "a\"|\"b");
}

#[test]
fn long_pairs_replace_the_short_ones_inside_them() {
    assert_eq!(typed("javascript", "/*|", '*'), "/**| */");
    assert_eq!(typed("html", "<!-|", '-'), "<!--|-->");
    let mut languages = Languages::default();
    let rules = json!({"pairs": [["(", ")", ""], ["(*", "*)", ""]]});
    languages.change("ml".into(), serde_json::from_value(rules).unwrap());
    let rules = languages.get("ml");
    let typed = |before| typed_with(&rules, "ml", &[], before, '*');
    assert_eq!(typed("(|)"), "(*|*)");
    assert_eq!(typed("(|"), "(*|*)");
    assert_eq!(typed("|"), "*|");
}

#[test]
fn settings_decide_for_each_kind() {
    let rules = Languages::default().get("javascript");
    let typed = |settings, before, c| typed_with(&rules, "javascript", settings, before, c);
    let never = &[(BRACKETS, NEVER)];
    assert_eq!(typed(never, "|", '('), "(|");
    assert_eq!(typed(never, "|", '\''), "'|'");
    assert_eq!(typed(never, "/*|", '*'), "/**| */");
    assert_eq!(typed(&[(COMMENTS, NEVER)], "/*|", '*'), "/**|");
    let space = &[(BRACKETS, "beforeWhitespace")];
    assert_eq!(typed(space, "| a", '('), "(|) a");
    assert_eq!(typed(space, "|;", '('), "(|;");
    assert_eq!(typed(space, "[|]", '('), "[(|)]");
    assert_eq!(typed(&[(BRACKETS, ALWAYS)], "|a", '('), "(|)a");
    // A closing bracket that is alone already belongs to the typed one.
    let (text, carets) = parse("|\n)");
    let close = |settings| {
        with(&rules, "javascript", settings, &text, |pairing, source| {
            pairing.closing(source, &carets, '(', |_, open| open == "(")
        })
    };
    assert_eq!(close(&[]), None);
    assert_eq!(close(&[(BRACKETS, ALWAYS)]), Some((1, ")".into())));
}

/// What the editor remembers after it added brackets at some carets.
fn added(before: &str, close: usize) -> (Rope, Closers) {
    let (text, carets) = parse(before);
    let mut closers = Closers::default();
    closers.add(&carets, 1, close);
    (Rope::from(text.as_str()), closers)
}

#[test]
fn typing_over_needs_a_bracket_from_the_editor() {
    let rules = Languages::default().get("javascript");
    let over = |settings, before: &str, c, closers: &Closers| {
        let (text, carets) = parse(before);
        with(&rules, "javascript", settings, &text, |pairing, _| {
            pairing.types_over(&text, &carets, c, closers)
        })
    };
    let none = Closers::default();
    let (_, own) = added("a(|)\nb(|)", 1);
    assert!(over(&[], "a(|)\nb(|)", ')', &own));
    assert!(!over(&[], "a(|)\nb(|)", ')', &none));
    assert!(!over(&[], "a(|)\nb(|)", ']', &own));
    assert!(over(&[(OVERTYPE, ALWAYS)], "a(|)\nb(|)", ')', &none));
    assert!(!over(&[(OVERTYPE, ALWAYS)], "a(|)\nb|", ')', &none));
    assert!(!over(&[(OVERTYPE, NEVER)], "a(|)\nb(|)", ')', &own));
    // An escaped quote does not end the string.
    assert!(!over(&[(OVERTYPE, ALWAYS)], "'\\|'", '\'', &none));
    assert!(over(&[(OVERTYPE, ALWAYS)], "'\\|)", ')', &none));
}

#[test]
fn deleting_takes_both_halves() {
    let rules = Languages::default().get("javascript");
    let deleted = |settings, before: &str, closers: &Closers| {
        let (text, carets) = parse(before);
        with(&rules, "javascript", settings, &text, |pairing, _| {
            pairing.deleted(&text, &carets, closers)
        })
    };
    let none = Closers::default();
    let (_, own) = added("a(|)\nb'|'", 1);
    let both = Some(vec![1..3, 5..7]);
    assert_eq!(deleted(&[], "a(|)\nb'|'", &own), both);
    assert_eq!(deleted(&[], "a(|)\nb'|'", &none), None);
    assert_eq!(deleted(&[(DELETE, ALWAYS)], "a(|)\nb'|'", &none), both);
    assert_eq!(deleted(&[(DELETE, NEVER)], "a(|)\nb'|'", &own), None);
    assert_eq!(deleted(&[(QUOTES, NEVER)], "a(|)\nb'|'", &own), None);
    assert_eq!(deleted(&[(DELETE, ALWAYS)], "a(|]", &none), None);
    assert_eq!(deleted(&[(DELETE, ALWAYS)], "|)", &none), None);
}

#[test]
fn brackets_are_forgotten_with_the_cursors_that_leave_them() {
    let (text, own) = added("a(|)\nb(|)", 1);
    let after = |marked: &str| {
        let mut closers = own.clone();
        closers.check(&text, &parse(marked).1);
        closers.all().count()
    };
    assert_eq!(after("a(|)\nb(|)"), 2);
    assert_eq!(after("a()|\nb(|)"), 0);
    assert_eq!(after("|a(|)\nb(|)"), 0);
    // One cursor inside is enough once there is only one.
    assert_eq!(after("a(|)\nb()"), 2);

    // Text inside moves the closing bracket along.
    let mut closers = own.clone();
    closers.follow(&Tracked::new([(2..2, 1), (6..6, 1)]));
    let (text, carets) = parse("a(x|)\nb(x|)");
    closers.check(&text.as_str().into(), &carets);
    assert_eq!(closers.all().cloned().collect::<Vec<_>>(), [3..4, 8..9]);
    // A line break ends it.
    closers.follow(&Tracked::new([(3..3, 1), (8..8, 1)]));
    let (text, carets) = parse("a(x\n|)\nb(x\n|)");
    closers.check(&text.as_str().into(), &carets);
    assert_eq!(closers.all().count(), 0);
}
