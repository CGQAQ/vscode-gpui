//! Native Quick Open modes backed by extension language providers.
use super::*;

// Code OSS SymbolKind order and Codicon glyphs. Cache the outlines as rows
// are recycled on every keystroke and while scrolling.
const KINDS: [(&str, char); 26] = [
    ("File", '\u{eb60}'),
    ("Module", '\u{ea8b}'),
    ("Namespace", '\u{ea8b}'),
    ("Package", '\u{ea8b}'),
    ("Class", '\u{eb5b}'),
    ("Method", '\u{ea8c}'),
    ("Property", '\u{eb65}'),
    ("Field", '\u{eb5f}'),
    ("Constructor", '\u{ea8c}'),
    ("Enum", '\u{ea95}'),
    ("Interface", '\u{eb61}'),
    ("Function", '\u{ea8c}'),
    ("Variable", '\u{ea88}'),
    ("Constant", '\u{eb5d}'),
    ("String", '\u{eb8d}'),
    ("Number", '\u{ea90}'),
    ("Boolean", '\u{ea8f}'),
    ("Array", '\u{ea8a}'),
    ("Object", '\u{ea8b}'),
    ("Key", '\u{ea93}'),
    ("Null", '\u{ea8f}'),
    ("Enum Member", '\u{eb5e}'),
    ("Struct", '\u{ea91}'),
    ("Event", '\u{ea86}'),
    ("Operator", '\u{eb64}'),
    ("Type Parameter", '\u{ea92}'),
];

impl host::Symbol {
    pub(super) fn kind_label(&self) -> &'static str {
        KINDS.get(self.kind as usize).map_or("Symbol", |k| k.0)
    }

    pub(super) fn glyph(&self) -> Option<&'static [u8]> {
        static ICONS: std::sync::OnceLock<[Option<Vec<u8>>; KINDS.len()]> =
            std::sync::OnceLock::new();
        ICONS
            .get_or_init(|| KINDS.map(|(_, glyph)| icons::codicon(glyph)))
            .get(self.kind as usize)?
            .as_deref()
    }
}

impl Workbench {
    pub(super) fn document_symbols(
        &mut self,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let doc = self.tabs.get(self.active).and_then(Tab::doc);
        let Some((path, version)) = doc
            .and_then(|doc| Some((doc.path.clone()?, doc.version)))
            .filter(|_| self.host.is_some())
        else {
            if self.picker.is_some() {
                self.dismiss(window, cx);
            }
            self.message(
                "info",
                "Open a saved file and load a symbol provider first.",
                cx,
            );
            return;
        };
        self.symbol_session += 1;
        let session = self.symbol_session;
        self.send(
            json!({"type":"documentSymbols","session":session,"path":path,"version":version}),
        );
        self.pick_with_query(
            Picker::DocumentSymbols {
                session,
                path,
                version,
                items: None,
            },
            query,
            window,
            cx,
        );
    }

    pub(super) fn dismiss_symbols(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.picker, Some(Picker::DocumentSymbols { .. })) {
            self.dismiss(window, cx);
        }
    }

    pub(super) fn query_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.query.read(cx).value();
        match self.picker {
            Some(Picker::Files) if query.starts_with('@') => {
                self.document_symbols(&query, window, cx)
            }
            Some(Picker::DocumentSymbols { .. }) if !query.starts_with('@') => {
                self.quick_open(&query, window, cx)
            }
            _ => self.filter(cx),
        }
    }
}
