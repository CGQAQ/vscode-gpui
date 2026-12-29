//! Tabs that come back with the window. Each one sleeps until somebody sees
//! it, and only then gets a page.
use super::*;
use crate::webview::{PageMenu, Right, Screen, Search, Work};
use base64::prelude::*;
use gpui::FocusHandle;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;

/// The largest icon that a session keeps, in bytes.
const ICON: usize = 32 * 1024;

/// A page with what tells the tab about it.
struct Awake {
    browser: Browser,
    _events: Task<()>,
    _file: Option<Task<()>>,
    _location: Option<Task<()>>,
    _focus: Option<gpui::Subscription>,
}

pub(in crate::workbench) struct Sleeper {
    awake: Option<Awake>,
    /// Where the page goes when it wakes up.
    url: RefCell<String>,
    focus: FocusHandle,
}

impl Sleeper {
    pub(super) fn new(url: &str, cx: &App) -> Self {
        Self {
            awake: None,
            url: RefCell::new(url.to_owned()),
            focus: cx.focus_handle(),
        }
    }

    fn page(&self) -> Option<&Browser> {
        self.awake.as_ref().map(|awake| &awake.browser)
    }

    fn awake(&self) -> Result<&Browser> {
        self.page().context("The page has not loaded yet")
    }

    pub fn sleeps(&self) -> bool {
        self.awake.is_none()
    }

    /// Know when somebody uses the page, as long as it is awake.
    pub(super) fn hear(&mut self, used: gpui::Subscription) {
        if let Some(awake) = &mut self.awake {
            awake._focus = Some(used);
        }
    }

    /// Show the page in a window. It tells whether that is another one. A page
    /// that sleeps wakes up in the window that shows it.
    pub fn enter(&mut self, w: &mut Window, cx: &mut App) -> Result<bool> {
        match &mut self.awake {
            Some(awake) => awake.browser.enter(w, cx),
            None => Ok(false),
        }
    }

    pub fn element(&self) -> gpui::AnyElement {
        match self.page() {
            Some(page) => page.element(),
            None => gpui::div()
                .size_full()
                .track_focus(&self.focus)
                .into_any_element(),
        }
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        (self.page()).map_or_else(|| self.focus.clone(), |page| page.focus_handle(cx))
    }

    pub fn url(&self) -> Result<String> {
        match self.page() {
            Some(page) => page.url(),
            None => Ok(self.url.borrow().clone()),
        }
    }

    pub fn navigate(&self, url: &str) -> Result<()> {
        if let Some(page) = self.page() {
            return page.navigate(url);
        }
        self.url.replace(browser_url(url)?);
        Ok(())
    }

    /// A page that wakes up is new anyway.
    pub fn reload(&self, hard: bool) -> Result<()> {
        self.page().map_or(Ok(()), |page| page.reload(hard))
    }

    pub fn history(&self, back: bool) -> Result<()> {
        self.page().map_or(Ok(()), |page| page.history(back))
    }

    pub fn stop(&self) -> Result<()> {
        self.page().map_or(Ok(()), Browser::stop)
    }

    pub fn title(&self) -> Option<String> {
        self.page()?.title()
    }

    pub fn ways(&self) -> (bool, bool) {
        self.page().map_or((false, false), Browser::ways)
    }

    pub fn entry(&self) -> Option<Work<(i64, String)>> {
        Some(self.page()?.entry())
    }

    pub fn clear(&self, cx: &mut App) -> Option<Work> {
        Some(self.page()?.clear(cx))
    }

    pub fn set_agent(&self, agent: Option<&str>) {
        if let Some(page) = self.page() {
            page.set_agent(agent);
        }
    }

    pub fn emulate(&self, screen: Option<Screen>, zoom: f64) {
        if let Some(page) = self.page() {
            page.emulate(screen, zoom);
        }
    }

    pub fn renew_device(&self) {
        if let Some(page) = self.page() {
            page.renew_device();
        }
    }

    pub fn set_right(&self, origin: &str, right: Right, decision: Option<bool>) {
        if let Some(page) = self.page() {
            page.set_right(origin, right, decision);
        }
    }

    pub fn set_zoom(&self, zoom: f64) {
        if let Some(page) = self.page() {
            page.set_zoom(zoom);
        }
    }

    pub fn search(&self, text: &str, how: Search, case: bool) -> Result<()> {
        self.awake()?.search(text, how, case)
    }

    pub fn end_search(&self, keep: bool) -> Result<()> {
        self.page().map_or(Ok(()), |page| page.end_search(keep))
    }

    pub fn offer_find(&self, open: bool) {
        if let Some(page) = self.page() {
            page.offer_find(open);
        }
    }

    pub fn selected(&self) -> Option<Work<String>> {
        Some(self.page()?.selected())
    }

    /// The developer tools for someone else, who gets the answers.
    pub fn tools(&self, said: async_channel::Sender<Value>) -> Result<crate::webview::Tools> {
        self.awake()?.tools(said)
    }

    pub fn show_devtools(&self) -> Result<()> {
        self.awake()?.show_devtools()
    }

    pub fn forget_certificates(&self) {
        if let Some(page) = self.page() {
            page.forget_certificates();
        }
    }

    pub fn edit(&self, command: &str) -> Result<()> {
        self.awake()?.edit(command)
    }

    pub fn place(&self, menu: &PageMenu, w: &Window) -> gpui::Point<gpui::Pixels> {
        (self.page()).map_or_else(|| w.mouse_position(), |page| page.place(menu, w))
    }

    pub fn inspect(&self, script: String, measures: Option<bool>) -> Result<Work<String>> {
        self.awake()?.inspect(script, measures)
    }

    #[cfg(windows)]
    pub fn exclude_overlay(&self, bounds: gpui::Bounds<gpui::Pixels>) {
        if let Some(page) = self.page() {
            page.exclude_overlay(bounds);
        }
    }

    #[cfg(all(not(target_os = "macos"), feature = "smoke"))]
    pub fn devtools(&self, method: &'static str, params: Value) -> Work<Value> {
        self.page().unwrap().devtools(method, params)
    }

    #[cfg(all(windows, feature = "smoke"))]
    pub fn native(&self) -> Option<&crate::webview::Child> {
        self.page()?.native()
    }

    #[cfg(all(not(target_os = "macos"), feature = "smoke"))]
    pub fn corner(&self) -> gpui::Point<gpui::Pixels> {
        self.page().unwrap().corner()
    }
}

/// What stays of a tab when its window closes. What the page did, and what a
/// private tab stored, is gone.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(in crate::workbench) struct Saved {
    url: String,
    #[serde(default)]
    title: String,
    /// The icon as PNG.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    storage: storage::Kind,
    /// Private tabs with the same name have the same storage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    private: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    file: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    refreshes: Option<bool>,
}

impl Saved {
    /// The address, if a tab may still have it.
    fn address(&self) -> Option<String> {
        match &self.file {
            Some(path) if opens_file(path) => Some(url::Url::from_file_path(path).ok()?.into()),
            Some(_) => None,
            None => browser_url(&self.url).ok(),
        }
    }
}

impl Page {
    pub(in crate::workbench) fn saved(&self) -> Saved {
        // The title and the icon still belong to the page before.
        let next = match &self.failure {
            Some(failure) => Some(&failure.url),
            None => self.loading.as_ref().filter(|url| **url != self.url),
        };
        let is_private = self.shared.kind == storage::Kind::Ephemeral;
        let icon = (self.png.as_ref()).filter(|png| next.is_none() && png.len() <= ICON);
        Saved {
            url: next.unwrap_or(&self.url).clone(),
            title: match next {
                Some(url) => host_label(url),
                None => self.title.clone(),
            },
            icon: icon.map(|png| BASE64_STANDARD.encode(png)),
            storage: self.shared.kind,
            private: is_private.then(|| self.shared.key.clone()),
            file: self.file.clone(),
            refreshes: self.refreshes,
        }
    }

    /// Start the page. `files` are the ones that the page of a file can use.
    pub(super) fn wake(
        &mut self,
        agent: Option<String>,
        rights: Vec<((String, Right), bool)>,
        files: Option<Files>,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) -> Result<()> {
        let url = self.browser.url()?;
        let (reporter, woken) = Reporter::new();
        let trust = self.shared.trust.clone();
        let start = Start {
            url: &url,
            agent,
            rights,
        };
        let browser = Browser::new(start, files, &self.shared.place, trust, &reporter, w, cx)?;
        let _file =
            (self.file.clone()).map(|path| Workbench::follow_file(self.id.clone(), path, cx));
        // WKWebView does not say that a script changed the address.
        let _location = cfg!(target_os = "macos").then(|| {
            let executor = cx.background_executor().clone();
            let bell = reporter.bell();
            cx.background_spawn(async move {
                while !bell.is_closed() {
                    executor.timer(Duration::from_millis(500)).await;
                    let _ = bell.try_send(());
                }
            })
        });
        let focus = browser.focus_handle(cx);
        let _events = cx.spawn_in(w, {
            let id = self.id.clone();
            async move |this, cx| {
                while woken.recv().await.is_ok() {
                    let (news, asks) = reporter.take();
                    let ix = |app: &Workbench| app.browser_index(&id);
                    let heard = Workbench::beside_tab(&this, cx, ix, |app, w, cx| {
                        app.hear_browser(&id, news, w, cx);
                        for ask in asks {
                            app.answer_page(&id, ask, w, cx);
                        }
                    });
                    if heard.is_err() {
                        break;
                    }
                }
            }
        });
        if self.browser.focus.is_focused(w) {
            w.focus(&focus, cx);
        }
        self.browser.awake = Some(Awake {
            browser,
            _events,
            _file,
            _location,
            _focus: None,
        });
        self.follow(cx.weak_entity(), w, cx);
        self.loading = (url != BLANK).then(|| url.clone());
        self.url = url;
        self.set_address(w, cx);
        Ok(())
    }
}

impl Workbench {
    /// Add the tab of a page that was open before. It has no group yet.
    pub(in crate::workbench) fn restore_browser(
        &mut self,
        saved: Saved,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let url = saved.address()?;
        self.load_browser_store(cx);
        let shared = self.storage_again(saved.storage, saved.private, cx).ok()?;
        let mut page = self.new_page(url, saved.file, shared, w, cx);
        if !saved.title.trim().is_empty() {
            page.set_title(saved.title);
        }
        let icon = saved
            .icon
            .and_then(|text| BASE64_STANDARD.decode(text).ok());
        page.set_icon(icon);
        page.refreshes = saved.refreshes;
        self.tabs.push(Tab::Browser(page));
        Some(self.tabs.len() - 1)
    }

    /// Start the pages that somebody can see now in a window. Called for each
    /// of its frames.
    pub(in crate::workbench) fn wake_browsers(&self, w: &Window, cx: &mut Context<Self>) {
        let here = self.number_of(w).unwrap_or(groups::MAIN);
        for (ix, tab) in self.tabs.iter().enumerate() {
            let Tab::Browser(page) = tab else { continue };
            let sleeps = page.browser.sleeps() && page.failure.is_none();
            if sleeps && self.groups.visible(ix) && here == self.window_of_tab(ix) {
                let id = page.id.clone();
                cx.defer_here(w, move |app, w, cx| app.wake_browser(&id, w, cx));
            }
        }
    }

    pub(super) fn wake_browser(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let page = self.browser_page(id).filter(|page| page.browser.sleeps());
        let Some(file) = page.map(|page| page.file.clone()) else {
            return;
        };
        let agent = self.usual_agent();
        let files = file.as_ref().map(|path| self.files_of(path)).transpose();
        let scope = page.map(|page| page.shared.key.clone());
        let rights = self.browsers.store.rights(&scope.unwrap_or_default());
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        page.failure = None;
        let (code, error) = match files {
            Ok(files) => match page.wake(agent, rights, files, w, cx) {
                Ok(()) => return cx.notify(),
                Err(error) => ("ERR_FAILED", Some(error)),
            },
            // The folder isn't trusted any more, or the file is gone.
            Err(_) => match file.is_some_and(|path| path.is_file()) {
                true => ("ERR_ACCESS_DENIED", None),
                false => ("ERR_FILE_NOT_FOUND", None),
            },
        };
        page.failure = Some(Failure {
            url: page.url.clone(),
            code: code.into(),
            certificate: None,
            kept: false,
        });
        cx.notify();
        if let Some(error) = error {
            self.message("error", format!("{error:#}"), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(url: &str, file: Option<PathBuf>) -> Saved {
        Saved {
            url: url.into(),
            title: String::new(),
            icon: None,
            storage: storage::Kind::Global,
            private: None,
            file,
            refreshes: None,
        }
    }

    #[test]
    fn only_addresses_that_a_tab_can_have_come_back() {
        let address = |url: &str| saved(url, None).address();
        assert_eq!(
            address("http://a.test/b?c#d").unwrap(),
            "http://a.test/b?c#d"
        );
        assert_eq!(address(BLANK).unwrap(), BLANK);
        for other in [
            "file:///C:/a.html",
            "javascript:alert(1)",
            "https://a@b",
            "",
        ] {
            assert_eq!(address(other), None, "{other}");
        }
        let base = std::env::temp_dir();
        assert_eq!(saved(BLANK, Some(base.join("a.txt"))).address(), None);
        assert_eq!(saved(BLANK, Some("a.html".into())).address(), None);
        let page = saved(BLANK, Some(base.join("a b.html"))).address();
        assert!(page.unwrap().ends_with("/a%20b.html"));
    }

    #[test]
    fn a_session_keeps_little_of_a_tab() {
        let json = serde_json::to_string(&saved(BLANK, None)).unwrap();
        assert_eq!(
            json,
            r#"{"url":"about:blank","title":"","storage":"global"}"#
        );
        let least = r#"{"url":"about:blank","storage":"ephemeral"}"#;
        let least: Saved = serde_json::from_str(least).unwrap();
        assert_eq!(least.storage, storage::Kind::Ephemeral);
    }
}
