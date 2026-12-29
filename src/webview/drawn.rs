//! Pages for systems without a web view that a window of the app can hold. A
//! browser that is installed draws them without a window of its own. It sends
//! pictures, and gets the keys and the mouse from here.
use super::{
    keys::{Kept, watch},
    panel::Parts,
    *,
};
use engine::{Answer, Engine};
use gpui::{ClipboardEntry, ClipboardItem, Entity, WeakEntity, prelude::*};
use http::{Request, Response};
use image::{Frame, ImageFormat};
use ring::rand::{SystemRandom, generate};
use serde_json::json;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeSet,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};
use surface::Surface;

#[path = "drawn/downloads.rs"]
mod downloads;
#[path = "drawn/engine.rs"]
mod engine;
#[path = "drawn/installed.rs"]
mod installed;
#[path = "drawn/keys.rs"]
mod keys;
#[path = "drawn/program.rs"]
mod program;
#[path = "drawn/surface.rs"]
mod surface;
#[allow(dead_code)] // The standalone example has no tabs.
#[path = "drawn/tab.rs"]
mod tab;
pub(super) use tab::{Browser, Store, clear};

/// Where files are that fill the page, such as documents. The browser runs no
/// scripts there, also not those of a PDF file, which could go on for ever.
const PAPER: &str = "https://vscode-paper.local";

#[cfg(all(native_pages, feature = "smoke"))]
thread_local! {
    /// A workflow can try drawn pages here, too.
    pub static INSTEAD: Cell<bool> = const { Cell::new(false) };
}

/// Whether pages are drawn ones, even if the system has a web view.
pub(super) fn instead() -> bool {
    #[cfg(native_pages)]
    return INSTEAD.get() || std::env::var_os("CODE_GPUI_DRAWN_PAGES").is_some();
    #[cfg(not(native_pages))]
    true
}

/// For workflows: as if no browser was installed.
#[cfg(feature = "smoke")]
#[allow(unused_imports)]
pub use installed::HIDDEN;

/// How many pages there are, and how many browsers draw them.
#[cfg(feature = "smoke")]
#[allow(dead_code)]
pub fn alive() -> (usize, usize) {
    engine::alive()
}

const MISSING: &str = "Pages need Chromium, Google Chrome, Microsoft Edge or Brave. Install one of \
    them, or name another browser made of Chromium in CODE_GPUI_BROWSER.";
/// A browser that ends again so soon would do so every time.
const TOO_SOON: Duration = Duration::from_secs(20);

/// What pages get when they paste, and where it goes when they copy.
#[derive(Clone, Copy)]
pub struct PageClipboard {
    pub put: fn(ClipboardItem, &mut App),
    pub get: fn(&App) -> Option<ClipboardItem>,
}

impl gpui::Global for PageClipboard {}

fn clipboard_text(cx: &App) -> Option<ClipboardItem> {
    match cx.try_global::<PageClipboard>() {
        Some(clipboard) => (clipboard.get)(cx),
        None => cx.read_from_clipboard(),
    }
}

fn copy(item: ClipboardItem, cx: &mut App) {
    match cx.try_global::<PageClipboard>().copied() {
        Some(clipboard) => (clipboard.put)(item, cx),
        None => cx.write_to_clipboard(item),
    }
}

/// A page, as the rest of the app sees it.
pub struct View {
    page: Rc<Page>,
    surface: Entity<Surface>,
    kept: Rc<Cell<Kept>>,
    _ways: Vec<Rc<ports::ways::Way>>,
}

/// What a page is for.
enum Role {
    /// It belongs to an extension or to the app itself.
    Extension(Parts),
    /// It is any page of the web.
    Tab(Box<tab::Tab>),
}

struct Page {
    role: Role,
    /// Comes before everything that the page itself says. Its frames don't
    /// know it.
    word: String,
    /// How many dots of the screen one pixel of the window has.
    scale: Cell<f32>,
    /// How much larger than its display asks for the window draws.
    window: Cell<f64>,
    /// How large the page is compared to its place, and where that is.
    zoom: Cell<f64>,
    corner: Cell<gpui::Point<gpui::Pixels>>,
    /// The page is a document, which has a size of its own.
    paper: Cell<bool>,
    engine: RefCell<Option<Rc<Engine>>>,
    /// The connection to this page. Until it is there, everything waits.
    session: RefCell<Option<String>>,
    /// Those to its frames from other sites.
    frames: RefCell<BTreeSet<String>>,
    /// What the page keeps, such as cookies, is in a context of its own. Tabs
    /// can share one.
    context: RefCell<Option<String>>,
    target: RefCell<String>,
    /// Where the page is now, and where the workbench has sent it.
    address: RefCell<String>,
    wanted: RefCell<Option<String>>,
    waiting: RefCell<Vec<(&'static str, Value, Option<Answer>)>>,
    /// The developer tools of others.
    lines: RefCell<Vec<Weak<tools::Line>>>,
    surface: WeakEntity<Surface>,
    begun: Cell<Option<Instant>>,
    ended: Cell<bool>,
    restarts: async_channel::Sender<()>,
    shown: Cell<bool>,
    focused: Cell<bool>,
    size: Cell<(u32, u32)>,
    /// The size that the browser knows, and whether the page has another one.
    told: Cell<Option<((u32, u32), bool)>>,
    /// Where the right button went down last.
    pressed: Cell<Option<(Instant, gpui::Point<gpui::Pixels>)>>,
    arrived: Cell<u64>,
    drawn: Cell<u64>,
}

impl Drop for Page {
    fn drop(&mut self) {
        self.leave();
    }
}

/// Where a page keeps what it stores.
enum Place {
    /// In a context of its own, perhaps without any network.
    Own { offline: bool },
    /// Together with other pages of an extension.
    Pages(Store),
    /// Together with other tabs.
    Shared(Store),
}

/// The names of a new page: its context, itself, and the connection to it.
struct Made {
    context: Option<String>,
    is_own: bool,
    target: String,
    session: String,
    /// The name that sites get.
    agent: Option<Value>,
}

impl Made {
    fn end(self, engine: &Engine) {
        match self.context.filter(|_| self.is_own) {
            Some(context) => {
                let context = json!({"browserContextId": context});
                engine.call(None, "Target.disposeBrowserContext", context, None);
            }
            None => engine.close(&self.target),
        }
    }
}

async fn make(engine: &Rc<Engine>, place: Place, (width, height): (u32, u32)) -> Result<Made> {
    let is_own = matches!(place, Place::Own { .. });
    let (context, agent) = match place {
        Place::Own { offline } => {
            let mut wish = json!({"disposeOnDetach": true});
            if offline {
                // Nobody listens there, so nothing gets out.
                wish["proxyServer"] = "127.0.0.1:1".into();
                wish["proxyBypassList"] = "<-loopback>".into();
            }
            let made = (engine.ask(None, "Target.createBrowserContext", wish)).await?;
            let context = made["browserContextId"].as_str();
            (Some(context.unwrap_or_default().to_owned()), None)
        }
        Place::Pages(store) => (store.context(engine).await?, None),
        Place::Shared(store) => {
            let version = engine.ask(None, "Browser.getVersion", json!({})).await?;
            let agent = tab::usual_agent(&version, &engine.browser);
            (store.context(engine).await?, Some(agent))
        }
    };
    let mut wish = json!({"width": width, "height": height});
    if let Some(context) = &context {
        wish["browserContextId"] = context.as_str().into();
    }
    let (target, session) = engine.open(wish).await?;
    Ok(Made {
        context,
        is_own,
        target,
        session,
        agent,
    })
}

/// The picture in a message, as GPUI wants it.
fn picture(data: &str) -> Option<Arc<gpui::RenderImage>> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let bytes = STANDARD.decode(data).ok()?;
    let image = image::load_from_memory_with_format(&bytes, ImageFormat::Png).ok()?;
    let mut pixels = image.into_rgba8();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    Some(Arc::new(gpui::RenderImage::new([Frame::new(pixels)])))
}

/// The address that the browser gets for a page of the app.
fn for_browser(url: &str) -> String {
    match url.strip_prefix(panel::PAGE_ORIGIN) {
        Some(file) if !file.starts_with("/.gpui-webview/") => format!("{PAPER}{file}"),
        _ => url.to_owned(),
    }
}

/// The address that the app has for a page of the browser.
fn for_app(url: &str) -> String {
    match url.strip_prefix(PAPER) {
        Some(file) if file.starts_with('/') => format!("{}{file}", panel::PAGE_ORIGIN),
        _ => url.to_owned(),
    }
}

/// The request of a page, with the address that the app has for its files.
fn request(asked: &Value) -> Option<Request<Vec<u8>>> {
    let url = for_app(asked["url"].as_str()?);
    let rest = url.strip_prefix(panel::PAGE_ORIGIN)?;
    if !rest.starts_with('/') {
        return None;
    }
    let mut request = Request::builder()
        .method(asked["method"].as_str()?)
        .uri(format!("{}{rest}", panel::RESOURCE_ORIGIN));
    if let Some(headers) = asked["headers"].as_object() {
        let range = |(name, _): &(&String, &Value)| name.eq_ignore_ascii_case("range");
        if let Some(range) = headers
            .iter()
            .find(range)
            .and_then(|(_, range)| range.as_str())
        {
            request = request.header("Range", range);
        }
    }
    request.body(Vec::new()).ok()
}

/// What the browser gets in place of an answer from the network.
fn response(id: &Value, response: &Response<Vec<u8>>) -> Value {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let headers = response.headers().iter().map(|(name, value)| {
        let value = String::from_utf8_lossy(value.as_bytes());
        json!({"name": name.as_str(), "value": value})
    });
    json!({"requestId": id, "responseCode": response.status().as_u16(),
        "responseHeaders": headers.collect::<Vec<_>>(), "body": STANDARD.encode(response.body())})
}

impl Page {
    fn is_target(&self, id: &str) -> bool {
        *self.target.borrow() == id
    }

    fn is_beside(&self, context: &str) -> bool {
        self.context.borrow().as_deref() == Some(context)
    }

    /// Whether this is the connection to the page itself.
    fn has_session(&self, session: &str) -> bool {
        self.session.borrow().as_deref() == Some(session)
    }

    fn context(&self) -> Option<String> {
        self.context.borrow().clone()
    }

    /// The page would like to have another window for this address. Tabs say
    /// themselves why they want one.
    fn opened(&self, url: &str) {
        if let Role::Extension(parts) = &self.role
            && !url.is_empty()
        {
            (parts.opens)(url.to_owned());
        }
    }

    fn lines(&self) -> impl Iterator<Item = Rc<tools::Line>> + use<> {
        let lines = self.lines.borrow().clone();
        lines.into_iter().filter_map(|line| line.upgrade())
    }

    fn tools(&self, said: tools::Said) -> tools::Tools {
        let tools = tools::Tools::new(said);
        self.lines.borrow_mut().push(Rc::downgrade(tools.line()));
        let engine = self.engine.borrow().clone();
        if let Some(engine) = engine.filter(|_| self.session.borrow().is_some()) {
            let route = engine as Rc<dyn tools::Route>;
            tools.line().begin(&route, &self.target.borrow());
        }
        tools
    }

    /// Close the page in its browser, and forget it.
    fn leave(&self) {
        let session = self.session.take();
        let (frames, context) = (self.frames.take(), self.context.take());
        let target = self.target.take();
        self.told.take();
        self.lines
            .borrow_mut()
            .retain(|line| line.strong_count() > 0);
        for line in self.lines().filter(|line| line.has_begun()) {
            line.end();
        }
        let Some(engine) = self.engine.take() else {
            return;
        };
        for session in session.iter().chain(&frames) {
            engine.detach(session);
        }
        if let Some(session) = session {
            let made = Made {
                context,
                is_own: matches!(&self.role, Role::Extension(parts) if parts.storage.is_none()),
                target,
                session,
                agent: None,
            };
            made.end(&engine);
        }
    }

    /// Ask the browser for something. It hears it when the page is there.
    fn call(&self, method: &'static str, params: Value, then: Option<Answer>) {
        match (&*self.engine.borrow(), &*self.session.borrow()) {
            (Some(engine), Some(session)) => engine.call(Some(session), method, params, then),
            _ => self.waiting.borrow_mut().push((method, params, then)),
        }
    }

    fn tell(&self, method: &'static str, params: Value) {
        self.call(method, params, None);
    }

    /// Tell it to the page and to all of its frames.
    fn tell_all(&self, method: &str, params: &Value) {
        let session = self.session.borrow();
        for session in session.iter().chain(&*self.frames.borrow()) {
            self.tell_in(session, method, params.clone());
        }
    }

    /// The same for one of its frames.
    fn tell_in(&self, session: &str, method: &str, params: Value) {
        if let Some(engine) = &*self.engine.borrow() {
            engine.call(Some(session), method, params, None);
        }
    }

    fn start(self: &Rc<Self>, cx: &mut App) -> Result<()> {
        let (home, place) = match &self.role {
            Role::Extension(parts) => {
                let offline = parts.offline;
                let place = match &parts.storage {
                    Some(storage) => Place::Pages(storage.drawn()),
                    None => Place::Own { offline },
                };
                (program::Home::Pages, place)
            }
            Role::Tab(tab) => (tab.store.home(), Place::Shared(tab.store.clone())),
        };
        self.leave();
        let engine = Engine::of(&home, self.scale.get(), cx)?;
        self.engine.replace(Some(engine.clone()));
        self.begun.set(Some(Instant::now()));
        self.ended.set(false);
        let page = Rc::downgrade(self);
        let size = self.size.get();
        cx.spawn(async move |cx| {
            let made = make(&engine, place, size).await;
            cx.update(|cx| {
                let current = |page: &Rc<Self>| {
                    let now = page.engine.borrow();
                    (now.as_ref()).is_some_and(|now| Rc::ptr_eq(now, &engine))
                };
                match (page.upgrade().filter(current), made) {
                    (Some(page), Ok(made)) => page.set_up(made),
                    (Some(page), Err(error)) => page.fail(error.to_string(), cx),
                    // Nobody waits for it anymore.
                    (None, Ok(made)) => made.end(&engine),
                    (None, Err(_)) => {}
                }
            });
        })
        .detach();
        Ok(())
    }

    fn set_up(self: &Rc<Self>, made: Made) {
        let Some(engine) = self.engine.borrow().clone() else {
            return;
        };
        let session = made.session;
        engine.attach(session.clone(), self);
        self.context.replace(made.context);
        self.target.replace(made.target);
        let waiting = self.waiting.take();
        self.session.replace(Some(session.clone()));
        let route = engine.clone() as Rc<dyn tools::Route>;
        for line in self.lines() {
            line.begin(&route, &self.target.borrow());
        }
        if let Role::Tab(tab) = &self.role {
            tab.renew(made.agent);
        }
        self.equip(&session, false);
        self.tell("Input.setInterceptDrags", json!({"enabled": true}));
        match &self.role {
            Role::Extension(parts) => self.set_up_extension(&engine, parts),
            Role::Tab(tab) => self.set_up_tab(&engine, tab),
        }
        self.tell_size();
        if self.shown.get() {
            self.tell("Page.startScreencast", json!({"format": "png"}));
        }
        for (method, params, then) in waiting {
            self.call(method, params, then);
        }
        let wanted = self.wanted.borrow().clone();
        if let Some(url) = wanted {
            self.tell("Page.navigate", json!({"url": url}));
        }
    }

    fn set_up_extension(&self, engine: &Engine, parts: &Parts) {
        let context = json!({"browserContextId": self.context()});
        // All rights that are not in this list are refused, and nobody asks.
        // The clipboard is the one of the app, as `speak.js` leads there.
        let mut rights = context.clone();
        rights["permissions"] = match parts.offline {
            true => json!([]),
            false => json!(["clipboardReadWrite", "clipboardSanitizedWrite"]),
        };
        engine.call(None, "Browser.grantPermissions", rights, None);
        let mut downloads = context;
        downloads["behavior"] = "deny".into();
        engine.call(None, "Browser.setDownloadBehavior", downloads, None);
        let color = json!({"color": {"r": 31, "g": 31, "b": 31, "a": 1}});
        self.tell("Emulation.setDefaultBackgroundColorOverride", color);
    }

    /// Each connection hears only of its own part: the page with the frames of
    /// its site, or a frame from another one. Such a frame can be there for a
    /// while already.
    fn equip(&self, session: &str, late: bool) {
        let tell = |method: &str, params: Value| self.tell_in(session, method, params);
        tell("Page.enable", json!({}));
        tell("Runtime.enable", json!({}));
        let own = json!({"name": "gpuiTell", "executionContextName": "code-gpui"});
        tell("Runtime.addBinding", own);
        let word = Value::from(&*self.word);
        let hears = "(key, came, prevented) => \
            gpuiTell(JSON.stringify({ type: \"key\", key, came, prevented }))";
        // A list of ours that is open uses keys, too.
        let page = format!("{}{}", watch(hears), include_str!("drawn/page.js"));
        let (scripts, beside, patterns) = match &self.role {
            Role::Extension(parts) => {
                tell("Runtime.addBinding", json!({"name": "gpuiSay"}));
                let speak = include_str!("drawn/speak.js").trim_end();
                let speak = format!("{speak}({word}, {});", parts.enable_scripts);
                if !parts.enable_scripts {
                    let off = json!({"value": true});
                    tell("Emulation.setScriptExecutionDisabled", off);
                }
                let scripts: Vec<_> = [speak].into_iter().chain(parts.scripts.clone()).collect();
                let patterns = json!([{"urlPattern": format!("{}/*", panel::PAGE_ORIGIN)},
                    {"urlPattern": format!("{PAPER}/*")},
                    {"urlPattern": "*", "resourceType": "Document"}]);
                (scripts, page, json!({"patterns": patterns}))
            }
            Role::Tab(tab) => {
                tell("Runtime.addBinding", json!({"name": "gpuiAsk"}));
                let site = include_str!("site.js").trim_end();
                if let Some(agent) = tab.agent() {
                    tell("Emulation.setUserAgentOverride", agent);
                }
                let patterns = json!([{"urlPattern": "file://*"},
                    {"urlPattern": "*", "resourceType": "Document"}]);
                (
                    vec![format!("{site}({word});")],
                    format!("{page}{}", include_str!("drawn/tab.js")),
                    json!({"patterns": patterns, "handleAuthRequests": true}),
                )
            }
        };
        const FIRST: &str = "Page.addScriptToEvaluateOnNewDocument";
        for script in scripts {
            tell(FIRST, json!({"source": script, "runImmediately": late}));
        }
        let beside = json!({"source": beside, "worldName": "code-gpui", "runImmediately": late});
        tell(FIRST, beside);
        tell("Fetch.enable", patterns);
        let on = json!({"enabled": true});
        tell("Page.setInterceptFileChooserDialog", on);
        let frames = json!({"autoAttach": true, "waitForDebuggerOnStart": false, "flatten": true,
            "filter": [{"type": "iframe"}]});
        tell("Target.setAutoAttach", frames);
    }

    /// A frame from another site has come, or has gone.
    fn adopt(self: &Rc<Self>, session: &str) {
        if let Some(engine) = self.engine.borrow().clone() {
            engine.attach(session.to_owned(), self);
            self.frames.borrow_mut().insert(session.to_owned());
            self.equip(session, true);
        }
    }

    fn abandon(&self, session: &str) {
        if self.frames.borrow_mut().remove(session)
            && let Some(engine) = &*self.engine.borrow()
        {
            engine.detach(session);
        }
    }

    fn load(&self, url: &str) {
        let url = match &self.role {
            Role::Extension(_) => for_browser(url),
            Role::Tab(_) => url.to_owned(),
        };
        self.wanted.replace(Some(url.clone()));
        if self.session.borrow().is_some() {
            self.tell("Page.navigate", json!({"url": url}));
        } else if self.ended.get() {
            let _ = self.restarts.try_send(());
        }
    }

    fn run(&self, script: &str, heard: impl Fn(String) + 'static) {
        self.call(
            "Runtime.evaluate",
            json!({"expression": script, "returnByValue": true}),
            Some(result(heard)),
        );
    }

    fn resize(&self, size: (u32, u32)) {
        if self.size.replace(size) != size {
            self.tell_size();
        }
    }

    /// How much larger a pixel of the window is than one of the browser. That
    /// changes when the window moves to another screen.
    fn ratio(&self) -> f64 {
        let engine = self.engine.borrow();
        let own = engine
            .as_ref()
            .map_or(self.scale.get(), |engine| engine.scale);
        f64::from(self.scale.get()) / f64::from(own)
    }

    /// The window draws everything larger or smaller now.
    fn rescale(&self, scale: f32, window: f64) {
        let before = (self.scale.replace(scale), self.window.replace(window));
        if before != (scale, window) {
            self.tell_size();
        }
    }

    fn tell_size(&self) {
        const METHOD: &str = "Emulation.setDeviceMetricsOverride";
        if self.session.borrow().is_none() {
            return;
        }
        let (size, scale) = (self.size.get(), f64::from(self.scale.get()));
        let other = match &self.role {
            // Documents have a size of their own, and can't take another one.
            Role::Tab(tab) if !self.paper.get() => tab.sizes(size, scale, self.window.get()),
            _ => None,
        };
        let ratio = self.ratio();
        let part = |side: u32| (f64::from(side) * ratio).round().max(1.);
        let shown = (part(size.0) as u32, part(size.1) as u32);
        let is_plain = other.is_none() && ratio == 1.;
        // First the size of the picture. Zero is the scale that the browser
        // has already.
        if is_plain || self.told.get() != Some((shown, true)) {
            let (width, height) = shown;
            let wish = json!({"width": width, "height": height, "deviceScaleFactor": 0,
                "mobile": false});
            self.tell(METHOD, wish);
        }
        self.told.set(Some((shown, !is_plain)));
        let (zoom, mut wish) = other.unwrap_or_else(|| {
            let (width, height) = size;
            let wish = json!({"width": width, "height": height, "deviceScaleFactor": scale,
                "mobile": false});
            (1., wish)
        });
        self.zoom.set(zoom);
        // And then what the page believes, drawn as large as the picture.
        if !is_plain {
            wish["scale"] = (zoom * ratio).into();
            wish["dontSetVisibleSize"] = true.into();
            self.tell(METHOD, wish);
        }
    }

    /// Nobody needs pictures of a page that is not on the screen.
    fn show(&self, shown: bool) {
        if self.shown.replace(shown) != shown && self.session.borrow().is_some() {
            match shown {
                true => self.tell("Page.startScreencast", json!({"format": "png"})),
                false => self.tell("Page.stopScreencast", json!({})),
            }
        }
    }

    fn focus(&self, has: bool) {
        if self.focused.replace(has) != has {
            self.beside(format!("gpuiFocus({has})"), None);
        }
    }

    /// Run a script beside those of the page: in one of its frames, or in the
    /// page itself.
    fn beside(&self, script: String, then: Option<Answer>) {
        // The same world as that of the script which is there already.
        let world = json!({"frameId": *self.target.borrow(), "worldName": "code-gpui"});
        let (Some(engine), Some(session)) =
            (self.engine.borrow().clone(), self.session.borrow().clone())
        else {
            return;
        };
        let (of, own) = (session.clone(), Rc::downgrade(&engine));
        let made: Answer = Box::new(move |made, _| {
            if let (Ok(made), Some(engine)) = (made, own.upgrade()) {
                let run = json!({"expression": script, "returnByValue": true,
                    "contextId": made["executionContextId"]});
                engine.call(Some(&of), "Runtime.evaluate", run, then);
            }
        });
        engine.call(
            Some(&session),
            "Page.createIsolatedWorld",
            world,
            Some(made),
        );
    }

    fn hear(self: &Rc<Self>, session: &str, method: &str, mut params: Value, cx: &mut App) {
        let whole = self.has_session(session);
        let id = params["frameId"].as_str().unwrap_or_default();
        match method {
            "Page.screencastFrame" => return self.draw(params, cx),
            "Fetch.requestPaused" => match &self.role {
                Role::Extension(parts) => return self.serve(parts, session, &params),
                Role::Tab(tab) => return self.serve_tab(tab, session, &params),
            },
            "Runtime.bindingCalled" => return self.called(session, &params, cx),
            "Target.attachedToTarget" => {
                return self.adopt(params["sessionId"].as_str().unwrap_or_default());
            }
            "Target.detachedFromTarget" => {
                return self.abandon(params["sessionId"].as_str().unwrap_or_default());
            }
            "Page.frameNavigated" if whole && params["frame"]["parentId"].is_null() => {
                if let Role::Extension(_) = &self.role {
                    let url = params["frame"]["url"].as_str().unwrap_or_default();
                    self.address.replace(url.to_owned());
                    let _ = (self.surface).update(cx, |surface, _| surface.set_still(false));
                }
                self.beside(format!("gpuiFocus({}, true)", self.focused.get()), None);
            }
            "Page.navigatedWithinDocument" if self.is_target(id) => {
                let url = params["url"].as_str().unwrap_or_default();
                self.address.replace(url.to_owned());
            }
            "Page.fileChooserOpened" => return self.choose_files(session, &params, cx),
            "Input.dragIntercepted" => {
                let data = params["data"].take();
                let _ = (self.surface).update(cx, |surface, _| surface.drag(data));
                return;
            }
            "Inspector.targetCrashed" if whole => {
                return self.fail("This page has ended. Reload it to try again.".into(), cx);
            }
            _ => {}
        }
        match &self.role {
            Role::Tab(tab) => self.hear_tab(tab, session, method, &params, cx),
            Role::Extension(_) if method == "Page.windowOpen" => {
                self.opened(params["url"].as_str().unwrap_or_default());
            }
            Role::Extension(_) if method == "Page.javascriptDialogOpening" => {
                // Pages of extensions have no such boxes in VS Code either.
                let leaves = params["type"] == "beforeunload";
                let answer = json!({"accept": leaves});
                self.tell_in(session, "Page.handleJavaScriptDialog", answer);
            }
            Role::Extension(_) => {}
        }
    }

    /// One of our scripts calls.
    fn called(self: &Rc<Self>, session: &str, params: &Value, cx: &mut App) {
        let said = params["payload"].as_str().unwrap_or_default();
        let place = &params["executionContextId"];
        match (params["name"].as_str(), &self.role) {
            (Some("gpuiSay"), Role::Extension(parts)) => {
                if let Some(said) = said.strip_prefix(&self.word) {
                    self.said(parts, said, cx);
                }
            }
            (Some("gpuiAsk"), Role::Tab(tab)) => {
                let wish = serde_json::from_str(said).unwrap_or_default();
                self.asked(tab, session, &wish, place, cx);
            }
            (Some("gpuiTell"), role) => {
                let told = serde_json::from_str(said).unwrap_or_default();
                match role {
                    Role::Tab(tab) if self.told_tab(tab, session, &told, cx) => {}
                    _ => self.told(session, &told, place, cx),
                }
            }
            _ => {}
        }
    }

    fn draw(self: &Rc<Self>, mut params: Value, cx: &mut App) {
        let number = self.arrived.get() + 1;
        self.arrived.set(number);
        let Value::String(data) = params["data"].take() else {
            return;
        };
        let picture = cx.background_spawn(async move { picture(&data) });
        let page = Rc::downgrade(self);
        cx.spawn(async move |cx| {
            let picture = picture.await;
            cx.update(|cx| {
                let Some(page) = page.upgrade() else {
                    return;
                };
                if let Some(picture) = picture
                    && page.drawn.get() < number
                {
                    page.drawn.set(number);
                    let _ = (page.surface).update(cx, |surface, cx| surface.show(picture, cx));
                }
                // The next one comes only now, so there are never too many.
                page.tell(
                    "Page.screencastFrameAck",
                    json!({"sessionId": params["sessionId"]}),
                );
            });
        })
        .detach();
    }

    /// The files of a page come from the app, and its other documents too, if
    /// they may be shown.
    fn serve(&self, parts: &Parts, session: &str, params: &Value) {
        let (id, asked) = (&params["requestId"], &params["request"]);
        let url = for_app(asked["url"].as_str().unwrap_or_default());
        let whole = params["frameId"]
            .as_str()
            .is_some_and(|id| self.is_target(id));
        if whole && params["resourceType"] == "Document" && !(parts.goes)(url) {
            // Without a content, the page stays as it is.
            let stay = json!({"requestId": id, "responseCode": 204});
            return self.tell_in(session, "Fetch.fulfillRequest", stay);
        }
        let Some(request) = request(asked) else {
            let go = json!({"requestId": id});
            return self.tell_in(session, "Fetch.continueRequest", go);
        };
        let engine = self.engine.borrow();
        let Some(engine) = &*engine else {
            return;
        };
        let (wire, session, id) = (engine.wire.clone(), session.to_owned(), id.clone());
        let respond = move |answer: Response<Vec<u8>>| {
            wire.send(
                Some(&session),
                "Fetch.fulfillRequest",
                response(&id, &answer),
            );
        };
        (parts.serve)(request, Box::new(respond));
    }

    /// What the scripts of the page say.
    fn said(self: &Rc<Self>, parts: &Parts, said: &str, cx: &mut App) {
        if let Some(body) = said.strip_prefix("ipc:") {
            let from = self.address.borrow().clone();
            (parts.hear)(&from, body);
        } else if let Some(text) = said.strip_prefix("copy:") {
            // Other browsers don't let pages do this behind others, too.
            if self.focused.get() {
                copy(ClipboardItem::new_string(text.to_owned()), cx);
            }
        } else if let Some(image) = said.strip_prefix("image:") {
            use base64::{Engine as _, engine::general_purpose::STANDARD};
            if let Ok(bytes) = STANDARD.decode(image)
                && self.focused.get()
            {
                let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes);
                copy(ClipboardItem::new_image(&image), cx);
            }
        } else if let Some(id) = said
            .strip_prefix("paste:")
            .and_then(|id| id.parse::<u64>().ok())
        {
            let may = self.focused.get() && !parts.offline;
            let text = may.then(|| clipboard_text(cx).and_then(|item| item.text()));
            let text = json!(text.map(Option::unwrap_or_default));
            self.run(&format!("window.__gpuiPasted?.({id}, {text})"), |_| {});
        }
    }

    /// What our own script in the page tells.
    fn told(self: &Rc<Self>, session: &str, told: &Value, frame: &Value, cx: &mut App) {
        match told["type"].as_str() {
            Some("copy") => {
                let text = told["text"].as_str().unwrap_or_default();
                copy(ClipboardItem::new_string(text.to_owned()), cx);
            }
            Some("paste") => {
                let Some(item) = clipboard_text(cx) else {
                    return;
                };
                let image = item.entries().iter().find_map(|entry| match entry {
                    ClipboardEntry::Image(image) if image.format == gpui::ImageFormat::Png => {
                        use base64::{Engine as _, engine::general_purpose::STANDARD};
                        Some(STANDARD.encode(&image.bytes))
                    }
                    _ => None,
                });
                let pasted = json!({"text": item.text(), "image": image});
                // Into the frame that asked for it.
                let paste = json!({"expression": format!("gpuiPaste({pasted})"),
                    "contextId": frame, "userGesture": true});
                self.tell_in(session, "Runtime.evaluate", paste);
            }
            Some(_) => {
                let _ = (self.surface).update(cx, |surface, cx| surface.told(told, cx));
            }
            None => {}
        }
    }

    fn choose_files(self: &Rc<Self>, session: &str, params: &Value, cx: &mut App) {
        let options = gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: params["mode"] == "selectMultiple",
            prompt: None,
        };
        let (field, page) = (params["backendNodeId"].clone(), Rc::downgrade(self));
        let session = session.to_owned();
        let chosen = cx.prompt_for_paths(options);
        cx.spawn(async move |_| {
            if let Ok(Ok(Some(files))) = chosen.await
                && let Some(page) = page.upgrade()
            {
                let files = json!({"files": files, "backendNodeId": field});
                page.tell_in(&session, "DOM.setFileInputFiles", files);
            }
        })
        .detach();
    }

    fn fail(&self, trouble: String, cx: &mut App) {
        if let Role::Tab(tab) = &self.role {
            tab.give_up();
        }
        let _ = (self.surface).update(cx, |surface, cx| surface.fail(trouble, cx));
    }

    /// The page has closed its window.
    fn closed(&self, cx: &mut App) {
        self.leave();
        self.ended.set(true);
        match self.reporter() {
            Some(reporter) => reporter.ask(Ask::Close),
            None => self.fail("This page has closed itself.".into(), cx),
        }
    }

    /// The browser has ended. The page begins again in another one, if there
    /// was no `trouble` to start it.
    fn end(self: &Rc<Self>, trouble: Option<&str>, cx: &mut App) {
        self.engine.take();
        self.leave();
        self.ended.set(true);
        let long = (self.begun.get()).is_none_or(|begun| begun.elapsed() > TOO_SOON);
        match trouble {
            Some(trouble) => self.fail(trouble.to_owned(), cx),
            None if long => self.again(cx),
            None => self.fail("The browser that draws this page has ended.".into(), cx),
        }
    }

    fn again(self: &Rc<Self>, cx: &mut App) {
        if let Role::Tab(_) = &self.role {
            // The page that was there last, and not the first one.
            let last = self.address.borrow().clone();
            self.wanted
                .replace(Some(last).filter(|url| !url.is_empty()));
        }
        if let Err(error) = self.start(cx) {
            self.fail(error.to_string(), cx);
        }
    }
}

/// The value of a script, as JSON.
fn result(heard: impl Fn(String) + 'static) -> Answer {
    Box::new(move |answer, _| {
        let value = answer.map(|mut answer| answer["result"]["value"].take());
        heard(value.unwrap_or_default().to_string());
    })
}

type Keys = Rc<Cell<Kept>>;

/// A page and its place in the window. It has no browser yet.
fn create(role: Role, window: &Window, cx: &mut App) -> Result<(Rc<Page>, Entity<Surface>, Keys)> {
    let word = generate::<[u8; 16]>(&SystemRandom::new())
        .map_err(|_| anyhow::anyhow!("The system has no random numbers"))?;
    let word = format!("w{:032x}", u128::from_be_bytes(word.expose()));
    let (restarts, wishes) = async_channel::bounded(1);
    let kept = Keys::new(Cell::new(Kept {
        still: true,
        ..Default::default()
    }));
    let mut made = None;
    let surface = cx.new(|cx| {
        let page = Rc::new(Page {
            role,
            word,
            scale: Cell::new(window.scale_factor()),
            window: Cell::new(zoom(window)),
            zoom: Cell::new(1.),
            corner: Cell::default(),
            paper: Cell::default(),
            engine: RefCell::default(),
            session: RefCell::default(),
            frames: RefCell::default(),
            context: RefCell::default(),
            target: RefCell::default(),
            address: RefCell::default(),
            wanted: RefCell::default(),
            waiting: RefCell::default(),
            lines: RefCell::default(),
            surface: cx.weak_entity(),
            begun: Cell::default(),
            ended: Cell::new(false),
            restarts,
            shown: Cell::new(false),
            focused: Cell::new(false),
            size: Cell::new((800, 600)),
            told: Cell::default(),
            pressed: Cell::default(),
            arrived: Cell::new(0),
            drawn: Cell::new(0),
        });
        let surface = Surface::new(&page, kept.clone(), cx);
        made = Some(page);
        surface
    });
    let page = made.expect("the page was made with its surface");
    let target = Rc::downgrade(&page);
    cx.spawn(async move |cx| {
        while wishes.recv().await.is_ok() {
            let Some(page) = target.upgrade() else {
                break;
            };
            cx.update(|cx| {
                if page.ended.get() {
                    page.again(cx);
                }
            });
        }
    })
    .detach();
    Ok((page, surface, kept))
}

impl View {
    pub(in crate::webview) fn new(
        parts: Parts,
        ports: &ports::Ports,
        window: &Window,
        cx: &mut App,
    ) -> Result<Self> {
        let (page, surface, kept) = create(Role::Extension(parts), window, cx)?;
        page.again(cx);
        Ok(Self {
            page,
            surface,
            kept,
            _ways: ports::ways::open(ports),
        })
    }

    pub fn load_url(&self, url: &str) {
        self.page.load(url);
    }

    pub fn tools(&self, said: tools::Said) -> tools::Tools {
        self.page.tools(said)
    }

    pub fn run(&self, script: &str, heard: impl Fn(String) + 'static) {
        self.page.run(script, heard);
    }

    /// The page can't see or change what this script does.
    pub fn beside(&self, script: &str, heard: impl Fn(String) + 'static) {
        self.page.beside(script.to_owned(), Some(result(heard)));
    }

    /// Cut, copy or paste, as with the keys for that.
    pub fn edit(&self, command: &'static str) {
        self.page.tell(
            "Input.dispatchKeyEvent",
            json!({"type": "rawKeyDown", "commands": [command]}),
        );
    }

    pub fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.surface.read(cx).focus.clone()
    }

    pub fn element(&self) -> AnyElement {
        self.surface.clone().into_any_element()
    }

    pub fn visible(&self) -> bool {
        self.page.shown.get()
    }

    /// Change which keys the page leaves to the workbench.
    pub(in crate::webview) fn keeps(&self, change: impl FnOnce(&mut Kept)) {
        let mut kept = self.kept.get();
        change(&mut kept);
        self.kept.set(kept);
    }

    /// Save what the page looks like.
    #[cfg(feature = "smoke")]
    #[allow(dead_code)]
    pub fn save(&self, path: PathBuf, done: impl FnOnce() + 'static) {
        let then: Answer = Box::new(move |answer, _| {
            use base64::{Engine as _, engine::general_purpose::STANDARD};
            let data = answer.unwrap_or_else(|error| {
                eprintln!("There is no picture of the page: {error}");
                Value::Null
            });
            let bytes = STANDARD.decode(data["data"].as_str().unwrap_or_default());
            if let Err(error) = std::fs::write(path, bytes.unwrap_or_default()) {
                eprintln!("Cannot save the picture of a page: {error}");
            }
            done();
        });
        self.page
            .call("Page.captureScreenshot", json!({}), Some(then));
    }

    /// Write as an input method does it: each step replaces the last one.
    #[cfg(feature = "smoke")]
    #[allow(dead_code)]
    pub fn compose(&self, steps: &[&str], end: &str, window: &mut Window, cx: &mut App) {
        use gpui::EntityInputHandler as _;
        self.surface.update(cx, |surface, cx| {
            for step in steps {
                surface.replace_and_mark_text_in_range(None, step, None, window, cx);
            }
            surface.replace_text_in_range(None, end, window, cx);
        });
    }

    /// The cursor above the page, and why there is no page.
    #[cfg(feature = "smoke")]
    #[allow(dead_code)]
    pub fn looks(&self, cx: &App) -> (gpui::CursorStyle, Option<String>) {
        self.surface.read(cx).looks()
    }

    /// Stop the browser, as if it had ended by itself.
    #[cfg(feature = "smoke")]
    #[allow(dead_code)]
    pub fn crash(&self) {
        if let Some(engine) = &*self.page.engine.borrow() {
            engine.call(None, "Browser.crash", json!({}), None);
        }
    }

    /// Any call to the browser, for workflows. The answer is JSON.
    #[cfg(feature = "smoke")]
    pub fn devtools(&self, method: &str, params: &Value) -> async_channel::Receiver<String> {
        let (tx, rx) = async_channel::bounded(1);
        let then: Answer = Box::new(move |answer, _| {
            let _ = tx.try_send(answer.map_or_else(|error| error, |answer| answer.to_string()));
        });
        let method = method.to_owned().leak();
        self.page.call(method, params.clone(), Some(then));
        rx
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    #[test]
    fn documents_have_a_site_of_their_own() {
        let page = format!("{}/.gpui-webview/3", panel::PAGE_ORIGIN);
        assert_eq!(for_browser(&page), page);
        assert_eq!(for_app(&page), page);
        let file = format!("{}/home/me/a.pdf?version=2", panel::PAGE_ORIGIN);
        let there = for_browser(&file);
        assert_eq!(there, format!("{PAPER}/home/me/a.pdf?version=2"));
        assert_eq!(for_app(&there), file);
        for other in [
            "https://example.org/",
            "https://vscode-paper.local.example.org/",
        ] {
            assert_eq!(
                (for_browser(other), for_app(other)),
                (other.into(), other.into())
            );
        }
        let asked = json!({"url": there, "method": "GET", "headers": {"range": "bytes=0-9"}});
        let asked = request(&asked).unwrap();
        assert_eq!(asked.uri().path(), "/home/me/a.pdf");
        assert_eq!(asked.headers()["Range"], "bytes=0-9");
    }
}
