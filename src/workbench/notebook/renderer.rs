//! Interactive output uses the same native child webviews as extension panels.
//! A single output owns its panel, its live token, and its IPC subscription.
//! Only outputs near the screen have a panel, as each one is a browser.
//! Every editor of a notebook has panels of its own.
use super::*;
use crate::host::notebook::Renderer;
use base64::prelude::*;
use gpui::{Bounds, Pixels, WeakEntity, point, px};
use sha2::{Digest, Sha256};
use std::{cell::Cell as Slot, rc::Rc};

/// How many browsers a notebook has at a time.
const MOST: usize = 8;
/// The heights of a page before it is drawn, and at most. Longer ones scroll.
const FIRST: f32 = 96.;
const TALLEST: f32 = 2000.;
/// It draws HTML, SVG and scripts of outputs like VS Code does. Notebooks of
/// folders that are not trusted never get here.
const BUILT_IN: &str = "vscode.builtin-renderer";

fn html(built_in: bool) -> String {
    let script = include_str!("renderer.js");
    let origin = if cfg!(windows) {
        "https://vscode-resource.local"
    } else {
        "vscode-resource:"
    };
    let policy = if built_in {
        format!(
            "script-src {origin} https: blob: 'unsafe-inline' 'unsafe-eval'; style-src {origin} https: 'unsafe-inline'; img-src {origin} https: http: data: blob:; font-src {origin} https: data:; connect-src https: data: blob:; media-src https: data: blob:; frame-src https: data: blob:; worker-src blob:"
        )
    } else {
        let hash = BASE64_STANDARD.encode(Sha256::digest(script.as_bytes()));
        format!(
            "script-src 'sha256-{hash}' {origin}; style-src 'unsafe-inline' {origin}; img-src {origin} data: blob:; font-src {origin} data:; connect-src {origin}; base-uri 'none'; form-action 'none'"
        )
    };
    format!(
        r#"<!doctype html><html><head><meta charset="UTF-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; {policy}">
<style>
body {{ margin:0; background:var(--vscode-editor-background); color:var(--vscode-editor-foreground); font:var(--vscode-font-size) var(--vscode-font-family); }}
#output {{ display:flow-root; overflow-x:auto; overflow-wrap:anywhere; font-size:var(--notebook-cell-output-font-size); }}
a {{ color:var(--vscode-textLink-foreground); }}
table, thead, tr, th, td, tbody {{ border:none; border-color:transparent; border-spacing:0; border-collapse:collapse; }}
table, th, tr {{ vertical-align:middle; text-align:right; }}
thead {{ font-weight:bold; background-color:rgba(130, 130, 130, 0.16); }}
th, td {{ padding:4px 8px; }}
tr:nth-child(even) {{ background-color:rgba(130, 130, 130, 0.08); }}
tbody th {{ font-weight:normal; }}
</style></head><body><div id="output"></div><script>{script}</script></body></html>"#
    )
}

pub(super) enum Live {
    /// Not near the screen, or about to appear.
    Waiting,
    Shown(Box<Browser>),
    /// Too many other pages are nearer. The text of the output is shown.
    Crowded,
    Failed,
}

/// An output that a renderer draws.
pub(super) struct Page {
    info: Rc<Renderer>,
    pub mime: String,
    data: Rc<str>,
    /// What the output says without the renderer.
    pub text: text::Printed,
    pub height: f32,
    /// Whether the renderer drew nothing.
    pub empty: bool,
    /// What the renderer wants to keep while there is no page.
    state: Option<SharedString>,
    pub live: Live,
    /// Where it was in the last frame, if anywhere.
    pub place: Rc<Slot<Option<Bounds<Pixels>>>>,
}

impl Page {
    pub(super) fn new(info: Renderer, mime: String, data: String, text: text::Printed) -> Self {
        Self {
            info: Rc::new(info),
            mime,
            data: data.into(),
            text,
            height: FIRST,
            empty: false,
            state: None,
            live: Live::Waiting,
            place: Rc::default(),
        }
    }

    /// The same output for another editor.
    pub(super) fn twin(&self) -> Self {
        Self {
            info: self.info.clone(),
            mime: self.mime.clone(),
            data: self.data.clone(),
            text: self.text.clone(),
            height: self.height,
            empty: self.empty,
            state: None,
            live: Live::Waiting,
            place: Rc::default(),
        }
    }

    pub(super) fn is_picture(&self) -> bool {
        self.mime.starts_with("image/")
    }

    pub(super) fn token(&self) -> &str {
        &self.info.token
    }

    pub(super) fn close(&mut self) {
        if let Live::Shown(browser) = &self.live {
            self.state = browser.panel.state();
            self.live = Live::Waiting;
        }
    }
}

pub(super) struct Browser {
    pub panel: Panel,
    /// The settings and fonts that the page knows.
    look: Value,
    /// The editor that shows it.
    #[cfg_attr(not(any(target_os = "macos", windows)), allow(dead_code))]
    view: String,
    _receive: Task<()>,
    _focus: Subscription,
}

impl Browser {
    /// Tell the page about other settings and fonts.
    pub(super) fn follow(&mut self, look: &Value) {
        if self.look != *look
            && (self.panel)
                .post_message(&json!({"op":"look","look":look}))
                .is_ok()
        {
            self.look = look.clone();
        }
    }

    /// Show the page in a window, with what is in it.
    #[cfg(any(target_os = "macos", windows))]
    fn enter(
        &mut self,
        app: &WeakEntity<Workbench>,
        w: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<()> {
        if self.panel.enter(w, cx)? {
            self._focus = used(app.clone(), &self.panel, self.view.clone(), w, cx);
        }
        Ok(())
    }
}

/// A click in a page passes by the list of cells.
fn used(
    app: WeakEntity<Workbench>,
    panel: &Panel,
    view: String,
    w: &mut Window,
    cx: &mut App,
) -> Subscription {
    let focus = panel.focus_handle(cx);
    auxiliary::webs::used(app, focus, w, cx, move |app, focus, w, cx| {
        app.enter_page(&view, focus, w, cx);
    })
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.panel.post_message(&json!({"op":"dispose"}));
    }
}

/// What to do after a message of a page.
enum Next {
    Go,
    Stop,
    /// The user has to answer first.
    Wait(Task<()>),
}

impl Browser {
    fn new(
        page: &Page,
        look: Value,
        view: String,
        window: &mut Window,
        cx: &mut Context<Workbench>,
    ) -> anyhow::Result<Self> {
        let info = page.info.clone();
        let (send, events) = async_channel::bounded(128);
        let source = html(info.id == BUILT_IN);
        let state = page.state.clone();
        let access = crate::webview::Access {
            enable_scripts: true,
            enable_forms: true,
            ..Default::default()
        };
        let panel = Panel::new_with_state(window, cx, &source, access, state, move |event, _| {
            let _ = send.try_send(event);
        })?;
        Workbench::watch_panel_activity(&panel, cx);
        Workbench::watch_output_files(&panel, info.token.clone(), cx);
        #[cfg(target_os = "macos")]
        panel.reserve::<Cmd>();
        #[cfg(windows)]
        panel.reserve_history();
        let preloads: Vec<_> = info
            .preloads
            .iter()
            .filter(|script| panel.allow_module(&script.root, &script.src).is_ok())
            .map(|script| json!({"src":script.src, "provides":script.provides}))
            .collect();
        let modules: Vec<_> = info
            .modules
            .iter()
            .map(|m| json!({"id":m.id, "parent":m.parent, "messaging":m.messaging, "dependencies":m.dependencies}))
            .collect();
        panel.post_message(&json!({
            "op":"render","renderer":info.id,"output":info.output,
            "mime":page.mime,"data":&*page.data,"metadata":info.metadata,
            "modules":modules,"preloads":preloads,"look":look,
        }))?;
        let home = view.clone();
        let focus = used(cx.weak_entity(), &panel, home.clone(), window, cx);
        let receive = cx.spawn_in(window, async move |this, cx| {
            let mut messaging = std::collections::HashSet::new();
            while let Ok(data) = events.recv().await {
                let ix = |app: &Workbench| app.page_tab(&view);
                let next = Workbench::beside_tab(&this, cx, ix, |app, w, cx| {
                    app.page_message(&view, &info, &data, &mut messaging, w, cx)
                });
                match next {
                    Ok(Next::Go) => {}
                    Ok(Next::Wait(answer)) => answer.await,
                    Ok(Next::Stop) | Err(_) => break,
                }
            }
        });
        Ok(Self {
            panel,
            look,
            view: home,
            _receive: receive,
            _focus: focus,
        })
    }
}

/// What the page of the tab for one output calls its editor.
pub(super) fn alone(id: &str) -> String {
    format!("preview:{id}")
}

impl Workbench {
    /// The tab with the pages of an editor.
    fn page_index(&self, view: &str) -> Option<usize> {
        match view.strip_prefix("preview:") {
            Some(id) => self.notebook_by_id(id),
            None => self.notebook_view(view),
        }
    }

    /// The tab that shows a page of an editor.
    fn page_tab(&self, view: &str) -> Option<usize> {
        match view.starts_with("preview:") {
            true => self.output_tab(),
            false => self.notebook_view(view),
        }
    }

    /// A page got the keyboard. Its editor becomes the active one.
    fn enter_page(
        &mut self,
        view: &str,
        focus: &FocusHandle,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown = |ix: &usize| {
            let group = self.groups.group_of(*ix);
            *ix != self.active && group.is_some_and(|g| self.groups.selected(g) == Some(*ix))
        };
        if focus.is_focused(w)
            && let Some(ix) = self.notebook_view(view).filter(shown)
        {
            self.activate(ix, w, cx);
            w.focus(focus, cx);
        }
    }

    fn page_message(
        &mut self,
        view: &str,
        info: &Renderer,
        data: &Value,
        messaging: &mut std::collections::HashSet<String>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Next {
        let token = &info.token;
        let Some(ix) = self.page_index(view) else {
            return Next::Stop;
        };
        let Some(book) = self.tabs[ix].book_mut() else {
            return Next::Stop;
        };
        let (id, view) = (book.id.clone(), book.view.clone());
        // The tab for one output has no list of cells around it.
        let alone = book.preview.as_mut().and_then(|part| part.page_mut());
        let alone = alone.is_some_and(|page| page.token() == token);
        let all = book.all_outputs;
        let Some((cell, page)) = book.page_mut(token) else {
            return Next::Stop;
        };
        let Live::Shown(browser) = &page.live else {
            return Next::Stop;
        };
        let renderer = data["renderer"].as_str().unwrap_or_default();
        match data["op"].as_str() {
            Some("load") => {
                // Renderer code can request an ID, never supply a path.
                let src = info
                    .modules
                    .iter()
                    .find(|m| m.id == renderer)
                    .and_then(|m| {
                        let script = &m.script;
                        browser.panel.allow_module(&script.root, &script.src).ok()?;
                        if m.messaging {
                            messaging.insert(m.id.clone());
                        }
                        Some(&script.src)
                    });
                let _ = browser
                    .panel
                    .post_message(&json!({"op":"module","renderer":renderer,"src":src}));
            }
            Some("kernelMessage") if !info.preloads.is_empty() => {
                self.send(json!({"type":"notebook","op":"kernelMessage","id":id,"token":token,"message":data["message"]}));
            }
            Some("warning") => {
                let reason = data["reason"].as_str().unwrap_or("Activation failed");
                self.log(format!("Notebook module {renderer}: {reason}"));
                if messaging.remove(renderer) {
                    self.send(json!({"type":"notebook","op":"rendererDisabled","id":id,"view":view,"token":token,"rendererId":renderer}));
                }
            }
            Some("resize") => {
                if let Some(height) = data["height"].as_f64() {
                    page.height = (height as f32).clamp(1., TALLEST);
                    page.empty = height <= 0.;
                    cx.notify();
                }
            }
            Some("scroll") if !alone => {
                let delta = |key: &str| px(data[key].as_f64().unwrap_or(0.) as f32);
                let (offset, most) = (book.scroll.offset(), book.scroll.max_offset().y);
                let y = (offset.y - delta("y")).clamp(-most, px(0.));
                book.scroll.set_offset(point(offset.x, y));
                cx.notify();
            }
            // Only the page that has the keyboard can give it away.
            Some(op @ ("selectAll" | "copyAll" | "selectOther"))
                if browser.panel.focus_handle(cx).is_focused(w) =>
            {
                match op {
                    _ if alone => {}
                    "selectAll" => book.select_outputs(cell),
                    "selectOther" => book.select_outputs(None),
                    _ if all == cell && ix == self.active => {
                        self.notebook_command(whole_output::COPY, w, cx);
                    }
                    _ => {}
                }
                cx.notify();
            }
            Some("leave") if !alone && browser.panel.focus_handle(cx).is_focused(w) => {
                let command = match data["to"].as_str() {
                    Some("next") => "notebook.focusNextEditor",
                    Some("text") => paging::OUT_OF_OUTPUT,
                    _ => "notebook.cell.quitEdit",
                };
                if ix == self.active {
                    self.notebook_command(command, w, cx);
                }
            }
            Some("link") => {
                let url = data["href"].as_str().unwrap_or_default();
                let target = links::read(url);
                if let Some(target) = target.filter(links::Target::is_near) {
                    // Only a click gives the page the keyboard.
                    if browser.panel.focus_handle(cx).is_focused(w) {
                        self.activate(ix, w, cx);
                        self.open_target(&target, w, cx);
                    }
                    return Next::Go;
                }
                if browsers::tab_link(&self.settings, url).is_some() {
                    return Next::Wait(links::ask_for_tab(url, w, cx));
                }
                let opening = self.visit(url, sites::From::Workspace, w, cx);
                return Next::Wait(cx.spawn(async move |_, _| {
                    opening.await;
                }));
            }
            Some("message" | "ready") if messaging.contains(renderer) => {
                let op = if data["op"] == "ready" {
                    "rendererReady"
                } else {
                    "rendererMessage"
                };
                self.send(json!({"type":"notebook","op":op,"id":id,"view":view,"token":token,"rendererId":renderer,"message":data["message"]}));
            }
            Some("failed") => {
                page.live = Live::Failed;
                self.send(json!({"type":"notebook","op":"rendererFailed","id":id,"view":view,"token":token}));
                let reason = data["reason"].as_str().unwrap_or("Renderer failed");
                let text = format!("Showing fallback output for {}. {reason}", info.id);
                self.message("warn", text, cx);
                cx.notify();
                return Next::Stop;
            }
            _ => {}
        }
        Next::Go
    }

    /// Open the pages that came near the screen in this frame, and close
    /// others for them.
    pub(super) fn sync_pages(&mut self, view: &str, w: &Window, cx: &mut Context<Self>) {
        let Some(ix) = self.notebook_view(view) else {
            return;
        };
        let look = {
            let Some(book) = self.tabs[ix].book() else {
                return;
            };
            let has_pages = book.cells.iter().any(|cell| cell.pages().next().is_some());
            if !has_pages || book.disconnected {
                return;
            }
            self.page_look(book, cx)
        };
        let Some(book) = self.tabs[ix].book_mut() else {
            return;
        };
        let area = book.scroll.bounds();
        let mut pages: Vec<_> = book.cells.iter_mut().flat_map(Cell::pages_mut).collect();
        for page in &mut pages {
            if let Live::Shown(browser) = &mut page.live {
                browser.follow(&look);
            }
        }
        let places: Vec<_> = pages
            .iter()
            .map(|page| (page.place.take(), matches!(page.live, Live::Shown(_))))
            .collect();
        let plan = plan(&places, area);
        let mut changes = Vec::new();
        for (page, wish) in pages.into_iter().zip(plan) {
            match (wish, &page.live) {
                (_, Live::Failed) => {}
                (Wish::Open, Live::Waiting | Live::Crowded) => {
                    page.live = Live::Waiting;
                    changes.push((page.info.token.clone(), true));
                }
                (Wish::Close, Live::Shown(_)) => changes.push((page.info.token.clone(), false)),
                (Wish::Text, Live::Waiting) => {
                    page.live = Live::Crowded;
                    cx.notify();
                }
                _ => {}
            }
        }
        if changes.is_empty() {
            return;
        }
        // Closing first keeps the number of browsers small.
        changes.sort_by_key(|(_, opens)| *opens);
        self.change_pages(view, changes, look, w, cx);
    }

    /// Open pages, or close them.
    pub(super) fn change_pages(
        &self,
        view: &str,
        changes: Vec<(String, bool)>,
        look: Value,
        w: &Window,
        cx: &mut Context<Self>,
    ) {
        let view = view.to_owned();
        // Windows handles other messages while a browser starts. Only in a
        // task do they leave the workbench alone.
        cx.spawn_in(w, async move |this, cx| {
            for (token, opens) in changes {
                let ix = |app: &Self| app.page_tab(&view);
                let changed = Self::beside_tab(&this, cx, ix, |app, w, cx| {
                    app.change_page(&view, &token, opens, &look, w, cx);
                    cx.notify();
                });
                if changed.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn change_page(
        &mut self,
        view: &str,
        token: &str,
        opens: bool,
        look: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(ix) = self.page_index(view) else {
            return;
        };
        let Some(book) = self.tabs[ix].book_mut() else {
            return;
        };
        let Some((_, page)) = book.page_mut(token) else {
            return;
        };
        if !opens {
            page.close();
        } else if !matches!(page.live, Live::Shown(_)) {
            page.live = match Browser::new(page, look.clone(), view.to_owned(), w, cx) {
                Ok(browser) => Live::Shown(Box::new(browser)),
                Err(error) => {
                    eprintln!("Notebook renderer unavailable: {error}");
                    Live::Failed
                }
            };
        }
    }

    /// The settings that renderers follow.
    pub(super) fn page_look(&self, book: &Notebook, cx: &App) -> Value {
        let path = book.path.as_deref();
        let options = self.settings.notebook(path, &book.view_type);
        let font = self
            .settings
            .output_font(self.metrics(path, &book.language), cx);
        json!({
            "settings": {
                "lineLimit": options.text_lines, "outputScrolling": options.scrolls,
                "outputWordWrap": options.wraps, "linkifyFilePaths": options.links_files,
                "minimalError": options.short_errors,
            },
            "style": {
                "--notebook-cell-output-font-size": format!("{}px", font.size),
                "--notebook-cell-output-line-height": format!("{}px", font.line),
                "--notebook-cell-output-font-family": font.font.family.as_ref(),
            },
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wish {
    Open,
    Close,
    /// Show the text, as there are too many pages.
    Text,
    Stay,
}

/// Which pages to open and close, from their places and whether they are open.
fn plan(pages: &[(Option<Bounds<Pixels>>, bool)], view: Bounds<Pixels>) -> Vec<Wish> {
    let distance = |place: Bounds<Pixels>| {
        (view.top() - place.bottom())
            .max(place.top() - view.bottom())
            .max(px(0.))
    };
    let mut order: Vec<_> = (0..pages.len()).collect();
    let far = |ix: usize| pages[ix].0.map(distance);
    // Pages that are not on the page at all come last.
    order.sort_by(|&a, &b| match (far(a), far(b)) {
        (Some(a), Some(b)) => a.partial_cmp(&b).unwrap_or(std::cmp::Ordering::Equal),
        (a, b) => a.is_none().cmp(&b.is_none()),
    });
    let is_near = |ix: usize| far(ix).is_some_and(|far| far <= view.size.height);
    let near = order.iter().filter(|&&ix| is_near(ix)).count().min(MOST);
    let mut room = MOST - near;
    let mut wishes = vec![Wish::Stay; pages.len()];
    for (at, ix) in order.into_iter().enumerate() {
        let is_open = pages[ix].1;
        wishes[ix] = match () {
            () if at < near && !is_open => Wish::Open,
            () if at < near => Wish::Stay,
            () if is_open && room > 0 => {
                room -= 1;
                Wish::Stay
            }
            () if is_open => Wish::Close,
            () if is_near(ix) => Wish::Text,
            () => Wish::Stay,
        };
    }
    wishes
}

impl Cell {
    pub(super) fn pages(&self) -> impl Iterator<Item = &Page> {
        self.rendered.iter().filter_map(preview::Part::page)
    }

    fn pages_mut(&mut self) -> impl Iterator<Item = &mut Page> {
        self.rendered.iter_mut().filter_map(preview::Part::page_mut)
    }

    pub(super) fn close_pages(&mut self) {
        self.pages_mut().for_each(Page::close);
    }

    /// Nothing answers the pages any more. Show the text of the outputs.
    pub(super) fn fail_pages(&mut self) {
        self.pages_mut().for_each(|page| page.live = Live::Failed);
    }
}

impl preview::Part {
    fn page(&self) -> Option<&Page> {
        match &self.output {
            preview::Output::Page(page) => Some(page),
            _ => None,
        }
    }

    pub(super) fn page_mut(&mut self) -> Option<&mut Page> {
        match &mut self.output {
            preview::Output::Page(page) => Some(page),
            _ => None,
        }
    }
}

impl Notebook {
    /// A page and its cell. The tab for one output has none.
    fn page_mut(&mut self, token: &str) -> Option<(Option<u64>, &mut Page)> {
        let alone = self.preview.iter_mut().filter_map(|part| part.page_mut());
        let pages = self.cells.iter_mut().flat_map(|cell| {
            let handle = Some(cell.handle);
            cell.pages_mut().map(move |page| (handle, page))
        });
        let mut pages = pages.chain(alone.map(|page| (None, page)));
        pages.find(|(_, page)| page.info.token == token)
    }

    /// Show the pages with outputs in a window. The one with a tab of its own
    /// goes `alone`.
    #[cfg(any(target_os = "macos", windows))]
    pub(in crate::workbench) fn enter(
        &mut self,
        alone: bool,
        app: &WeakEntity<Workbench>,
        w: &mut Window,
        cx: &mut App,
    ) -> anyhow::Result<()> {
        let own = self.preview.iter_mut().filter(|_| alone);
        let cells = self.cells.iter_mut().filter(|_| !alone);
        let pages = cells.flat_map(Cell::pages_mut);
        for page in pages.chain(own.filter_map(|part| part.page_mut())) {
            if let Live::Shown(browser) = &mut page.live {
                browser.enter(app, w, cx)?;
            }
        }
        Ok(())
    }

    /// Start all pages again, also those that failed.
    pub(super) fn reset_pages(&mut self) {
        if self.disconnected {
            return;
        }
        for page in self.cells.iter_mut().flat_map(Cell::pages_mut) {
            page.close();
            page.live = Live::Waiting;
        }
    }

    pub(super) fn post_renderer_message(
        &mut self,
        token: &str,
        renderer: Option<&str>,
        message: &Value,
    ) {
        if let Some(Live::Shown(browser)) = self.page_mut(token).map(|(_, page)| &page.live)
            && let Err(error) = browser
                .panel
                .post_message(&json!({"op":"message","renderer":renderer,"message":message}))
        {
            eprintln!("Notebook renderer message failed: {error}");
        }
    }

    #[cfg(windows)]
    pub(in crate::workbench) fn exclude_overlay(&self, bounds: gpui::Bounds<gpui::Pixels>) {
        let alone = self.preview.iter().filter_map(|part| part.page());
        for page in self.cells.iter().flat_map(Cell::pages).chain(alone) {
            if let Live::Shown(browser) = &page.live {
                browser.panel.exclude_overlay(bounds);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    fn at(top: f32) -> Option<Bounds<Pixels>> {
        Some(Bounds::new(point(px(0.), px(top)), size(px(400.), px(50.))))
    }

    #[test]
    fn the_nearest_outputs_have_pages() {
        let view = Bounds::new(point(px(0.), px(0.)), size(px(400.), px(100.)));
        // One screen around the visible part gets ready.
        let few = [
            (at(-600.), false),
            (at(20.), false),
            (at(190.), false),
            (at(900.), true),
        ];
        assert_eq!(
            plan(&few, view),
            [Wish::Stay, Wish::Open, Wish::Open, Wish::Stay]
        );
        // A page that is off the screen makes room.
        let mut many: Vec<_> = (0..MOST).map(|ix| (at(10. + ix as f32), true)).collect();
        many[0] = (at(-5000.), true);
        many.push((at(60.), false));
        many.push((at(70.), false));
        let wishes = plan(&many, view);
        assert_eq!(
            (wishes[0], wishes[MOST], wishes[MOST + 1]),
            (Wish::Close, Wish::Open, Wish::Text)
        );
        assert!(wishes[1..MOST].iter().all(|wish| *wish == Wish::Stay));
        // Outputs in collapsed cells have no place.
        assert_eq!(plan(&[(None, false), (None, true)], view), [Wish::Stay; 2]);
    }

    #[test]
    fn only_the_built_in_renderer_runs_scripts_of_outputs() {
        let (own, other) = (html(true), html(false));
        assert!(own.contains("'unsafe-inline' 'unsafe-eval'") && !own.contains("sha256-"));
        assert!(other.contains("script-src 'sha256-") && !other.contains("unsafe-eval"));
        assert!(other.contains("default-src 'none'"));
    }
}
