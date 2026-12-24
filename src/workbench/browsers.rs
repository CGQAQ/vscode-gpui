//! Browser tabs are native editors. An extension can observe their public
//! metadata but must ask separately before opening a URL or attaching.
use super::*;
use crate::webview::{Browser, BrowserEvent, DomQuery, browser_url, dom_reply, page_origin};
use anyhow::{Result, ensure};
use gpui::{App, FutureExt};
use host::BrowserAction;
use std::collections::BTreeSet;

pub(super) const OPEN: &str = "workbench.action.browser.open";
pub(super) const NEW: &str = "workbench.action.browser.newTab";
pub(super) const ADDRESS: &str = "workbench.action.browser.focusUrlInput";
pub(super) const BACK: &str = "workbench.action.browser.goBack";
pub(super) const FORWARD: &str = "workbench.action.browser.goForward";
pub(super) const RELOAD: &str = "workbench.action.browser.reload";
pub(super) const DUPLICATE: &str = "workbench.action.browser.duplicateTab";
pub(super) const CLOSE_ALL: &str = "workbench.action.browser.closeAll";
const BLANK: &str = "about:blank";
const LOCAL_LINKS: &str = "workbench.browser.openLocalhostLinks";

pub(super) fn handles(cmd: &str) -> bool {
    matches!(
        cmd,
        OPEN | NEW | ADDRESS | BACK | FORWARD | RELOAD | DUPLICATE | CLOSE_ALL
    )
}

pub(super) struct Page {
    pub id: String,
    pub title: String,
    pub url: String,
    pub browser: Browser,
    pub address: Entity<InputState>,
    /// Sites where the user let an extension read the page.
    approved: BTreeSet<String>,
    loads: u64,
    _events: Task<()>,
    _location: Task<()>,
    _focus: gpui::Subscription,
    _input: gpui::Subscription,
}

fn label(url: &str) -> String {
    if url == BLANK {
        return "New Browser Tab".to_owned();
    }
    url::Url::parse(url)
        .ok()
        .and_then(|url| url.host_str().map(String::from))
        .unwrap_or_else(|| "Browser".into())
}

/// The address of a page that this computer serves.
pub(super) fn local_page(raw: &str) -> Option<String> {
    let url = url::Url::parse(raw).ok()?;
    let local = match url.host()? {
        url::Host::Domain(name) => name == "localhost",
        url::Host::Ipv4(ip) => ip.is_loopback(),
        url::Host::Ipv6(ip) => ip.is_loopback(),
    };
    (local
        && matches!(url.scheme(), "http" | "https")
        && url.username().is_empty()
        && url.password().is_none())
    .then(|| url.into())
}

fn address_url(raw: &str) -> Result<String> {
    let input = raw.trim();
    if input.is_empty() {
        return Ok(BLANK.into());
    }
    if input.contains("://") || input == BLANK {
        return browser_url(input);
    }
    // Preserve the common local development shorthand localhost:PORT.
    let host = input.split(['/', '?', '#']).next().unwrap_or_default();
    let local = host.split(':').next().is_some_and(|h| {
        h.eq_ignore_ascii_case("localhost")
            || h.parse::<std::net::Ipv4Addr>()
                .is_ok_and(|ip| ip.is_loopback())
    }) || host == "[::1]"
        || host.starts_with("[::1]:");
    let scheme = if local { "http" } else { "https" };
    browser_url(&format!("{scheme}://{input}"))
}

impl Page {
    #[cfg(feature = "smoke")]
    pub fn loads(&self) -> u64 {
        self.loads
    }
    fn snapshot(&self) -> Value {
        json!({"id":self.id, "url":self.url,"title":self.title,"loads":self.loads})
    }
    fn set_address(&self, w: &mut Window, cx: &mut App) {
        let value = if self.url == BLANK { "" } else { &self.url };
        if self.address.read(cx).value().as_str() != value {
            self.address
                .update(cx, |field, cx| field.set_value(value.to_owned(), w, cx));
        }
    }
    fn refresh(&mut self, title: Option<String>, load: bool, w: &mut Window, cx: &mut App) -> bool {
        let Ok(url) = self.browser.url() else {
            return false;
        };
        let changed = self.url != url;
        if changed {
            self.url = url;
            if !self.address.focus_handle(cx).is_focused(w) {
                self.set_address(w, cx);
            }
        }
        let old = &self.title;
        if title.is_none() && (!changed || !load) {
            return changed;
        }
        let title = title
            .filter(|s| !s.trim().is_empty() && s != BLANK)
            .unwrap_or_else(|| label(&self.url));
        if &title == old {
            return changed;
        }
        self.title = title;
        true
    }
    fn focus_address(&self, w: &mut Window, cx: &mut App) {
        self.address.update(cx, |field, cx| {
            field.focus(w, cx);
            field.set_selected_range(0..field.value().len(), cx);
        });
    }
}

impl Workbench {
    pub(super) fn browser_available(&self, command: &str) -> bool {
        match command {
            OPEN | NEW => true,
            CLOSE_ALL => self.tabs.iter().any(|t| matches!(t, Tab::Browser(_))),
            _ => matches!(self.tabs.get(self.active), Some(Tab::Browser(_))),
        }
    }
    fn browser_index(&self, id: &str) -> Option<usize> {
        self.tabs
            .iter()
            .position(|t| matches!(t,Tab::Browser(page) if page.id==id))
    }

    fn browser_page(&self, id: &str) -> Option<&Page> {
        match &self.tabs[self.browser_index(id)?] {
            Tab::Browser(page) => Some(page),
            _ => None,
        }
    }

    pub(super) fn sync_browser_tabs(&self) {
        let mut active = None;
        let tabs: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(ix, tab)| {
                let Tab::Browser(page) = tab else {
                    return None;
                };
                if ix == self.active {
                    active = Some(&page.id);
                }
                Some(page.snapshot())
            })
            .collect();
        if !tabs.is_empty()
            || self
                .last_tabs
                .as_ref()
                .and_then(|last| last["tabs"].as_array())
                .is_some_and(|tabs| tabs.iter().any(|t| t["kind"] == "browser"))
        {
            self.send(json!({"type":"browserTabs","tabs":tabs,"active":active}));
        }
    }

    fn open_browser(
        &mut self,
        url: &str,
        placement: host::Placement,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        let url = browser_url(url)?;
        let address = cx.new(|cx| InputState::new(w, cx).placeholder("Enter a browser address"));
        let id = format!("browser:{}", address.entity_id().as_u64());
        let (tx, rx) = async_channel::bounded(32);
        let browser = Browser::new(&url, tx.clone(), w, cx)?;
        // History API and fragment changes can bypass the OS load callbacks.
        // Observe the top-level native URL without injecting a page script.
        let executor = cx.background_executor().clone();
        let _location = cx.background_spawn(async move {
            loop {
                executor.timer(Duration::from_millis(500)).await;
                if tx.send(BrowserEvent::Location).await.is_err() {
                    break;
                }
            }
        });
        let focus = browser.focus_handle(cx);
        let _focus = cx.on_focus(&focus, w, {
            let id = id.clone();
            move |app, w, cx| {
                if let Some(ix) = app.browser_index(&id)
                    && app.groups.visible(ix)
                    && ix != app.active
                {
                    app.activate(ix, w, cx);
                }
            }
        });
        let _input = cx.subscribe_in(&address, w, {
            let id = id.clone();
            move |app, _, event: &InputEvent, w, cx| {
                let Some(page) = app.browser_page(&id) else {
                    return;
                };
                match event {
                    InputEvent::PressEnter { .. } => {
                        let input = page.address.read(cx).value();
                        match address_url(&input).and_then(|url| page.browser.navigate(&url)) {
                            Ok(()) => w.focus(&page.browser.focus_handle(cx), cx),
                            Err(error) => app.message("warn", error.to_string(), cx),
                        }
                    }
                    InputEvent::Blur => page.set_address(w, cx),
                    _ => {}
                }
            }
        });
        let _events = cx.spawn_in(w, {
            let id = id.clone();
            async move |this, cx| {
                while let Ok(first) = rx.recv().await {
                    let mut title = None;
                    let (mut load, mut loads) = (false, 0);
                    for event in
                        std::iter::once(first).chain(std::iter::from_fn(|| rx.try_recv().ok()))
                    {
                        match event {
                            BrowserEvent::Title(value) => title = Some(value),
                            BrowserEvent::Load => load = true,
                            BrowserEvent::Loaded => loads += 1,
                            BrowserEvent::Location => {}
                        }
                    }
                    if this
                        .update_in(cx, |app, w, cx| {
                            let Some(ix) = app.browser_index(&id) else {
                                return;
                            };
                            let Tab::Browser(page) = &mut app.tabs[ix] else {
                                return;
                            };
                            page.loads += loads;
                            let inspected = loads > 0 && !page.approved.is_empty();
                            if page.refresh(title, load, w, cx) {
                                app.title(w);
                                cx.notify();
                            }
                            // A reload can replace the document at the same URL.
                            if inspected {
                                app.sync_browser_tabs();
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }
        });
        let page = Box::new(Page {
            id,
            title: label(&url),
            url,
            browser,
            address,
            approved: BTreeSet::new(),
            loads: 0,
            _focus,
            _input,
            _events,
            _location,
        });
        page.set_address(w, cx);
        let dto = page.snapshot();
        self.tabs.push(Tab::Browser(page));
        self.place_tab(self.tabs.len() - 1, placement, w, cx);
        Ok(dto)
    }

    /// Opens a page that the user clicked on. Pages of this computer can have
    /// a tab here, all others belong to the browser of the system.
    pub(super) fn open_page(
        &mut self,
        url: &str,
        beside: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let here = self.settings.get(LOCAL_LINKS, "").as_bool() == Some(true);
        if here && let Some(page) = local_page(url) {
            let placement = host::Placement {
                column: beside.then_some(-2),
                ..Default::default()
            };
            if let Err(error) = self.open_browser(&page, placement, w, cx) {
                self.message("error", error.to_string(), cx);
            }
        } else if services::smoke_test() {
            // A desktop check must not start a real browser.
            self.message("info", format!("Open link: {url}"), cx);
        } else {
            external::open(url, cx);
        }
    }

    pub(super) fn browser_command(&mut self, cmd: &str, w: &mut Window, cx: &mut Context<Self>) {
        if cmd == CLOSE_ALL {
            for i in (0..self.tabs.len()).rev() {
                if matches!(self.tabs[i], Tab::Browser(_)) {
                    self.close(i, w, cx);
                }
            }
            return;
        }
        let result = if matches!(cmd, OPEN | NEW | DUPLICATE) {
            let url = match (cmd, self.tabs.get(self.active)) {
                (DUPLICATE, Some(Tab::Browser(page))) => page.url.clone(),
                (DUPLICATE, _) => return,
                _ => BLANK.to_owned(),
            };
            self.open_browser(&url, host::Placement::default(), w, cx)
                .map(|_| {
                    if url == BLANK
                        && let Some(Tab::Browser(page)) = self.tabs.get(self.active)
                    {
                        page.focus_address(w, cx);
                    }
                })
        } else if let Some(Tab::Browser(page)) = self.tabs.get(self.active) {
            match cmd {
                BACK | FORWARD => page.browser.history(cmd == BACK),
                RELOAD => page.browser.reload(),
                ADDRESS => {
                    page.focus_address(w, cx);
                    Ok(())
                }
                _ => return,
            }
        } else {
            return;
        };
        if let Err(e) = result {
            self.message("error", e.to_string(), cx);
        }
    }

    pub(super) fn browser_action(
        &mut self,
        id: &str,
        cmd: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.browser_index(id) {
            if ix != self.active {
                self.activate(ix, w, cx);
            }
            self.browser_command(cmd, w, cx);
        }
    }

    pub(super) fn handle_browser(
        &mut self,
        request: host::BrowserRequest,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.host.is_none() || !self.require_trust(cx) {
            self.reply(request.request_id, false, Value::Null);
            return;
        }
        let question = match &request.action {
            BrowserAction::Open { url, .. } => browser_url(url)
                .ok()
                .map(|url| ("Allow an extension to open this browser tab?", url)),
            BrowserAction::Attach { id } => self.browser_page(id).map(|page| {
                (
                    "Allow an extension to inspect and control this browser tab?",
                    page.url.clone(),
                )
            }),
            BrowserAction::Inspect { id, origin, query } => {
                self.inspect_browser(request.request_id, id, origin, query, cx);
                return;
            }
            _ => {
                self.answer_browser(request, true, w, cx);
                return;
            }
        };
        let Some((question, url)) = question else {
            self.reply(request.request_id, false, Value::Null);
            return;
        };
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            // Never auto-approve a network destination in the smoke harness.
            // The probe can inspect the page it serves to itself.
            let own = matches!(request.action, BrowserAction::Attach { .. })
                && url.starts_with("http://127.0.0.1:");
            let allow =
                std::env::var_os("CODE_GPUI_BROWSER_PROBE").is_some() && (url == BLANK || own);
            self.answer_browser(request, allow, w, cx);
            return;
        }
        let sender = self.host.as_ref().unwrap().sender.clone();
        let detail = if matches!(request.action, BrowserAction::Attach { .. }) {
            let site = page_origin(&url)
                .filter(|origin| origin != "null")
                .unwrap_or_else(|| "a blank page".to_owned());
            format!(
                "{url}\n\nThis session can read the page’s HTML while the tab stays on {site}. Until it closes, it can also read the tab’s title and URL, receive navigation events, reload the tab and bring it to the front."
            )
        } else {
            url.clone()
        };
        let prompt = w.prompt(
            PromptLevel::Warning,
            question,
            Some(&detail),
            &["Cancel", "Allow Once"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let accepted = matches!(prompt.await, Ok(1));
            let _ = this.update_in(cx, |app, w, cx| {
                if !app
                    .host
                    .as_ref()
                    .is_some_and(|h| h.sender.same_channel(&sender))
                {
                    return;
                }
                let current = match &request.action {
                    BrowserAction::Attach { id } => app.browser_page(id).is_some_and(|p| {
                        p.url == url && p.browser.url().is_ok_and(|actual| actual == url)
                    }),
                    _ => true,
                };
                let approved = accepted && current && app.require_trust(cx);
                app.answer_browser(request, approved, w, cx);
            });
        })
        .detach();
    }

    // The page can hang, close or move to another site before it answers.
    fn inspect_browser(
        &self,
        request: u64,
        id: &str,
        origin: &str,
        query: &DomQuery,
        cx: &mut Context<Self>,
    ) {
        let reply = self
            .browser_page(id)
            .filter(|page| page.approved.contains(origin))
            .and_then(|page| page.browser.inspect(query.script(origin).ok()?).ok());
        let Some(reply) = reply else {
            self.reply(request, false, Value::Null);
            return;
        };
        let sender = self.host.as_ref().unwrap().sender.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |this, cx| {
            let reply = reply
                .with_timeout(Duration::from_secs(5), &executor)
                .await
                .ok()
                .and_then(Result::ok)
                .and_then(|text| dom_reply(&text).ok());
            let _ = this.update(cx, |app, _| {
                let host = app.host.as_ref();
                if host.is_some_and(|h| h.sender.same_channel(&sender)) {
                    app.reply(request, reply.is_some(), reply.unwrap_or_default());
                }
            });
        })
        .detach();
    }

    fn answer_browser(
        &mut self,
        request: host::BrowserRequest,
        approved: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !approved {
            self.reply(request.request_id, false, Value::Null);
            return;
        }
        let result = self.perform_browser_action(request.action, w, cx);
        match result {
            Ok(value) => self.reply(request.request_id, true, value),
            Err(error) => {
                self.reply(request.request_id, false, Value::Null);
                self.message("warn", error.to_string(), cx);
            }
        }
    }
    fn perform_browser_action(
        &mut self,
        action: BrowserAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value> {
        let closed = || anyhow::anyhow!("Browser tab closed");
        match action {
            BrowserAction::Open {
                url,
                view_column,
                preserve_focus,
                inactive,
            } => {
                return self.open_browser(
                    &url,
                    host::Placement {
                        column: view_column,
                        preserve_focus,
                        background: inactive,
                        preview: Some(false),
                        reveal: false,
                    },
                    w,
                    cx,
                );
            }
            BrowserAction::Close { id } => {
                self.close(self.browser_index(&id).ok_or_else(closed)?, w, cx);
                ensure!(self.browser_index(&id).is_none(), "Browser is still open");
            }
            BrowserAction::Attach { id } => {
                let ix = self.browser_index(&id).ok_or_else(closed)?;
                if let Tab::Browser(page) = &mut self.tabs[ix] {
                    page.approved.extend(page_origin(&page.url));
                }
            }
            BrowserAction::Inspect { .. } => anyhow::bail!("Unexpected page query"),
            BrowserAction::Reload { id } => self
                .browser_page(&id)
                .ok_or_else(closed)?
                .browser
                .reload()?,
            BrowserAction::Focus { id } => {
                self.activate(self.browser_index(&id).ok_or_else(closed)?, w, cx)
            }
        }
        Ok(Value::Bool(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_pages_are_on_this_computer() {
        for page in [
            "http://localhost:3000/a?b=1",
            "https://127.0.0.1/",
            "http://[::1]:80/x",
        ] {
            assert!(local_page(page).is_some(), "{page}");
        }
        for other in [
            "http://example.org/",
            "http://localhost.example.org/",
            "http://10.0.0.1/",
            "http://me:secret@localhost/",
            "file:///C:/a.html",
            "ftp://localhost/",
            "localhost:3000",
        ] {
            assert_eq!(local_page(other), None, "{other}");
        }
    }

    #[test]
    fn navigation_expands_hostnames_but_rejects_credentials_and_other_schemes() {
        assert_eq!(
            address_url("localhost:1234").unwrap(),
            "http://localhost:1234/"
        );
        assert_eq!(
            address_url("[::1]:9999/test").unwrap(),
            "http://[::1]:9999/test"
        );
        assert_eq!(address_url("example.org").unwrap(), "https://example.org/");
        for url in [
            "file:///a",
            "ftp://example.org",
            "https://a@b",
            "javascript:alert(1)",
            "vscode-resource://host/local",
        ] {
            assert!(address_url(url).is_err(), "{url}");
        }
    }
}
