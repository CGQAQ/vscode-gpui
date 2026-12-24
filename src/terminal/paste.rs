//! Text from the clipboard. A shell runs every line it gets, so several lines
//! need a look first.
use super::options::Warning;
use super::*;
use gpui::{ClipboardEntry, PromptLevel};

#[derive(Debug, PartialEq)]
enum Check {
    Send(String),
    /// The question and a few of the lines.
    Ask(String, String),
}

/// The path of the first file, if there is no text beside it.
fn copied_file(item: &ClipboardItem) -> Option<String> {
    let mut entries = item.entries().iter();
    let mut file = None;
    let text = entries.any(|entry| match entry {
        ClipboardEntry::String(text) => !text.text().is_empty(),
        ClipboardEntry::ExternalPaths(paths) => {
            let first = paths.paths().first();
            file = file
                .take()
                .or(first.map(|path| path.to_string_lossy().into_owned()));
            false
        }
        ClipboardEntry::Image(_) => false,
    });
    file.filter(|_| !text)
}

fn lines(text: &str) -> Vec<&str> {
    let mut lines: Vec<_> = text.split('\n').collect();
    let last = lines.len() - 1;
    for line in &mut lines[..last] {
        *line = line.strip_suffix('\r').unwrap_or(line);
    }
    lines
}

fn check(text: String, bracketed: bool, warning: Warning) -> Check {
    let lines = lines(&text);
    if lines.len() == 1 || warning == Warning::Never {
        return Check::Send(text);
    }
    if warning == Warning::Auto {
        if bracketed {
            return Check::Send(text);
        }
        // The command waits for Enter, in case it is not the one that someone
        // meant to copy.
        if let [first, second] = lines[..]
            && second.trim().is_empty()
        {
            return Check::Send(first.to_owned());
        }
    }
    let mut detail = String::from("Preview:");
    for line in lines.iter().take(3) {
        detail.push('\n');
        detail.extend(line.chars().take(30));
        if line.chars().nth(30).is_some() {
            detail.push('…');
        }
    }
    if lines.len() > 3 {
        detail.push_str("\n…");
    }
    let count = lines.len();
    let title = format!("Are you sure you want to paste {count} lines of text into the terminal?");
    Check::Ask(title, detail)
}

pub(super) fn encode(text: &str, bracketed: bool) -> String {
    // A pasted escape must not be able to terminate bracketed paste early.
    let text = text
        .replace(['\x1b', '\0'], "")
        .replace("\r\n", "\n")
        .replace('\n', "\r");
    if bracketed {
        format!("\x1b[200~{text}\x1b[201~")
    } else {
        text
    }
}

impl Terminal {
    pub fn paste_clipboard(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let item = clipboard::get(cx);
        self.paste_item(item, w, cx);
    }

    /// What was selected last in any program.
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    pub fn paste_primary(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let item = cx.read_from_primary();
        self.paste_item(item, w, cx);
    }

    /// PowerShell takes the text from the clipboard by itself, but it knows
    /// nothing of copied files.
    pub fn paste_in_powershell(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let item = clipboard::get(cx);
        match item.as_ref().and_then(copied_file) {
            Some(_) => self.paste_item(item, w, cx),
            None => self.send("\x16".into(), cx),
        }
    }

    fn paste_item(&mut self, item: Option<ClipboardItem>, w: &mut Window, cx: &mut Context<Self>) {
        let text = item.and_then(|item| copied_file(&item).or_else(|| item.text()));
        let Some(text) = text.filter(|text| !text.is_empty()) else {
            return;
        };
        let bracketed = self.buffer().screen().bracketed_paste();
        let (title, detail) = match check(text.clone(), bracketed, self.options.warning) {
            Check::Send(text) => return self.paste_text(&text, cx),
            Check::Ask(title, detail) => (title, detail),
        };
        let buttons = [
            "Paste",
            "Paste as one line",
            "Paste and Don’t Ask Again",
            "Cancel",
        ];
        let answer = w.prompt(PromptLevel::Warning, &title, Some(&detail), &buttons, cx);
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| match answer {
                Ok(0) => this.paste_text(&text, cx),
                Ok(1) => this.paste_text(&lines(&text).concat(), cx),
                Ok(2) => {
                    cx.emit(Wish::NoWarning);
                    this.paste_text(&text, cx);
                }
                _ => {}
            });
        })
        .detach();
    }

    pub(super) fn paste_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let bracketed = self.pastes_whole();
        self.send(encode(text, bracketed), cx);
    }

    /// Whether the shell wants to know where pasted text begins and ends.
    pub(super) fn pastes_whole(&self) -> bool {
        !self.options.ignore_brackets && self.buffer().screen().bracketed_paste()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(text: &str, bracketed: bool, warning: Warning) -> Option<String> {
        match check(text.into(), bracketed, warning) {
            Check::Send(text) => Some(text),
            Check::Ask(..) => None,
        }
    }

    #[test]
    fn a_copied_file_counts_if_there_is_no_text() {
        let files = |names: &[&str]| {
            let paths = names.iter().map(std::path::PathBuf::from).collect();
            ClipboardEntry::ExternalPaths(gpui::ExternalPaths(paths))
        };
        let copied = |entries| copied_file(&ClipboardItem { entries });
        assert_eq!(copied(vec![files(&["one", "two"])]).unwrap(), "one");
        let text = ClipboardItem::new_string("text".into()).entries;
        assert_eq!(copied(text.clone()), None);
        let both = vec![files(&["one"]), text[0].clone()];
        assert_eq!(copied(both), None);
        assert_eq!(copied(vec![]), None);
    }

    #[test]
    fn asks_before_a_shell_would_run_lines() {
        use Warning::*;
        for warning in [Auto, Always, Never] {
            assert_eq!(sent("a", false, warning).as_deref(), Some("a"));
        }
        assert_eq!(sent("a\nb", false, Auto), None);
        assert_eq!(sent("a\nb", true, Auto).as_deref(), Some("a\nb"));
        assert_eq!(sent("a\nb", true, Always), None);
        assert_eq!(sent("a\nb", false, Never).as_deref(), Some("a\nb"));
        assert_eq!(sent("a\r\n", false, Auto).as_deref(), Some("a"));
        assert_eq!(sent("a\n  ", false, Auto).as_deref(), Some("a"));
        assert_eq!(sent("a\n", true, Auto).as_deref(), Some("a\n"));
        assert_eq!(sent("a\n", false, Always), None);
        assert_eq!(sent("a\n", false, Never).as_deref(), Some("a\n"));
    }

    #[test]
    fn the_question_shows_a_few_lines() {
        let long = "x".repeat(31);
        let Check::Ask(title, detail) = check(format!("{long}\r\nb\nc\nd"), false, Warning::Auto)
        else {
            panic!("No question");
        };
        assert_eq!(
            title,
            "Are you sure you want to paste 4 lines of text into the terminal?"
        );
        let cut = "x".repeat(30);
        assert_eq!(detail, format!("Preview:\n{cut}…\nb\nc\n…"));
        let Check::Ask(_, detail) = check("a\nb".into(), false, Warning::Auto) else {
            panic!("No question");
        };
        assert_eq!(detail, "Preview:\na\nb");
    }

    #[test]
    fn pasted_text_cannot_end_the_paste() {
        assert_eq!(encode("a\r\nb\n", false), "a\rb\r");
        assert_eq!(encode("a\x1b[201~b", true), "\x1b[200~a[201~b\x1b[201~");
    }

    #[test]
    fn lines_break_where_text_does() {
        assert_eq!(lines("a\r\nb\nc\r"), ["a", "b", "c\r"]);
        assert_eq!(lines("a\r\nb\n").concat(), "ab");
    }
}
