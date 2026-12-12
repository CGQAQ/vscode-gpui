//! Provider resources are keyed by the complete URI. Keeping this separate
//! from Document prevents a provider path entering file saves or recovery.
use super::*;

pub(super) struct ProviderTab {
    pub uri: String,
    pub title: String,
    pub language: String,
    pub editor: Entity<EditorState>,
    pub version: u64,
    selection: (Pos, Pos),
    _observer: gpui::Subscription,
}

impl ProviderTab {
    pub(super) fn select(&self, anchor: Pos, active: Pos, cx: &mut Context<Workbench>) {
        self.editor.update(cx, |state, cx| {
            let a = anchor.byte(state.text());
            let b = active.byte(state.text());
            state.set_selected_range_with_direction(a.min(b)..a.max(b), a > b, cx);
        });
    }

    fn current(&self, cx: &gpui::App) -> (Pos, Pos) {
        let state = self.editor.read(cx);
        let range = state.selected_range();
        let a = Pos::at(state.text(), range.start);
        let b = Pos::at(state.text(), range.end);
        if state.is_selection_reversed() {
            (b, a)
        } else {
            (a, b)
        }
    }
}

impl Workbench {
    pub(super) fn virtual_editor(&self, uri: &str) -> Option<&ProviderTab> {
        self.tabs.iter().find_map(|tab| match tab {
            Tab::Virtual(doc) if doc.uri == uri => Some(doc.as_ref()),
            _ => None,
        })
    }

    fn virtual_selection(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(Tab::Virtual(doc)) = self.tabs.get_mut(ix) else {
            return;
        };
        let selection = doc.current(cx);
        if doc.selection == selection {
            return;
        }
        doc.selection = selection;
        let event = json!({"type":"virtualSelection", "uri":doc.uri, "version":doc.version,
            "anchor":selection.0,"activePosition":selection.1});
        self.send(event);
        cx.notify();
    }

    pub(super) fn virtual_document(
        &mut self,
        event: host::VirtualDocument,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let host::VirtualDocument {
            request_id,
            uri,
            title,
            language_id,
            text,
            version,
            anchor,
            active_position,
            mut placement,
        } = event;
        let existing = self
            .tabs
            .iter()
            .position(|tab| matches!(tab, Tab::Virtual(doc) if doc.uri == uri));
        let ix = if let Some(ix) = existing {
            let Tab::Virtual(doc) = &mut self.tabs[ix] else {
                unreachable!()
            };
            if version > doc.version {
                let (a, b) = doc.current(cx);
                doc.version = version;
                doc.editor.update(cx, |state, cx| {
                    let y = state.scroll_y_f64();
                    state.set_value(text, window, cx);
                    state.set_scroll_y_f64(y, cx);
                });
                doc.select(a, b, cx);
            }
            // A change event never reopens, repositions or activates an editor.
            if request_id.is_none() {
                self.virtual_selection(ix, cx);
                return;
            }
            doc.title = title;
            if placement.preview == Some(true) {
                placement.preview = None;
            }
            ix
        } else {
            if request_id.is_none() {
                return;
            }
            let editor = cx.new(|cx| {
                let mut state = EditorState::new(window, cx)
                    .language(document::grammar(&language_id))
                    .soft_wrap(self.wrap)
                    .tab_size(self.settings.tab_size(None, &language_id))
                    .default_value(text);
                state.set_readonly(true, cx);
                state
            });
            let observer = cx.observe(&editor, |app, editor, cx| {
                if let Some(ix) = app
                    .tabs
                    .iter()
                    .position(|tab| matches!(tab, Tab::Virtual(doc) if doc.editor == editor))
                {
                    app.virtual_selection(ix, cx);
                }
            });
            self.tabs.push(Tab::Virtual(Box::new(ProviderTab {
                uri,
                title,
                language: language_id,
                editor,
                version,
                selection: Default::default(),
                _observer: observer,
            })));
            self.tabs.len() - 1
        };
        if self.settings.at(None, "workbench.editor.enablePreview", "") == false {
            placement.preview = Some(false);
        }
        let ix = self.place_tab(ix, placement, false, window, cx);
        if let (Some(a), Some(b), Tab::Virtual(doc)) = (anchor, active_position, &self.tabs[ix]) {
            doc.select(a, b, cx);
            self.virtual_selection(ix, cx);
        }
        if let Some(id) = request_id {
            self.reply(id, true, Value::Null);
        }
    }
}
