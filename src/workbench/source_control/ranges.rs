//! Stage or revert the changes in the selected lines of an ordinary editor.
use super::*;
use crate::workbench::scm_gutter::compare;
use anyhow::Context as _;
use document::Tracked;
use flow::{Flow, Step, Stop};
use repository::partial::Operation;
use std::ops::Range;

const NOTHING: &str = "The selection range does not contain any changes.";
const COMPARED: &str = "The Git comparison changed. Select the changes again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    StageHunk,
    StageLines,
    Revert,
}

fn parse(id: &str) -> Option<Act> {
    Some(match id {
        "git.diff.stageHunk" => Act::StageHunk,
        "git.stageSelectedRanges" | "git.diff.stageSelection" => Act::StageLines,
        "git.revertSelectedRanges" => Act::Revert,
        _ => return None,
    })
}

/// Where the keys of these commands work.
pub(crate) fn key_context(id: &str) -> Option<&'static str> {
    match id {
        "git.stageSelectedRanges" | "git.revertSelectedRanges" => {
            Some("(CodeTextEditor > Input) || Comparison")
        }
        "git.unstageSelectedRanges" => Some("Comparison"),
        _ => None,
    }
}

/// Lines of the staged text, and what the editor has there. Both count from
/// zero. A text that ends with a line break has an empty last line.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Lines {
    old: Range<usize>,
    new: Range<usize>,
}

/// A line and a byte in it.
type Spot = (usize, usize);

fn lines(text: &str) -> Vec<&str> {
    text.split('\n').collect()
}

impl From<[usize; 4]> for Lines {
    fn from([a, b, c, d]: [usize; 4]) -> Self {
        Self {
            old: a - 1..b - 1,
            new: c - 1..d - 1,
        }
    }
}

fn differences(old: &str, new: &str) -> Vec<Lines> {
    let found = compare(old, new, false).into_iter();
    found.map(Lines::from).collect()
}

/// Where a change is in the editor. Removed lines are between two others.
fn span(change: &Lines, text: &[&str]) -> (Spot, Spot) {
    let end = |line: usize| (line, text[line].len());
    let last = text.len() - 1;
    match (&change.new, change.new.start) {
        (new, _) if !new.is_empty() => ((new.start, 0), end(new.end - 1)),
        (_, 0) => ((0, 0), end(0)),
        (_, at) if at > last => (end(last), end(last)),
        (_, at) => (end(at - 1), (at, 0)),
    }
}

fn touch(one: (Spot, Spot), other: (Spot, Spot)) -> bool {
    one.0.max(other.0) <= one.1.min(other.1)
}

/// The part of a change that is in these lines.
fn within(change: &Lines, rows: &Range<usize>, text: &[&str]) -> Option<Lines> {
    let all = ((rows.start, 0), (rows.end - 1, text[rows.end - 1].len()));
    if !touch(span(change, text), all) {
        return None;
    }
    if change.new.is_empty() {
        return Some(change.clone());
    }
    let new = change.new.start.max(rows.start)..change.new.end.min(rows.end);
    let old = if change.old.len() == change.new.len() {
        // Then one line most likely stands for the other.
        let start = change.old.start + new.start - change.new.start;
        start..start + new.len()
    } else {
        change.old.clone()
    };
    Some(Lines { old, new })
}

/// Whole lines, each only once.
fn rows(selections: &[(Spot, Spot)]) -> Vec<Range<usize>> {
    let mut all: Vec<_> = (selections.iter())
        .map(|(start, end)| start.0..end.0 + 1)
        .collect();
    all.sort_by_key(|rows| rows.start);
    let mut result: Vec<Range<usize>> = vec![];
    for rows in all {
        match result.last_mut() {
            Some(last) if rows.start <= last.end => last.end = last.end.max(rows.end),
            _ => result.push(rows),
        }
    }
    result
}

/// Without the lines where a selection ends before their first letter.
fn whole_lines(selections: &[(Spot, Spot)], text: &str) -> Vec<(Spot, Spot)> {
    let text = lines(text);
    let ends_before = |(start, end): &(Spot, Spot)| end.1 == 0 && end.0 > start.0;
    let whole = selections.iter().map(|selection| {
        let (start, (row, _)) = *selection;
        match ends_before(selection) {
            true => (start, (row - 1, text[row - 1].len())),
            false => *selection,
        }
    });
    whole.collect()
}

/// The old text with some of the changes.
fn apply(old: &str, new: &str, changes: &[Lines]) -> String {
    let (old, new) = (lines(old), lines(new));
    let mut result: Vec<&str> = vec![];
    let mut at = 0;
    for change in changes {
        result.extend(&old[at..change.old.start]);
        result.extend(&new[change.new.clone()]);
        at = change.old.end;
    }
    result.extend(&old[at..]);
    result.join("\n")
}

/// The changes to apply to the staged text, or why there are none.
fn choose(
    act: Act,
    old: &str,
    new: &str,
    selections: &[(Spot, Spot)],
    cursor: Spot,
) -> Result<Vec<Lines>, &'static str> {
    let mut changes = differences(old, new);
    let text = lines(new);
    match act {
        Act::StageHunk => {
            changes.retain(|change| touch(span(change, &text), (cursor, cursor)));
            changes.truncate(1);
            if changes.is_empty() {
                return Err("No hunk found at cursor position.");
            }
        }
        Act::StageLines => {
            let rows = rows(selections);
            let part = |change| rows.iter().find_map(|rows| within(change, rows, &text));
            changes = changes.iter().filter_map(part).collect();
            if changes.is_empty() {
                return Err(NOTHING);
            }
        }
        // These are the ones that stay.
        Act::Revert => {
            let count = changes.len();
            let is_selected = |change: &Lines| {
                let span = span(change, &text);
                selections.iter().any(|selection| touch(span, *selection))
            };
            changes.retain(|change| !is_selected(change));
            if changes.len() == count {
                return Err(NOTHING);
            }
        }
    }
    Ok(changes)
}

/// What an editor shows.
pub(super) struct Shown {
    path: PathBuf,
    text: SharedString,
    crlf: bool,
    format: document::TextEncoding,
    selections: Vec<(Spot, Spot)>,
    cursor: Spot,
}

impl Flow {
    /// The text that Git has staged. It has none of a new file.
    async fn staged_text(&mut self, shown: &Shown) -> Step<Option<String>> {
        let (path, fallback) = (shown.path.clone(), shown.format.fallback());
        let root = self.root.clone();
        self.git(move |_| Ok(Repository::gutter_base(&root, &path, fallback).ok()))
            .await
    }

    async fn stage_text(&mut self, shown: &Shown, text: &str) -> Step {
        let bytes = match document::checked_bytes(text, shown.format) {
            Ok(bytes) => bytes.into_owned(),
            Err(error) => return Err(Stop::Say("error", format!("{error:#}"))),
        };
        let path = shown.path.clone();
        self.git(move |git| git.stage_bytes(&path, &bytes)).await
    }

    /// Add changes of the editor to the staged text.
    async fn stage_lines(&mut self, shown: &Shown, staged: &str, changes: &[Lines]) -> Step {
        let new = if shown.crlf {
            shown.text.replace('\n', "\r\n")
        } else {
            shown.text.to_string()
        };
        // Lines that stay keep the line breaks that they have in Git.
        self.stage_text(shown, &apply(staged, &new, changes)).await
    }

    /// Stage one of the changes, which the caller knows.
    pub(super) async fn stage_one(
        &mut self,
        shown: &Shown,
        find: impl FnOnce(&[[usize; 4]]) -> Option<usize>,
    ) -> Step {
        let staged = self.staged_text(shown).await?;
        let staged = staged.unwrap_or_default();
        let all = compare(&staged, &shown.text, false);
        match find(&all).and_then(|ix| all.get(ix)) {
            Some(change) => {
                self.stage_lines(shown, &staged, &[Lines::from(*change)])
                    .await
            }
            None => Stop::warn("The change is no longer there."),
        }
    }

    /// Stage a part of a comparison whose text is not saved, or take it back.
    async fn take_part(
        &mut self,
        operation: Operation,
        shown: &Shown,
        part: &diff::Selection,
        version: u64,
    ) -> Step {
        let staged = self.staged_text(shown).await?.unwrap_or_default();
        if staged != part.sides().0 {
            self.app(|app, _, cx| app.staged_again(version, staged, cx))?;
            return Stop::warn(COMPARED);
        }
        let text = match part.splice(operation == Operation::Revert) {
            Ok(text) => text,
            Err(error) => return Stop::warn(format!("Git changes not applied. {error}")),
        };
        if operation == Operation::Stage {
            return self.stage_text(shown, &text).await;
        }
        let text = if shown.crlf {
            text.replace("\r\n", "\n")
        } else {
            text
        };
        self.app(|app, w, cx| app.replace_and_save(shown, &text, w, cx))?
    }

    async fn act_on_lines(&mut self, act: Act, shown: Shown) -> Step {
        // There is nothing to compare a new file with.
        let Some(staged) = self.staged_text(&shown).await? else {
            return Ok(());
        };
        let plain = staged.replace("\r\n", "\n");
        let chosen = choose(act, &plain, &shown.text, &shown.selections, shown.cursor);
        let changes = match chosen {
            Ok(changes) => changes,
            Err(text) => return Stop::info(text),
        };
        if act == Act::Revert {
            let new = apply(&plain, &shown.text, &changes);
            return self.app(|app, w, cx| app.replace_and_save(&shown, &new, w, cx))?;
        }
        self.stage_lines(&shown, &staged, &changes).await
    }
}

impl Workbench {
    fn shown_text(&self, cx: &gpui::App) -> Option<(usize, Shown)> {
        let ix = self.model_index(self.active)?;
        let doc = self.tabs[ix].doc()?;
        let path = doc.path.clone()?;
        let editor = self.tabs[self.active].editor()?.read(cx);
        let spot = |byte: usize| {
            let byte = byte.min(doc.text.len());
            let before = &doc.text[..doc.text.floor_char_boundary(byte)];
            let start = before.rfind('\n').map_or(0, |at| at + 1);
            (before.matches('\n').count(), before.len() - start)
        };
        let ranges = editor.selections();
        let selections = (ranges.iter()).map(|(range, _)| (spot(range.start), spot(range.end)));
        Some((
            ix,
            Shown {
                path,
                text: doc.text.clone(),
                crlf: doc.crlf,
                format: doc.format(),
                selections: selections.collect(),
                cursor: spot(editor.cursor()),
            },
        ))
    }

    /// The text of an open file, whatever is selected there.
    pub(super) fn whole_text(&self, path: &Path, cx: &gpui::App) -> Option<Shown> {
        let ix = self.index(path).and_then(|ix| self.model_index(ix))?;
        let doc = self.tabs[ix].doc()?;
        let state = doc.editor.read(cx);
        (!state.is_composing() && state.value() == doc.text).then(|| Shown {
            path: path.to_owned(),
            text: doc.text.clone(),
            crlf: doc.crlf,
            format: doc.format(),
            selections: vec![],
            cursor: (0, 0),
        })
    }

    /// The commands for parts of the comparison in front, whose text is not
    /// saved.
    pub(super) fn take_unsaved(
        &mut self,
        operation: Operation,
        line: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Diff(diff, _)) = self.front_tab() else {
            return;
        };
        let (version, part) = (diff.version, diff.selection(line));
        let path = diff.git.as_ref().map(|(path, _)| path);
        let (Some(part), Some(path)) = (part, path) else {
            return;
        };
        // A file that is saved by now can have other line breaks.
        let compared = part.sides().1.replace("\r\n", "\n");
        let shown = self.whole_text(path, cx);
        let shown = shown.filter(|shown| shown.text.replace("\r\n", "\n") == compared);
        let Some(shown) = shown else {
            return self.message("warn", COMPARED, cx);
        };
        self.git_flow(w, cx, async move |flow| {
            flow.take_part(operation, &shown, &part, version).await?;
            if operation == Operation::Stage {
                flow.reload().await?;
                flow.app(|app, w, cx| app.compare_again(version, w, cx))?;
            }
            Ok(())
        });
    }

    /// Whether the active editor can stage or revert its lines. The viewer of
    /// a comparison has a line of its own for this.
    pub(in crate::workbench) fn lines_available(&self, id: &str) -> bool {
        let path = match self.tabs.get(self.active) {
            _ if self.diff_viewer_focus().is_some() => None,
            Some(Tab::Doc(_) | Tab::Linked(_)) => self.active_path(),
            _ => None,
        };
        parse(id).is_some()
            && self.git_may_run()
            && path.is_some_and(|path| self.reaches(path))
            && !self.git.branch.is_empty()
    }

    pub(super) fn lines_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let Some(act) = parse(id).filter(|_| self.lines_available(id)) else {
            return;
        };
        let path = self.active_path().map(Path::to_owned);
        if !path.is_some_and(|path| self.enter_around(&path, w, cx)) {
            return;
        }
        let Some((_, mut shown)) = self.shown_text(cx) else {
            return;
        };
        let compared = match self.front_tab() {
            Some(Tab::Diff(diff, _)) => {
                // The comparison shows which lines are chosen.
                shown.selections = whole_lines(&shown.selections, &shown.text);
                (act != Act::Revert).then_some(diff.version)
            }
            _ => None,
        };
        self.git_flow(w, cx, async move |flow| {
            flow.act_on_lines(act, shown).await?;
            if let Some(version) = compared {
                flow.reload().await?;
                flow.app(|app, w, cx| app.compare_again(version, w, cx))?;
            }
            Ok(())
        });
    }

    fn replace_and_save(
        &mut self,
        shown: &Shown,
        new: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Step {
        let ix = self.index(&shown.path).and_then(|ix| self.model_index(ix));
        let same = |ix: &usize| (self.tabs[*ix].doc()).is_some_and(|doc| doc.text == shown.text);
        let Some(ix) = ix.filter(same) else {
            return Stop::warn("The file changed. Try again.");
        };
        self.write_text(ix, new, w, cx)
            .map_err(|error| Stop::Say("error", format!("Could not save the file. {error:#}")))
    }

    /// Change an open file and save it. Undo works as after typing.
    pub(super) fn write_text(
        &mut self,
        ix: usize,
        new: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let doc = self.tabs[ix].doc().context("The file is not open.")?;
        let edits = Tracked::between(&doc.text, new);
        let editor = doc.editor.clone();
        let ranges = edits.follow(&editor.read(cx).selections());
        self.edit_text(&editor, &edits, new, ranges, tracked::Keep::Offset, w, cx);
        self.changed(ix, w, cx);
        self.save(ix, None, w, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLD: &str = "a\nb\nc\nd\ne\nf\n";
    /// Two changed lines, a removed one, and a new one at the end.
    const NEW: &str = "A\nB\nc\ne\nf\ng\n";

    fn at(row: usize) -> (Spot, Spot) {
        ((row, 0), (row, 0))
    }

    fn staged(act: Act, selections: &[(Spot, Spot)]) -> Result<String, &'static str> {
        let changes = choose(act, OLD, NEW, selections, selections[0].1)?;
        Ok(apply(OLD, NEW, &changes))
    }

    #[test]
    fn differences_count_lines_from_zero() {
        let line = |old, new| Lines { old, new };
        assert_eq!(
            differences(OLD, NEW),
            [line(0..2, 0..2), line(3..4, 3..3), line(6..6, 5..6)]
        );
        assert_eq!(apply(OLD, NEW, &differences(OLD, NEW)), NEW);
        assert_eq!(apply(OLD, NEW, &[]), OLD);
        for (old, new) in [("a", "a\nb"), ("a\nb", "a"), ("", "a\n"), ("a\n", "")] {
            assert_eq!(apply(old, new, &differences(old, new)), new, "{old:?}");
        }
    }

    #[test]
    fn a_hunk_is_staged_at_the_cursor() {
        let hunk = |spot| staged(Act::StageHunk, &[(spot, spot)]);
        assert_eq!(hunk((1, 0)).unwrap(), "A\nB\nc\nd\ne\nf\n");
        // Removed lines are between the end of one line and the next one.
        assert_eq!(hunk((2, 1)).unwrap(), "a\nb\nc\ne\nf\n");
        assert_eq!(hunk((3, 0)).unwrap(), "a\nb\nc\ne\nf\n");
        assert_eq!(hunk((2, 0)), Err("No hunk found at cursor position."));
        assert_eq!(hunk((5, 1)).unwrap(), "a\nb\nc\nd\ne\nf\ng\n");
    }

    #[test]
    fn only_selected_lines_are_staged() {
        let lines = |all: &[(Spot, Spot)]| staged(Act::StageLines, all);
        assert_eq!(lines(&[at(1)]).unwrap(), "a\nB\nc\nd\ne\nf\n");
        assert_eq!(lines(&[at(0), at(5)]).unwrap(), "A\nb\nc\nd\ne\nf\ng\n");
        assert_eq!(lines(&[at(2)]).unwrap(), "a\nb\nc\ne\nf\n");
        assert_eq!(lines(&[at(4)]), Err(NOTHING));
        assert_eq!(lines(&[((0, 1), (6, 0))]).unwrap(), NEW);
        assert_eq!(rows(&[at(3), at(1), at(2), at(6)]), [1..4, 6..7]);
    }

    #[test]
    fn a_comparison_leaves_out_a_line_without_selected_text() {
        let chosen = [((0, 0), (2, 0)), ((3, 1), (3, 1)), ((4, 0), (5, 1))];
        let whole = [((0, 0), (1, 1)), ((3, 1), (3, 1)), ((4, 0), (5, 1))];
        assert_eq!(whole_lines(&chosen, NEW), whole);
    }

    #[test]
    fn reverting_keeps_the_other_changes() {
        let revert = |all: &[(Spot, Spot)]| staged(Act::Revert, all);
        assert_eq!(revert(&[at(1)]).unwrap(), "a\nb\nc\ne\nf\ng\n");
        assert_eq!(revert(&[at(5), at(3)]).unwrap(), "A\nB\nc\nd\ne\nf\n");
        assert_eq!(revert(&[at(4)]), Err(NOTHING));
    }
}
