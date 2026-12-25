//! Remove trailing whitespace and fix the last line of a document that is
//! about to be saved. As in Code OSS, whitespace goes first and the last line
//! waits until code actions and formatters have finished.
use super::*;
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Step {
    Whitespace,
    Ending,
}

/// Bytes to remove, in document order, then text to add at the end.
#[derive(Default, PartialEq, Debug)]
struct Edit {
    remove: Vec<Range<usize>>,
    append: bool,
}

impl Edit {
    fn apply(&self, text: &str) -> Option<String> {
        if self.remove.is_empty() && !self.append {
            return None;
        }
        let mut output = String::with_capacity(text.len() + 1);
        let mut from = 0;
        for range in &self.remove {
            output.push_str(&text[from..range.start]);
            from = range.end;
        }
        output.push_str(&text[from..]);
        if self.append {
            output.push('\n');
        }
        Some(output)
    }

    /// Where an offset ends up. One inside removed text moves to its start.
    fn moved(&self, at: usize) -> usize {
        let removed: usize = self
            .remove
            .iter()
            .map(|range| at.clamp(range.start, range.end) - range.start)
            .sum();
        at - removed
    }
}

/// `carets` hold back the text in front of them, and `skip` is asked about the
/// first byte that would go.
fn whitespace(text: &str, carets: &[usize], skip: impl Fn(usize) -> bool) -> Edit {
    let mut edit = Edit::default();
    let mut start = 0;
    for line in text.split('\n') {
        let end = start + line.len();
        let from = start + line.trim_end_matches([' ', '\t']).len();
        let kept = carets
            .iter()
            .filter(|at| (start..=end).contains(at))
            .max()
            .map_or(from, |at| from.max(*at));
        if kept < end && !skip(from) {
            edit.remove.push(kept..end);
        }
        start = end + 1;
    }
    edit
}

/// None if a space could belong to a string and nobody can tell.
fn trimmed(text: &str, language: &str, carets: &[usize], in_strings: bool) -> Option<Edit> {
    let strings = match in_strings {
        true => Vec::new(),
        false => syntax_tokens::literals(language, text)?,
    };
    Some(whitespace(text, carets, |at| {
        let next = strings.partition_point(|range| range.end <= at);
        strings.get(next).is_some_and(|range| range.start <= at)
    }))
}

/// The text that a cell of a notebook is saved with. None if it stays.
pub(in crate::workbench) fn cell(
    settings: &settings::Settings,
    path: Option<&Path>,
    language: &str,
    text: &str,
    step: Step,
    carets: &[usize],
) -> Option<String> {
    let on = |key| settings.at(path, key, "") == true;
    let edit = match step {
        Step::Whitespace if on("files.trimTrailingWhitespace") => {
            let key = "files.trimTrailingWhitespaceInRegexAndStrings";
            let in_strings = settings.at(path, key, "") != false;
            trimmed(text, language, carets, in_strings)?
        }
        Step::Whitespace => return None,
        Step::Ending => ending(
            text,
            on("notebook.insertFinalNewline"),
            on("files.trimFinalNewlines"),
            carets.iter().copied().max(),
        ),
    };
    edit.apply(text)
}

/// `caret` is the last one that has to stay on its own line.
fn ending(text: &str, insert: bool, trim: bool, caret: Option<usize>) -> Edit {
    let mut edit = Edit::default();
    let last = text.rfind('\n').map_or(0, |at| at + 1);
    edit.append = insert && !text[last..].trim_matches([' ', '\t']).is_empty();
    // One line break ends the last line. The ones after it are extra.
    let kept = text.trim_end_matches('\n').len();
    if trim && kept < text.len() {
        let first = if kept == 0 { 0 } else { kept + 1 };
        let from = caret.map_or(first, |at| {
            let next = text[at..].find('\n').map_or(text.len(), |n| at + n + 1);
            first.max(next)
        });
        if from < text.len() {
            edit.remove.push(from..text.len());
        }
    }
    edit
}

impl Workbench {
    /// No code actions or formatters run between the steps for these files.
    pub(in crate::workbench) fn tidy_provider(
        &mut self,
        ix: usize,
        reason: Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for step in [Step::Whitespace, Step::Ending] {
            self.tidy(ix, step, reason, w, cx);
        }
    }

    /// Returns whether the text changed. Auto Save after a delay leaves the
    /// lines with a cursor alone, because the user may still be typing there.
    pub(super) fn tidy(
        &mut self,
        ix: usize,
        step: Step,
        reason: Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (editor, text, path, language) = match self.tabs.get(ix) {
            Some(Tab::Virtual(doc)) if doc.writable => (
                doc.editor.clone(),
                doc.text.clone(),
                None,
                doc.language.clone(),
            ),
            tab => match tab.and_then(Tab::doc) {
                Some(doc) => (
                    doc.editor.clone(),
                    doc.text.clone(),
                    doc.path.clone(),
                    doc.language().to_owned(),
                ),
                None => return false,
            },
        };
        let on = |key| self.settings.at(path.as_deref(), key, &language) == true;
        let mut options = match step {
            Step::Whitespace => [on("files.trimTrailingWhitespace"), false],
            Step::Ending => [
                on("files.insertFinalNewline"),
                on("files.trimFinalNewlines"),
            ],
        };
        let state = editor.read(cx);
        if options == [false; 2] || state.is_composing() || state.value() != text {
            return false;
        }
        let typing = reason == Reason::Delay;
        // Fields of a snippet can end in spaces the user has yet to fill in.
        if typing && self.tabs[ix].doc().is_some_and(|doc| doc.snippet.is_some()) {
            return false;
        }
        let mut carets = Vec::new();
        if typing {
            for (view, tab) in self.tabs.iter().enumerate() {
                if let Some(view) = tab.editor().filter(|editor_of_tab| {
                    **editor_of_tab == editor || self.model_index(view) == Some(ix)
                }) {
                    carets.extend(view.read(cx).selections().iter().map(|(range, reversed)| {
                        if *reversed { range.start } else { range.end }
                    }));
                }
            }
            match (self.carets_of_pages(ix), step) {
                (Some(places), _) => {
                    carets.extend(places.iter().map(|at| at.byte(state.text())));
                }
                (None, Step::Whitespace) => return false,
                (None, Step::Ending) => options[1] = false,
            }
        }
        let edit = match step {
            Step::Whitespace => {
                let key = "files.trimTrailingWhitespaceInRegexAndStrings";
                let in_strings = self.settings.at(path.as_deref(), key, &language) != false;
                match trimmed(&text, &language, &carets, in_strings) {
                    Some(edit) => edit,
                    None => return false,
                }
            }
            Step::Ending => ending(&text, options[0], options[1], carets.iter().copied().max()),
        };
        let Some(next) = edit.apply(&text) else {
            return false;
        };
        let selections = state
            .selections()
            .iter()
            .map(|(range, reversed)| (edit.moved(range.start)..edit.moved(range.end), *reversed))
            .collect();
        let edits = document::Tracked::between(&text, &next);
        let keep = tracked::Keep::Offset;
        self.edit_text(&editor, &edits, &next, selections, keep, w, cx);
        // A save in progress must not schedule another one for its own edit.
        let applying = std::mem::replace(&mut self.saves.applying, true);
        if self.tabs[ix].doc().is_some() {
            self.changed(ix, w, cx);
        } else {
            self.virtual_changed(ix, None, w, cx);
        }
        self.saves.applying = applying;
        true
    }

    /// Where extensions show a cursor in this text on their visible pages.
    /// None if one of them doesn't tell, so nobody knows where the user types.
    fn carets_of_pages(&self, ix: usize) -> Option<Vec<Pos>> {
        let mut carets = vec![];
        for (view, tab) in self.tabs.iter().enumerate() {
            if let Tab::Custom(page) = tab
                && self.model_index(view) == Some(ix)
                && self.groups.visible(view)
            {
                carets.push(page.navigation.as_ref()?.selection?.1);
            }
        }
        Some(carets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `|` marks a cursor.
    fn parse(marked: &str) -> (String, Vec<usize>) {
        let carets = marked
            .match_indices('|')
            .enumerate()
            .map(|(n, (at, _))| at - n)
            .collect();
        (marked.replace('|', ""), carets)
    }

    fn trimmed(marked: &str) -> String {
        let (text, carets) = parse(marked);
        whitespace(&text, &carets, |_| false)
            .apply(&text)
            .unwrap_or(text)
    }

    fn ended(marked: &str, insert: bool, trim: bool) -> String {
        let (text, carets) = parse(marked);
        ending(&text, insert, trim, carets.into_iter().max())
            .apply(&text)
            .unwrap_or(text)
    }

    #[test]
    fn whitespace_goes_from_every_line_except_in_front_of_a_cursor() {
        assert_eq!(trimmed("a  \n\t\nb\t \n"), "a\n\nb\n");
        assert_eq!(trimmed("a\u{a0} \n"), "a\u{a0}\n");
        assert_eq!(trimmed("a  |\nb  \n"), "a  \nb\n");
        assert_eq!(trimmed("a |  \n  |"), "a \n  ");
        assert_eq!(trimmed("|a  "), "a");
        assert_eq!(trimmed("a |  | \n"), "a   \n");
    }

    /// From the unit test of Code - OSS.
    #[test]
    fn several_cursors_hold_what_is_before_the_last_of_them() {
        assert_eq!(trimmed("|t|e|xt   "), "text");
        assert_eq!(trimmed("|text|   "), "text");
        assert_eq!(trimmed("|text| |  "), "text ");
        let text =
            "some text\t|\nsome more text\n\t|  \n|even more text  \n|and some |mixed\t   \t";
        let kept = "some text\t\nsome more text\n\t\neven more text\nand some mixed";
        assert_eq!(trimmed(text), kept);
        let text = text.replace('|', "");
        assert_eq!(trimmed(&text), kept.replace("\t", ""));
    }

    #[test]
    fn spaces_in_a_string_stay() {
        let text = "x = `a  \nb`  \n";
        let edit = whitespace(text, &[], |at| (4..11).contains(&at));
        assert_eq!(edit.apply(text).unwrap(), "x = `a  \nb`\n");
    }

    #[test]
    fn the_last_line_ends_once() {
        assert_eq!(ended("a", true, false), "a\n");
        assert_eq!(ended("a\n", true, false), "a\n");
        assert_eq!(ended("a\n  ", true, false), "a\n  ");
        assert_eq!(ended("", true, true), "");
        assert_eq!(ended("a\n\n\n", false, true), "a\n");
        assert_eq!(ended("a", false, true), "a");
        assert_eq!(ended("\n\n", false, true), "");
        assert_eq!(ended("a\n  \n\n", false, true), "a\n  \n");
        // A cursor holds the lines up to its own.
        assert_eq!(ended("a\n\n|\n\n", false, true), "a\n\n\n");
        assert_eq!(ended("a\n\n|", false, true), "a\n\n");
        assert_eq!(ended("|a\n\n", false, true), "a\n");
    }

    #[test]
    fn cells_have_a_setting_of_their_own_for_the_last_line() {
        let mut settings = settings::Settings::default();
        let tidied = |settings: &settings::Settings, text: &str| {
            let step = |text: &str, step| {
                cell(settings, None, "plaintext", text, step, &[]).unwrap_or(text.into())
            };
            step(&step(text, Step::Whitespace), Step::Ending)
        };
        settings.user = json!({"files.insertFinalNewline": true});
        assert_eq!(tidied(&settings, "a \n\n"), "a \n\n");
        assert_eq!(tidied(&settings, "a"), "a");
        settings.user = json!({
            "notebook.insertFinalNewline": true,
            "files.trimFinalNewlines": true,
            "files.trimTrailingWhitespace": true,
            "files.trimTrailingWhitespaceInRegexAndStrings": true,
        });
        assert_eq!(tidied(&settings, "a \nb\t"), "a\nb\n");
        assert_eq!(tidied(&settings, "a \n \n\n"), "a\n");
        assert_eq!(tidied(&settings, ""), "");
    }

    #[test]
    fn offsets_follow_the_text_around_them() {
        let edit = whitespace("ab  \n  \ncd", &[], |_| false);
        assert_eq!(edit.apply("ab  \n  \ncd").unwrap(), "ab\n\ncd");
        let moved = [0, 2, 3, 4, 5, 6, 7, 8, 10].map(|at| edit.moved(at));
        assert_eq!(moved, [0, 2, 2, 2, 3, 3, 3, 4, 6]);
    }
}
