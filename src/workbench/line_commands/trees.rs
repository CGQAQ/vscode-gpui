//! Syntax trees for keys and commands. The tree of a long text stays for the
//! next letter, which then reads only what is near the change.
use crate::document::splice;
use gpui_kit::component::highlighter::LanguageRegistry;
use std::{
    cell::RefCell,
    ops::ControlFlow,
    time::{Duration, Instant},
};
use tree_sitter::{InputEdit, ParseOptions, ParseState, Parser, Point, Tree};

/// The window waits this long at most.
const TIME: Duration = Duration::from_millis(20);
/// Reading a shorter text from its start takes a small part of a frame.
const LONG: usize = 64 * 1024;
/// How long a language goes without trees after a text took too long.
const PAUSE: Duration = Duration::from_secs(10);

struct Last {
    language: String,
    read: Read,
}

enum Read {
    Tree(String, Tree),
    /// This many bytes took too long.
    Late(usize, Instant),
}

thread_local! {
    static LAST: RefCell<Option<Last>> = const { RefCell::new(None) };
}

/// The tree of a text, or nothing if it takes too long.
pub(in crate::workbench) fn parse(language: &str, text: &str) -> Option<Tree> {
    if text.len() < LONG {
        return read(language, text, None);
    }
    LAST.with_borrow_mut(|last| {
        let before = last.take().filter(|last| last.language == language);
        let before = match before.map(|last| last.read) {
            Some(Read::Late(size, at)) if text.len() >= size && at.elapsed() < PAUSE => {
                let read = Read::Late(size, at);
                *last = Some(Last {
                    language: language.into(),
                    read,
                });
                return None;
            }
            Some(Read::Tree(old, tree)) => Some(moved(&old, text, tree)),
            _ => None,
        };
        let tree = read(language, text, before.as_ref());
        let read = match &tree {
            Some(tree) => Read::Tree(text.into(), tree.clone()),
            None => Read::Late(text.len(), Instant::now()),
        };
        *last = Some(Last {
            language: language.into(),
            read,
        });
        tree
    })
}

/// A file with this text was closed, so its tree has no use any more.
pub(in crate::workbench) fn forget(text: &str) {
    if text.len() >= LONG {
        LAST.set(None);
    }
}

/// The tree of an earlier text, with its places in the new one.
fn moved(old: &str, new: &str, mut tree: Tree) -> Tree {
    let (before, after) = splice(old, new);
    if before.is_empty() && after.is_empty() {
        return tree;
    }
    tree.edit(&InputEdit {
        start_byte: before.start,
        old_end_byte: before.end,
        new_end_byte: after.end,
        start_position: point(old, before.start),
        old_end_position: point(old, before.end),
        new_end_position: point(new, after.end),
    });
    tree
}

fn point(text: &str, at: usize) -> Point {
    let before = &text.as_bytes()[..at];
    let start = before.iter().rposition(|byte| *byte == b'\n');
    Point {
        row: before.iter().filter(|byte| **byte == b'\n').count(),
        column: at - start.map_or(0, |start| start + 1),
    }
}

fn read(language: &str, text: &str, before: Option<&Tree>) -> Option<Tree> {
    let config = LanguageRegistry::singleton().language(crate::document::grammar(language))?;
    let mut parser = Parser::new();
    parser.set_language(&config.language?).ok()?;
    let start = Instant::now();
    let mut budget = |_: &ParseState| match start.elapsed() < TIME {
        true => ControlFlow::Continue(()),
        false => ControlFlow::Break(()),
    };
    parser.parse_with_options(
        &mut |offset, _| &text.as_bytes()[offset..],
        before,
        Some(ParseOptions::new().progress_callback(&mut budget)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads without a limit, so that a busy computer changes nothing.
    fn whole(text: &str, before: Option<&Tree>) -> Tree {
        let config = LanguageRegistry::singleton()
            .language("javascript")
            .unwrap();
        let mut parser = Parser::new();
        parser.set_language(&config.language.unwrap()).unwrap();
        parser.parse(text, before).unwrap()
    }

    #[test]
    fn a_moved_tree_reads_like_a_new_one() {
        let old = "const a = `é\n${b}`; // c\nlet d = [1];\n".repeat(200);
        let place = old.len() / 40 * 20;
        let place = old[..place].rfind("[1]").unwrap() + 1;
        for (range, added) in [
            (place..place, "\"x\\ny\", ü, "),
            (place..place + 1, ""),
            (place - 20..place, "/*"),
            (0..0, "\n"),
        ] {
            let mut new = old.clone();
            let start = old.floor_char_boundary(range.start);
            new.replace_range(start..range.end, added);
            let moved = moved(&old, &new, whole(&old, None));
            let (moved, fresh) = (whole(&new, Some(&moved)), whole(&new, None));
            assert_eq!(moved.root_node().to_sexp(), fresh.root_node().to_sexp());
            let end = |tree: &Tree| tree.root_node().end_position();
            assert_eq!(end(&moved), end(&fresh));
        }
        let same = moved(&old, &old, whole(&old, None));
        assert!(!same.root_node().has_changes());
    }

    #[test]
    fn points_count_bytes_after_the_last_line_break() {
        let at = |text: &str, at| (point(text, at).row, point(text, at).column);
        assert_eq!(at("aé\nb", 0), (0, 0));
        assert_eq!(at("aé\nb", 3), (0, 3));
        assert_eq!(at("aé\nb", 4), (1, 0));
        assert_eq!(at("aé\n\nb", 6), (2, 1));
    }

    #[test]
    fn a_language_that_takes_too_long_rests_only_for_texts_as_long() {
        let text = "x = 1;\n".repeat(LONG / 7 + 1);
        let late = |size, ago| {
            let at = Instant::now().checked_sub(ago).unwrap();
            LAST.set(Some(Last {
                language: "javascript".into(),
                read: Read::Late(size, at),
            }));
            parse("javascript", &text);
            LAST.with_borrow(|last| match &last.as_ref().unwrap().read {
                Read::Late(_, new) => *new != at,
                Read::Tree(..) => true,
            })
        };
        assert!(!late(text.len(), Duration::ZERO));
        assert!(late(text.len() + 1, Duration::ZERO));
        assert!(late(text.len(), PAUSE));
    }

    #[test]
    fn a_closed_long_file_leaves_no_tree() {
        let text = "x = 1;\n".repeat(LONG / 7 + 1);
        parse("javascript", &text);
        forget("x = 1;");
        assert!(LAST.with_borrow(Option::is_some));
        forget(&text);
        assert!(LAST.with_borrow(Option::is_none));
    }
}
