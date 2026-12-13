//! Custom text editor navigation is per panel. The extension host holds
//! the view state. A picker session is the only reference we send back.
use super::*;

pub(super) struct Navigation {
    pub selection: Option<(Pos, Pos)>,
    pub version: u64,
    pub session: u64,
    symbols: Vec<host::Symbol>,
}

impl Navigation {
    pub fn current_symbol(&self) -> Option<&host::Symbol> {
        let pos = self.selection?.1;
        // Symbols arrive in document order with parents before children.
        self.symbols
            .iter()
            .rev()
            .find(|item| item.body.is_some_and(|(a, b)| a <= pos && pos <= b))
    }
}

impl Workbench {
    pub(super) fn update_custom_navigation(
        &mut self,
        id: &str,
        enabled: bool,
        version: Option<u64>,
        selection: Option<(Pos, Pos)>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.panel_index(id) else {
            return;
        };
        let Tab::Custom(editor) = &mut self.tabs[ix] else {
            return;
        };
        let Some(doc) = &editor.document else { return };
        if enabled {
            if version != Some(doc.version) {
                return;
            }
            if let Some(nav) = &mut editor.navigation
                && nav.version == doc.version
            {
                nav.selection = selection;
                cx.notify();
                return;
            }
            editor.navigation = Some(Navigation {
                selection,
                version: doc.version,
                session: 0,
                symbols: vec![],
            });
        } else {
            editor.navigation = None;
        }
        if matches!(&self.picker,Some(Picker::DocumentSymbols{panel:Some(target),..}) if target==id)
        {
            self.dismiss(w, cx);
        }
        if ix == self.active && enabled {
            self.request_custom_outline();
        }
        cx.notify();
    }

    pub(super) fn request_custom_outline(&mut self) {
        if self.picker.is_some() {
            return;
        }
        let Some(Tab::Custom(editor)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(nav) = &mut editor.navigation else {
            return;
        };
        self.symbol_session += 1;
        nav.session = self.symbol_session;
        let event = json!({"type":"documentSymbols","id":editor.pane.id,"path":editor.path,
            "session":nav.session,"version":nav.version});
        self.send(event);
    }

    pub(super) fn custom_outline_received(
        &mut self,
        id: &str,
        session: u64,
        version: u64,
        path: &Path,
        items: &[host::Symbol],
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Tab::Custom(editor)) = self.tabs.get_mut(self.active) else {
            return false;
        };
        let Some(nav) = &mut editor.navigation else {
            return false;
        };
        if editor.pane.id != id
            || editor.path != path
            || nav.version != version
            || session != nav.session
            || editor
                .document
                .as_ref()
                .is_none_or(|doc| doc.version != version)
        {
            return false;
        }
        nav.symbols = items.to_vec();
        cx.notify();
        true
    }

    pub(super) fn reveal_custom(
        &self,
        ix: usize,
        (anchor, at): (Pos, Pos),
        preview: bool,
        cx: &gpui::App,
    ) -> bool {
        let Some(Tab::Custom(editor)) = self.tabs.get(ix) else {
            return false;
        };
        let (Some(doc), Some(nav)) = (&editor.document, &editor.navigation) else {
            return false;
        };
        if doc.version != nav.version {
            return true;
        }
        // Use the same clamping as the text editor for Go to Line.
        let text = doc.editor.read(cx).text();
        let clamp = |pos: Pos| Pos::at(text, pos.byte(text));
        let (a, b) = (clamp(anchor), clamp(at));
        let mut event = json!({"type":"customNavigation","op":"reveal","id":editor.pane.id,"version":nav.version,
            "range":[a.min(b),a.max(b)],"preserveFocus":preview});
        if !preview {
            event["selection"] = json!([a, b]);
        }
        self.send(event);
        true
    }

    pub(super) fn custom_symbol_preview(&self, cx: &gpui::App) {
        let Some(Picker::DocumentSymbols {
            panel: Some(id),
            version,
            items: Some(items),
            ..
        }) = &self.picker
        else {
            return;
        };
        if self
            .tabs
            .get(self.active)
            .and_then(Tab::pane)
            .is_none_or(|pane| &pane.id != id)
            || self.tabs[self.active]
                .doc()
                .is_none_or(|doc| doc.version != *version)
        {
            return;
        }
        if let Some(item) = self
            .choices
            .get(self.selected)
            .and_then(|row| items.get(row.index))
        {
            self.reveal_custom(self.active, (item.start, item.end), true, cx);
        } else {
            self.send(json!({"type":"customNavigation","op":"cancel","id":id}));
        }
    }
}
