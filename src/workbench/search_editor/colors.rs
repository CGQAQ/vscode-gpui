//! Colors for the lines of the results that are on the screen, and for some
//! around them. There can be so many that all at once would take too long.
use super::*;
use gpui_kit::component::input::RopeExt;

/// How many lines more get their colors at each end.
const AROUND: usize = 400;
/// The next ones get theirs when they are this near.
const NEAR: usize = 100;
/// With folded files, many lines are between the first and the last one.
const MOST: usize = 4000;

pub(super) struct Colored {
    version: u64,
    seen: Range<usize>,
    rows: Range<usize>,
}

impl Colored {
    fn new(version: u64, seen: Range<usize>, lines: usize) -> Self {
        let start = seen.start.min(lines).saturating_sub(AROUND);
        let end = (seen.end + AROUND).min(lines).min(start + MOST);
        Self {
            version,
            seen,
            rows: start..end.max(start),
        }
    }

    fn reaches(&self, seen: &Range<usize>, lines: usize) -> bool {
        let near = seen.start.saturating_sub(NEAR)..(seen.end + NEAR).min(lines);
        self.seen == *seen || self.rows.start <= near.start && near.end <= self.rows.end
    }
}

impl Workbench {
    /// The part of the results that gets its colors now. All other texts get
    /// them at once.
    pub(in crate::workbench) fn part_to_color(
        &mut self,
        editor: gpui::EntityId,
        cx: &gpui::App,
    ) -> Option<Range<usize>> {
        let page = self.tabs.iter_mut().find_map(|tab| match tab {
            Tab::Search(page) if page.doc.editor.entity_id() == editor => Some(page),
            _ => None,
        })?;
        let state = page.doc.editor.read(cx);
        let text = state.text();
        let seen = state.visible_row_range().unwrap_or_default();
        let colored = Colored::new(page.doc.version, seen, text.lines_len());
        let last = colored.rows.end.saturating_sub(1);
        let part = text.line_start_offset(colored.rows.start)..text.line_end_offset(last);
        page.colored = Some(colored);
        Some(part)
    }

    /// Go on when other lines come near. The host starts from the beginning if
    /// a question is taken back, so there is only one at a time.
    pub(in crate::workbench) fn color_results(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for group in 0..self.groups.len() {
            let ix = self.groups.showing(group);
            let Some(Tab::Search(page)) = ix.and_then(|ix| self.tabs.get_mut(ix)) else {
                continue;
            };
            let state = page.doc.editor.read(cx);
            let provider = state.lsp().semantic_tokens_provider.clone();
            let (Some(provider), Some(seen), Some(colored)) =
                (provider, state.visible_row_range(), &page.colored)
            else {
                continue;
            };
            // The editor itself asks after each change.
            if page.coloring.is_some()
                || colored.version != page.doc.version
                || colored.reaches(&seen, state.text().lines_len())
            {
                continue;
            }
            let (id, editor) = (page.id(), page.doc.editor.clone());
            page.coloring = Some(cx.spawn_in(w, async move |this, cx| {
                let task = cx.update(|w, cx| {
                    let text = editor.read(cx).text().clone();
                    provider.semantic_tokens(&text, 0..text.len(), w, cx)
                });
                if let Ok(task) = task {
                    let _ = task.await;
                }
                let _ = this.update(cx, |app, cx| {
                    if let Some(page) = app.search_editor_mut(id) {
                        page.coloring = None;
                        cx.notify();
                    }
                });
            }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_go_on_before_their_end_is_in_sight() {
        let all = Colored::new(1, 0..40, 300);
        assert_eq!(all.rows, 0..300);
        assert!(all.reaches(&(260..300), 300));
        let part = Colored::new(1, 1000..1040, 9000);
        assert_eq!(part.rows, 600..1440);
        assert!(part.reaches(&(700..740), 9000) && part.reaches(&(1300..1340), 9000));
        assert!(!part.reaches(&(699..739), 9000) && !part.reaches(&(1301..1341), 9000));
        // Folded files.
        let far = Colored::new(1, 0..9000, 9000);
        assert_eq!(far.rows, 0..MOST);
        assert!(far.reaches(&(0..9000), 9000) && !far.reaches(&(5000..5040), 9000));
        // The text has become shorter since the last frame.
        assert_eq!(Colored::new(1, 500..540, 10).rows, 0..10);
        assert_eq!(Colored::new(1, 0..0, 0).rows, 0..0);
    }
}
