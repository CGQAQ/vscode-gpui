//! The cases come from the shift command tests of VS Code.
use super::{
    super::tests::{PLAIN, indent, mark, parse, with},
    *,
};

struct Case {
    language: &'static str,
    style: Indent,
    stops: bool,
}

const TABS: Case = Case {
    language: PLAIN,
    style: Indent {
        tab_size: 4,
        insert_spaces: false,
        indent_size: None,
    },
    stops: true,
};

impl Case {
    fn run(&self, shift: Shift, before: &str) -> String {
        let (text, ranges) = parse(before);
        let change = with(self.language, self.style, &text, |model, _, _| {
            let shifting = Shifting {
                model,
                strategy: Strategy::Full,
                stops: self.stops,
            };
            shifting.change(&ranges, shift)
        });
        let (text, ranges) = change.apply(&text);
        mark(&text, &ranges)
    }

    #[track_caller]
    fn indents(&self, before: &str, after: &str) {
        assert_eq!(
            self.run(Shift::Indent, before),
            after,
            "indenting {before:?}"
        );
    }

    #[track_caller]
    fn outdents(&self, before: &str, after: &str) {
        assert_eq!(
            self.run(Shift::Outdent, before),
            after,
            "outdenting {before:?}"
        );
    }
}

#[test]
fn lines_move_by_one_step_and_selections_keep_their_text() {
    // Shifting without any selection
    TABS.indents("|My First Line", "\t|My First Line");
    TABS.indents("‹My› First Line", "‹\tMy› First Line");
    // simple shift: the last line is not selected.
    TABS.indents(
        "‹My First Line\n›\t\tMy Second Line",
        "‹\tMy First Line\n›\t\tMy Second Line",
    );
    TABS.indents("a\n‹\t\tb\n›    c", "a\n‹\t\t\tb\n›    c");
    // shifting on two lines
    TABS.indents("M‹y First\n\t›\tMy Second", "\tM‹y First\n\t›\t\tMy Second");
    // TAB should not indent empty lines in a multi-line selection
    TABS.indents(
        "‹My First\n\t\tMy Second\n    Third\n\n1›23",
        "‹\tMy First\n\t\t\tMy Second\n\t\tThird\n\n\t1›23",
    );
    TABS.indents("a\n‹\n›123", "a\n‹\t\n›123");
    TABS.indents("‹Hello world!›\nanother", "‹\tHello world!›\nanother");
    TABS.indents("\t‹\ta›", "\t‹\t\ta›");
    TABS.outdents("‹a\n›\t\tb", "‹a\n›\t\tb");
    TABS.outdents("\t\t|b", "\t|b");
    TABS.outdents("|\t\tb", "|\tb");
    TABS.outdents("‹\t\tb›\nc", "‹\tb›\nc");
    TABS.outdents("‹\ta\n\n    b\n  c›", "‹a\n\nb\nc›");
    // Each line once, and every cursor on its own text.
    TABS.indents("a|b|c\nd|", "\ta|b|c\n\td|");
}

#[test]
fn a_blank_line_takes_its_cursor_along() {
    TABS.indents("a\n|", "a\n\t|");
    TABS.indents("a\n|\t", "a\n\t\t|");
    TABS.outdents("a\n|\t\t", "a\n\t|");
    TABS.outdents("a\n|", "a\n|");
}

#[test]
fn lines_go_to_the_next_tab_stop() {
    // Shift+Tab doesn't go back to tabstop
    let cases = [
        ("", 0, 1),
        ("\t", 0, 2),
        (" ", 0, 1),
        (" \t", 0, 2),
        ("   ", 0, 1),
        ("    ", 0, 2),
        ("\t\t", 1, 3),
        ("\t ", 1, 2),
        ("\t   \t", 1, 3),
        ("\t    ", 1, 3),
        ("  \t  ", 1, 2),
        ("     ", 1, 2),
        ("       \t", 1, 3),
        ("        ", 1, 3),
        ("         ", 2, 3),
        ("\t\t\t", 2, 4),
    ];
    for spaces in [true, false] {
        let case = Case {
            style: indent(spaces, 4),
            ..TABS
        };
        let step = if spaces { "    " } else { "\t" };
        for (before, less, more) in cases {
            let line = format!("{before}|aaa");
            case.outdents(&line, &format!("{}|aaa", step.repeat(less)));
            case.indents(&line, &format!("{}|aaa", step.repeat(more)));
        }
    }
    let narrow = Case {
        style: Indent {
            indent_size: Some(2),
            ..indent(true, 8)
        },
        ..TABS
    };
    narrow.outdents("\t|a", "      |a");
    narrow.indents("   |a", "    |a");
}

#[test]
fn without_tab_stops_lines_move_by_a_whole_step() {
    // Line indent doesn't handle leading whitespace properly
    let case = Case {
        style: indent(true, 4),
        stops: false,
        ..TABS
    };
    case.indents("‹   a\n     b\n›c", "‹       a\n         b\n›c");
    case.outdents("‹       a\n     b\n›c", "‹   a\n b\n›c");
    case.outdents("‹\t   a\n  \t b\n c›", "‹   a\n b\nc›");
    case.indents("|", "    |");
    case.indents("  ‹a›", "      ‹a›");
    case.indents("‹  a›", "‹      a›");
}

#[test]
fn comments_keep_their_stars_in_line() {
    // indenting around doc block comments
    let case = Case {
        language: "javascript",
        ..TABS
    };
    let plain = "‹\n/**\n * a doc comment\n *\n * @type {number}\n */\nfunction hello() {}›";
    let deep =
        "‹\n\t/**\n\t * a doc comment\n\t *\n\t * @type {number}\n\t */\n\tfunction hello() {}›";
    case.indents(plain, deep);
    case.outdents(deep, plain);
    case.outdents(plain, plain);
}

#[test]
fn tab_adds_space_up_to_the_next_stop() {
    let run = |spaces, before| {
        let case = Case {
            style: indent(spaces, 4),
            ..TABS
        };
        case.run(Shift::Tab, before)
    };
    assert_eq!(run(true, "|My Second"), "    |My Second");
    assert_eq!(run(true, "M|y Second"), "M   |y Second");
    assert_eq!(run(true, "My S|econd"), "My S    |econd");
    assert_eq!(run(true, "\tab|c\n|d"), "\tab  |c\n    |d");
    assert_eq!(run(false, "ab|c"), "ab\t|c");
    assert_eq!(run(true, "a中|b"), "a中 |b");
    // A part of a line is replaced, and whole lines are indented.
    assert_eq!(run(true, "a‹b›c"), "a   |c");
    assert_eq!(run(true, "‹abc›\nd"), "‹    abc›\nd");
    assert_eq!(run(true, "a‹b\nc›d"), "    a‹b\n    c›d");
    // A blank line goes to the indentation of its block first.
    assert_eq!(run(true, "    a\n|"), "    a\n    |");
    assert_eq!(run(true, "    a\n    |"), "    a\n        |");
    assert_eq!(run(true, "    a\n|\n  b|"), "    a\n    |\n  b |");
}
