//! A selection borrows both immutable, complete snapshots. Only a real Git
//! comparison can attach a local review and turn one into an index operation.
use super::*;
use crate::theme::Marks as _;
use crate::workbench::view::roles::Spoken;
use anyhow::{Result, ensure};
use gpui::Role;
use std::sync::Arc;

#[derive(Clone)]
pub(in crate::workbench) struct Selection {
    model: Arc<Model>,
    old: Range<usize>,
    new: Range<usize>,
}

impl Selection {
    /// All lines of a change.
    pub(super) fn whole(model: Arc<Model>, change: usize) -> Option<Self> {
        let (old, new) = model.changes.get(change)?.ranges();
        Some(Self { model, old, new })
    }

    pub fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.model, &other.model) && self.old == other.old && self.new == other.new
    }

    pub fn sides(&self) -> (&str, &str) {
        (&self.model.old.text, &self.model.new.text)
    }

    pub fn description(&self, staged: bool) -> String {
        let (side, range) = if self.new.is_empty() {
            (if staged { "HEAD" } else { "Index" }, &self.old)
        } else {
            (if staged { "Index" } else { "Working tree" }, &self.new)
        };
        if range.len() == 1 {
            format!("{side} line {}", range.start + 1)
        } else {
            format!("{side} lines {}–{}", range.start + 1, range.end)
        }
    }

    pub fn splice(&self, reverse: bool) -> Result<String> {
        let model = &self.model;
        let old = (&model.old, self.old.clone());
        let new = (&model.new, self.new.clone());
        let ((target, remove), (source, add)) = if reverse { (new, old) } else { (old, new) };
        let left = target.raw(0..remove.start);
        let insert = source.raw(add);
        let right = target.raw(remove.end..target.len());
        // The viewer compares lines independently of CRLF spelling. Preserve
        // the destination convention if both sides have uniform, different
        // endings (e.g. an LF index and autocrlf checkout).
        let normalized;
        let insert = if !insert.is_empty() && target.text.contains('\n') {
            let lf = |s: &str| !s.contains('\r');
            let crlf =
                |s: &str| s.contains("\r\n") && !s.replace("\r\n", "").contains(['\r', '\n']);
            if lf(&target.text) && crlf(&source.text) {
                normalized = insert.replace("\r\n", "\n");
                &normalized
            } else if lf(&source.text) && crlf(&target.text) {
                normalized = insert.replace('\n', "\r\n");
                &normalized
            } else {
                insert
            }
        } else {
            insert
        };
        // Selecting one half of an EOF replacement must never join two lines
        // or create a CRLF out of separate terminators without showing it.
        for (a, b) in [
            (left, if insert.is_empty() { right } else { insert }),
            (insert, right),
        ] {
            ensure!(
                a.is_empty()
                    || b.is_empty()
                    || a.ends_with('\n')
                    || (a.ends_with('\r') && !b.starts_with('\n')),
                "Select the entire hunk to preserve line boundaries."
            );
        }
        Ok([left, insert, right].concat())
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
    }

    fn selection(&self, line: bool) -> Option<Selection> {
        let model = self.model();
        let change = model.changes.get(self.current.get())?;
        let (old, new) = if line {
            change.row_ranges(self.selected.get()?, self.layout())?
        } else {
            change.ranges()
        };
        Some(Selection {
            model: model.clone(),
            old,
            new,
        })
    }
}

impl DiffEditor {
    pub(in crate::workbench) fn selection(&self, line: bool) -> Option<Selection> {
        self.partial.as_ref()?;
        self.state
            .selection(line)
            .filter(|selection| selection.model.actionable())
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
        cx: &mut Context<Workbench>,
    ) -> Div {
        let version = self.version;
        let staged = matches!(self.git, Some((_, true)));
        let selected = self.state.selected.get().is_some();
        let mut bar = row()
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
        };
        if staged {
            bar = bar.child(command("Unstage Hunk", "git.unstageChange", cx));
            if selected {
                bar = bar.child(command("Unstage Line", "git.unstageSelectedRanges", cx));
            }
        } else {
            bar = bar
                .child(command("Stage Hunk", "git.stageChange", cx))
                .child(command("Revert Hunk…", "git.revertChange", cx));
            if selected {
                bar = bar
                    .child(command("Stage Line", "git.stageSelectedRanges", cx))
                    .child(command("Revert Line…", "git.revertSelectedRanges", cx));
            }
        }
        let label = self.state.selection(selected).unwrap().description(staged);
        let caption = if selected {
            label
        } else {
            format!("{label} · Click a line or use ↑ ↓")
        };
        bar.child(div().min_w_0().truncate().pl(px(6.)).child(caption))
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
