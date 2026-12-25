//! Taking the text of cells apart and putting it together, and shortening
//! what they print.
use super::*;
use std::{cell::RefCell, ops::Range, rc::Rc};

/// The pieces of a text that is split at some offsets. At the end of a line
/// the next piece starts with the next line.
pub(super) fn split(text: &str, points: impl IntoIterator<Item = usize>) -> Vec<String> {
    let points = points.into_iter().map(|at| {
        let at = at.min(text.len());
        let is_end = text[at..].starts_with('\n');
        let is_blank = at == 0 || text[..at].ends_with('\n');
        at + usize::from(is_end && !is_blank)
    });
    let mut points: Vec<_> = points.collect();
    points.sort_unstable();
    points.dedup();
    let mut pieces = Vec::new();
    let mut start = 0;
    for end in points.into_iter().chain([text.len()]) {
        pieces.push(text[start..end].to_owned());
        start = end;
    }
    pieces
}

/// Longer outputs that scroll only have their last lines.
const LAST_LINES: usize = 5000;

/// How to show a printed text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Wish {
    /// How many lines to show, unless the text scrolls.
    pub lines: usize,
    pub scrolls: bool,
    /// Whether paths of files are links.
    pub files: bool,
    /// Whether only web pages are links. The others need the notebook.
    pub web: bool,
}

/// What is on the page of a printed text.
#[derive(Debug, Default)]
pub(super) struct Shown {
    pub text: SharedString,
    pub styles: Vec<(Range<usize>, ansi::Style)>,
    pub links: links::Links,
    /// Whether lines in the middle are missing.
    pub cut: bool,
    /// Whether the start is missing.
    pub late: bool,
}

/// A text with escape sequences as a cell printed it, or the stack of an
/// error. Finding its colors and links takes time, so that is done once.
#[derive(Clone)]
pub(super) struct Printed {
    source: String,
    is_stack: bool,
    shown: RefCell<Option<(Wish, Rc<Shown>)>>,
}

impl Printed {
    pub(super) fn new(source: &str, is_stack: bool) -> Self {
        let source = source.replace("\r\n", "\n").replace('\r', "\n");
        Self {
            source,
            is_stack,
            shown: RefCell::default(),
        }
    }

    /// All of it without colors, to read it somewhere else.
    /// Whether there is nothing to see, except for colors.
    pub(super) fn is_empty(&self) -> bool {
        self.source.len() < 256 && self.plain().is_empty()
    }

    pub(super) fn plain(&self) -> String {
        ansi::parse(&self.source).0
    }

    pub(super) fn shown(&self, wish: Wish) -> Rc<Shown> {
        let mut last = self.shown.borrow_mut();
        if let Some((old, shown)) = last.as_ref()
            && *old == wish
        {
            return shown.clone();
        }
        let shown = Rc::new(self.show(wish));
        *last = Some((wish, shown.clone()));
        shown
    }

    fn show(&self, wish: Wish) -> Shown {
        let source = self.source.strip_suffix('\n').unwrap_or(&self.source);
        let mut shown = Shown::default();
        let (mut text, mut styles) = if wish.scrolls {
            let breaks = source.rmatch_indices('\n').map(|(at, _)| at + 1);
            let start = breaks.clone().nth(LAST_LINES - 1).unwrap_or(0);
            shown.late = start > 0;
            ansi::parse(&source[start..])
        } else if let Some((head, tail)) = shorten(source, wish.lines) {
            shown.cut = true;
            let (mut text, mut styles) = ansi::parse(head);
            text.push_str(if text.is_empty() { "...\n" } else { "\n...\n" });
            let (end, more) = ansi::parse(tail);
            let start = text.len();
            text.push_str(&end);
            let more = more.into_iter();
            styles
                .extend(more.map(|(range, style)| (range.start + start..range.end + start, style)));
            (text, styles)
        } else {
            ansi::parse(source)
        };
        shown.links = if self.is_stack {
            links::stack(&text)
        } else {
            links::find(&text, wish.files)
        };
        if wish.web {
            let is_page = |target: &links::Target| matches!(target, links::Target::Web(_));
            shown.links.retain(|(_, target)| is_page(target));
        }
        shown.styles.append(&mut styles);
        shown.text = std::mem::take(&mut text).into();
        shown
    }

    /// The first place in a stack that is in a cell.
    pub(super) fn origin(&self) -> Option<(String, links::Target)> {
        let shown = self.show(Wish {
            lines: 1000,
            scrolls: false,
            files: false,
            web: false,
        });
        let mut links = shown.links.iter();
        let (range, target) =
            links.find(|(_, target)| matches!(target, links::Target::Cell(_, Some(_))))?;
        Some((shown.text[range.clone()].to_owned(), target.clone()))
    }
}

/// The first and last lines of a text with more lines than fit.
fn shorten(text: &str, most: usize) -> Option<(&str, &str)> {
    // Only look at the lines that are shown. There can be a million.
    text.match_indices('\n').nth(most.saturating_sub(1))?;
    let head = match most.saturating_sub(5) {
        0 => 0,
        first => text.match_indices('\n').nth(first - 1)?.0,
    };
    let tail = text.rmatch_indices('\n').nth(4).map_or(0, |(at, _)| at + 1);
    Some((&text[..head], &text[tail..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_splits_at_every_cursor() {
        assert_eq!(split("var b = 1;", [5, 3]), ["var", " b", " = 1;"]);
        assert_eq!(split("ab\ncd", [2]), ["ab\n", "cd"]);
        assert_eq!(split("ab\ncd", [2, 3]), ["ab\n", "cd"]);
        assert_eq!(split("ab\n\ncd", [3]), ["ab\n", "\ncd"]);
        assert_eq!(split("ab", [0]), ["", "ab"]);
        assert_eq!(split("ab", [2]), ["ab", ""]);
        assert_eq!(split("", [0]), ["", ""]);
    }

    const FEW: Wish = Wish {
        lines: 8,
        scrolls: false,
        files: false,
        web: false,
    };

    fn numbers(count: usize) -> String {
        let lines: Vec<_> = (0..count).map(|line| line.to_string()).collect();
        lines.join("\n")
    }

    #[test]
    fn long_text_keeps_its_first_and_last_lines() {
        let show = |count, lines| Printed::new(&numbers(count), false).shown(Wish { lines, ..FEW });
        assert_eq!(show(30, 30).text, numbers(30));
        let shown = show(40, 8);
        assert_eq!(shown.text, "0\n1\n2\n...\n35\n36\n37\n38\n39");
        assert!(shown.cut && !show(0, 1).cut && !show(1, 1).cut);
        assert_eq!(show(9, 2).text, "...\n4\n5\n6\n7\n8");
        // The end of the last line is not another line.
        assert!(
            !Printed::new("1\r\n2\r3\n", false)
                .shown(Wish { lines: 3, ..FEW })
                .cut
        );
    }

    #[test]
    fn only_web_pages_stay_links_away_from_the_notebook() {
        let text = Printed::new("See https://example.com and ./src/main.rs:3", false);
        let files = Wish { files: true, ..FEW };
        assert_eq!(text.shown(files).links.len(), 2);
        let shown = text.shown(Wish { web: true, ..files });
        assert!(matches!(&shown.links[..], [(_, links::Target::Web(_))]));
    }

    #[test]
    fn text_that_scrolls_ends_with_its_last_line() {
        let scrolls = Wish {
            scrolls: true,
            ..FEW
        };
        let shown = Printed::new(&numbers(LAST_LINES), false).shown(scrolls);
        assert!(!shown.late && !shown.cut && shown.text.starts_with("0\n"));
        let shown = Printed::new(&numbers(LAST_LINES + 2), false).shown(scrolls);
        assert!(shown.late && shown.text.starts_with("2\n") && shown.text.ends_with("5001"));
    }

    #[test]
    fn colors_and_links_stay_at_their_text() {
        let source = format!(
            "\u{1b}[31mred\n{}\n\u{1b}[32mhttps://a.b/c\u{1b}[0m",
            numbers(20)
        );
        let shown = Printed::new(&source, false).shown(FEW);
        let marked: Vec<_> = shown
            .styles
            .iter()
            .map(|(range, _)| &shown.text[range.clone()])
            .collect();
        // Colors do not go on after the gap.
        assert_eq!(marked, ["red\n0\n1", "https://a.b/c"]);
        assert_eq!(&shown.text[shown.links[0].0.clone()], "https://a.b/c");
        let stack = Printed::new("Cell In[2], line 7\n----> 7 x", true);
        assert_eq!(
            stack.origin(),
            Some(("line 7".into(), links::Target::Cell(2, Some(7))))
        );
        assert_eq!(Printed::new("ValueError", true).origin(), None);
    }
}
