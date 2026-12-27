//! A selection borrows both immutable, complete snapshots. Only a real Git
//! comparison can attach a local review and turn one into an index operation.
use super::*;
use crate::theme::Marks as _;
use crate::workbench::parts::{ByKey, tool_row_in};
use crate::workbench::view::roles::Spoken;
use anyhow::{Result, ensure};
use gpui::Role;
use std::sync::Arc;

#[derive(Clone)]
pub(in crate::workbench) struct Selection {
    model: Arc<Model>,
    /// Lines of the original and what is there now, in order.
    parts: Vec<(Range<usize>, Range<usize>)>,
}

impl Selection {
    /// All lines of a change.
    pub(super) fn whole(model: Arc<Model>, change: usize) -> Option<Self> {
        let parts = vec![model.changes.get(change)?.ranges()];
        Some(Self { model, parts })
    }

    /// Whether it has more than one line of a text.
    pub fn is_long(&self) -> bool {
        let count = |(old, new): &(Range<usize>, Range<usize>)| old.len().max(new.len());
        self.parts.iter().map(count).sum::<usize>() > 1
    }

    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.model, &other.model) && self.parts == other.parts
    }

    pub fn sides(&self) -> (&str, &str) {
        (&self.model.old.text, &self.model.new.text)
    }

    pub fn description(&self, staged: bool) -> String {
        let hull = |ranges: Vec<&Range<usize>>| {
            let shown = || ranges.iter().filter(|range| !range.is_empty());
            Some(shown().next()?.start..shown().next_back()?.end)
        };
        let new = hull(self.parts.iter().map(|(_, new)| new).collect());
        let old = hull(self.parts.iter().map(|(old, _)| old).collect());
        let (side, range) = match new {
            Some(new) => (if staged { "Index" } else { "Working tree" }, new),
            None => (
                if staged { "HEAD" } else { "Index" },
                old.unwrap_or_default(),
            ),
        };
        if range.len() == 1 {
            format!("{side} line {}", range.start + 1)
        } else {
            format!("{side} lines {}–{}", range.start + 1, range.end)
        }
    }

    pub fn splice(&self, reverse: bool) -> Result<String> {
        let model = &self.model;
        let (target, source) = match reverse {
            true => (&model.new, &model.old),
            false => (&model.old, &model.new),
        };
        // The viewer compares lines independently of CRLF spelling. Preserve
        // the destination convention if both sides have uniform, different
        // endings (e.g. an LF index and autocrlf checkout).
        let lf = |s: &str| !s.contains('\r');
        let crlf = |s: &str| s.contains("\r\n") && !s.replace("\r\n", "").contains(['\r', '\n']);
        let has_lines = target.text.contains('\n');
        let shorter = has_lines && lf(&target.text) && crlf(&source.text);
        let longer = has_lines && lf(&source.text) && crlf(&target.text);
        let normalized = |insert: &str| match (shorter, longer) {
            (true, _) => insert.replace("\r\n", "\n"),
            (_, true) => insert.replace('\n', "\r\n"),
            _ => insert.to_owned(),
        };
        let mut pieces = vec![];
        let mut end = 0;
        for (old, new) in &self.parts {
            let (remove, add) = if reverse { (new, old) } else { (old, new) };
            pieces.push(target.raw(end..remove.start).to_owned());
            pieces.push(normalized(source.raw(add.clone())));
            end = remove.end;
        }
        pieces.push(target.raw(end..target.len()).to_owned());
        pieces.retain(|piece| !piece.is_empty());
        // Selecting one half of an EOF replacement must never join two lines
        // or create a CRLF out of separate terminators without showing it.
        for pair in pieces.windows(2) {
            ensure!(
                pair[0].ends_with('\n') || (pair[0].ends_with('\r') && !pair[1].starts_with('\n')),
                "Select the entire hunk to preserve line boundaries."
            );
        }
        Ok(pieces.concat())
    }
}

impl State {
    pub(super) fn select(&self, index: usize) {
        let layout = self.layout();
        let Some(current) = self.model().change_at(index, layout) else {
            return;
        };
        self.current.set(current);
        self.selected.set(Some(index));
        self.select.rows.take();
    }

    /// The rows of the chosen line, or of the selected text around it.
    pub(super) fn chosen_rows(&self) -> Option<Range<usize>> {
        let row = self.selected.get()?;
        let rows = self.select.rows.borrow().clone();
        let around = rows.filter(|rows| rows.contains(&row));
        Some(around.unwrap_or(row..row + 1))
    }

    /// Choose the changed lines in these rows, if there are any.
    pub(super) fn choose_rows(&self, rows: Range<usize>) {
        let (model, layout) = (self.model(), self.layout());
        let touches = |change: &model::Change| change.ranges_in(&rows, layout).is_some();
        let change = model.changes.iter().position(touches);
        if let Some(change) = change {
            self.current.set(change);
        }
        let row = change.map(|change| rows.start.max(model.changes[change].start(layout)));
        self.selected.set(row);
        self.select.rows.replace(Some(rows));
    }

    fn selection(&self, line: bool) -> Option<Selection> {
        let model = self.model();
        if !line {
            return Selection::whole(model.clone(), self.current.get());
        }
        let (rows, layout) = (self.chosen_rows()?, self.layout());
        let changes = model.changes.iter();
        let parts = Vec::from_iter(changes.filter_map(|change| change.ranges_in(&rows, layout)));
        (!parts.is_empty()).then(|| Selection {
            model: model.clone(),
            parts,
        })
    }
}

impl DiffEditor {
    pub(in crate::workbench) fn selection(&self, line: bool) -> Option<Selection> {
        let selection = self.state.selection(line).filter(|_| self.has_parts());
        selection.filter(|selection| selection.model.actionable())
    }

    pub(in crate::workbench) fn select_line(&self, next: bool) {
        let state = &self.state;
        let layout = state.layout();
        let model = state.model();
        let changes = &model.changes;
        let current = state.current.get();
        let Some(h) = changes.get(current) else {
            return;
        };
        let index = match state.selected.get() {
            None if next => h.start(layout),
            None => h.end(layout) - 1,
            Some(i) if next && i + 1 < h.end(layout) => i + 1,
            Some(i) if !next && i > h.start(layout) => i - 1,
            Some(_) if next => changes[(current + 1) % changes.len()].start(layout),
            Some(_) => changes[(current + changes.len() - 1) % changes.len()].end(layout) - 1,
        };
        state.select(index);
        state.scroll_to(index, ScrollStrategy::Center);
    }

    pub(super) fn partial_bar(
        &self,
        colors: Palette,
        key: usize,
        app: Option<&Workbench>,
        cx: &mut Context<Workbench>,
    ) -> Div {
        let version = self.version;
        let staged = matches!(self.git, Some((_, true)));
        let selected = self.state.selected.get().is_some();
        let shown = self.state.selection(selected).unwrap();
        let is_long = selected && shown.is_long();
        let label = |one, more| if is_long { more } else { one };
        let bar = row()
            .h(px(28.))
            .flex_shrink_0()
            .px(px(8.))
            .gap(px(4.))
            .text_size(px(12.))
            .text_color(rgb(colors.dim))
            .border_b_1()
            .border_color(rgb(colors.border))
            .overflow_hidden();
        let command = |label: &'static str, id: &'static str, cx: &mut Context<Workbench>| {
            row()
                .id((id, key))
                .named(Role::Button, label)
                .h(px(22.))
                .px(px(6.))
                .flex_shrink_0()
                .cursor_pointer()
                .rounded(px(3.))
                .text_color(rgb(colors.text))
                .hover(move |s| s.hovered(colors))
                .child(label)
                .on_click(
                    cx.listener(move |app, _, w, cx| app.partial_command(id, Some(version), w, cx)),
                )
                .by_key_in(app, cx)
        };
        // Undo brings back what was in the editor, so that needs no question.
        let revert = match self.unsaved {
            true => ["Revert Hunk", "Revert Line", "Revert Lines"],
            false => ["Revert Hunk…", "Revert Line…", "Revert Lines…"],
        };
        let mut commands = match staged {
            true => vec![("Unstage Hunk", "git.unstageChange")],
            false => vec![
                ("Stage Hunk", "git.stageChange"),
                (revert[0], "git.revertChange"),
            ],
        };
        if selected && staged {
            let unstage = label("Unstage Line", "Unstage Lines");
            commands.push((unstage, "git.unstageSelectedRanges"));
        } else if selected {
            let stage = label("Stage Line", "Stage Lines");
            let revert = label(revert[1], revert[2]);
            commands.push((stage, "git.stageSelectedRanges"));
            commands.push((revert, "git.revertSelectedRanges"));
        }
        let name = format!("change-{key}");
        let commands = tool_row_in(app, name, "Change", cx, |cx| {
            let commands = commands.into_iter();
            let commands = commands.map(|(label, id)| command(label, id, cx));
            row().flex_shrink_0().gap(px(4.)).children(commands)
        });
        let label = shown.description(staged);
        let caption = if selected {
            label
        } else {
            format!("{label} · Click a line or use ↑ ↓")
        };
        bar.child(commands)
            .child(div().min_w_0().truncate().pl(px(6.)).child(caption))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(old: &str, new: &str, unified: bool) -> DiffEditor {
        let editor = DiffEditor::new(
            "Example".into(),
            "a".into(),
            "b".into(),
            Prepared::new(old.into(), new.into()),
        );
        editor
            .state
            .width
            .set(px(if unified { 400. } else { 800. }));
        editor
    }

    #[test]
    fn split_line_selection_preserves_other_changes_and_navigation_resets_it() {
        let diff = sample("a\nb\nmatch\nc", "1\n2\n3\nmatch\n4", false);
        diff.state.select(1);
        let selection = diff.state.selection(true).unwrap();
        assert_eq!(selection.splice(false).unwrap(), "a\n2\nmatch\nc");
        assert_eq!(selection.splice(true).unwrap(), "1\nb\n3\nmatch\n4");
        diff.select_line(true);
        assert_eq!(
            diff.state.selection(true).unwrap().splice(false).unwrap(),
            "a\nb\n3\nmatch\nc"
        );
        diff.select_line(true);
        assert_eq!(diff.state.current.get(), 1);
        diff.navigate(true);
        assert_eq!(diff.state.current.get(), 0);
        assert!(diff.state.selection(true).is_none());
        assert!(
            diff.selection(false).is_none(),
            "non-Git comparisons stay read-only"
        );
    }

    #[test]
    fn selected_lines_of_several_changes_go_together() {
        let diff = sample("a\nb\nc\nd\ne\nf\n", "a\n1\n2\nd\ne\n3\nf\n", false);
        let state = &diff.state;
        let texts = |rows| {
            state.choose_rows(rows);
            let selection = state.selection(true)?;
            let [stage, revert] = [false, true].map(|back| selection.splice(back).unwrap());
            Some((stage, revert, selection.description(false)))
        };
        let both = texts(2..6).unwrap();
        assert_eq!(both.0, "a\nb\n2\nd\ne\n3\nf\n");
        assert_eq!(both.1, "a\n1\nc\nd\ne\nf\n");
        assert_eq!(both.2, "Working tree lines 3–6");
        assert_eq!((state.current.get(), state.selected.get()), (0, Some(2)));
        assert!(state.selection(true).unwrap().is_long());
        let one = texts(4..7).unwrap();
        assert_eq!(one.0, "a\nb\nc\nd\ne\n3\nf\n");
        assert_eq!(one.2, "Working tree line 6");
        assert_eq!(state.current.get(), 1);
        assert!(!state.selection(true).unwrap().is_long());
        // Text without changes leaves nothing to stage by lines.
        assert!(texts(3..5).is_none());
        // A click chooses one line again.
        state.choose_rows(0..7);
        state.select(1);
        assert_eq!(state.chosen_rows(), Some(1..2));
    }

    #[test]
    fn unified_line_selection_only_applies_the_displayed_side() {
        let diff = sample("a\nb\nmatch\n", "1\n2\nmatch\n", true);
        diff.state.select(0);
        let deletion = diff.state.selection(true).unwrap();
        assert_eq!(deletion.splice(false).unwrap(), "b\nmatch\n");
        assert_eq!(deletion.splice(true).unwrap(), "a\n1\n2\nmatch\n");
        diff.state.select(3);
        let addition = diff.state.selection(true).unwrap();
        assert_eq!(addition.splice(false).unwrap(), "a\nb\n2\nmatch\n");
        assert_eq!(addition.splice(true).unwrap(), "1\nmatch\n");
    }

    #[test]
    fn unified_unterminated_eof_cannot_join_lines() {
        let diff = sample("left", "right", true);
        diff.state.select(0);
        assert!(diff.state.selection(true).unwrap().splice(true).is_err());
        diff.state.select(1);
        assert!(diff.state.selection(true).unwrap().splice(false).is_err());
        assert_eq!(
            diff.state.selection(false).unwrap().splice(false).unwrap(),
            "right"
        );
    }
}
