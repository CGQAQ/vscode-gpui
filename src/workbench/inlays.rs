//! GPUI owns inline layout, wrapping and caret hit testing. It debounces
//! provider calls for each editor independently, including split editors.
use super::*;
use gpui::{App, EntityId, WeakEntity};
use gpui_kit::component::input::{InlayHintProvider, Rope, RopeExt};
use lsp_types::{InlayHint, Position};
use std::{collections::HashMap, ops::Range, rc::Rc};

struct Request {
    session: u64,
    version: u64,
    tx: async_channel::Sender<Vec<InlayHint>>,
}

#[derive(Default)]
pub(super) struct Inlays {
    enabled: bool,
    sequence: u64,
    pending: HashMap<PathBuf, Request>,
}

impl Inlays {
    pub(super) fn cancel(&mut self, path: &Path, host: Option<&Host>) {
        if let Some(previous) = self.pending.remove(path)
            && let Some(host) = host
        {
            host.send(json!({"type":"dismissInlayHints","session":previous.session}));
        }
    }
}

struct Provider {
    owner: WeakEntity<Workbench>,
    editor: EntityId,
}

// The renderer consumes Unicode scalar offsets, unlike VS Code's UTF-16
// columns. Convert with the rope index, including for long single-line files.
fn render_position(text: &Rope, pos: Position) -> Option<Position> {
    let row = pos.line as usize;
    if row >= text.lines_len() {
        return None;
    }
    let line = text.slice_line(row);
    let utf16 = pos.character as usize;
    if utf16 > line.byte_to_utf16_idx(line.len()) {
        return None;
    }
    let byte = line.utf16_to_byte_idx(utf16);
    if line.byte_to_utf16_idx(byte) != utf16 {
        return None;
    }
    Some(Position::new(pos.line, line.byte_to_char_idx(byte) as u32))
}

impl InlayHintProvider for Provider {
    fn inlay_hints(
        &self,
        text: &Rope,
        range: Range<usize>,
        _: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<Vec<InlayHint>>> {
        let rx = self
            .owner
            .update(cx, |wb, _| {
                let host = wb.host.as_ref()?;
                if !wb.inlays.enabled {
                    return None;
                }
                let doc = wb
                    .tabs
                    .iter()
                    .filter_map(Tab::doc)
                    .find(|doc| doc.editor.entity_id() == self.editor)?;
                let path = doc.path.as_ref()?;
                let version = doc.version;
                wb.inlays.cancel(path, Some(host));
                wb.inlays.sequence += 1;
                let session = wb.inlays.sequence;
                let (tx, rx) = async_channel::bounded(1);
                wb.inlays.pending.insert(
                    path.clone(),
                    Request {
                        session,
                        version,
                        tx,
                    },
                );
                host.send(
                    json!({"type":"inlayHints","session":session,"path":path,"version":version,
                "start":Pos::at(text,range.start),"end":Pos::at(text,range.end)}),
                );
                Some(rx)
            })
            .ok()
            .flatten();
        let Some(rx) = rx else {
            return Task::ready(Ok(vec![]));
        };
        let text = text.clone();
        cx.spawn(async move |_| {
            let mut items = rx.recv().await.unwrap_or_default();
            items.retain_mut(|hint| {
                let Some(pos) = render_position(&text, hint.position) else {
                    return false;
                };
                hint.position = pos;
                true
            });
            Ok(items)
        })
    }
}

impl Workbench {
    pub(super) fn attach_inlays(&self, editor: &Entity<EditorState>, cx: &mut Context<Self>) {
        let provider = Provider {
            owner: cx.weak_entity(),
            editor: editor.entity_id(),
        };
        editor.update(cx, |state, _| {
            state.lsp_mut().inlay_hint_provider = Some(Rc::new(provider));
        });
    }

    pub(super) fn refresh_inlays(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if !enabled && !self.inlays.enabled {
            return;
        }
        self.inlays.enabled = enabled;
        for (_, request) in self.inlays.pending.drain() {
            if let Some(host) = &self.host {
                host.send(json!({"type":"dismissInlayHints","session":request.session}));
            }
        }
        for doc in self
            .tabs
            .iter()
            .filter_map(Tab::doc)
            .filter(|d| d.path.is_some())
        {
            doc.editor.update(cx, |state, cx| state.refresh(cx));
        }
    }

    pub(super) fn receive_inlays(
        &mut self,
        session: u64,
        path: &Path,
        version: u64,
        items: Vec<InlayHint>,
    ) {
        if self
            .inlays
            .pending
            .get(path)
            .is_some_and(|q| q.session == session && q.version == version)
            && let Some(request) = self.inlays.pending.remove(path)
            && let Some(ix) = self.index(path)
            && self.tabs[ix]
                .doc()
                .is_some_and(|doc| doc.version == version)
        {
            let _ = request.tx.try_send(items);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_hints_are_translated_to_gpui_columns() {
        let text = Rope::from("a\n猫🐈b");
        let at = |n| Position::new(1, n);
        assert_eq!(render_position(&text, at(1)), Some(at(1)));
        assert_eq!(render_position(&text, at(2)), None);
        assert_eq!(render_position(&text, at(3)), Some(at(2)));
        assert_eq!(render_position(&text, at(4)), Some(at(3)));
        assert_eq!(render_position(&text, at(5)), None);
        assert_eq!(render_position(&text, Position::new(2, 0)), None);
    }
}
