//! Taking the text of cells apart and putting it together, and shortening
//! what they print.
use super::*;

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

#[derive(Debug, PartialEq)]
pub(super) struct Shown {
    pub text: SharedString,
    /// Whether lines in the middle are missing.
    pub cut: bool,
}

/// The first and last lines of a text with more lines than fit.
pub(super) fn shorten(text: &SharedString, most: usize) -> Shown {
    // Only look at the lines that are shown. There can be a million.
    if text.lines().nth(most).is_none() {
        return Shown {
            text: text.clone(),
            cut: false,
        };
    }
    let first = most.saturating_sub(5);
    let mut lines: Vec<_> = text.lines().take(first).collect();
    lines.push("...");
    let last: Vec<_> = text.lines().rev().take(5).collect();
    lines.extend(last.into_iter().rev());
    Shown {
        text: lines.join("\n").into(),
        cut: true,
    }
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

    #[test]
    fn long_text_keeps_its_first_and_last_lines() {
        let text = |count: usize| {
            let lines: Vec<_> = (0..count).map(|line| line.to_string()).collect();
            SharedString::from(lines.join("\n"))
        };
        assert_eq!(shorten(&text(30), 30).text, text(30));
        let shown = shorten(&text(40), 8);
        assert_eq!(shown.text, "0\n1\n2\n...\n35\n36\n37\n38\n39");
        assert!(shown.cut && !shorten(&"".into(), 1).cut);
        assert_eq!(shorten(&text(9), 2).text, "...\n4\n5\n6\n7\n8");
    }
}
