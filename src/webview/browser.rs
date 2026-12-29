//! Ordinary pages have no editor IPC, resource protocol, preload or extension state.
use super::*;
use anyhow::{Context as _, ensure};
use gpui::FocusHandle;
use std::path::Path;
use url::Url;

#[cfg(any(test, target_os = "macos", drawn_pages))]
#[path = "certificates.rs"]
pub(super) mod certificates;
#[cfg(windows)]
#[path = "edge.rs"]
pub(super) mod edge;
#[cfg(any(test, target_os = "macos", drawn_pages))]
#[path = "places.rs"]
pub(super) mod places;
#[cfg(target_os = "macos")]
#[path = "webkit.rs"]
mod webkit;
#[cfg(target_os = "macos")]
pub(super) use webkit::asks;

pub fn browser_url(input: &str) -> Result<String> {
    if input == "about:blank" {
        return Ok(input.into());
    }
    let invalid = "Enter an HTTP or HTTPS address without credentials";
    ensure!(
        input.len() <= 16 * 1024
            && !input.contains(['\\', '\u{2028}', '\u{2029}'])
            && !input.chars().any(char::is_control),
        "{invalid}"
    );
    let authority = input
        .split_once("://")
        .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or_default())
        .unwrap_or_default();
    ensure!(
        !authority.is_empty()
            && !authority.contains('@')
            && !authority.chars().any(char::is_whitespace),
        "{invalid}"
    );
    let url = Url::parse(input)?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none(),
        "{invalid}"
    );
    Ok(url.into())
}

/// What a page may change in the tab: always the latest of each.
#[derive(Default)]
pub struct News {
    /// A new document came, perhaps at the same address.
    pub load: bool,
    /// How many documents finished.
    pub loads: u64,
    pub title: Option<String>,
    /// The picture of the page as PNG, if it has one.
    pub icon: Option<Option<Vec<u8>>>,
    pub phase: Option<Phase>,
    /// What the last search found so far.
    pub hits: Option<super::Hits>,
    asks: Vec<Ask>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    /// This address loads.
    Loading(String),
    Done,
    Failed(Failure),
}

/// What only the workbench can do for a page.
pub enum Ask {
    /// Show an address in another tab.
    Open {
        url: String,
        behind: bool,
    },
    /// Show where a file leads. The file keeps its tab.
    Follow(String),
    Close,
    Menu(PageMenu),
    Permission(Request),
    Message(Message),
    SignIn(SignIn),
    Notify(Notice),
    /// The page takes the notification with this name back.
    Unnotify(String),
    Paste(Paste),
    Download(Download),
    /// A download came to its end, or broke off.
    Downloaded {
        path: PathBuf,
        complete: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub url: String,
    /// The name that Chromium gives this error.
    pub code: String,
    pub certificate: Option<Certificate>,
    /// The page before is still there.
    pub kept: bool,
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Certificate {
    pub host: String,
    pub fingerprint: String,
    pub error: String,
    pub issuer: String,
    pub subject: String,
    /// Seconds since 1970.
    pub from: i64,
    pub until: i64,
}

/// Where someone clicked for a menu, in pixels of the page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageMenu {
    pub x: i32,
    pub y: i32,
    pub link: Option<String>,
    pub image: Option<String>,
    /// Whether text is selected or can be typed there.
    pub selection: bool,
    pub editable: bool,
}

pub type Work<T = ()> = std::pin::Pin<Box<dyn Future<Output = Result<T>>>>;

/// Where pages keep cookies and what else sites store.
#[derive(Clone)]
pub struct Storage {
    #[cfg(windows)]
    folder: PathBuf,
    /// The folder of private pages goes away with the last of them.
    #[cfg(windows)]
    open: Option<async_channel::Sender<()>>,
    #[cfg(target_os = "macos")]
    store: std::rc::Rc<webkit::Store>,
    #[cfg(drawn_pages)]
    drawn: super::drawn::Store,
}

/// WebKit names a place for data by a number. A folder always has the same.
#[cfg(any(test, target_os = "macos"))]
fn number(folder: &Path) -> [u8; 16] {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(folder.as_os_str().as_encoded_bytes());
    let mut number: [u8; 16] = std::array::from_fn(|at| digest[at]);
    // Version 8 of these numbers is for those that programs make up.
    number[6] = number[6] & 0x0f | 0x80;
    number[8] = number[8] & 0x3f | 0x80;
    number
}

thread_local! {
    /// The places of all pages of extensions since the start.
    static OF_PAGES: std::cell::RefCell<Vec<(PathBuf, std::rc::Rc<Storage>)>> = const {
        std::cell::RefCell::new(vec![])
    };
}

impl Storage {
    /// The place that all pages of a kind share. Pages that a browser draws
    /// forget it with the last of them.
    pub(super) fn of_pages(folder: &Path) -> std::rc::Rc<Self> {
        OF_PAGES.with_borrow_mut(|places| {
            if let Some((_, place)) = places.iter().find(|(known, _)| known == folder) {
                return place.clone();
            }
            #[cfg_attr(not(drawn_pages), allow(unused_mut))]
            let mut place = Self::folder(folder.to_owned());
            #[cfg(drawn_pages)]
            {
                place.drawn = super::drawn::Store::new(None);
            }
            let place = std::rc::Rc::new(place);
            places.push((folder.to_owned(), place.clone()));
            place
        })
    }

    #[cfg(windows)]
    pub(super) fn context(&self) -> wry::WebContext {
        wry::WebContext::new(Some(self.folder.clone()))
    }

    #[cfg(target_os = "macos")]
    pub(super) fn configuration(
        &self,
    ) -> Result<objc2::rc::Retained<objc2_web_kit::WKWebViewConfiguration>> {
        self.store.empty()
    }

    #[cfg(drawn_pages)]
    pub(super) fn drawn(&self) -> super::drawn::Store {
        self.drawn.clone()
    }

    pub fn private(cx: &App) -> Result<Self> {
        #[cfg(windows)]
        let (folder, open) = windows::private_folder(cx)?;
        #[cfg(not(windows))]
        let _ = cx;
        Ok(Self {
            #[cfg(windows)]
            folder,
            #[cfg(windows)]
            open: Some(open),
            #[cfg(target_os = "macos")]
            store: Default::default(),
            #[cfg(drawn_pages)]
            drawn: super::drawn::Store::new(None),
        })
    }

    /// Pages find again what they stored the last time.
    pub fn folder(folder: PathBuf) -> Self {
        Self {
            #[cfg(target_os = "macos")]
            store: std::rc::Rc::new(webkit::Store::numbered(number(&folder))),
            #[cfg(drawn_pages)]
            drawn: super::drawn::Store::new(Some(folder.clone())),
            #[cfg(windows)]
            folder,
            #[cfg(windows)]
            open: None,
        }
    }
}

/// The first page of a tab, and the name that sites get from it.
pub struct Start<'a> {
    pub url: &'a str,
    pub agent: Option<String>,
    /// What sites may do. The web view of Windows knows it itself.
    pub rights: Vec<((String, Right), bool)>,
}

/// A page can ask for more than anybody reads.
const MOST_ASKS: usize = 16;

/// Carries news from the callbacks of the system to the workbench.
#[derive(Clone)]
pub struct Reporter {
    news: std::rc::Rc<std::cell::RefCell<News>>,
    hits: std::sync::Arc<std::sync::Mutex<Option<super::Hits>>>,
    wake: async_channel::Sender<()>,
}

impl Reporter {
    pub fn new() -> (Self, async_channel::Receiver<()>) {
        let (wake, woken) = async_channel::bounded(1);
        let (news, hits) = Default::default();
        (Self { news, hits, wake }, woken)
    }

    pub fn tell(&self, change: impl FnOnce(&mut News)) {
        change(&mut self.news.borrow_mut());
        let _ = self.wake.try_send(());
    }

    pub fn ask(&self, ask: Ask) {
        // One that is too many answers itself, when nothing is borrowed.
        let mut ask = Some(ask);
        self.tell(|news| {
            if news.asks.len() < MOST_ASKS {
                news.asks.extend(ask.take());
            }
        });
    }

    /// Takes the results of a search, from any thread.
    pub fn hits(&self) -> impl Fn(super::Hits) + Clone + Send + use<> {
        let (hits, wake) = (self.hits.clone(), self.wake.clone());
        move |found| {
            if let Ok(mut hits) = hits.lock() {
                *hits = Some(found);
            }
            let _ = wake.try_send(());
        }
    }

    /// Only wakes the workbench, from any thread.
    pub fn bell(&self) -> async_channel::Sender<()> {
        self.wake.clone()
    }

    /// The news, and what to do.
    pub fn take(&self) -> (News, Vec<Ask>) {
        let mut news = self.news.take();
        news.hits = self.hits.lock().ok().and_then(|mut hits| hits.take());
        let asks = std::mem::take(&mut news.asks);
        (news, asks)
    }
}

/// How long an accepted certificate stays accepted: a week.
const TRUST_SECONDS: i64 = 7 * 24 * 60 * 60;

/// The certificates that are not valid, and those the user accepts anyway.
#[derive(Default)]
pub struct Trust {
    /// Until when, by host and fingerprint.
    accepted: std::cell::RefCell<std::collections::BTreeMap<(String, String), i64>>,
    /// The last bad certificate of each host.
    bad: std::cell::RefCell<std::collections::BTreeMap<String, Certificate>>,
}

impl Trust {
    pub fn accept(&self, certificate: &Certificate, now: i64) {
        let key = (certificate.host.clone(), certificate.fingerprint.clone());
        self.accepted.borrow_mut().insert(key, Self::end(now));
    }

    /// Until when a certificate stays accepted that is accepted now.
    pub fn end(now: i64) -> i64 {
        now + TRUST_SECONDS
    }

    /// Accept what was accepted before, and nothing else.
    pub fn renew(&self, accepted: impl Iterator<Item = (Certificate, i64)>) {
        let mut all = self.accepted.borrow_mut();
        all.clear();
        for (certificate, until) in accepted {
            let key = (certificate.host.clone(), certificate.fingerprint.clone());
            all.insert(key, until);
            // WebView2 can keep an exception without telling this window.
            let mut bad = self.bad.borrow_mut();
            bad.entry(certificate.host.clone()).or_insert(certificate);
        }
    }

    pub fn revoke(&self, certificate: &Certificate) {
        let key = (certificate.host.clone(), certificate.fingerprint.clone());
        self.accepted.borrow_mut().remove(&key);
    }

    pub fn accepts(&self, certificate: &Certificate, now: i64) -> bool {
        let key = (certificate.host.clone(), certificate.fingerprint.clone());
        (self.accepted.borrow().get(&key)).is_some_and(|until| now <= *until)
    }

    pub fn note(&self, certificate: Certificate) {
        (self.bad.borrow_mut()).insert(certificate.host.clone(), certificate);
    }

    /// Whether this one is bad, and the user does not accept it, or no longer.
    #[cfg(any(test, target_os = "macos"))]
    pub fn refuses(&self, certificate: &Certificate, now: i64) -> bool {
        let known = self.bad.borrow().get(&certificate.host).cloned();
        known.is_some_and(|known| known.fingerprint == certificate.fingerprint)
            && !self.accepts(certificate, now)
    }

    /// The bad certificate that lets this page load nevertheless.
    pub fn exception(&self, url: &str, now: i64) -> Option<Certificate> {
        let url = Url::parse(url).ok().filter(|url| url.scheme() == "https")?;
        let certificate = self.bad.borrow().get(url.host_str()?)?.clone();
        self.accepts(&certificate, now).then_some(certificate)
    }
}

/// The file that a tab shows, and the folders whose files it can use. Every
/// other page has none of this.
#[derive(Clone, Debug, PartialEq)]
pub struct Files {
    page: PathBuf,
    url: String,
    roots: Vec<PathBuf>,
}

/// The file behind an address of this computer.
pub fn file_path(url: &str) -> Option<PathBuf> {
    let url = Url::parse(url).ok()?;
    if url.scheme() != "file" || url.host().is_some() {
        return None;
    }
    url.to_file_path().ok()
}

impl Files {
    /// The folders have to be ones that the user trusts.
    pub fn new(page: &Path, roots: &[PathBuf]) -> Result<Self> {
        let url = Url::from_file_path(page).ok();
        let url = url.context("This file has no address")?.to_string();
        ensure!(
            file_path(&url).is_some(),
            "This file is not on this computer"
        );
        let files = Self {
            page: page.canonicalize()?,
            url,
            roots: (roots.iter())
                .filter_map(|root| root.canonicalize().ok())
                .collect(),
        };
        ensure!(
            files.allows(&files.url),
            "This file is outside of the folders that you trust"
        );
        Ok(files)
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// The folder whose files the page can use on macOS: the smallest one that
    /// has the page. WebKit takes only one, and compares it with the address.
    #[cfg(any(test, target_os = "macos"))]
    fn folder(&self) -> Option<PathBuf> {
        let path = file_path(&self.url)?;
        let is_root = |folder: &Path| {
            let folder = folder.canonicalize();
            folder.is_ok_and(|folder| self.roots.contains(&folder))
        };
        let mut folders = path.ancestors().skip(1);
        folders.find(|folder| is_root(folder)).map(Path::to_owned)
    }

    /// The folders beside that one.
    #[cfg(any(test, target_os = "macos"))]
    fn others(&self) -> Vec<PathBuf> {
        let own = self.folder().and_then(|own| own.canonicalize().ok());
        let others = self.roots.iter().filter(|root| Some(*root) != own.as_ref());
        others.cloned().collect()
    }

    /// Whether the page may read this file. Links count with their target.
    pub fn allows(&self, url: &str) -> bool {
        let path = file_path(url).and_then(|path| path.canonicalize().ok());
        path.is_some_and(|path| {
            path.is_file() && self.roots.iter().any(|root| path.starts_with(root))
        })
    }

    /// Whether this is still the same file.
    pub fn is_page(&self, url: &str) -> bool {
        let path = file_path(url).and_then(|path| path.canonicalize().ok());
        path.as_ref() == Some(&self.page)
    }
}

/// Whether a page may lead a tab to this address.
pub(super) fn stays(files: Option<&Files>, url: &str) -> bool {
    match files {
        Some(files) => files.is_page(url),
        None => browser_url(url).is_ok(),
    }
}

/// Seconds since 1970.
pub fn now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs() as i64)
}

/// Names of pages come without control characters.
pub(super) fn plain(text: &str) -> String {
    let hidden =
        |c: &char| c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    text.chars().filter(|c| !hidden(c)).take(256).collect()
}

#[cfg(native_pages)]
mod native {
    use super::*;
    use crate::webview::calmly;
    #[cfg(windows)]
    use crate::webview::windows::Child;
    use gpui::{Styled as _, prelude::*};
    #[cfg(target_os = "macos")]
    use mac::Child;
    use std::rc::Rc;
    use wry::{NewWindowResponse, WebView, WebViewBuilder};
    #[cfg(target_os = "macos")]
    use {
        objc2_foundation::NSString,
        wry::{WebViewBuilderExtMacos, WebViewExtMacOS},
    };
    #[cfg(windows)]
    use {
        serde_json::json,
        wry::{WebViewBuilderExtWindows, WebViewExtWindows},
    };

    pub struct Browser {
        surface: Child,
        view: Rc<WebView>,
        #[cfg(target_os = "macos")]
        loads: webkit::Loads,
        files: Option<Files>,
        finder: panel::Finder,
        reporter: Reporter,
        /// Where the page is in the window.
        origin: Rc<std::cell::Cell<gpui::Point<gpui::Pixels>>>,
        agent: std::cell::RefCell<Option<String>>,
        /// The name before anyone changed it.
        #[cfg(windows)]
        usual: std::cell::OnceCell<String>,
        /// What the page was told, with the zoom of the window.
        screen: std::cell::RefCell<Option<(super::Screen, f64)>>,
        /// The zoom of the site, and the one that the page has.
        zoom: std::cell::Cell<(f64, f64)>,
        /// What private tabs store goes away with the last of them.
        #[cfg_attr(windows, allow(dead_code))]
        storage: Storage,
    }

    #[cfg(windows)]
    fn windows_builder<'a>(
        context: &'a mut wry::WebContext,
        storage: &Storage,
    ) -> WebViewBuilder<'a> {
        // All pages of a folder need the same arguments.
        WebViewBuilder::new_with_web_context(context)
            .with_incognito(storage.open.is_some())
            .with_browser_accelerator_keys(false)
            .with_additional_browser_args(edge::ARGS)
            .with_visible(false)
    }

    impl Browser {
        pub fn new(
            start: Start<'_>,
            files: Option<Files>,
            storage: &Storage,
            trust: Rc<Trust>,
            reporter: &Reporter,
            window: &mut Window,
            cx: &mut App,
        ) -> Result<Self> {
            let url = match &files {
                Some(files) => files.url().to_owned(),
                None => browser_url(start.url)?,
            };
            #[cfg(windows)]
            let mut context = wry::WebContext::new(Some(storage.folder.clone()));
            #[cfg(windows)]
            let builder = {
                let load = reporter.clone();
                windows_builder(&mut context, storage)
                    .with_on_page_load_handler(move |_, _| load.tell(|news| news.load = true))
            };
            #[cfg(target_os = "macos")]
            let builder = {
                let others = files.as_ref().map(Files::others).unwrap_or_default();
                let configuration = storage.store.configuration(&others)?;
                WebViewBuilder::new().with_webview_configuration(configuration)
            };
            let title = reporter.clone();
            let own = files.clone();
            let view = Rc::new(calmly(|| {
                builder
                    .with_focused(false)
                    .with_devtools(cfg!(windows))
                    .with_general_autofill_enabled(false)
                    .with_background_color((31, 31, 31, 255))
                    .with_back_forward_navigation_gestures(true)
                    .with_navigation_handler(move |url| stays(own.as_ref(), &url))
                    .with_new_window_req_handler(|_, _| {
                        // A window of its own would be outside of the editor.
                        NewWindowResponse::Deny
                    })
                    .with_document_title_changed_handler(move |text| {
                        title.tell(|news| news.title = Some(plain(&text)));
                    })
                    .build_as_child(window)
            })?);
            // Only the place is shared with pages of extensions. A tab never
            // gets their scripts, files or rights.
            let surface = Child::new(&view, window, cx)?;
            #[cfg(windows)]
            {
                surface.keeps(|kept| kept.tab = true);
                edge::attach(&view, files.clone(), trust, reporter)?;
            }
            #[cfg(target_os = "macos")]
            let loads = {
                let page = view.webview().into_super();
                inspector::allow(&page);
                let known = start.rights.into_iter();
                (storage.store.rights.borrow_mut()).extend(known);
                let rights = &storage.store.rights;
                webkit::Loads::new(page, files.clone(), trust, rights, reporter)?
            };
            let browser = Self {
                surface,
                view,
                #[cfg(target_os = "macos")]
                loads,
                files,
                finder: Default::default(),
                reporter: reporter.clone(),
                origin: Default::default(),
                agent: Default::default(),
                #[cfg(windows)]
                usual: Default::default(),
                screen: Default::default(),
                zoom: (1., 1.).into(),
                storage: storage.clone(),
            };
            browser.set_agent(start.agent.as_deref());
            // The first page takes the place of the blank one that is there.
            if cfg!(target_os = "macos") || url != "about:blank" {
                browser.load(&url)?;
            }
            Ok(browser)
        }
        fn load(&self, url: &str) -> Result<()> {
            // Without a folder, WebKit would let the page read the whole disk.
            #[cfg(target_os = "macos")]
            if let Some(files) = &self.files {
                if saved::is_saved(&files.page) {
                    let page = saved::page(&files.page)?;
                    return webkit::show(&self.view.webview(), url, &page);
                }
                let folder = files.folder().context("The page has no folder")?;
                return webkit::load_file(&self.view.webview(), url, &folder);
            }
            Ok(self.view.load_url(url)?)
        }
        /// Show the page in a window, with what is in it. It tells whether
        /// that is another one.
        pub fn enter(&mut self, window: &mut Window, cx: &mut App) -> Result<bool> {
            self.surface.enter(&self.view, window, cx)
        }
        /// The name that sites get from the next page on. `None` is the usual one.
        pub fn set_agent(&self, agent: Option<&str>) {
            if self.agent.borrow().as_deref() == agent {
                return;
            }
            self.agent.replace(agent.map(str::to_owned));
            let view = self.view.webview();
            #[cfg(windows)]
            {
                let usual = (self.usual).get_or_init(|| edge::agent(&view).unwrap_or_default());
                let _ = edge::set_agent(&view, agent.unwrap_or(usual));
            }
            // SAFETY: The view is live on the UI thread.
            #[cfg(target_os = "macos")]
            unsafe {
                view.setCustomUserAgent(agent.map(NSString::from_str).as_deref());
            }
        }
        /// Show the page as on another device. `None` is as usual.
        pub fn emulate(&self, screen: Option<super::Screen>, zoom: f64) {
            let screen = screen.map(|screen| (screen, zoom));
            if *self.screen.borrow() == screen {
                return;
            }
            let before = self.screen.replace(screen.clone());
            let view = self.view.webview();
            if device::by_script() {
                self.fit();
                let facts = |screen: Option<(super::Screen, f64)>| Some(screen?.0.facts());
                let now = facts(screen);
                if facts(before) != now {
                    #[cfg(target_os = "macos")]
                    let _ = webkit::tell_device(&view, now.as_ref());
                    #[cfg(all(windows, feature = "smoke"))]
                    let _ = edge::tell_device(&view, now.as_ref());
                }
                return;
            }
            #[cfg(windows)]
            {
                let calls = match &screen {
                    Some((screen, zoom)) => screen.calls(*zoom),
                    None => super::Screen::end(),
                };
                for (method, params) in calls {
                    let _ = edge::tell(&view, method, &params);
                }
            }
        }
        /// Draw the page as large as its site and its device want it.
        fn fit(&self) {
            let device = match &*self.screen.borrow() {
                Some((screen, window)) if device::by_script() => screen.view(*window).2 / window,
                _ => 1.,
            };
            let (site, before) = self.zoom.get();
            let zoom = site * device;
            self.zoom.set((site, zoom));
            // The next frame applies it.
            #[cfg(windows)]
            {
                let _ = before;
                self.surface.set_zoom(zoom);
            }
            #[cfg(target_os = "macos")]
            if before != zoom {
                let _ = self.view.zoom(zoom);
            }
        }
        /// Chromium can forget the device when another page comes.
        pub fn renew_device(&self) {
            #[cfg(windows)]
            self.screen.take();
        }
        pub fn element(&self) -> AnyElement {
            let page = self.surface.element(false);
            let origin = self.origin.clone();
            let place = gpui::canvas(
                move |bounds, _, _| origin.set(bounds.origin),
                |_, _, _, _| {},
            );
            gpui::div()
                .size_full()
                .relative()
                .child(place.absolute().size_full())
                .child(page)
                .into_any_element()
        }
        /// Where a point of the page is in the window.
        pub fn place(&self, menu: &PageMenu, window: &Window) -> gpui::Point<gpui::Pixels> {
            let scale = window.scale_factor();
            let at = |value: i32| gpui::px(value as f32 / scale);
            self.origin.get() + gpui::point(at(menu.x), at(menu.y))
        }
        /// Real clicks for a workflow. The answer is JSON.
        #[cfg(all(windows, feature = "smoke"))]
        #[allow(dead_code)] // The standalone example has no tabs.
        pub fn devtools(
            &self,
            method: &'static str,
            params: Value,
        ) -> impl Future<Output = Result<Value>> + use<> {
            let view = self.view.webview();
            async move { edge::ask(&view, method, params).await }
        }
        #[cfg(all(windows, feature = "smoke"))]
        #[allow(dead_code)]
        pub fn child(&self) -> &Child {
            &self.surface
        }
        /// The corner of the page in the window.
        #[cfg(feature = "smoke")]
        #[allow(dead_code)]
        pub fn corner(&self) -> gpui::Point<gpui::Pixels> {
            self.origin.get()
        }
        #[cfg(windows)]
        pub fn exclude_overlay(&self, bounds: gpui::Bounds<gpui::Pixels>) {
            self.surface.exclude_overlay(bounds);
        }
        pub fn focus_handle(&self, cx: &App) -> FocusHandle {
            self.surface.focus_handle(cx)
        }
        /// What the view shows now. A page that did not load can leave nothing.
        fn address(&self) -> Result<String> {
            #[cfg(windows)]
            return Ok(self.view.url()?);
            #[cfg(target_os = "macos")]
            return webkit::address(&self.view.webview()).context("The tab shows no page");
        }
        pub fn url(&self) -> Result<String> {
            let url = self.address()?;
            match &self.files {
                Some(files) if files.is_page(&url) => Ok(url),
                _ => browser_url(&url),
            }
        }
        pub fn navigate(&self, url: &str) -> Result<()> {
            let url = match &self.files {
                Some(files) if files.is_page(url) => url.to_owned(),
                Some(_) => anyhow::bail!("This tab belongs to a file"),
                None => browser_url(url)?,
            };
            self.load(&url)
        }
        /// The page as it is on the server, if `hard`.
        pub fn reload(&self, hard: bool) -> Result<()> {
            // WebKit only knows how to load a page again that was there.
            #[cfg(target_os = "macos")]
            if self.address().is_err() {
                return self.navigate(&self.loads.last());
            }
            #[cfg(target_os = "macos")]
            if let Some(files) = self.files.as_ref()
                && saved::is_saved(&files.page)
            {
                return self.load(&files.url);
            }
            if !hard {
                return Ok(self.view.reload()?);
            }
            #[cfg(windows)]
            edge::tell(
                &self.view.webview(),
                "Page.reload",
                &json!({"ignoreCache":true}),
            )?;
            // SAFETY: The view is live on the UI thread.
            #[cfg(target_os = "macos")]
            unsafe {
                self.view.webview().reloadFromOrigin();
            }
            Ok(())
        }
        pub fn stop(&self) -> Result<()> {
            // SAFETY: The view is live on the UI thread.
            #[cfg(windows)]
            unsafe {
                self.view.webview().Stop()?;
            }
            #[cfg(target_os = "macos")]
            unsafe {
                self.view.webview().stopLoading();
            }
            Ok(())
        }
        /// The title of the page that is in the view now.
        pub fn title(&self) -> Option<String> {
            #[cfg(windows)]
            return edge::title(&self.view.webview()).map(|title| plain(&title));
            // SAFETY: The view is live on the UI thread.
            #[cfg(target_os = "macos")]
            unsafe {
                let title = self.view.webview().title()?.to_string();
                Some(plain(&title)).filter(|title| !title.is_empty())
            }
        }
        /// Whether there is a page before and after this one.
        pub fn ways(&self) -> (bool, bool) {
            #[cfg(windows)]
            return edge::ways(&self.view.webview()).unwrap_or_default();
            // SAFETY: The view is live on the UI thread.
            #[cfg(target_os = "macos")]
            unsafe {
                let view = self.view.webview();
                (view.canGoBack(), view.canGoForward())
            }
        }
        /// Which page of this tab is there: a number and the address.
        pub fn entry(&self) -> impl Future<Output = Result<(i64, String)>> + use<> {
            #[cfg(windows)]
            let view = self.view.webview();
            #[cfg(target_os = "macos")]
            let url = self.address();
            async move {
                #[cfg(windows)]
                return edge::entry(&view).await;
                #[cfg(target_os = "macos")]
                {
                    use std::hash::{Hash, Hasher};
                    let url = url?;
                    let mut hasher = std::hash::DefaultHasher::new();
                    url.hash(&mut hasher);
                    Ok((hasher.finish() as i64, url))
                }
            }
        }
        /// Delete what sites stored here and in the other pages of the storage.
        pub fn clear(&self, _: &mut App) -> Work {
            #[cfg(windows)]
            {
                let view = self.view.webview();
                Box::pin(async move { edge::clear(&view).await })
            }
            #[cfg(target_os = "macos")]
            {
                let cleared = self.storage.store.clear();
                Box::pin(async move { cleared?.await })
            }
        }
        /// The same without any page. This needs a window, but shows nothing.
        pub fn clear_storage(storage: &Storage, window: &Window) -> Result<Work> {
            #[cfg(windows)]
            {
                if !storage.folder.exists() {
                    return Ok(Box::pin(async { Ok(()) }));
                }
                let mut context = wry::WebContext::new(Some(storage.folder.clone()));
                let builder = windows_builder(&mut context, storage);
                let view = calmly(|| builder.build_as_child(window))?;
                Ok(Box::pin(async move {
                    let core = view.webview();
                    let done = edge::clear(&core).await;
                    drop(view);
                    done
                }))
            }
            #[cfg(target_os = "macos")]
            {
                let _ = window;
                storage.store.clear()
            }
        }
        /// Allow or block something for a site, or leave it to the next question.
        pub fn set_right(&self, origin: &str, right: Right, decision: Option<bool>) {
            #[cfg(windows)]
            let _ = edge::set_right(&self.view.webview(), origin, right, decision);
            #[cfg(target_os = "macos")]
            self.storage.store.set_right(origin, right, decision);
        }
        pub fn set_zoom(&self, zoom: f64) {
            self.zoom.set((zoom, self.zoom.get().1));
            self.fit();
        }
        /// The answer comes as news.
        pub fn search(&self, text: &str, how: panel::Search, case: bool) -> Result<()> {
            let heard = self.reporter.hits();
            self.finder.search(&*self.view, text, how, case, heard)
        }
        pub fn end_search(&self, keep: bool) -> Result<()> {
            self.finder.stop(&*self.view, keep)
        }
        /// The keys of the find widget, which can be open.
        pub fn offer_find(&self, open: bool) {
            #[cfg(windows)]
            self.surface.keeps(|kept| kept.finds = open);
            #[cfg(target_os = "macos")]
            let _ = open;
        }
        /// The selected text, or some of it.
        pub fn selected(&self) -> Work<String> {
            let text = self.inspect("String(getSelection()).slice(0, 4096)".into(), None);
            Box::pin(async move { text?.await })
        }
        /// The developer tools have a window of their own, which stays open.
        pub fn show_devtools(&self) -> Result<()> {
            // SAFETY: The view is live on the UI thread.
            #[cfg(windows)]
            unsafe {
                self.view.webview().OpenDevToolsWindow()?;
            }
            #[cfg(target_os = "macos")]
            inspector::show(&self.view.webview())?;
            Ok(())
        }
        pub fn tools(&self, said: tools::Said) -> Result<tools::Tools> {
            #[cfg(windows)]
            return Ok(edge::tools(self.view.webview(), said));
            #[cfg(target_os = "macos")]
            {
                drop(said);
                anyhow::bail!("Nobody else can have the developer tools of a page on macOS")
            }
        }
        /// Certificates that were accepted are no longer.
        pub fn forget_certificates(&self) {
            #[cfg(windows)]
            let _ = edge::forget_certificates(&self.view.webview());
        }
        /// Copy, paste and the like, as the page does it itself.
        pub fn edit(&self, command: &str) -> Result<()> {
            #[cfg(windows)]
            edge::tell(
                &self.view.webview(),
                "Input.dispatchKeyEvent",
                &json!({"type":"rawKeyDown","commands":[command]}),
            )?;
            #[cfg(target_os = "macos")]
            let _ = command;
            Ok(())
        }
        /// Run one of our own scripts away from the page's scripts. The world
        /// keeps its state until the tab loads another document. With
        /// `measures` the script finds a node, and the answer is its boxes or
        /// the areas of its content.
        #[cfg(windows)]
        pub fn inspect(
            &self,
            script: String,
            measures: Option<bool>,
        ) -> Result<impl Future<Output = Result<String>> + use<>> {
            let view = self.view.webview();
            Ok(async move {
                let tree = edge::ask(&view, "Page.getFrameTree", json!({})).await?;
                let world = edge::ask(
                    &view,
                    "Page.createIsolatedWorld",
                    json!({"frameId":tree["frameTree"]["frame"]["id"],"worldName":"code-gpui"}),
                )
                .await?;
                let reply = edge::ask(
                    &view,
                    "Runtime.evaluate",
                    json!({
                        "expression":script,"contextId":world["executionContextId"],
                        "returnByValue":measures.is_none(),"awaitPromise":true,"timeout":3000
                    }),
                )
                .await?;
                let result = &reply["result"];
                let (Some(quads), Some(id)) = (measures, result["objectId"].as_str()) else {
                    let text = result["value"].as_str();
                    return Ok(text.context("The page could not be inspected")?.to_owned());
                };
                // The script gave the node itself, and the browser knows its size.
                let object = json!({"objectId":id});
                let method = match quads {
                    true => "DOM.getContentQuads",
                    false => "DOM.getBoxModel",
                };
                let measured = edge::ask(&view, method, object.clone()).await;
                edge::tell(&view, "Runtime.releaseObject", &object)?;
                Ok(match measured {
                    Ok(value) => json!({"value":value}),
                    Err(_) => json!({"error":if quads { "quads" } else { "box" }}),
                }
                .to_string())
            })
        }
        #[cfg(target_os = "macos")]
        pub fn inspect(
            &self,
            script: String,
            _: Option<bool>,
        ) -> Result<impl Future<Output = Result<String>> + use<>> {
            let (tx, rx) = async_channel::bounded(1);
            mac::evaluate(&self.view.webview(), &script, move |text| {
                let _ = tx.try_send(text);
            })?;
            Ok(async move { rx.recv().await?.context("The page could not be inspected") })
        }
        pub fn history(&self, back: bool) -> Result<()> {
            // SAFETY: Both native handles belong to this live view on the UI thread.
            #[cfg(target_os = "macos")]
            unsafe {
                let view = self.view.webview();
                if back {
                    view.goBack();
                } else {
                    view.goForward();
                }
            }
            #[cfg(windows)]
            unsafe {
                let view = self.view.controller().CoreWebView2()?;
                if back {
                    view.GoBack()?;
                } else {
                    view.GoForward()?;
                }
            }
            Ok(())
        }
    }
}

/// The page of a tab, in the web view of the system or drawn by a browser.
pub enum Browser {
    #[cfg(native_pages)]
    Native(Box<native::Browser>),
    #[cfg(drawn_pages)]
    Drawn(super::drawn::Browser),
}

/// Do the same with each kind of page.
macro_rules! each {
    ($browser:expr, $page:ident => $work:expr) => {
        match $browser {
            #[cfg(native_pages)]
            Browser::Native($page) => $work,
            #[cfg(drawn_pages)]
            Browser::Drawn($page) => $work,
        }
    };
}

impl Browser {
    /// The place of a page in WebView2, for checks of its keys.
    #[cfg(all(windows, feature = "smoke"))]
    #[allow(dead_code)] // The standalone example has no checks.
    pub fn native(&self) -> Option<&super::windows::Child> {
        match self {
            Self::Native(page) => Some(page.child()),
            #[cfg(drawn_pages)]
            Self::Drawn(_) => None,
        }
    }

    pub fn new(
        start: Start<'_>,
        files: Option<Files>,
        storage: &Storage,
        trust: std::rc::Rc<Trust>,
        reporter: &Reporter,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self> {
        match super::draws() {
            #[cfg(drawn_pages)]
            true => {
                let store = storage.drawn.clone();
                let page =
                    super::drawn::Browser::new(start, files, store, trust, reporter, window, cx);
                Ok(Self::Drawn(page?))
            }
            #[cfg(native_pages)]
            false => {
                let page = native::Browser::new(start, files, storage, trust, reporter, window, cx);
                Ok(Self::Native(Box::new(page?)))
            }
            #[allow(unreachable_patterns)]
            _ => unreachable!("this system has the other kind of pages"),
        }
    }

    /// Delete what sites stored when no tab has the storage open. This needs a
    /// window, but shows nothing.
    pub fn clear_storage(storage: &Storage, window: &Window, cx: &mut App) -> Result<Work> {
        match super::draws() {
            #[cfg(drawn_pages)]
            true => {
                let _ = window;
                Ok(super::drawn::clear(&storage.drawn, cx))
            }
            #[cfg(native_pages)]
            false => {
                let _ = cx;
                native::Browser::clear_storage(storage, window)
            }
            #[allow(unreachable_patterns)]
            _ => unreachable!("this system has the other kind of pages"),
        }
    }

    pub fn enter(&mut self, window: &mut Window, cx: &mut App) -> Result<bool> {
        each!(self, page => page.enter(window, cx))
    }

    pub fn set_agent(&self, agent: Option<&str>) {
        each!(self, page => page.set_agent(agent));
    }

    pub fn emulate(&self, screen: Option<super::Screen>, zoom: f64) {
        each!(self, page => page.emulate(screen, zoom));
    }

    pub fn renew_device(&self) {
        each!(self, page => page.renew_device());
    }

    pub fn element(&self) -> AnyElement {
        each!(self, page => page.element())
    }

    pub fn place(&self, menu: &PageMenu, window: &Window) -> gpui::Point<gpui::Pixels> {
        each!(self, page => page.place(menu, window))
    }

    #[cfg(windows)]
    pub fn exclude_overlay(&self, bounds: gpui::Bounds<gpui::Pixels>) {
        match self {
            Self::Native(page) => page.exclude_overlay(bounds),
            // What is above a drawn page covers it anyway.
            #[cfg(drawn_pages)]
            Self::Drawn(_) => {}
        }
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        each!(self, page => page.focus_handle(cx))
    }

    pub fn url(&self) -> Result<String> {
        each!(self, page => page.url())
    }

    pub fn navigate(&self, url: &str) -> Result<()> {
        each!(self, page => page.navigate(url))
    }

    pub fn reload(&self, hard: bool) -> Result<()> {
        each!(self, page => page.reload(hard))
    }

    pub fn stop(&self) -> Result<()> {
        each!(self, page => page.stop())
    }

    pub fn title(&self) -> Option<String> {
        each!(self, page => page.title())
    }

    pub fn ways(&self) -> (bool, bool) {
        each!(self, page => page.ways())
    }

    pub fn entry(&self) -> Work<(i64, String)> {
        each!(self, page => Box::pin(page.entry()))
    }

    pub fn clear(&self, cx: &mut App) -> Work {
        each!(self, page => page.clear(cx))
    }

    pub fn set_right(&self, origin: &str, right: Right, decision: Option<bool>) {
        each!(self, page => page.set_right(origin, right, decision));
    }

    pub fn set_zoom(&self, zoom: f64) {
        each!(self, page => page.set_zoom(zoom));
    }

    pub fn search(&self, text: &str, how: Search, case: bool) -> Result<()> {
        each!(self, page => page.search(text, how, case))
    }

    pub fn end_search(&self, keep: bool) -> Result<()> {
        each!(self, page => page.end_search(keep))
    }

    pub fn offer_find(&self, open: bool) {
        each!(self, page => page.offer_find(open));
    }

    pub fn selected(&self) -> Work<String> {
        each!(self, page => page.selected())
    }

    pub fn show_devtools(&self) -> Result<()> {
        each!(self, page => page.show_devtools())
    }

    /// The developer tools for someone else, who gets the answers.
    pub fn tools(&self, said: tools::Said) -> Result<tools::Tools> {
        each!(self, page => page.tools(said))
    }

    pub fn forget_certificates(&self) {
        each!(self, page => page.forget_certificates());
    }

    pub fn edit(&self, command: &str) -> Result<()> {
        each!(self, page => page.edit(command))
    }

    pub fn inspect(&self, script: String, measures: Option<bool>) -> Result<Work<String>> {
        each!(self, page => Ok(Box::pin(page.inspect(script, measures)?)))
    }

    pub fn history(&self, back: bool) -> Result<()> {
        each!(self, page => page.history(back))
    }

    #[cfg(all(not(target_os = "macos"), feature = "smoke"))]
    #[allow(dead_code)] // The standalone example has no tabs.
    pub fn devtools(&self, method: &'static str, params: Value) -> Work<Value> {
        each!(self, page => Box::pin(page.devtools(method, params)))
    }

    #[cfg(feature = "smoke")]
    #[allow(dead_code)]
    pub fn corner(&self) -> gpui::Point<gpui::Pixels> {
        each!(self, page => page.corner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordinary_browser_navigation_never_inherits_extension_schemes() {
        for url in [
            "file:///etc/hosts",
            "vscode-resource://local/script.js",
            "vscode://extension/command",
            "data:text/html,hello",
            "javascript:alert(1)",
            "blob:https://example.org/id",
            "about:config",
            "https://user:pass@invalid.test",
            "https://@invalid.test",
            "https:///host",
            r"https:\\example.org",
            "https://example.org/\n",
            "https://example.org/\u{2028}",
        ] {
            assert!(browser_url(url).is_err(), "{url}");
        }
        for url in [
            "about:blank",
            "http://127.0.0.1:8123/",
            "https://example.org/test?q=name@example.org#ok",
            "http://[::1]:8080/",
        ] {
            assert_eq!(browser_url(url).unwrap(), url);
        }
        assert_eq!(
            browser_url("https://EXAMPLE.ORG/a b").unwrap(),
            "https://example.org/a%20b"
        );
    }

    #[test]
    fn a_folder_always_has_the_same_number() {
        let one = number(Path::new("/data/browser/global"));
        assert_eq!(one, number(Path::new("/data/browser/global")));
        assert_ne!(one, number(Path::new("/data/browser/workspace-a")));
        assert_eq!((one[6] >> 4, one[8] >> 6), (8, 2));
    }

    #[test]
    fn a_file_uses_only_files_of_the_folders() {
        let base = tempfile::tempdir().unwrap();
        let folder = base.path().join("site");
        std::fs::create_dir(&folder).unwrap();
        let (page, near) = (folder.join("my page.html"), folder.join("near.js"));
        let outside = base.path().join("outside.js");
        for path in [&page, &near, &outside] {
            std::fs::write(path, "").unwrap();
        }
        let url = |path: &Path| String::from(Url::from_file_path(path).unwrap());
        let roots = [folder.clone()];
        let files = Files::new(&page, &roots).unwrap();
        assert!(files.url().ends_with("/my%20page.html"));
        assert!(files.is_page(&format!("{}?a=1#b", files.url())));
        assert!(!files.is_page(&url(&near)));
        assert!(files.allows(&url(&near)));
        for other in [url(&outside), url(&folder), "http://a.test/near.js".into()] {
            assert!(!files.allows(&other), "{other}");
        }
        let up = files.url().replace("my%20page.html", "%2e%2e/outside.js");
        assert!(!files.allows(&up));
        assert!(Files::new(&page, &[]).is_err() && Files::new(&outside, &roots).is_err());
        // WebKit gets the address of the folder as the page has it.
        let near_page = files.folder().unwrap();
        assert!(page.starts_with(&near_page) && near_page.canonicalize().is_ok());
        assert!(files.roots.contains(&near_page.canonicalize().unwrap()));
        assert!(files.others().is_empty());
        let other = base.path().join("other");
        std::fs::create_dir(&other).unwrap();
        let files = Files::new(&page, &[folder.clone(), other.clone()]).unwrap();
        assert_eq!(files.others(), [other.canonicalize().unwrap()]);

        // Such a tab goes nowhere else, and no other tab goes to files.
        assert!(stays(Some(&files), files.url()) && !stays(None, files.url()));
        assert!(!stays(Some(&files), "http://a.test/") && stays(None, "http://a.test/"));
        assert_eq!(file_path("file://server/share/a.html"), None);
        assert_eq!(file_path("http://a.test/a.html"), None);
    }

    #[test]
    fn news_are_the_latest_and_questions_are_few() {
        let (reporter, woken) = Reporter::new();
        for title in ["one", "two"] {
            reporter.tell(|news| news.title = Some(title.into()));
        }
        for _ in 0..100 {
            reporter.ask(Ask::Close);
        }
        assert_eq!(woken.len(), 1);
        let (news, asks) = reporter.take();
        assert_eq!(
            (news.title.as_deref(), asks.len()),
            (Some("two"), MOST_ASKS)
        );
        let (news, asks) = reporter.take();
        assert!(news.title.is_none() && asks.is_empty());
    }

    #[test]
    fn titles_are_plain_text() {
        assert_eq!(plain("a\u{202e}b\nc\u{2066}"), "abc");
        assert_eq!(plain(&"x".repeat(1000)).len(), 256);
    }
}
