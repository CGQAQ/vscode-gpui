//! What is wrong with the message for a commit, and how to put it right.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::workbench) enum Fix {
    Clear,
    Wrap(usize),
    WrapAll,
}

impl Fix {
    pub fn title(self) -> &'static str {
        crate::workbench::locale::say(match self {
            Self::Clear => "Clear whitespace characters",
            Self::Wrap(_) => "Hard wrap line",
            Self::WrapAll => "Hard wrap all lines",
        })
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(in crate::workbench) struct Note {
    pub text: String,
    pub fixes: Vec<Fix>,
}

/// The first line has a limit of its own.
fn limit(line: usize, lengths: [usize; 2]) -> usize {
    lengths[usize::from(line > 0)]
}

/// VS Code counts UTF-16 units.
fn length(line: &str) -> usize {
    line.encode_utf16().count()
}

fn too_long(text: &str, lengths: [usize; 2]) -> impl Iterator<Item = (usize, &str)> {
    let lines = text.split('\n').enumerate();
    lines.filter(move |(ix, line)| length(line) > limit(*ix, lengths))
}

/// `current` is the line with the cursor. Its note goes before the others.
fn check(text: &str, current: usize, lengths: [usize; 2]) -> Option<Note> {
    if !text.is_empty() && text.trim().is_empty() {
        return Some(Note {
            text: "Current commit message only contains whitespace characters".into(),
            fixes: vec![Fix::Clear],
        });
    }
    let all: Vec<_> = too_long(text, lengths).collect();
    let own = all.iter().find(|(ix, _)| *ix == current);
    let &(ix, line) = own.or(all.first())?;
    let most = limit(ix, lengths);
    let over = length(line) - most;
    let characters = if over == 1 { "character" } else { "characters" };
    let place = if ix == current {
        "current line".into()
    } else {
        format!("line {}", ix + 1)
    };
    let mut fixes = vec![Fix::Wrap(ix)];
    if all.len() > 1 {
        fixes.push(Fix::WrapAll);
    }
    Some(Note {
        text: format!("{over} {characters} over {most} in {place}"),
        fixes,
    })
}

/// Break a line at spaces. A word that is too long stays as it is.
fn wrap(line: &str, most: usize) -> String {
    let mut rest = line.trim();
    let mut parts = vec![];
    while length(rest) > most {
        let mut units = 0;
        let mut before = None;
        let mut after = None;
        for (at, char) in rest.char_indices() {
            if char == ' ' && units > 0 {
                if units <= most {
                    before = Some(at);
                } else {
                    after = Some(at);
                    break;
                }
            }
            units += char.len_utf16();
        }
        let Some(at) = before.or(after) else {
            break;
        };
        parts.push(&rest[..at]);
        rest = &rest[at + 1..];
    }
    if !rest.is_empty() {
        parts.push(rest);
    }
    parts.join("\n")
}

fn fixed(text: &str, fix: Fix, lengths: [usize; 2]) -> String {
    if fix == Fix::Clear {
        return String::new();
    }
    let long: Vec<_> = too_long(text, lengths).map(|(ix, _)| ix).collect();
    let lines = text.split('\n').enumerate().map(|(ix, line)| {
        if long.contains(&ix) && (fix == Fix::WrapAll || fix == Fix::Wrap(ix)) {
            wrap(line, limit(ix, lengths))
        } else {
            line.to_owned()
        }
    });
    lines.collect::<Vec<_>>().join("\n")
}

impl Workbench {
    pub(in crate::workbench) fn message_note(&self, cx: &gpui::App) -> Option<Note> {
        if let Some(most) = self.git.limited {
            return Some(Note {
                text: format!(
                    "Too many changes were detected. Only the first {most} changes will be shown below."
                ),
                fixes: vec![],
            });
        }
        let input = self.git_commit.input.read(cx);
        let text = input.value();
        if self.git_commit.hides_note.as_ref() == Some(&text) {
            return None;
        }
        if let Some(message) = &self.git.progress.rebasing
            && text.trim_end() != message
        {
            return Some(Note {
                text: "It's not possible to change the commit message in the middle of a rebase. Please complete the rebase operation and use interactive rebase instead.".into(),
                fixes: vec![],
            });
        }
        if !self.git_setting_on("inputValidation") {
            return None;
        }
        let before = text.get(..input.cursor()).unwrap_or_default();
        let line = before.matches('\n').count();
        check(&text, line, self.message_lengths())
    }

    pub(in crate::workbench) fn fix_message(
        &mut self,
        fix: Fix,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let lengths = self.message_lengths();
        self.git_commit.input.clone().update(cx, |input, cx| {
            let text = fixed(&input.value(), fix, lengths);
            let end = text.len();
            input.replace_all(text, w, cx);
            input.set_selected_range(end..end, cx);
            w.focus(&input.focus_handle(cx), cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENGTHS: [usize; 2] = [10, 16];

    #[test]
    fn a_note_is_about_the_line_with_the_cursor() {
        assert_eq!(check("", 0, LENGTHS), None);
        assert_eq!(check("1234567890\n1234567890123456", 0, LENGTHS), None);
        let note = check(" \n ", 0, LENGTHS).unwrap();
        assert_eq!(note.fixes, [Fix::Clear]);
        let text = "1234567890a\n\n1234567890123456ab";
        let note = check(text, 0, LENGTHS).unwrap();
        assert_eq!(note.text, "1 character over 10 in current line");
        assert_eq!(note.fixes, [Fix::Wrap(0), Fix::WrapAll]);
        let note = check(text, 2, LENGTHS).unwrap();
        assert_eq!(note.text, "2 characters over 16 in current line");
        let note = check(text, 1, LENGTHS).unwrap();
        assert_eq!(note.text, "1 character over 10 in line 1");
        // This character counts twice in VS Code.
        assert!(check("12345678\u{1f600}1", 0, LENGTHS).is_some());
    }

    #[test]
    fn lines_break_at_spaces() {
        assert_eq!(wrap("one two three four", 9), "one two\nthree\nfour");
        assert_eq!(wrap("one two three four", 10), "one two\nthree four");
        assert_eq!(wrap("  abcdefghijk lm  ", 5), "abcdefghijk\nlm");
        assert_eq!(wrap("abcdefghijk", 5), "abcdefghijk");
        assert_eq!(wrap("one two", 7), "one two");
        assert_eq!(
            wrap("a \u{1f600}\u{1f600} b", 3),
            "a\n\u{1f600}\u{1f600}\nb"
        );
    }

    #[test]
    fn only_long_lines_change() {
        let text = "one two three\n  x\none two three four";
        assert_eq!(
            fixed(text, Fix::Wrap(0), LENGTHS),
            "one two\nthree\n  x\none two three four"
        );
        assert_eq!(
            fixed(text, Fix::WrapAll, LENGTHS),
            "one two\nthree\n  x\none two three\nfour"
        );
        assert_eq!(fixed(text, Fix::Clear, LENGTHS), "");
    }
}
