//! Language-provider occurrences have their own decoration layer, independent
//! of search matches, diagnostics and extension-created decorations.
use super::*;
use gpui::{App, HighlightStyle, rgba};
use gpui_kit::component::input::{TextDecoration, TextDecorationCollection};
use host::Highlight;

#[derive(Default)]
pub(super) struct Highlights {
    pub enabled: bool,
    sequence: u64,
    timer: Option<Task<()>>,
    pending: Option<Request>,
    visible: Option<Visible>,
}

struct Request {
    session: u64,
    selection: (Pos, Pos),
    navigate: Option<bool>,
}

struct Visible {
    version: u64,
    items: Vec<Highlight>,
    layer: TextDecorationCollection,
}

fn target(items: &[Highlight], caret: Pos, previous: bool) -> Option<Pos> {
    if items.is_empty() {
        return None;
    }
    let index = items
        .iter()
        .position(|h| h.start <= caret && caret <= h.end);
    let next = match index {
        Some(i) if previous => i.checked_sub(1).unwrap_or(items.len() - 1),
        Some(i) => (i + 1) % items.len(),
        None if previous => items
            .iter()
            .rposition(|h| h.start < caret)
            .unwrap_or(items.len() - 1),
        None => items.iter().position(|h| h.start > caret).unwrap_or(0),
    };
    Some(items[next].start)
}

impl Workbench {
    fn highlight_snapshot(&self, cx: &App) -> Option<(u64, (Pos, Pos))> {
        let Tab::Doc(doc) = self.tabs.get(self.active)? else {
            return None;
        };
        let state = doc.editor.read(cx);
        if doc.path.is_none() || state.is_composing() || state.selections().len() != 1 {
            return None;
        }
        let selection = doc.current_selection(cx);
        (selection.0.line == selection.1.line).then_some((doc.version, selection))
    }

    fn clear_highlights(&mut self, cx: &mut Context<Self>) {
        self.highlights.timer = None;
        if let Some(q) = self.highlights.pending.take() {
            self.send(json!({"type":"dismissDocumentHighlights","session":q.session}));
        }
        if let Some(visible) = self.highlights.visible.take() {
            visible.layer.clear(cx);
        }
    }

    pub(super) fn refresh_highlights(&mut self, force: bool, cx: &mut Context<Self>) {
        if !self.highlights.enabled {
            self.clear_highlights(cx);
            return;
        }
        let snapshot = self.highlight_snapshot(cx);
        // Moving within or between known occurrences keeps the marks in place.
        if !force
            && let Some((version, (a, b))) = snapshot
            && let Some(visible) = &self.highlights.visible
            && version == visible.version
            && visible
                .items
                .iter()
                .any(|h| h.start <= a.min(b) && h.end >= a.max(b))
        {
            return;
        }
        self.clear_highlights(cx);
        if snapshot.is_none() {
            return;
        }
        self.highlights.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(220))
                .await;
            let _ = this.update(cx, |wb, cx| wb.request_highlights(None, cx));
        }));
    }

    pub(super) fn request_highlights(&mut self, navigate: Option<bool>, cx: &mut Context<Self>) {
        self.clear_highlights(cx);
        if !self.highlights.enabled {
            return;
        }
        let Some((version, selection)) = self.highlight_snapshot(cx) else {
            return;
        };
        self.highlights.sequence += 1;
        let session = self.highlights.sequence;
        self.highlights.pending = Some(Request {
            session,
            selection,
            navigate,
        });
        self.send(
            json!({"type":"documentHighlights", "session":session, "path":self.active_path(),
            "version":version, "position":selection.1}),
        );
    }

    pub(super) fn receive_highlights(
        &mut self,
        session: u64,
        path: &Path,
        version: u64,
        items: Vec<Highlight>,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = self.highlights.pending.take_if(|q| q.session == session) else {
            return;
        };
        if self.active_path() != Some(path)
            || self.highlight_snapshot(cx) != Some((version, request.selection))
            || items.is_empty()
        {
            return;
        }
        let active = cx.global::<theme::Active>();
        let theme = self.themes.iter().find(|t| t.id == active.id);
        let light = matches!(active.kind.as_str(), "light" | "hcLight");
        let color = |name, dark, pale| {
            decorations::color(name, theme)
                .unwrap_or_else(|| rgba(if light { pale } else { dark }).into())
        };
        let text = color("editor.wordHighlightTextBackground", 0x91919138, 0x57575728);
        let read = color("editor.wordHighlightBackground", 0x575757b8, 0x57575740);
        let write = color(
            "editor.wordHighlightStrongBackground",
            0x004972cf,
            0x0e639c55,
        );
        let Some(Tab::Doc(doc)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let rope = doc.editor.read(cx).text();
        let decorations = items
            .iter()
            .map(|item| {
                let background = match item.kind {
                    2 => read,
                    3 => write,
                    _ => text,
                };
                TextDecoration::new(
                    item.start.byte(rope)..item.end.byte(rope),
                    HighlightStyle {
                        background_color: Some(background),
                        ..Default::default()
                    },
                )
            })
            .collect();
        // GPUI text collections are reusable but cannot be disposed individually.
        let layer = doc.occurrences.get_or_insert_with(|| {
            doc.editor.update(cx, |state, cx| {
                state.create_decorations_collection(vec![], cx)
            })
        });
        layer.set(decorations, cx);
        self.highlights.visible = Some(Visible {
            version,
            items,
            layer: layer.clone(),
        });
        if let Some(previous) = request.navigate {
            self.navigate_highlight(previous, cx);
        }
    }

    pub(super) fn navigate_highlight(&mut self, previous: bool, cx: &mut Context<Self>) {
        let Some((version, selection)) = self.highlight_snapshot(cx) else {
            return;
        };
        if let Some(visible) = &self.highlights.visible
            && visible.version == version
            && let Some(pos) = target(&visible.items, selection.1, previous)
        {
            self.set_selection(self.active, pos, pos, cx);
        } else if let Some(request) = &mut self.highlights.pending
            && request.selection == selection
        {
            request.navigate = Some(previous);
        } else {
            self.request_highlights(Some(previous), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pos(character: usize) -> Pos {
        Pos { line: 0, character }
    }
    #[test]
    fn navigation_skips_the_current_occurrence_and_wraps() {
        let items = [2, 8, 15].map(|i| Highlight {
            start: pos(i),
            end: pos(i + 3),
            kind: 2,
        });
        assert_eq!(target(&items, pos(4), false), Some(pos(8)));
        assert_eq!(target(&items, pos(2), true), Some(pos(15)));
        assert_eq!(target(&items, pos(18), false), Some(pos(2)));
        assert_eq!(target(&items, pos(7), true), Some(pos(2)));
        assert_eq!(target(&[], pos(0), false), None);
    }
}
