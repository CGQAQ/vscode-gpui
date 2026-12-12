//! Mirror the native tab strip into Code - OSS without resending file contents.
use super::*;
use gpui_kit::component::input::RopeExt;

impl Tab {
    // Paths and labels can change during Save As. Use the lifetime of the
    // native editor or the extension host's handle for identity instead.
    pub(super) fn tab_id(&self) -> String {
        match self {
            Self::Diff(_, id) => format!("diff:{id}"),
            Self::Doc(doc) => format!("text:{}", doc.editor.entity_id().as_u64()),
            Self::Custom(editor) => format!("custom:{}", editor.pane.id),
            Self::Web(pane) => format!("web:{}", pane.id),
            Self::Notebook(book) => format!("notebook:{}", book.id),
            Self::Extension(page) => format!("extension:{}", page.listing.id),
        }
    }

    fn tab_snapshot(&self) -> Value {
        let mut item = match self {
            Self::Diff(editor, _) => {
                json!({"kind":"diff","original":editor.original,"modified":editor.modified})
            }
            Self::Doc(doc) => json!({"kind":"text","path":doc.path}),
            Self::Web(pane) => json!({"kind":"webview","viewType":pane.view_type}),
            Self::Custom(editor) => {
                json!({"kind":"custom","path":editor.path,"viewType":editor.pane.view_type})
            }
            Self::Notebook(book) => {
                json!({"kind":"notebook","path":book.path,"viewType":book.view_type})
            }
            Self::Extension(_) => json!({"kind":"extension"}),
        };
        item["id"] = self.tab_id().into();
        item["title"] = self.title().into();
        item["dirty"] = self.dirty().into();
        item
    }
}

impl Workbench {
    pub(super) fn sync_tabs(&mut self) {
        let Some(host) = &self.host else { return };
        let tabs = self.tabs.iter().map(Tab::tab_snapshot).collect::<Vec<_>>();
        let active = if tabs.is_empty() {
            -1
        } else {
            self.active as i64
        };
        let snapshot = json!({"type":"tabs","active":active,"tabs":tabs});
        if self.last_tabs.as_ref() != Some(&snapshot) {
            host.send(snapshot.clone());
            self.last_tabs = Some(snapshot);
        }
    }

    pub(super) fn close_tabs(
        &mut self,
        ids: &[String],
        preserve_focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Preflight the entire request. Never let an extension discard unsaved
        // work or close an unrelated tab after the user rearranges the strip.
        let mut indices = Vec::with_capacity(ids.len());
        for id in ids {
            let Some(ix) = self.tabs.iter().position(|t| &t.tab_id() == id) else {
                return false;
            };
            let tab = &self.tabs[ix];
            if tab.dirty() || matches!(tab, Tab::Notebook(book) if book.saving()) {
                return false;
            }
            indices.push(ix);
        }
        indices.sort_unstable();
        indices.dedup();
        let focus = w
            .focused(cx)
            .filter(|_| preserve_focus && !indices.contains(&self.active));
        for ix in indices.into_iter().rev() {
            self.remove(ix, w, cx);
        }
        if let Some(focus) = focus {
            w.focus(&focus, cx);
        }
        true
    }

    pub(super) fn reveal_range(
        &self,
        path: &Path,
        start: Pos,
        end: Pos,
        kind: u8,
        cx: &mut Context<Self>,
    ) {
        let Some(doc) = self
            .tabs
            .get(self.active)
            .and_then(Tab::doc)
            .filter(|doc| doc.path.as_deref() == Some(path))
        else {
            return;
        };
        doc.editor.update(cx, |state, cx| {
            let height = f64::from(f32::from(state.line_height().unwrap_or(gpui::px(20.))));
            let bounds = state.input_bounds();
            let viewport = f64::from(f32::from(bounds.size.height)).max(height);
            let scroll = -state.scroll_y_f64();
            let first = start.line.min(state.text().lines_len().saturating_sub(1));
            let last = end
                .line
                .min(state.text().lines_len().saturating_sub(1))
                .max(first);
            let range = start.byte(state.text())..end.byte(state.text());
            // Prefer shaped coordinates for wrapped text already in the viewport.
            let (top, bottom) = if let Some(rect) = state.range_to_bounds(&range) {
                let y = scroll + f64::from(f32::from(rect.origin.y - bounds.origin.y));
                (y, y + f64::from(f32::from(rect.size.height)).max(height))
            } else {
                (first as f64 * height, (last + 1) as f64 * height)
            };
            let target = match kind {
                3 => top,
                0 | 2 if top >= scroll && bottom <= scroll + viewport => return,
                1 | 2 => top - (viewport - (bottom - top)).max(0.) / 2.,
                _ if top < scroll => top,
                _ => (bottom - viewport).min(top),
            };
            state.set_scroll_y_f64(-target.max(0.), cx);
        });
    }
}
