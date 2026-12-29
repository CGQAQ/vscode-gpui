//! Native Quick Open modes backed by extension language providers.
use super::*;

pub(super) mod sought;

// Code OSS SymbolKind order and Codicon glyphs. Cache the outlines as rows
// are recycled on every keystroke and while scrolling.
// Outlines of notebooks add the last three.
const KINDS: [(&str, char); 29] = [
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
    ("Heading", '\u{eb1d}'),
    ("Markdown Cell", '\u{eb1d}'),
    ("Code Cell", '\u{eac4}'),
];

/// The names of the groups in Quick Open, in the same order.
const GROUPS: [&str; KINDS.len()] = [
    "files",
    "modules",
    "namespaces",
    "packages",
    "classes",
    "methods",
    "properties",
    "fields",
    "constructors",
    "enumerations",
    "interfaces",
    "functions",
    "variables",
    "constants",
    "strings",
    "numbers",
    "booleans",
    "arrays",
    "objects",
    "keys",
    "properties",
    "enumeration members",
    "structs",
    "events",
    "operators",
    "type parameters",
    "headings",
    "markdown cells",
    "code cells",
];

impl host::Symbol {
    /// A row of the Outline for all symbols of one provider. The host makes it
    /// if there are several.
    pub(super) fn is_provider(&self) -> bool {
        self.kind as usize == KINDS.len()
    }

    pub(super) fn kind_label(&self) -> &'static str {
        let other = if self.is_provider() { "" } else { "Symbol" };
        KINDS.get(self.kind as usize).map_or(other, |k| k.0)
    }

    /// The name for several symbols like this one.
    pub(super) fn kinds(&self) -> &'static str {
        GROUPS.get(self.kind as usize).unwrap_or(&"properties")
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

pub(super) enum Search {
    Loading { _timer: Task<()> },
    Ready(Vec<host::WorkspaceSymbol>),
    Resolving,
}

impl Workbench {
    pub(super) fn workspace_symbols(
        &mut self,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.host.is_none() {
            if self.picker.is_some() {
                self.dismiss(window, cx);
            }
            self.message("info", "Load a workspace symbol provider first.", cx);
            return;
        }
        self.symbol_session += 1;
        let session = self.symbol_session;
        let term = query.strip_prefix('#').unwrap_or(query).trim().to_owned();
        // Drop the timer on the next keystroke. Cancel requests already sent
        // immediately so old lists cannot be accepted during the debounce.
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let _ = this.update(cx, |this, _| {
                if this.symbol_session == session {
                    this.send(json!({"type":"workspaceSymbols", "session":session, "query":term}));
                }
            });
        });
        let picker = Picker::WorkspaceSymbols {
            session,
            state: Search::Loading { _timer: timer },
        };
        if let Some(Picker::WorkspaceSymbols { session: old, .. }) = self.picker {
            self.send(json!({"type":"dismissWorkspaceSymbols", "session":old}));
            self.picker = Some(picker);
            self.filter(cx);
        } else {
            self.pick_with_query(picker, query, window, cx);
        }
    }

    pub(super) fn symbol_detail(&self, item: &host::WorkspaceSymbol) -> String {
        let path = self.workspace.project.label(&item.path);
        match &item.symbol.container {
            Some(name) => format!("{name} • {path}"),
            None => path,
        }
    }

    pub(super) fn symbol_row(
        &self,
        index: usize,
        item: &host::WorkspaceSymbol,
        finder: &mut sought::Finder,
    ) -> picker::Choice {
        let symbol = &item.symbol;
        let detail = self.symbol_detail(item);
        let found = finder.find(&symbol.name, &detail);
        let found = found.filter(|_| !symbol.deprecated).unwrap_or_default();
        picker::Choice {
            index,
            title: symbol.name.clone(),
            detail,
            glyph: symbol.glyph(),
            marks: found.name,
            detail_marks: found.around,
            struck: symbol.deprecated,
            ..Default::default()
        }
    }

    pub(super) fn open_workspace_symbol(
        &mut self,
        session: u64,
        item: Option<host::WorkspaceSymbol>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(self.picker, Some(Picker::WorkspaceSymbols {
            session: current, state: Search::Resolving
        }) if session == current)
        {
            return;
        }
        self.picker = None;
        self.focus_editor(window, cx);
        if let Some(host::WorkspaceSymbol { path, symbol }) = item {
            self.go_to_target(
                &language::Target {
                    path,
                    start: symbol.start,
                    end: symbol.end,
                },
                window,
                cx,
            );
        } else {
            self.message("info", "The extension could not locate this symbol.", cx);
        }
    }

    pub(super) fn document_symbols(
        &mut self,
        query: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.tabs.get(self.active), Some(Tab::Notebook(_))) {
            return self.book_symbols(query, window, cx);
        }
        let doc = self.tabs.get(self.active).and_then(Tab::text);
        let Some((path, version)) = doc
            .and_then(|doc| Some((doc.key()?.to_owned(), doc.version)))
            .filter(|_| self.host.is_some())
        else {
            if self.picker.is_some() {
                self.dismiss(window, cx);
            }
            self.message("info", "Open a file and load a symbol provider first.", cx);
            return;
        };
        if self.picker.is_some() {
            self.dismiss(window, cx);
        }
        self.symbol_session += 1;
        let session = self.symbol_session;
        let mut request =
            json!({"type":"documentSymbols","session":session,"path":path,"version":version});
        let panel = if let Some(Tab::Custom(editor)) = self.tabs.get_mut(self.active) {
            let Some(nav) = &mut editor.navigation else {
                self.message(
                    "info",
                    "This custom editor does not provide symbol navigation.",
                    cx,
                );
                return;
            };
            if nav.version != version {
                return;
            }
            nav.session = session;
            let id = editor.pane.id.clone();
            self.send(json!({"type":"customNavigation","op":"capture","id":id,"version":version,"state":session}));
            request["id"] = json!(id);
            Some(id)
        } else {
            None
        };
        self.send(request);
        self.pick_with_query(
            Picker::DocumentSymbols {
                session,
                panel,
                book: None,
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
        if matches!(
            self.picker,
            Some(Picker::DocumentSymbols { .. } | Picker::WorkspaceSymbols { .. })
        ) {
            self.dismiss(window, cx);
        }
    }

    pub(super) fn query_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Extensions can set initial focus. After a user edit, focus the
        // best match even if the previous row still matches the filter.
        if let Some(Picker::Extension { input, .. }) = &mut self.picker {
            input.options.active = None;
        }
        if self.path_typed(window, cx) {
            return;
        }
        self.input_changed(cx);
        if !self.quick_typed(window, cx) {
            self.filter(cx);
        }
        if let Some(live) = self.live_input() {
            let query = self.query.read(cx).value();
            self.quick_event(live, "value", json!(query.as_ref()));
        }
    }
}
