//! What a web page asks of the workbench, and the find widget over an editor
//! that is a page.
use super::*;
use crate::webview::{FileAsk, PageEvent, Panel, Search};
use crate::workbench::locale::Hint;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gpui::{App, OperatingSystem, point, px};
use gpui_kit::component::input::{InputEvent, InputState};

pub(super) const FIND: &str = "editor.action.webvieweditor.showFind";
pub(super) const CLOSE: &str = "editor.action.webvieweditor.hideFind";
pub(super) const NEXT: &str = "editor.action.webvieweditor.findNext";
pub(super) const PREVIOUS: &str = "editor.action.webvieweditor.findPrevious";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, FIND | CLOSE | NEXT | PREVIOUS)
}

/// Keys, and where they apply. The page is an editor, the widget is over it.
pub(crate) fn keys(os: OperatingSystem) -> [(&'static str, &'static str, &'static str); 5] {
    let find = match os {
        OperatingSystem::Mac => "cmd-f",
        _ => "ctrl-f",
    };
    [
        (FIND, find, "WebviewEditor"),
        (NEXT, "enter", "WebviewFind > Input"),
        (PREVIOUS, "shift-enter", "WebviewFind > Input"),
        (CLOSE, "escape", "WebviewFound"),
        (CLOSE, "escape", "WebviewFind > Input"),
    ]
}

/// The widget of one page. It keeps its text while it is closed.
pub(super) struct Find {
    pub query: Entity<InputState>,
    pub visible: bool,
    pub found: bool,
    _changes: gpui::Subscription,
}

impl Find {
    fn new(id: String, window: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx).hint("Find", window, cx));
        let _changes = cx.subscribe(&query, move |app, query, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(ix) = app.panel_index(&id)
                && let Some(pane) = app.tabs[ix].pane_mut()
            {
                let text = query.read(cx).value();
                let result = if text.is_empty() {
                    pane.end_find(false)
                } else {
                    pane.panel.search(&text, Search::Text)
                };
                if let Err(error) = result {
                    app.message("error", format!("Could not search the page. {error}"), cx);
                }
                cx.notify();
            }
        });
        Self {
            query,
            visible: false,
            found: false,
            _changes,
        }
    }

    /// Whether the buttons lead anywhere.
    pub(super) fn moves(&self, cx: &App) -> bool {
        self.found && !self.query.read(cx).value().is_empty()
    }
}

/// Files that pages wait for, because only the extension host can read them.
#[derive(Default)]
pub(super) struct Files {
    last: u64,
    asked: BTreeMap<u64, FileAsk>,
}

impl Files {
    pub(super) fn arrived(&mut self, request: u64, data: Option<String>) {
        if let Some(ask) = self.asked.remove(&request) {
            ask.answer(data.and_then(|data| STANDARD.decode(data).ok()));
        }
    }
}

impl WebPane {
    /// Know in this window when someone uses the page.
    pub(super) fn follow(
        &mut self,
        app: gpui::WeakEntity<Workbench>,
        w: &mut Window,
        cx: &mut App,
    ) {
        let id = self.id.clone();
        let closes_lists = cfg!(windows) || self.view_id.is_none();
        let focus = self.panel.focus_handle(cx);
        let used = auxiliary::webs::used(app, focus, w, cx, move |app, page, w, cx| {
            if !page.is_focused(w) {
                return;
            }
            if closes_lists && app.picker.is_some() {
                app.dismiss(w, cx);
                w.focus(page, cx);
            }
            if let Some(view) = app.views.iter().find(|view| view.id == id) {
                let view = view.view_id.as_deref().unwrap_or_default();
                app.note_view_focus(app.view_locations.side(view));
            }
            let shown = |ix: &usize| {
                let group = app.groups.group_of(*ix);
                group.is_some_and(|group| app.groups.selected(group) == Some(app.groups.outer(*ix)))
            };
            let ix = app.panel_index(&id).filter(shown);
            if let Some(ix) = ix.filter(|ix| *ix != app.active) {
                app.activate(ix, w, cx);
            }
        });
        self._focus_subscription = Some(used);
    }

    pub(super) fn shown_find(&self) -> Option<&Find> {
        self.find.as_ref().filter(|find| find.visible)
    }

    fn end_find(&mut self, keep: bool) -> anyhow::Result<()> {
        if let Some(find) = &mut self.find {
            find.found = false;
            self.panel.end_search(keep)?;
        }
        Ok(())
    }

    /// Another page has other matches.
    pub(super) fn replace_html(&mut self, html: String) -> anyhow::Result<()> {
        self.end_find(true)?;
        self.panel.set_html(&html)?;
        self.html = html;
        Ok(())
    }

    /// Without this the page keeps the keys of find for itself.
    pub(super) fn offer_find(&self) {
        #[cfg(not(target_os = "macos"))]
        if self.searchable {
            self.panel.reserve_find(self.shown_find().is_some());
        }
        #[cfg(target_os = "macos")]
        if self.searchable {
            self.panel.reserve::<Cmd>();
        }
    }
}

impl Workbench {
    pub(super) fn watch_page(panel: &Panel, id: String, window: &Window, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::unbounded();
        panel.set_event_sender(tx);
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                let ix = |app: &Self| app.panel_index(&id);
                let done = Self::beside_tab(&this, cx, ix, |app, window, cx| {
                    app.page_event(&id, event, window, cx);
                });
                if done.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(super) fn watch_page_files(panel: &Panel, id: String, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::unbounded();
        panel.set_file_sender(tx);
        Self::ask_for_page_files(rx, "id", id, cx);
    }

    /// The page of an output can ask for files of the extensions that draw it.
    pub(super) fn watch_output_files(panel: &Panel, token: String, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::unbounded();
        panel.set_module_sender(tx);
        Self::ask_for_page_files(rx, "output", token, cx);
    }

    fn ask_for_page_files(
        rx: async_channel::Receiver<FileAsk>,
        owner: &'static str,
        name: String,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            while let Ok(ask) = rx.recv().await {
                let done = this.update(cx, |app, _| {
                    app.page_files.last += 1;
                    let request = app.page_files.last;
                    app.send(
                        json!({"type":"webviewFile", owner:name, "request":request, "url":ask.url}),
                    );
                    app.page_files.asked.insert(request, ask);
                });
                if done.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn page_event(
        &mut self,
        id: &str,
        event: PageEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            PageEvent::Link { href } => {
                self.send(json!({"type":"webviewLink", "id":id, "href":href}));
            }
            PageEvent::Menu { x, y, context } => {
                self.page_menu(id, point(px(x), px(y)), context, window, cx);
            }
            PageEvent::State => {
                // Panels keep theirs in the session of the window.
                if let Some(view) = self.views.iter().find(|view| view.id == id) {
                    let state = view.panel.state();
                    self.send(json!({"type":"webviewState", "id":id, "state":state}));
                }
            }
            PageEvent::Found(found) => {
                let Some(ix) = self.panel_index(id) else {
                    return;
                };
                let active = ix == self.active;
                if let Some(find) = self.tabs[ix].pane_mut().and_then(|pane| pane.find.as_mut())
                    && find.visible
                {
                    find.found = found && !find.query.read(cx).value().is_empty();
                    let field = find.query.focus_handle(cx);
                    if active && !field.is_focused(window) && self.picker.is_none() {
                        window.focus(&field, cx);
                    }
                    cx.notify();
                }
            }
        }
    }

    fn page_with_find(&self) -> Option<&WebPane> {
        (self.tabs.get(self.active)?.pane()).filter(|pane| pane.searchable)
    }

    /// The answers for conditions: enabled, visible, focused.
    pub(super) fn page_find_state(&self, window: &Window, cx: &App) -> [bool; 3] {
        let Some(pane) = self.page_with_find() else {
            return [false; 3];
        };
        let find = pane.shown_find();
        [
            true,
            find.is_some(),
            find.is_some_and(|find| find.query.focus_handle(cx).is_focused(window)),
        ]
    }

    /// Whether the keyboard is in the field that searches a page.
    pub(super) fn finds_in_page(&self, w: &Window, cx: &App) -> bool {
        self.page_find_state(w, cx)[2] || self.page_finder_facts(w, cx)[1].1
    }

    pub(super) fn page_find(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.page_with_find().map(|pane| pane.id.clone()) else {
            return;
        };
        let pane = self.tabs[self.active].pane_mut().unwrap();
        let result = match id {
            FIND => {
                let find = (pane.find).get_or_insert_with(|| Find::new(key, window, cx));
                find.visible = true;
                find.query.update(cx, |query, cx| {
                    query.focus(window, cx);
                    query.select_all(window, cx);
                });
                Ok(())
            }
            CLOSE if pane.shown_find().is_some() => {
                pane.find.as_mut().unwrap().visible = false;
                let focus = pane.panel.focus_handle(cx);
                window.focus(&focus, cx);
                pane.end_find(true)
            }
            NEXT | PREVIOUS => {
                let text = (pane.find.as_ref()).map(|find| find.query.read(cx).value());
                let how = match id {
                    NEXT => Search::Next,
                    _ => Search::Previous,
                };
                match text.filter(|text| !text.is_empty()) {
                    Some(text) => pane.panel.search(&text, how),
                    None => Ok(()),
                }
            }
            _ => Ok(()),
        };
        pane.offer_find();
        if let Err(error) = result {
            self.message("error", format!("Could not search the page. {error}"), cx);
        }
        cx.notify();
    }
}
