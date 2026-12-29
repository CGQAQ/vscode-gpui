//! A tab for ordinary pages of the web. It has no scripts, files or rights of
//! the app, but it follows where its page goes.
use super::{
    super::{
        Ask, Certificate, Failure, Files, PageMenu, Phase, Right, Screen, Search, Start, Trust,
        Work,
        browser::{Reporter, certificates, plain, stays},
        browser_url, now,
        panel::Finder,
    },
    engine::Engine,
    program::{self, Home},
    surface::Surface,
    *,
};
use anyhow::{Context as _, ensure};
use gpui::{FocusHandle, WindowId};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
    rc::Weak,
};

#[path = "asks.rs"]
mod asks;
#[path = "icons.rs"]
mod icons;

/// So long after a key or a click, a page may open another one.
const RECENT: Duration = Duration::from_secs(5);
/// A bad certificate comes a moment after the load that it stops.
const CERTIFICATE: Duration = Duration::from_millis(1500);
/// The page of Chromium for an error knows its exact name.
const ERROR_NAME: &str =
    "location.protocol === 'chrome-error:' ? String((window.loadTimeDataRaw || {}).errorCode) : ''";

type Rights = BTreeMap<(String, Right), Option<bool>>;

/// Where tabs keep what sites store, and what the sites may do.
#[derive(Clone)]
pub(in crate::webview) struct Store {
    /// Without a folder all of it goes away with the last tab.
    folder: Option<PathBuf>,
    private: Rc<Private>,
    /// A new browser has to hear it again.
    rights: Rc<RefCell<Rights>>,
}

/// The private place of some tabs in the browser that all private tabs share.
#[derive(Default)]
struct Private(RefCell<Made>);

#[derive(Default)]
enum Made {
    #[default]
    Not,
    /// Others wait until it is there.
    Soon(Vec<futures_channel::oneshot::Sender<()>>),
    There(Weak<Engine>, String),
}

impl Private {
    async fn context(&self, engine: &Rc<Engine>) -> Result<String> {
        loop {
            let wait = match &mut *self.0.borrow_mut() {
                Made::There(of, name) if of.as_ptr() == Rc::as_ptr(engine) => {
                    return Ok(name.clone());
                }
                Made::Soon(all) => {
                    let (tx, rx) = futures_channel::oneshot::channel();
                    all.push(tx);
                    Some(rx)
                }
                made => {
                    *made = Made::Soon(vec![]);
                    None
                }
            };
            if let Some(wait) = wait {
                let _ = wait.await;
                continue;
            }
            let wish = json!({"disposeOnDetach": true});
            let made = engine
                .ask(None, "Target.createBrowserContext", wish)
                .await
                .map(|made| {
                    made["browserContextId"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned()
                });
            self.0.replace(match &made {
                Ok(name) => Made::There(Rc::downgrade(engine), name.clone()),
                Err(_) => Made::Not,
            });
            return made;
        }
    }
}

impl Private {
    /// Forget everything.
    fn leave(&self) {
        if let Made::There(engine, name) = self.0.take()
            && let Some(engine) = engine.upgrade()
        {
            let context = json!({"browserContextId": name});
            engine.call(None, "Target.disposeBrowserContext", context, None);
        }
    }
}

impl Drop for Private {
    fn drop(&mut self) {
        self.leave();
    }
}

impl Store {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder,
            private: Rc::default(),
            rights: Rc::default(),
        }
    }

    pub(super) fn home(&self) -> Home {
        let folder = self.folder.clone();
        folder.map_or(Home::Private, Home::Folder)
    }

    /// The name of the place in its browser, if that isn't the usual one.
    pub(super) async fn context(&self, engine: &Rc<Engine>) -> Result<Option<String>> {
        match self.folder {
            Some(_) => Ok(None),
            None => self.private.context(engine).await.map(Some),
        }
    }
}

/// The page that loads, or the last one that did.
#[derive(Default)]
struct Load {
    /// Tells this load from others.
    number: u64,
    url: String,
    /// Its document has come.
    came: bool,
    /// The browser shows its own page about an error.
    failed: bool,
    /// It has come to an end.
    over: bool,
    /// It failed because of a certificate, which isn't there yet.
    refused: Option<Failure>,
}

/// What the page core has to know about a tab.
pub(super) struct Tab {
    pub store: Store,
    pub reporter: Reporter,
    files: Option<Files>,
    trust: Rc<Trust>,
    /// The name that sites get, and the one before anyone changed it.
    agent: RefCell<Option<String>>,
    usual: RefCell<Option<Value>>,
    screen: RefCell<Option<Screen>>,
    /// The size that the site has, compared to the usual one of this display.
    zoom: Cell<f64>,
    title: RefCell<Option<String>>,
    ways: Cell<(bool, bool)>,
    load: RefCell<Load>,
    /// The page before the first one of the tab is not one of its history.
    begun: Cell<bool>,
    /// A file has already led to another page.
    followed: Cell<bool>,
    /// The last key or click in the page, and whether it asks for a tab behind
    /// this one.
    used: Cell<Option<(Instant, bool)>>,
    /// The sites of the frames, by their connection and number.
    sites: RefCell<HashMap<(String, u64), String>>,
    frames: RefCell<HashSet<String>>,
    icon: RefCell<Option<String>>,
    /// Where a name and a password were given to since the last page.
    signed: RefCell<HashSet<String>>,
    /// The browser asks the app about certificates that it doesn't trust.
    overrides: Cell<bool>,
    /// Whether the page showed a message before, and may show another one.
    talked: Cell<Option<bool>>,
}

/// The name of this browser without the hint that it has no window. Sites also
/// ask for it in parts.
pub(super) fn usual_agent(version: &Value, browser: &Path) -> Value {
    let agent = version["userAgent"].as_str().unwrap_or_default();
    let agent = agent.replace("HeadlessChrome", "Chrome");
    let product = version["product"].as_str().unwrap_or_default();
    let number = product.rsplit('/').next().unwrap_or_default();
    let main = number.split('.').next().unwrap_or_default();
    let program = browser.file_name().unwrap_or_default().to_string_lossy();
    let brand = if agent.contains(" Edg/") {
        Some("Microsoft Edge")
    } else if program.contains("brave") {
        Some("Brave")
    } else if program.contains("google-chrome") || program == "chrome" {
        Some("Google Chrome")
    } else {
        None
    };
    let brands = |main: &str, other: &str| -> Vec<Value> {
        let own = brand.map(|brand| json!({"brand": brand, "version": main}));
        let chromium = json!({"brand": "Chromium", "version": main});
        let others = json!({"brand": "Not/A)Brand", "version": other});
        own.into_iter().chain([others, chromium]).collect()
    };
    let system = match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "macOS",
        _ => "Linux",
    };
    let processor = match std::env::consts::ARCH {
        "aarch64" => "arm",
        _ => "x86",
    };
    json!({"userAgent": agent, "userAgentMetadata": {
        "brands": brands(main, "8"), "fullVersionList": brands(number, "8.0.0.0"),
        "fullVersion": number, "platform": system, "platformVersion": "",
        "architecture": processor, "model": "", "mobile": false, "bitness": "64", "wow64": false,
    }})
}

impl Tab {
    fn new(files: Option<Files>, store: Store, trust: Rc<Trust>, reporter: Reporter) -> Self {
        Self {
            store,
            reporter,
            files,
            trust,
            agent: RefCell::default(),
            usual: RefCell::default(),
            screen: RefCell::default(),
            zoom: Cell::new(1.),
            title: RefCell::default(),
            ways: Cell::default(),
            load: RefCell::default(),
            begun: Cell::default(),
            followed: Cell::default(),
            used: Cell::default(),
            sites: RefCell::default(),
            frames: RefCell::default(),
            icon: RefCell::default(),
            signed: RefCell::default(),
            overrides: Cell::default(),
            talked: Cell::default(),
        }
    }

    /// Someone has pressed a key or a button in the page.
    pub fn use_now(&self, behind: bool) {
        self.used.set(Some((Instant::now(), behind)));
    }

    fn last_use(&self) -> Option<bool> {
        let (at, behind) = self.used.get()?;
        (at.elapsed() < RECENT).then_some(behind)
    }

    pub fn has_frame(&self, id: &str) -> bool {
        self.frames.borrow().contains(id)
    }

    /// Begin again in another browser, which knows nothing.
    pub fn renew(&self, usual: Option<Value>) {
        self.usual.replace(usual);
        self.begun.set(false);
        self.overrides.set(false);
        self.ways.take();
        self.sites.take();
        self.frames.take();
    }

    /// The name that sites get.
    pub fn agent(&self) -> Option<Value> {
        match &*self.agent.borrow() {
            // Other browsers have no parts of their name.
            Some(agent) => Some(json!({"userAgent": agent})),
            None => self.usual.borrow().clone(),
        }
    }

    /// How large the page is compared to its place, and the size that it has
    /// then, unless both are as usual. `scale` is the one of the window, which
    /// draws larger by `zoom`.
    pub fn sizes(
        &self,
        (width, height): (u32, u32),
        scale: f64,
        zoom: f64,
    ) -> Option<(f64, Value)> {
        let own = self.zoom.get() / zoom;
        let part = |side: u32| (f64::from(side) / own).round().max(1.);
        match &*self.screen.borrow() {
            None if (own - 1.).abs() < 0.001 => None,
            None => Some((
                own,
                json!({"width": part(width), "height": part(height), "mobile": false,
                    "deviceScaleFactor": scale * own}),
            )),
            Some(screen) => {
                let (width, height) = (part(screen.width), part(screen.height));
                let ratio = screen.ratio.unwrap_or(scale);
                Some((
                    own * screen.scale,
                    json!({"width": width, "height": height, "mobile": screen.mobile,
                        "screenWidth": width, "screenHeight": height,
                        "deviceScaleFactor": ratio * own}),
                ))
            }
        }
    }

    fn tell(&self) {
        self.reporter.tell(|_| {});
    }

    /// A load begins. The browser can say so twice, and again if a site leads
    /// on to another address.
    fn begin(&self, url: &str) {
        let mut load = self.load.borrow_mut();
        if load.url == url && !load.over && !load.came {
            return;
        }
        *load = Load {
            number: load.number + 1,
            url: url.to_owned(),
            ..Default::default()
        };
        drop(load);
        self.followed.set(false);
        self.talked.set(None);
        let url = url.to_owned();
        (self.reporter).tell(|news| news.phase = Some(Phase::Loading(url)));
    }

    /// There is no browser that could load anything.
    pub fn give_up(&self) {
        self.load.borrow_mut().over = true;
        (self.reporter).tell(|news| news.phase = Some(Phase::Done));
    }

    /// The load has ended, perhaps without a new page.
    fn finish(&self) {
        let mut load = self.load.borrow_mut();
        // For a failed one, the reason is the end.
        if load.over || load.failed {
            return;
        }
        load.over = true;
        let came = load.came;
        drop(load);
        self.reporter.tell(|news| {
            news.phase = Some(Phase::Done);
            news.loads += u64::from(came);
        });
    }

    fn fail(&self, failure: Failure) {
        let mut load = self.load.borrow_mut();
        load.over = true;
        load.refused = None;
        drop(load);
        (self.reporter).tell(|news| news.phase = Some(Phase::Failed(failure)));
    }

    /// The bad certificate of this site. The first one is that of the server.
    fn certificate(&self, state: &Value, url: &str) -> Option<Certificate> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let facts = &state["visibleSecurityState"]["certificateSecurityState"];
        let bytes = STANDARD.decode(facts["certificate"][0].as_str()?).ok()?;
        let url = url::Url::parse(url).ok()?;
        let mut certificate = certificates::read(url.host_str()?, &bytes, now());
        let error = facts["certificateNetworkError"].as_str();
        let error = error.map(|error| error.trim_start_matches("net::"));
        if let Some(error) = error.filter(|error| error.starts_with("ERR_CERT_")) {
            error.clone_into(&mut certificate.error);
        } else if self.load.borrow().refused.is_none() {
            // The browser is content with it.
            return None;
        }
        self.trust.note(certificate.clone());
        Some(certificate)
    }
}

/// A page asks for a tab of its own, after a key or a click.
fn open_beside(tab: &Tab, url: &str) {
    if let Some(behind) = tab.last_use()
        && !url.is_empty()
    {
        let url = url.to_owned();
        tab.reporter.ask(Ask::Open { url, behind });
    }
}

fn same_page(one: &str, other: &str) -> bool {
    let plain = |url: &str| {
        let mut url = url::Url::parse(url).ok()?;
        url.set_fragment(None);
        Some(url)
    };
    plain(one).is_some_and(|one| Some(one) == plain(other))
}

fn same_site(one: &str, other: &str) -> bool {
    let site = |url: &str| Some(url::Url::parse(url).ok()?.origin());
    let one = site(one).filter(url::Origin::is_tuple);
    one.is_some() && one == site(other)
}

fn error_name(answer: &Value) -> Option<String> {
    let name = answer["result"]["value"].as_str()?;
    let known = name.starts_with("ERR_")
        && name.len() < 64
        && (name.bytes()).all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    known.then(|| name.to_owned())
}

/// What a page of the web is, for a tab.
impl Page {
    pub fn tab(&self) -> Option<&Tab> {
        match &self.role {
            Role::Tab(tab) => Some(&**tab),
            Role::Extension(_) => None,
        }
    }

    pub fn reporter(&self) -> Option<&Reporter> {
        self.tab().map(|tab| &tab.reporter)
    }

    pub fn has_frame(&self, id: &str) -> bool {
        self.is_target(id) || self.tab().is_some_and(|tab| tab.has_frame(id))
    }

    /// What the page of a tab needs, besides what its frames need too.
    pub(super) fn set_up_tab(&self, engine: &Engine, tab: &Tab) {
        self.tell("Security.enable", json!({}));
        if tab.screen.borrow().is_some() {
            self.tell_screen(tab);
        }
        for ((origin, right), decision) in &*tab.store.rights.borrow() {
            self.tell_right(origin, *right, *decision);
        }
        if let Err(error) = engine.listen_to_downloads(self.context().as_deref()) {
            eprintln!("Browser tabs can't save files: {error:#}");
        }
        self.trust_site(tab, &self.address.borrow());
    }

    /// Load a page although its certificate is bad, if someone wants that.
    fn trust_site(&self, tab: &Tab, url: &str) {
        let wanted = tab.trust.exception(url, now()).is_some();
        if wanted && !tab.overrides.replace(true) {
            let on = json!({"override": true});
            self.tell("Security.setOverrideCertificateErrors", on);
        }
    }

    /// Whether to go on although this certificate is bad.
    fn judge(&self, tab: &Tab, params: &Value) {
        let url = params["requestURL"].as_str().unwrap_or_default();
        let known = tab.trust.exception(url, now()).is_some();
        let action = if known { "continue" } else { "cancel" };
        let answer = json!({"eventId": params["eventId"], "action": action});
        self.tell("Security.handleCertificateError", answer);
        let whole = {
            let load = tab.load.borrow();
            !load.over && !load.came && same_page(&load.url, url)
        };
        if !known && whole {
            // The browser says more about it when it judges by itself.
            tab.overrides.set(false);
            let off = json!({"override": false});
            self.tell("Security.setOverrideCertificateErrors", off);
            self.tell("Page.navigate", json!({"url": url}));
        }
    }

    /// Everything about the device but its size.
    fn tell_screen(&self, tab: &Tab) {
        let calls = match &*tab.screen.borrow() {
            Some(screen) => screen.calls(1.),
            None => Screen::end(),
        };
        for (method, params) in calls.into_iter().skip(1) {
            self.tell(method, params);
        }
    }

    pub(super) fn hear_tab(
        self: &Rc<Self>,
        tab: &Tab,
        session: &str,
        method: &str,
        params: &Value,
        cx: &mut App,
    ) {
        let text = |key: &str| params[key].as_str().unwrap_or_default();
        let own = self.has_session(session);
        let main = own && self.is_target(text("frameId"));
        match method {
            "Runtime.executionContextCreated" => {
                let context = &params["context"];
                if let (Some(id), Some(from)) = (context["id"].as_u64(), context["origin"].as_str())
                {
                    let place = (session.to_owned(), id);
                    tab.sites.borrow_mut().insert(place, from.to_owned());
                }
            }
            "Runtime.executionContextDestroyed" => {
                if let Some(id) = params["executionContextId"].as_u64() {
                    tab.sites.borrow_mut().remove(&(session.to_owned(), id));
                }
            }
            "Runtime.executionContextsCleared" => {
                (tab.sites.borrow_mut()).retain(|(of, _), _| of != session);
            }
            "Page.frameAttached" => {
                tab.frames.borrow_mut().insert(text("frameId").to_owned());
            }
            "Page.frameDetached" if params["reason"] != "swap" => {
                tab.frames.borrow_mut().remove(text("frameId"));
            }
            "Page.frameStartedNavigating" if main => {
                let stays_here = text("navigationType")
                    .to_lowercase()
                    .contains("samedocument");
                if !stays_here && stays(tab.files.as_ref(), text("url")) {
                    tab.begin(text("url"));
                }
            }
            "Page.frameRequestedNavigation" => {
                if matches!(text("disposition"), "newTab" | "newWindow") {
                    open_beside(tab, text("url"));
                }
            }
            "Page.windowOpen" if params["userGesture"] == true => {
                open_beside(tab, text("url"));
            }
            "Page.frameNavigated" if own && params["frame"]["parentId"].is_null() => {
                self.arrive(tab, params, cx);
            }
            "Page.navigatedWithinDocument" if main => self.look_back(),
            "Page.loadEventFired" if own => {
                if tab.load.borrow().came {
                    tab.finish();
                }
            }
            "Page.frameStoppedLoading" if main => tab.finish(),
            "Security.visibleSecurityStateChanged" => self.weigh(tab, params),
            "Security.certificateError" => self.judge(tab, params),
            "Fetch.authRequired" => self.ask_sign_in(tab, session, params),
            "Page.javascriptDialogOpening" => self.ask_message(tab, params),
            _ => {}
        }
    }

    /// Another document is there now.
    fn arrive(self: &Rc<Self>, tab: &Tab, params: &Value, cx: &mut App) {
        let frame = &params["frame"];
        let text = |key: &str| frame[key].as_str().unwrap_or_default();
        let is_failed = !frame["unreachableUrl"].is_null();
        let url = match is_failed {
            true => text("unreachableUrl").to_owned(),
            false => format!("{}{}", text("url"), text("urlFragment")),
        };
        // The first page of the browser is not one of the tab.
        let wanted = self.wanted.borrow().as_deref() == Some("about:blank");
        if !tab.begun.get() && url == "about:blank" && !wanted {
            return;
        }
        let before = self.address.replace(url.clone());
        tab.title.take();
        tab.icon.take();
        tab.signed.take();
        tab.frames.borrow_mut().clear();
        let paper = !is_failed && text("mimeType") == "application/pdf";
        if self.paper.replace(paper) != paper {
            self.tell_size();
        }
        let still = is_failed || paper;
        let _ = (self.surface).update(cx, |surface, _| surface.set_still(still));
        // A tab that wakes up has its icon, and most sites have only one.
        let keeps_icon = !is_failed && (!tab.begun.get() || same_site(&before, &url));
        if !tab.begun.replace(true) {
            self.tell("Page.resetNavigationHistory", json!({}));
        }
        self.look_back();
        tab.reporter.tell(|news| {
            news.load = true;
            if !keeps_icon {
                news.icon = Some(None);
            }
        });
        let again = params["type"] == "BackForwardCacheRestore";
        if again {
            tab.begin(&url);
        }
        let number = {
            let mut load = tab.load.borrow_mut();
            if load.over {
                // Nothing has announced this one.
                load.number += 1;
                load.over = false;
            }
            load.url.clone_from(&url);
            (load.came, load.failed) = (!is_failed, is_failed);
            load.number
        };
        if again {
            return tab.finish();
        }
        if is_failed {
            self.find_reason(url, number, cx);
        }
    }

    fn find_reason(self: &Rc<Self>, url: String, number: u64, cx: &mut App) {
        let page = Rc::downgrade(self);
        let app = cx.to_async();
        let then: Answer = Box::new(move |answer, _| {
            let Some(page) = page.upgrade() else {
                return;
            };
            // Perhaps the certificate was the reason, and is known already.
            let waits = |tab: &&Tab| {
                let load = tab.load.borrow();
                load.number == number && !load.over
            };
            let Some(tab) = page.tab().filter(waits) else {
                return;
            };
            let code = answer.ok().and_then(|answer| error_name(&answer));
            // The page about a certificate has no name for it.
            let is_named = code.is_some();
            let failure = Failure {
                url,
                code: code.unwrap_or_else(|| "ERR_FAILED".into()),
                certificate: None,
                kept: false,
            };
            if is_named && !failure.code.starts_with("ERR_CERT_") {
                return tab.fail(failure);
            }
            // The certificate itself follows.
            tab.load.borrow_mut().refused = Some(failure);
            let page = Rc::downgrade(&page);
            app.spawn(async move |cx| {
                cx.background_executor().timer(CERTIFICATE).await;
                let Some(page) = page.upgrade() else {
                    return;
                };
                let Some(tab) = page.tab() else {
                    return;
                };
                let failure = {
                    let mut load = tab.load.borrow_mut();
                    let same = load.number == number;
                    load.refused.take().filter(|_| same)
                };
                if let Some(failure) = failure {
                    tab.fail(failure);
                }
            })
            .detach();
        });
        let wish = json!({"expression": ERROR_NAME, "returnByValue": true, "timeout": 1000});
        self.call("Runtime.evaluate", wish, Some(then));
    }

    /// What the browser says about the certificate of the page.
    fn weigh(&self, tab: &Tab, state: &Value) {
        let url = self.address.borrow().clone();
        let Some(certificate) = tab.certificate(state, &url) else {
            return;
        };
        let refused = tab.load.borrow_mut().refused.take();
        if let Some(mut failure) = refused {
            failure.code.clone_from(&certificate.error);
            failure.certificate = Some(certificate);
            return tab.fail(failure);
        }
        // The browser remembers exceptions longer than the user wants.
        if !tab.trust.accepts(&certificate, now()) {
            self.tell("Page.stopLoading", json!({}));
            tab.fail(Failure {
                url,
                code: certificate.error.clone(),
                certificate: Some(certificate),
                kept: false,
            });
        }
    }

    /// Ask for the title of the page, and what is before and after it.
    fn look_back(self: &Rc<Self>) {
        let page = Rc::downgrade(self);
        let then: Answer = Box::new(move |answer, _| {
            let (Some(page), Ok(history)) = (page.upgrade(), answer) else {
                return;
            };
            let Some(tab) = page.tab() else {
                return;
            };
            let all = history["entries"].as_array().map_or(0, Vec::len);
            let at = history["currentIndex"].as_u64().unwrap_or_default() as usize;
            tab.ways.set((at > 0, at + 1 < all));
            // A page that comes back can tell its title before it is there.
            let title = plain(history["entries"][at]["title"].as_str().unwrap_or_default());
            if !title.is_empty() && tab.title.borrow().is_none() && !tab.load.borrow().failed {
                tab.title.replace(Some(title.clone()));
                tab.reporter.tell(|news| news.title = Some(title));
            }
            tab.tell();
        });
        self.call("Page.getNavigationHistory", json!({}), Some(then));
    }

    /// Whether the page of a tab may have this file or document. If not, it
    /// gets an answer from here.
    pub(super) fn serve_tab(&self, tab: &Tab, session: &str, params: &Value) {
        let (id, asked) = (&params["requestId"], &params["request"]);
        let url = asked["url"].as_str().unwrap_or_default();
        let go = || {
            let go = json!({"requestId": id});
            self.tell_in(session, "Fetch.continueRequest", go);
        };
        let whole = params["resourceType"] == "Document"
            && params["frameId"]
                .as_str()
                .is_some_and(|id| self.is_target(id));
        if whole {
            if stays(tab.files.as_ref(), url) {
                tab.begin(url);
                return go();
            }
            // A file keeps its tab. Its scripts may open one other page, a
            // click always does.
            let first = !tab.followed.replace(true);
            if tab.files.is_some() && (first || tab.last_use().is_some()) {
                tab.reporter.ask(Ask::Follow(url.to_owned()));
            }
            // Without a content, the page stays as it is.
            let stay = json!({"requestId": id, "responseCode": 204});
            return self.tell_in(session, "Fetch.fulfillRequest", stay);
        }
        let is_file = url
            .get(..5)
            .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file:"));
        if !is_file || (tab.files.as_ref()).is_some_and(|files| files.allows(url)) {
            return go();
        }
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let words = STANDARD.encode("This file is not in a folder that you trust.");
        let no = json!({"requestId": id, "responseCode": 403, "body": words,
            "responseHeaders": [{"name": "Content-Type", "value": "text/plain"}]});
        self.tell_in(session, "Fetch.fulfillRequest", no);
    }

    /// What our script beside a page of the web tells. The rest is the same as
    /// for pages of extensions.
    pub(super) fn told_tab(
        self: &Rc<Self>,
        tab: &Tab,
        session: &str,
        told: &Value,
        cx: &mut App,
    ) -> bool {
        match told["type"].as_str() {
            // The words of the browser about an error are not those of a site.
            Some("title" | "icon") if tab.load.borrow().failed => {}
            Some("title") => {
                let title = plain(told["title"].as_str().unwrap_or_default());
                tab.title.replace(Some(title.clone()));
                tab.reporter.tell(|news| news.title = Some(title));
            }
            Some("icon") => {
                let wanted = told["icon"].as_str().unwrap_or_default();
                if tab.icon.borrow().as_deref() != Some(wanted) {
                    tab.icon.replace(Some(wanted.to_owned()));
                    self.fetch_icon(tab, wanted, cx);
                }
            }
            Some("menu") => {
                let number = |key: &str| told[key].as_f64().unwrap_or_default() * self.zoom.get();
                let text = |key: &str| told[key].as_str().map(str::to_owned);
                // Frames only know where they have it themselves.
                let pressed = self.pressed.take();
                let pressed = pressed.filter(|(at, _)| at.elapsed() < Duration::from_secs(1));
                let (x, y) = match pressed {
                    Some((_, at)) => (f32::from(at.x).into(), f32::from(at.y).into()),
                    None if self.has_session(session) => (number("x"), number("y")),
                    None => (0., 0.),
                };
                tab.reporter.ask(Ask::Menu(PageMenu {
                    x: x.round() as i32,
                    y: y.round() as i32,
                    link: text("link"),
                    image: text("image"),
                    selection: told["selection"] == true,
                    editable: told["editable"] == true,
                }));
            }
            _ => return false,
        }
        true
    }

    /// Go to the page before or after this one.
    pub fn go(self: &Rc<Self>, back: bool) {
        let page = Rc::downgrade(self);
        let then: Answer = Box::new(move |answer, _| {
            let (Some(page), Ok(history)) = (page.upgrade(), answer) else {
                return;
            };
            let at = history["currentIndex"].as_u64().unwrap_or_default() as usize;
            let next = if back {
                at.checked_sub(1)
            } else {
                Some(at + 1)
            };
            let id = next.map(|next| &history["entries"][next]["id"]);
            if let Some(id) = id.filter(|id| !id.is_null()) {
                page.tell("Page.navigateToHistoryEntry", json!({"entryId": id}));
            }
        });
        self.call("Page.getNavigationHistory", json!({}), Some(then));
    }

    /// Run something that an extension or the app wants to know, away from the
    /// scripts of the page.
    fn inspect(&self, script: String, measures: Option<bool>) -> Work<String> {
        let place = (self.engine.borrow().clone()).zip(self.session.borrow().clone());
        let frame = self.target.borrow().clone();
        Box::pin(async move {
            let (engine, session) = place.context("The page has not loaded yet")?;
            let ask = async |method: &str, params: Value| {
                engine.ask(Some(&session), method, params).await
            };
            let world = json!({"frameId": frame, "worldName": "code-gpui"});
            let world = ask("Page.createIsolatedWorld", world).await?;
            let run = json!({"expression": script, "contextId": world["executionContextId"],
                "returnByValue": measures.is_none(), "awaitPromise": true, "timeout": 3000});
            let reply = ask("Runtime.evaluate", run).await?;
            let result = &reply["result"];
            let (Some(quads), Some(id)) = (measures, result["objectId"].as_str()) else {
                let text = result["value"].as_str();
                return Ok(text.context("The page could not be inspected")?.to_owned());
            };
            // The script gave the node itself, and the browser knows its size.
            let object = json!({"objectId": id});
            let method = match quads {
                true => "DOM.getContentQuads",
                false => "DOM.getBoxModel",
            };
            let measured = ask(method, object.clone()).await;
            engine.call(Some(&session), "Runtime.releaseObject", object, None);
            Ok(match measured {
                Ok(value) => json!({"value": value}),
                Err(_) => json!({"error": if quads { "quads" } else { "box" }}),
            }
            .to_string())
        })
    }
}

/// A browser tab, as the rest of the app sees it.
pub struct Browser {
    page: Rc<Page>,
    surface: Entity<Surface>,
    kept: Rc<Cell<Kept>>,
    finder: Finder,
    window: WindowId,
}

impl super::super::panel::Runs for Page {
    fn beside(&self, script: &str, heard: impl Fn(String) + Send + 'static) -> Result<()> {
        self.beside(script.to_owned(), Some(result(heard)));
        Ok(())
    }

    #[cfg(windows)]
    fn view(&self) -> Option<&wry::WebView> {
        None
    }
}

impl Browser {
    pub(in crate::webview) fn new(
        start: Start<'_>,
        files: Option<Files>,
        store: Store,
        trust: Rc<Trust>,
        reporter: &Reporter,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self> {
        let url = match &files {
            Some(files) => files.url().to_owned(),
            None => browser_url(start.url)?,
        };
        let tab = Tab::new(files, store, trust, reporter.clone());
        tab.agent.replace(start.agent);
        let rights = start.rights.into_iter();
        (tab.store.rights.borrow_mut()).extend(rights.map(|(place, yes)| (place, Some(yes))));
        let (page, surface, kept) = create(Role::Tab(Box::new(tab)), window, cx)?;
        kept.set(Kept {
            tab: true,
            ..kept.get()
        });
        page.address.replace(url);
        page.again(cx);
        Ok(Self {
            page,
            surface,
            kept,
            finder: Finder::default(),
            window: window.window_handle().window_id(),
        })
    }

    fn tab(&self) -> &Tab {
        self.page.tab().expect("a page never changes its kind")
    }

    /// Show the page in a window. It tells whether that is another one.
    pub fn enter(&mut self, window: &mut Window, _: &mut App) -> Result<bool> {
        let here = window.window_handle().window_id();
        Ok(std::mem::replace(&mut self.window, here) != here)
    }

    /// The name that sites get from the next page on. `None` is the usual one.
    pub fn set_agent(&self, agent: Option<&str>) {
        let tab = self.tab();
        if tab.agent.borrow().as_deref() != agent {
            tab.agent.replace(agent.map(str::to_owned));
            if let Some(agent) = tab.agent() {
                self.page.tell_all("Emulation.setUserAgentOverride", &agent);
            }
        }
    }

    /// Show the page as on another device. `None` is as usual.
    /// The window has told how large it draws already.
    pub fn emulate(&self, screen: Option<Screen>, _: f64) {
        let tab = self.tab();
        if *tab.screen.borrow() != screen {
            let kind = |screen: &Option<Screen>| screen.as_ref().map(|screen| screen.mobile);
            let before = tab.screen.replace(screen);
            if kind(&before) != kind(&tab.screen.borrow()) {
                self.page.tell_screen(tab);
            }
            self.page.tell_size();
        }
    }

    /// The browser keeps the device for all pages of the tab.
    pub fn renew_device(&self) {}

    pub fn tools(&self, said: tools::Said) -> Result<tools::Tools> {
        Ok(self.page.tools(said))
    }

    pub fn show_devtools(&self) -> Result<()> {
        anyhow::bail!("There are no developer tools for browser tabs on Linux yet")
    }

    /// The app looks at every certificate itself.
    pub fn forget_certificates(&self) {}

    pub fn set_zoom(&self, zoom: f64) {
        if self.tab().zoom.replace(zoom) != zoom {
            self.page.tell_size();
        }
    }

    pub fn element(&self) -> AnyElement {
        self.surface.clone().into_any_element()
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.surface.read(cx).focus.clone()
    }

    /// Where a point of the page is in the window.
    pub fn place(&self, menu: &PageMenu, _: &Window) -> gpui::Point<gpui::Pixels> {
        let at = |value: i32| gpui::px(value as f32);
        self.page.corner.get() + gpui::point(at(menu.x), at(menu.y))
    }

    pub fn url(&self) -> Result<String> {
        let url = self.page.address.borrow().clone();
        match &self.tab().files {
            Some(files) if files.is_page(&url) => Ok(url),
            _ => browser_url(&url),
        }
    }

    pub fn navigate(&self, url: &str) -> Result<()> {
        let tab = self.tab();
        let url = match &tab.files {
            Some(files) if files.is_page(url) => url.to_owned(),
            Some(_) => anyhow::bail!("This tab belongs to a file"),
            None => browser_url(url)?,
        };
        self.page.trust_site(tab, &url);
        if self.page.session.borrow().is_none() {
            self.page.address.replace(url.clone());
        }
        self.page.load(&url);
        Ok(())
    }

    /// The page as it is on the server, if `hard`.
    pub fn reload(&self, hard: bool) -> Result<()> {
        if self.page.session.borrow().is_none() {
            let url = self.page.address.borrow().clone();
            self.page.load(&url);
            return Ok(());
        }
        self.page.tell("Page.reload", json!({"ignoreCache": hard}));
        Ok(())
    }

    /// The selected text, or some of it.
    pub fn selected(&self) -> Work<String> {
        let script = "String(getSelection()).slice(0, 4096)";
        self.page.inspect(script.into(), None)
    }

    pub fn stop(&self) -> Result<()> {
        self.page.tell("Page.stopLoading", json!({}));
        Ok(())
    }

    pub fn title(&self) -> Option<String> {
        self.tab().title.borrow().clone()
    }

    pub fn ways(&self) -> (bool, bool) {
        self.tab().ways.get()
    }

    pub fn history(&self, back: bool) -> Result<()> {
        self.page.go(back);
        Ok(())
    }

    /// Which page of this tab is there: a number and the address.
    pub fn entry(&self) -> Work<(i64, String)> {
        let place = (self.page.engine.borrow().clone()).zip(self.page.session.borrow().clone());
        Box::pin(async move {
            let (engine, session) = place.context("The page has not loaded yet")?;
            let history =
                (engine.ask(Some(&session), "Page.getNavigationHistory", json!({}))).await?;
            let current = history["currentIndex"].as_u64().unwrap_or_default();
            let entry = &history["entries"][current as usize];
            let id = entry["id"].as_i64().context("The tab has no page")?;
            Ok((id, entry["url"].as_str().unwrap_or_default().to_owned()))
        })
    }

    /// Delete what sites stored here and in the other tabs of the storage.
    pub fn clear(&self, cx: &mut App) -> Work {
        clear(&self.tab().store, cx)
    }

    /// Allow or block something for a site, or leave it to the next question.
    pub fn set_right(&self, origin: &str, right: Right, decision: Option<bool>) {
        self.page.set_right(origin, right, decision);
    }

    /// The answer comes as news.
    pub fn search(&self, text: &str, how: Search, case: bool) -> Result<()> {
        let heard = self.tab().reporter.hits();
        self.finder.search(&*self.page, text, how, case, heard)
    }

    pub fn end_search(&self, keep: bool) -> Result<()> {
        self.finder.stop(&*self.page, keep)
    }

    /// The keys of the find widget, which can be open.
    pub fn offer_find(&self, open: bool) {
        let kept = self.kept.get();
        self.kept.set(Kept {
            finds: open,
            ..kept
        });
    }

    /// Copy, paste and the like, as the page does it itself.
    pub fn edit(&self, command: &str) -> Result<()> {
        self.page.tell(
            "Input.dispatchKeyEvent",
            json!({"type": "rawKeyDown", "commands": [command]}),
        );
        Ok(())
    }

    pub fn inspect(&self, script: String, measures: Option<bool>) -> Result<Work<String>> {
        Ok(self.page.inspect(script, measures))
    }

    /// Real clicks for a workflow.
    #[cfg(feature = "smoke")]
    #[allow(dead_code)] // The standalone example has no tabs.
    pub fn devtools(&self, method: &'static str, params: Value) -> Work<Value> {
        if params["type"] == "mousePressed" {
            let behind = params["button"] == "middle" || params["modifiers"] == 2;
            self.tab().use_now(behind);
        }
        let place = (self.page.engine.borrow().clone()).zip(self.page.session.borrow().clone());
        Box::pin(async move {
            let (engine, session) = place.context("The page has not loaded yet")?;
            engine.ask(Some(&session), method, params).await
        })
    }

    /// The corner of the page in the window.
    #[cfg(feature = "smoke")]
    #[allow(dead_code)]
    pub fn corner(&self) -> gpui::Point<gpui::Pixels> {
        self.page.corner.get()
    }
}

/// Delete what sites stored. A browser can't do that for all of them while it
/// runs. So it ends, and its tabs load again in an empty one.
pub(in crate::webview) fn clear(store: &Store, cx: &mut App) -> Work {
    let engine = Engine::running(&store.home(), 1.);
    let pages = engine.iter().flat_map(|engine| engine.all());
    let pages = pages.filter(|page| {
        let same =
            |tab: &Tab| store.folder.is_some() || Rc::ptr_eq(&tab.store.private, &store.private);
        page.tab().is_some_and(same)
    });
    let pages: Vec<_> = pages.collect();
    for page in &pages {
        if let Some(tab) = page.tab() {
            tab.store.rights.take();
            tab.give_up();
        }
        page.leave();
    }
    store.rights.take();
    store.private.leave();
    if let Some(engine) = engine.filter(|_| store.folder.is_some()) {
        engine.shut();
    }
    let wiped = wipe(store, cx);
    let pages: Vec<_> = pages.iter().map(Rc::downgrade).collect();
    Box::pin(cx.spawn(async move |cx| {
        let done = wiped.await;
        cx.update(|cx| {
            for page in pages.iter().filter_map(Weak::upgrade) {
                page.again(cx);
            }
        });
        done
    }))
}

/// Empty the folders of a storage that no browser of this window uses.
fn wipe(store: &Store, cx: &App) -> Work {
    let Some(storage) = store.folder.clone() else {
        return Box::pin(async { Ok(()) });
    };
    let done = cx.background_spawn(async move {
        let browser = installed::browser().unwrap_or_default();
        let home = program::home_of(&browser, &storage);
        for folder in program::folders(&home).filter(|folder| folder.exists()) {
            let lock = program::Lock::take(&folder)?;
            let lock = lock.context("Another window of Code GPUI still uses it")?;
            for entry in std::fs::read_dir(&lock.folder)?.flatten() {
                let path = entry.path();
                if entry.file_type()?.is_dir() {
                    std::fs::remove_dir_all(path)?;
                } else if path.file_name() != Some(program::LOCK.as_ref()) {
                    std::fs::remove_file(path)?;
                }
            }
        }
        Ok(())
    });
    Box::pin(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    fn tab() -> (Tab, async_channel::Receiver<()>) {
        let (reporter, woken) = Reporter::new();
        let store = Store::new(None);
        let trust = Rc::default();
        (Tab::new(None, store, trust, reporter), woken)
    }

    #[test]
    fn a_load_has_one_beginning_and_one_end() {
        let (tab, _woken) = tab();
        let phase = || tab.reporter.take().0;
        tab.begin("http://a.test/");
        assert_eq!(phase().phase, Some(Phase::Loading("http://a.test/".into())));
        // The browser says it twice.
        tab.begin("http://a.test/");
        assert_eq!(phase().phase, None);
        // The site leads on.
        tab.begin("http://a.test/b");
        assert_eq!(
            phase().phase,
            Some(Phase::Loading("http://a.test/b".into()))
        );
        tab.load.borrow_mut().came = true;
        tab.finish();
        let news = phase();
        assert_eq!((news.phase, news.loads), (Some(Phase::Done), 1));
        tab.finish();
        assert_eq!(phase().loads, 0);
        // The same page again, and nothing comes of it.
        tab.begin("http://a.test/b");
        tab.finish();
        let news = phase();
        assert_eq!((news.phase, news.loads), (Some(Phase::Done), 0));
    }

    #[test]
    fn sites_and_devices_have_their_own_size() {
        let (tab, _woken) = tab();
        assert_eq!(tab.sizes((800, 600), 1.5, 1.), None);
        tab.zoom.set(2.);
        let (own, size) = tab.sizes((800, 600), 1.5, 1.).unwrap();
        assert_eq!(
            (own, &size["width"], &size["deviceScaleFactor"]),
            (2., &json!(400.), &json!(3.))
        );
        // The window is as large as the site wants it.
        assert_eq!(tab.sizes((800, 600), 3., 2.), None);
        tab.screen.replace(Some(Screen {
            width: 400,
            height: 800,
            scale: 0.5,
            ratio: Some(3.),
            mobile: true,
        }));
        let (own, size) = tab.sizes((200, 400), 3., 2.).unwrap();
        assert_eq!(own, 0.5);
        assert_eq!(
            (&size["width"], &size["screenHeight"]),
            (&json!(400.), &json!(800.))
        );
        assert_eq!(
            (&size["deviceScaleFactor"], &size["mobile"]),
            (&json!(3.), &json!(true))
        );
    }

    #[test]
    fn sites_get_the_name_of_a_browser_with_a_window() {
        let version = json!({"product": "Chrome/159.0.7.1", "userAgent":
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) HeadlessChrome/159.0.0.0 Safari/537.36"});
        let name = usual_agent(&version, Path::new("/usr/bin/google-chrome-stable"));
        assert!(
            name["userAgent"]
                .as_str()
                .unwrap()
                .contains(" Chrome/159.0.0.0 ")
        );
        let brands = name["userAgentMetadata"]["brands"]
            .as_array()
            .unwrap()
            .clone();
        assert_eq!(
            brands[0],
            json!({"brand": "Google Chrome", "version": "159"})
        );
        assert_eq!(brands[2], json!({"brand": "Chromium", "version": "159"}));
        let plain = usual_agent(&version, Path::new("/usr/bin/chromium"));
        assert_eq!(
            plain["userAgentMetadata"]["brands"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn only_names_of_errors_are_shown() {
        let name = |value: &str| error_name(&json!({"result": {"value": value}}));
        assert_eq!(
            name("ERR_CONNECTION_REFUSED").unwrap(),
            "ERR_CONNECTION_REFUSED"
        );
        for other in ["", "undefined", "ERR_<b>", "HTTP ERROR 500"] {
            assert_eq!(name(other), None, "{other}");
        }
    }

    #[test]
    fn a_page_opens_others_only_after_a_click() {
        let (tab, _woken) = tab();
        assert_eq!(tab.last_use(), None);
        tab.use_now(true);
        assert_eq!(tab.last_use(), Some(true));
        assert!(!tab.has_frame("a"));
        assert!(same_page("https://a.test/b#c", "https://a.test/b"));
        assert!(!same_page("https://a.test/b", "https://a.test/c") && !same_page("", ""));
    }
}
