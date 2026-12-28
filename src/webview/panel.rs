#[cfg(windows)]
use super::windows::Child;
use super::*;
#[cfg(target_os = "macos")]
use mac::Child;
use percent_encoding::percent_decode_str;
use std::{
    cell::{Cell, OnceCell, RefCell},
    fs,
    path::Path,
    rc::{Rc, Weak},
    sync::Arc,
};
#[cfg(windows)]
use wry::WebViewBuilderExtWindows;
use wry::{
    NewWindowResponse, WebView, WebViewBuilder,
    http::{Method, Response, Uri},
};

#[allow(dead_code)] // The standalone example has no find widget.
#[path = "find.rs"]
mod find;
pub(in crate::webview) use find::Finder;
pub use find::Search;
#[cfg(all(windows, feature = "smoke"))]
pub use find::WITHOUT_NATIVE_FIND;
#[allow(dead_code)] // The standalone example has no menus.
#[path = "menu.rs"]
mod menu;

const MAX_MESSAGE_BYTES: usize = 64 * 1024 * 1024;
const MAX_BUFFER_BYTES: usize = 32 * 1024 * 1024;
const MAX_BUFFERS: usize = 1024;
const MAX_EVENT_BYTES: usize = 256 * 1024;
/// So much of a file is sent when a page asks for a part of it. Players of
/// sound and video ask again for the rest.
const MAX_PART: u64 = 4 * 1024 * 1024;
// WebView2 navigates and reports IPC from the HTTPS URL. Wry translates
// intercepted requests back to the custom scheme before calling our handler.
const RESOURCE_ORIGIN: &str = "vscode-resource://local";
/// Where a page finds the files of other file systems, as in `webview-uri.mjs`.
const PROVIDED: &str = "/.gpui-fs/";
/// The same for pages of the app itself.
const FAR: &str = "/.gpui-far/";
/// So much of such a file is sent at once. The connection can be slow.
const FAR_PART: u64 = 1024 * 1024;
const FAR_WHOLE: u64 = 256 * 1024 * 1024;
/// What a page may do that must not have forms.
const WITHOUT_FORMS: &str =
    "sandbox allow-same-origin allow-pointer-lock allow-scripts allow-downloads";
const PAGE_ORIGIN: &str = if cfg!(windows) {
    "https://vscode-resource.local"
} else {
    RESOURCE_ORIGIN
};

#[derive(serde::Deserialize)]
struct Envelope {
    url: String,
    message: Value,
    #[serde(default)]
    buffers: Vec<String>,
}

// Code - OSS represents typed arrays as references to a list of shared
// buffers. The workbench carries each backing buffer as base64 on its JSON pipe.
fn valid_buffers(buffers: &[String]) -> bool {
    buffers.len() <= MAX_BUFFERS
        && buffers.iter().map(String::len).sum::<usize>() <= MAX_BUFFER_BYTES
        && buffers.iter().all(|value| {
            let data = value.trim_end_matches('=');
            value.len().is_multiple_of(4)
                && value.len() - data.len() <= 2
                && data
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'))
        })
}

pub struct Panel {
    native: Child,
    browser: Rc<WebView>,
    #[cfg(windows)]
    _profile: async_channel::Sender<()>,
    #[cfg(not(windows))]
    _ways: Vec<Rc<ports::ways::Way>>,
    page: Rc<RefCell<Page>>,
    scripts: bool,
    finder: find::Finder,
    origin: Rc<Cell<gpui::Point<gpui::Pixels>>>,
    /// How large the page was last told to be, compared to the usual size.
    #[cfg(target_os = "macos")]
    zoom: Rc<Cell<f64>>,
    _theme: gpui::Subscription,
}

#[derive(Default)]
struct Page {
    activity: Option<async_channel::Sender<()>>,
    events: Option<async_channel::Sender<PageEvent>>,
    files: Option<async_channel::Sender<FileAsk>>,
    /// The folders elsewhere that this page may ask for, if it doesn't get
    /// what it wants from an extension.
    granted: Option<Vec<String>>,
    without_forms: bool,
    state: Option<gpui::SharedString>,
    roots: Arc<[PathBuf]>,
    revision: u64,
    url: String,
    resource_url: String,
    html: String,
    ready: bool,
    pending: Vec<String>,
    pending_bytes: usize,
    theme: Option<String>,
}

/// An address without what a page can add to it while it stays the same page,
/// such as with `history.replaceState` or `location.hash`.
fn document_of(url: &str) -> &str {
    url.split(['?', '#']).next().unwrap_or(url)
}

/// Whether somebody at this address is one of our pages. A page may give itself
/// any address of its own site, so the messages say which document they are from.
fn is_ours(url: &str) -> bool {
    url.strip_prefix(PAGE_ORIGIN)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']))
}

impl Page {
    fn may_ask(&self, path: &str) -> bool {
        let mut granted = self.granted.iter();
        granted.all(|roots| roots.iter().any(|root| path.starts_with(root)))
    }

    // WKWebView can report the current navigation URL for an earlier page's
    // queued IPC. Match the document that actually posted the worker reply.
    fn message(&self, body: &str) -> Option<Envelope> {
        let envelope = serde_json::from_str::<Envelope>(body).ok()?;
        (envelope.url == self.url && valid_buffers(&envelope.buffers)).then_some(envelope)
    }

    // A page can write anything here, so the host checks where a link leads.
    fn event(&self, payload: &str) -> Option<PageEvent> {
        let (url, json) = payload.split_once('\n')?;
        (url == self.url && json.len() <= MAX_EVENT_BYTES)
            .then(|| serde_json::from_str(json).ok())
            .flatten()
    }

    fn set_state(&mut self, payload: &str) {
        if let Some((url, json)) = payload.split_once('\n')
            && self.url == url
        {
            self.state = (json.len() <= MAX_STATE_BYTES
                && serde_json::from_str::<serde::de::IgnoredAny>(json).is_ok())
            .then(|| json.to_owned().into());
        }
    }
}

fn theme_script(cx: &App) -> Option<String> {
    let data = &cx.try_global::<WebTheme>()?.0;
    let payload = serde_json::to_string(&data.to_string()).ok()?;
    Some(format!("window.__gpuiColorTheme?.(JSON.parse({payload}))"))
}

struct Options {
    access: Access,
    state: Option<gpui::SharedString>,
    /// Gets the addresses that someone follows in an offline page.
    offline: Option<async_channel::Sender<String>>,
    far: Option<Far>,
    mime: Option<&'static str>,
}

impl Panel {
    #[allow(dead_code)] // Convenience API for JSON-only panels.
    pub fn new(
        window: &mut Window,
        cx: &mut App,
        html: &str,
        enable_scripts: bool,
        roots: Vec<PathBuf>,
        on_message: impl Fn(Value) + 'static,
    ) -> Result<Self> {
        Self::new_with_buffers(
            window,
            cx,
            html,
            enable_scripts,
            roots,
            move |message, _| on_message(message),
        )
    }

    /// Grant a validated renderer module access to its own package only
    /// when it is loaded. Other installed renderers remain inaccessible.
    #[allow(dead_code)] // The standalone webview smoke example has no notebook host.
    pub fn allow_module(&self, root: &Path, src: &str) -> Result<()> {
        if let Some(root) = far_root(root, src) {
            let mut page = self.page.borrow_mut();
            let granted = page.granted.get_or_insert_default();
            if !granted.contains(&root) {
                granted.push(root);
            }
            return Ok(());
        }
        let root = module_root(root, src)
            .ok_or_else(|| anyhow::anyhow!("Invalid notebook module or resource origin"))?;
        let mut page = self.page.borrow_mut();
        if !page.roots.contains(&root) {
            let mut roots = page.roots.to_vec();
            roots.push(root);
            page.roots = roots.into();
        }
        Ok(())
    }

    pub fn new_with_buffers(
        window: &mut Window,
        cx: &mut App,
        html: &str,
        enable_scripts: bool,
        roots: Vec<PathBuf>,
        on_message: impl Fn(Value, Vec<String>) + 'static,
    ) -> Result<Self> {
        let access = Access {
            enable_scripts,
            enable_forms: true,
            roots,
            ..Default::default()
        };
        Self::new_with_state(window, cx, html, access, None, on_message)
    }

    #[allow(dead_code)] // Standalone webview example.
    pub fn set_activity_sender(&self, sender: async_channel::Sender<()>) {
        self.page.borrow_mut().activity = Some(sender);
    }

    #[allow(dead_code)] // Standalone webview example.
    pub fn set_event_sender(&self, sender: async_channel::Sender<PageEvent>) {
        self.page.borrow_mut().events = Some(sender);
    }

    #[allow(dead_code)] // Standalone webview example.
    pub fn set_module_sender(&self, sender: async_channel::Sender<FileAsk>) {
        self.page.borrow_mut().granted.get_or_insert_default();
        self.set_file_sender(sender);
    }

    #[allow(dead_code)] // Standalone webview example.
    pub fn set_file_sender(&self, sender: async_channel::Sender<FileAsk>) {
        self.page.borrow_mut().files = Some(sender);
    }

    #[allow(dead_code)] // Only the workbench checkpoints open panels.
    pub fn state(&self) -> Option<gpui::SharedString> {
        self.page.borrow().state.clone()
    }

    pub fn new_with_state(
        window: &mut Window,
        cx: &mut App,
        html: &str,
        access: Access,
        state: Option<gpui::SharedString>,
        on_message: impl Fn(Value, Vec<String>) + 'static,
    ) -> Result<Self> {
        let options = Options {
            access,
            state,
            offline: None,
            far: None,
            mime: None,
        };
        Self::open(window, cx, html, options, on_message)
    }

    /// A page of the workbench for a file that can come from anywhere. It gets
    /// nothing but the files. On Windows the whole browser has no network.
    /// Without scripts, those in a PDF file don't run either.
    #[allow(dead_code)] // The standalone example has no such pages.
    pub fn offline(
        window: &mut Window,
        cx: &mut App,
        html: &str,
        allowed: Offline,
        links: async_channel::Sender<String>,
        on_message: impl Fn(Value) + 'static,
    ) -> Result<Self> {
        let access = Access {
            enable_scripts: allowed.scripts,
            enable_forms: true,
            roots: allowed.roots,
            ..Default::default()
        };
        let options = Options {
            access,
            state: None,
            offline: Some(links),
            far: allowed.far,
            mime: allowed.mime,
        };
        Self::open(window, cx, html, options, move |message, _| {
            on_message(message);
        })
    }

    fn open(
        window: &mut Window,
        cx: &mut App,
        html: &str,
        options: Options,
        on_message: impl Fn(Value, Vec<String>) + 'static,
    ) -> Result<Self> {
        let Options {
            access,
            state,
            offline,
            far,
            mime,
        } = options;
        let Access {
            enable_scripts,
            enable_forms,
            roots,
            ports,
            ..
        } = access;
        let roots: Arc<[PathBuf]> = roots
            .iter()
            .filter_map(|root| root.canonicalize().ok())
            .collect();
        let page = Rc::new(RefCell::new(Page {
            state,
            roots,
            without_forms: enable_scripts && !enable_forms,
            ..Default::default()
        }));
        let weak_browser = Rc::new(OnceCell::<Weak<WebView>>::new());
        let executor = cx.background_executor().clone();
        #[cfg(windows)]
        let (mut context, profile) = windows::profile(cx)?;
        #[cfg(windows)]
        let builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_https_scheme(true)
            .with_browser_accelerator_keys(false)
            .with_focused(false)
            .with_visible(false);
        #[cfg(windows)]
        let builder = if offline.is_some() {
            builder.with_additional_browser_args(windows::OFFLINE)
        } else {
            builder
        };
        #[cfg(windows)]
        let is_offline = offline.is_some();
        // WebKit also asks about the frames of a page, and about links of a PDF
        // file that is the page.
        let frames = cfg!(target_os = "macos") && offline.is_some();
        let followed = offline.clone().filter(|_| frames && !enable_scripts);
        #[cfg(target_os = "macos")]
        let builder = WebViewBuilder::new();
        let mut builder = builder
            .with_incognito(true)
            .with_background_color((31, 31, 31, 255))
            .with_initialization_script(format!(
                "{}\n{}",
                include_str!("theme.js"),
                theme_script(cx).unwrap_or_default()
            ))
            .with_new_window_req_handler(move |url, _| {
                if let Some(links) = &offline {
                    let _ = links.try_send(url);
                }
                NewWindowResponse::Deny
            })
            .with_navigation_handler({
                let page = page.clone();
                move |url| {
                    let stays = page.borrow().url == document_of(&url)
                        || frames && url.starts_with(RESOURCE_ORIGIN);
                    if let Some(links) = followed.as_ref().filter(|_| !stays) {
                        let _ = links.try_send(url);
                    }
                    stays
                }
            })
            .with_asynchronous_custom_protocol("vscode-resource".into(), {
                let page = page.clone();
                move |_, request, responder| {
                    if request.method() != Method::GET {
                        responder.respond(missing());
                    } else if document_of(&request.uri().to_string()) == page.borrow().resource_url
                    {
                        let html = page.borrow().html.as_bytes().to_vec();
                        let mut response = content("text/html; charset=utf-8", html);
                        if page.borrow().without_forms {
                            let policy = wry::http::HeaderValue::from_static(WITHOUT_FORMS);
                            let headers = response.headers_mut();
                            headers.insert("Content-Security-Policy", policy);
                        }
                        responder.respond(response);
                    } else if request.uri().path().starts_with(PROVIDED) {
                        let mime = mime_guess::from_path(request.uri().path());
                        let mime = mime.first_or_octet_stream();
                        let range = range_of(&request);
                        let ask = FileAsk::new(request.uri().to_string(), move |bytes| {
                            let found = bytes.and_then(|b| provided(mime.as_ref(), b, range));
                            responder.respond(found.unwrap_or_else(missing));
                        });
                        let page = page.borrow();
                        if let Some(files) = &page.files
                            && page.may_ask(request.uri().path())
                        {
                            let _ = files.try_send(ask);
                        }
                    } else if let Some(far) = far.clone()
                        && request.uri().path().starts_with(FAR)
                    {
                        let look = async move {
                            let name = &request.uri().path()[FAR.len()..];
                            let found = from_far(name, range_of(&request), &*far);
                            responder.respond(typed(found, mime).unwrap_or_else(missing));
                        };
                        executor.spawn(look).detach();
                    } else {
                        let roots = page.borrow().roots.clone();
                        executor
                            .spawn(async move {
                                let found = resource(request.uri(), range_of(&request), &roots);
                                responder.respond(typed(found, mime).unwrap_or_else(missing));
                            })
                            .detach();
                    }
                }
            });

        let hear = {
            let page = page.clone();
            let browser = weak_browser.clone();
            move |from: &str, body: &str| {
                // Native callbacks can outlive a disposed panel. A new
                // browser for the same extension handle starts at /1.
                let Some(browser) = browser.get().and_then(Weak::upgrade) else {
                    return;
                };
                if !is_ours(from) || body.len() > MAX_MESSAGE_BYTES {
                    return;
                }
                if let Some(url) = body.strip_prefix("activity:") {
                    let page = page.borrow();
                    if url == page.url
                        && let Some(tx) = &page.activity
                    {
                        let _ = tx.try_send(());
                    }
                    return;
                }
                if let Some(payload) = body.strip_prefix("state:") {
                    let mut page = page.borrow_mut();
                    page.set_state(payload);
                    if let Some(tx) = &page.events {
                        let _ = tx.try_send(PageEvent::State);
                    }
                    return;
                }
                if let Some(payload) = body.strip_prefix("page:") {
                    let page = page.borrow();
                    if let Some(event) = page.event(payload)
                        && let Some(tx) = &page.events
                    {
                        let _ = tx.try_send(event);
                    }
                    return;
                }
                // Wry reports the WKWebView's current URL, even if an
                // earlier navigation just finished. Wait for the actual
                // document to echo its revision-specific URL at load.
                if body != page.borrow().url {
                    let message = page.borrow().message(body);
                    if let Some(envelope) = message {
                        on_message(envelope.message, envelope.buffers);
                    }
                    return;
                }
                let pending = {
                    let mut page = page.borrow_mut();
                    page.ready = true;
                    page.pending_bytes = 0;
                    let mut pending = std::mem::take(&mut page.pending);
                    if let Some(theme) = &page.theme {
                        pending.insert(0, theme.clone());
                    }
                    if page.events.is_some() {
                        pending.insert(0, menu::START.into());
                    }
                    pending
                };
                for script in pending {
                    if let Err(error) = browser.evaluate_script(&script) {
                        eprintln!("Webview message failed: {error}");
                    }
                }
            }
        };
        if enable_scripts {
            builder = builder.with_initialization_script(include_str!("bridge.js").replace(
                "/*initial-state*/null",
                &serde_json::to_string(&page.borrow().state)?,
            ));
            #[cfg(not(windows))]
            {
                builder = builder.with_ipc_handler(move |request| {
                    hear(&request.uri().to_string(), request.body());
                });
            }
        } else {
            builder = builder.with_javascript_disabled();
        }
        let browser = builder.build_as_child(window);
        #[cfg(windows)]
        let browser = browser.map_err(|error| anyhow::anyhow!(
            "Cannot start WebView2. Check that the Microsoft Edge WebView2 Runtime is installed. {error}"
        ));
        let browser = Rc::new(browser?);
        #[cfg(windows)]
        {
            if enable_scripts {
                windows::listen(&browser, hear)?;
            }
            windows::guard(&browser, is_offline)?;
            if is_offline {
                windows::simplify(&browser)?;
            }
        }
        #[cfg(windows)]
        ports::attach(&browser, ports)?;
        #[cfg(not(windows))]
        let ways = ports::ways::open(&ports);
        weak_browser.set(Rc::downgrade(&browser)).unwrap();
        let native = Child::new(&browser, window, cx)?;
        // Update already open pages without navigation, including their JS
        // state. Reapply the newest colors after a subsequent HTML replacement.
        let theme_subscription = cx.observe_global::<WebTheme>({
            let browser = Rc::downgrade(&browser);
            let page = page.clone();
            move |cx| {
                if let Some(script) = theme_script(cx)
                    && let Some(browser) = browser.upgrade()
                {
                    page.borrow_mut().theme = Some(script.clone());
                    if page.borrow().ready
                        && let Err(error) = browser.evaluate_script(&script)
                    {
                        eprintln!("Webview theme update failed: {error}");
                    }
                }
            }
        });
        let mut panel = Self {
            _theme: theme_subscription,
            native,
            #[cfg(windows)]
            _profile: profile,
            #[cfg(not(windows))]
            _ways: ways,
            browser,
            page,
            scripts: enable_scripts,
            finder: Default::default(),
            origin: Default::default(),
            #[cfg(target_os = "macos")]
            zoom: Rc::new(Cell::new(1.)),
        };
        panel.set_html(html)?;
        Ok(panel)
    }

    /// Show the page in a window, with what is in it. It tells whether that is
    /// another one.
    #[allow(dead_code)] // The standalone example has one window.
    pub fn enter(&mut self, window: &mut Window, cx: &mut App) -> Result<bool> {
        self.native.enter(&self.browser, window, cx)
    }

    /// The keys of a command don't reach the page.
    #[cfg(target_os = "macos")]
    #[allow(dead_code)]
    pub fn reserve<A: gpui::Action>(&self) {
        self.native.reserve::<A>();
    }

    #[allow(dead_code)] // The standalone example does not request focus.
    pub fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.native.focus_handle(cx)
    }

    pub fn element(&self) -> AnyElement {
        self.placed(self.native.element(false))
    }

    #[cfg(windows)]
    #[allow(dead_code)] // Used by the workbench, not the standalone example.
    pub fn inset_element(&self) -> AnyElement {
        self.native.element(true)
    }

    #[cfg(windows)]
    #[allow(dead_code)]
    pub fn reserve_history(&self) {
        self.native.reserve_history();
    }

    /// Which keys of find the page gives away.
    #[cfg(windows)]
    #[allow(dead_code)]
    pub fn reserve_find(&self, open: bool) {
        self.native.reserve_find(open);
    }

    /// Leave the keys that find text in a PDF file to the workbench.
    #[cfg(windows)]
    #[allow(dead_code)]
    pub fn reserve_pdf_find(&self) {
        self.native.reserve_pdf_find();
    }

    #[cfg(any(target_os = "macos", windows))]
    #[allow(dead_code)]
    pub fn pdf_finder(&self, found: async_channel::Sender<pdf::Found>) -> Result<pdf::Finder> {
        pdf::Finder::new(&self.browser, found)
    }

    #[cfg(windows)]
    #[allow(dead_code)]
    pub fn exclude_overlay(&self, bounds: gpui::Bounds<gpui::Pixels>) {
        self.native.exclude_overlay(bounds);
    }

    /// Whether the page is on the screen. Only Windows can tell.
    #[allow(dead_code)] // The standalone example has one page only.
    pub fn visible(&self) -> bool {
        #[cfg(windows)]
        {
            use wry::WebViewExtWindows;
            let mut visible = Default::default();
            // SAFETY: Called on the UI thread with a live browser and out-parameter.
            let asked = unsafe { self.browser.controller().IsVisible(&mut visible) };
            asked.is_ok() && visible.as_bool()
        }
        #[cfg(not(windows))]
        true
    }

    /// Save what the page looks like, which pictures of the window leave out.
    #[cfg(all(windows, feature = "smoke"))]
    #[allow(dead_code)]
    pub fn picture(&self, path: &Path, done: impl FnOnce() + 'static) -> Result<()> {
        use webview2_com::{
            CapturePreviewCompletedHandler,
            Microsoft::Web::WebView2::Win32::COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
        };
        use wry::WebViewExtWindows;
        fs::write(path, [])?;
        let path = ::windows::core::HSTRING::from(path);
        // SAFETY: Called on the UI thread with a live browser. The handler
        // keeps the file open until the picture is in it.
        unsafe {
            let file =
                ::windows::Win32::UI::Shell::SHCreateStreamOnFileEx(&path, 1, 0, false, None)?;
            let kept = file.clone();
            self.browser.webview().CapturePreview(
                COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
                &file,
                &CapturePreviewCompletedHandler::create(Box::new(move |result| {
                    drop(kept);
                    done();
                    result
                })),
            )?;
        }
        Ok(())
    }

    /// Read a JSON-serializable result in a smoke test. Wry drops callbacks
    /// queued before initial navigation, so report null until the page is ready.
    #[cfg(feature = "smoke")]
    #[allow(dead_code)] // The standalone webview example also includes this module.
    pub fn probe(&self, js: &str, f: impl Fn(String) + Send + 'static) -> Result<()> {
        if self.page.borrow().ready {
            self.browser.evaluate_script_with_callback(js, f)?;
        } else {
            f("null".to_owned());
        }
        Ok(())
    }

    /// Real clicks and pictures for a smoke test. The answer is JSON.
    #[cfg(all(windows, feature = "smoke"))]
    #[allow(dead_code)]
    pub fn devtools(
        &self,
        method: &str,
        params: &Value,
    ) -> Result<async_channel::Receiver<String>> {
        use ::windows::core::HSTRING;
        use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
        use wry::WebViewExtWindows;
        let (tx, rx) = async_channel::bounded(1);
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
            move |status, reply: String| {
                let _ = tx.try_send(status.map_or_else(|error| error.to_string(), |()| reply));
                Ok(())
            },
        ));
        // SAFETY: the view is live on the UI thread and owns its handler.
        unsafe {
            let view = self.browser.controller().CoreWebView2()?;
            let params = HSTRING::from(params.to_string());
            view.CallDevToolsProtocolMethod(&HSTRING::from(method), &params, &done)?;
        }
        Ok(rx)
    }

    /// Show one of the files that the page may read, and nothing else.
    #[cfg(target_os = "macos")]
    #[allow(dead_code)]
    pub fn show_file(&self, address: &str) -> Result<()> {
        Ok(self.browser.load_url(address)?)
    }

    pub fn set_html(&mut self, html: &str) -> Result<()> {
        let url = {
            let mut page = self.page.borrow_mut();
            page.revision += 1;
            page.url = format!("{PAGE_ORIGIN}/.gpui-webview/{}", page.revision);
            page.resource_url = format!("{RESOURCE_ORIGIN}/.gpui-webview/{}", page.revision);
            page.ready = false;
            page.pending.clear();
            page.pending_bytes = 0;
            html.clone_into(&mut page.html);
            page.url.clone()
        };
        self.browser.load_url(&url)?;
        Ok(())
    }

    /// Show the developer tools of this page in a window of their own.
    #[allow(dead_code)] // The standalone example has no commands.
    pub fn open_tools(&self) -> Result<()> {
        #[cfg(windows)]
        {
            use wry::WebViewExtWindows;
            // SAFETY: The page belongs to the UI thread, which calls this.
            unsafe {
                self.browser
                    .controller()
                    .CoreWebView2()?
                    .OpenDevToolsWindow()?;
            }
            Ok(())
        }
        #[cfg(target_os = "macos")]
        return inspector::show(&wry::WebViewExtMacOS::webview(&*self.browser));
        #[cfg(not(any(target_os = "macos", windows)))]
        anyhow::bail!("They are only available on macOS and Windows")
    }

    /// Load the same page again. It keeps the state that it has saved.
    #[allow(dead_code)] // The standalone example has one page only.
    pub fn reload(&mut self) -> Result<()> {
        let html = std::mem::take(&mut self.page.borrow_mut().html);
        self.set_html(&html)
    }

    #[allow(dead_code)] // Convenience API for JSON-only panels.
    pub fn post_message(&self, message: &Value) -> Result<()> {
        self.post_message_with_buffers(message, &[])
    }

    pub fn post_message_with_buffers(&self, message: &Value, buffers: &[String]) -> Result<()> {
        anyhow::ensure!(self.scripts, "Scripts are disabled for this webview");
        anyhow::ensure!(
            valid_buffers(buffers),
            "Invalid or oversized webview buffers"
        );
        // Parse JSON as data, even for objects containing a "__proto__" key.
        let payload = serde_json::to_string(&message.to_string())?;
        let buffers = serde_json::to_string(buffers)?;
        let url = serde_json::to_string(&self.page.borrow().url)?;
        let script = format!("window.__gpuiDeliver({url},{payload},{buffers})");
        anyhow::ensure!(
            script.len() <= MAX_MESSAGE_BYTES,
            "Webview message too large"
        );
        if self.page.borrow().ready {
            self.browser.evaluate_script(&script)?;
        } else {
            let mut page = self.page.borrow_mut();
            anyhow::ensure!(
                page.pending.len() < 1024 && page.pending_bytes + script.len() <= MAX_MESSAGE_BYTES,
                "Webview message queue full"
            );
            page.pending_bytes += script.len();
            page.pending.push(script);
        }
        Ok(())
    }
}

/// The folder of a module on another computer, as its page has to spell it.
fn far_root(root: &Path, src: &str) -> Option<String> {
    let root = root.to_str()?.strip_prefix(PAGE_ORIGIN)?;
    let path = src.strip_prefix(PAGE_ORIGIN)?;
    let is_folder = root.ends_with('/') && root.strip_prefix(PROVIDED)?.contains('/');
    let is_inside = path.len() > root.len() && path.starts_with(root);
    let plain = percent_decode_str(path).decode_utf8().ok()?;
    let is_plain = !path.contains(['?', '#']) && plain.split(['/', '\\']).all(|part| part != "..");
    (is_folder && is_inside && is_plain).then(|| root.to_owned())
}

fn module_root(root: &Path, src: &str) -> Option<PathBuf> {
    let encoded = src.strip_prefix(PAGE_ORIGIN)?.strip_prefix('/')?;
    if encoded.starts_with('/') || encoded.contains(['?', '#']) || !root.is_absolute() {
        return None;
    }
    // The host supplied a realpath. A subsequently swapped directory
    // symlink must not redirect a deferred getRenderer() grant elsewhere.
    let canonical = root.canonicalize().ok()?;
    #[cfg(windows)]
    let unchanged = crate::long_path::simplified(&canonical)
        .as_os_str()
        .eq_ignore_ascii_case(root.as_os_str());
    #[cfg(not(windows))]
    let unchanged = canonical == root;
    if !unchanged {
        return None;
    }
    let root = canonical;
    let decoded = percent_decode_str(&src[PAGE_ORIGIN.len()..])
        .decode_utf8()
        .ok()?;
    let path = local_path(&decoded)?.canonicalize().ok()?;
    (path.starts_with(&root) && path.is_file()).then_some(root)
}

/// The address of a local file for pages that may read it, and the origin that
/// their security policy has to name. Files of other computers have none.
#[allow(dead_code)] // The standalone example has its own pages.
pub fn file_address(path: &Path) -> Option<(&'static str, String)> {
    let url = url::Url::from_file_path(path).ok()?;
    if url.host().is_some() {
        return None;
    }
    Some((PAGE_ORIGIN, format!("{PAGE_ORIGIN}{}", url.path())))
}

/// The address of a file elsewhere for a page that has a `Far` for it.
#[allow(dead_code)] // The standalone example has its own pages.
pub fn far_address(name: &str) -> Option<(&'static str, String)> {
    Some((PAGE_ORIGIN, format!("{PAGE_ORIGIN}{FAR}{name}")))
}

fn range_of<T>(request: &wry::http::Request<T>) -> Option<Range> {
    parse_range(request.headers().get("Range")?.to_str().ok()?)
}

fn resource(uri: &Uri, range: Option<Range>, roots: &[PathBuf]) -> Option<Response<Vec<u8>>> {
    if uri.scheme_str()? != "vscode-resource" || uri.authority()?.as_str() != "local" {
        return None;
    }
    let path = percent_decode_str(uri.path()).decode_utf8().ok()?;
    let path = local_path(&path)?.canonicalize().ok()?;
    // Both sides must be canonical before the component-wise comparison so
    // neither encoded traversal nor links to files outside a root are served.
    if !roots.iter().any(|root| path.starts_with(root)) || !path.is_file() {
        return None;
    }
    let mime = mime_guess::from_path(&path).first_or_octet_stream();
    let Some(range) = range else {
        return Some(content(mime.as_ref(), fs::read(path).ok()?));
    };
    let file = fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    partial(mime.as_ref(), file, size, range).ok()
}

/// The same file as another kind of it.
fn typed(
    response: Option<Response<Vec<u8>>>,
    mime: Option<&'static str>,
) -> Option<Response<Vec<u8>>> {
    let mut response = response?;
    if let Some(mime) = mime {
        let mime = wry::http::HeaderValue::from_static(mime);
        response.headers_mut().insert("Content-Type", mime);
    }
    Some(response)
}

/// What a page gets of a file that is in memory.
fn provided(mime: &str, bytes: Vec<u8>, range: Option<Range>) -> Option<Response<Vec<u8>>> {
    let Some(range) = range else {
        return Some(content(mime, bytes));
    };
    let size = bytes.len() as u64;
    partial(mime, std::io::Cursor::new(bytes), size, range).ok()
}

/// Reads bytes of a file by its name, from a place on. The size of the whole
/// file comes along.
type Read<'a> = &'a dyn Fn(&str, i64, u64) -> Option<(Vec<u8>, u64)>;

/// What a page gets of a file elsewhere.
fn from_far(name: &str, range: Option<Range>, read: Read) -> Option<Response<Vec<u8>>> {
    let mime = mime_guess::from_path(name).first_or_octet_stream();
    let Some((start, end)) = range else {
        let (bytes, size) = read(name, 0, FAR_WHOLE)?;
        return (bytes.len() as u64 == size).then(|| content(mime.as_ref(), bytes));
    };
    let Some(start) = start else {
        let count = end.unwrap_or(0);
        let at = 0_i64.checked_sub_unsigned(count)?;
        let (bytes, size) = read(name, at, count.min(FAR_PART))?;
        return Some(piece(
            mime.as_ref(),
            bytes,
            size.saturating_sub(count),
            size,
        ));
    };
    let count = end.map_or(u64::MAX, |end| end.saturating_add(1).saturating_sub(start));
    let (bytes, size) = read(name, i64::try_from(start).ok()?, count.min(FAR_PART))?;
    Some(piece(mime.as_ref(), bytes, start, size))
}

/// The first and the last byte. Without a first byte, the number at the end.
type Range = (Option<u64>, Option<u64>);

fn parse_range(text: &str) -> Option<Range> {
    let (start, end) = text.strip_prefix("bytes=")?.split_once('-')?;
    let number = |text: &str| match text.trim() {
        "" => Some(None),
        text => text.parse().ok().map(Some),
    };
    let range = (number(start)?, number(end)?);
    (range != (None, None)).then_some(range)
}

fn partial(
    mime: &str,
    mut file: impl std::io::Read + std::io::Seek,
    size: u64,
    range: Range,
) -> std::io::Result<Response<Vec<u8>>> {
    use std::io::{Read as _, SeekFrom};
    let (start, end) = match range {
        (Some(start), end) => (
            start,
            end.map_or(size, |end| end.saturating_add(1)).min(size),
        ),
        (None, last) => (size.saturating_sub(last.unwrap_or(0)), size),
    };
    let mut bytes = Vec::new();
    if start < end {
        file.seek(SeekFrom::Start(start))?;
        file.take((end - start).min(MAX_PART))
            .read_to_end(&mut bytes)?;
    }
    Ok(piece(mime, bytes, start, size))
}

/// Some bytes of a file, which begin at `start`.
fn piece(mime: &str, bytes: Vec<u8>, start: u64, size: u64) -> Response<Vec<u8>> {
    if bytes.is_empty() {
        let response = Response::builder().status(416);
        let response = response.header("Content-Range", format!("bytes */{size}"));
        return response.body(bytes).unwrap();
    }
    let last = start + bytes.len() as u64 - 1;
    let mut response = content(mime, bytes);
    *response.status_mut() = wry::http::StatusCode::PARTIAL_CONTENT;
    let range = format!("bytes {start}-{last}/{size}").parse().unwrap();
    response.headers_mut().insert("Content-Range", range);
    response
}

fn local_path(path: &str) -> Option<&Path> {
    // The URI path includes a leading slash before the Windows drive. Reject
    // UNC/device paths and alternate streams before touching the filesystem.
    #[cfg(windows)]
    let path = {
        let path = path.strip_prefix('/')?;
        let [drive, b':', b'/', ..] = path.as_bytes() else {
            return None;
        };
        if !drive.is_ascii_alphabetic() || path[3..].contains([':', '\\']) {
            return None;
        }
        path
    };
    let path = Path::new(path);
    path.is_absolute().then_some(path)
}

fn content(mime: &str, bytes: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .header("Content-Type", mime)
        .header("Cache-Control", "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .header("Accept-Ranges", "bytes")
        .body(bytes)
        .unwrap()
}

fn missing() -> Response<Vec<u8>> {
    Response::builder().status(404).body(Vec::new()).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_can_change_its_own_address() {
        let mut page = Page {
            url: format!("{PAGE_ORIGIN}/.gpui-webview/2"),
            ..Default::default()
        };
        for added in ["", "?session=1", "#part", "?a=b#c/d", "#a?b"] {
            let url = format!("{}{added}", page.url);
            assert!(is_ours(&url), "{url}");
            assert_eq!(document_of(&url), page.url);
        }
        assert!(is_ours(PAGE_ORIGIN) && is_ours(&format!("{PAGE_ORIGIN}/any/where")));
        for url in ["about:blank", "https://example.org/", ""] {
            assert!(!is_ours(url), "{url}");
        }
        assert!(!is_ours(&format!(
            "{PAGE_ORIGIN}.example.org/.gpui-webview/2"
        )));
        // What an earlier document said does not count for the next one.
        let says = |number| {
            let url = format!("{PAGE_ORIGIN}/.gpui-webview/{number}");
            serde_json::json!({ "url": url, "message": "hello" }).to_string()
        };
        assert!(page.message(&says(2)).is_some() && page.message(&says(1)).is_none());
        page.set_state(&format!("{}\n1", page.url.clone()));
        assert_eq!(page.state.as_deref(), Some("1"));
    }

    #[test]
    fn a_file_elsewhere_comes_in_parts() {
        let size = FAR_PART + 10;
        let asked = RefCell::new(vec![]);
        let read = |name: &str, at: i64, count: u64| {
            asked.borrow_mut().push((at, count));
            let start = match at {
                ..0 => size.saturating_sub(at.unsigned_abs()),
                _ => size.min(at as u64),
            };
            let bytes = vec![7; count.min(size - start) as usize];
            (name == "a.mp4").then_some((bytes, size))
        };
        for (range, first, count, says) in [
            ("bytes=0-", 0, FAR_PART, Some(format!("0-{}", FAR_PART - 1))),
            ("bytes=5-6", 5, 2, Some("5-6".into())),
            (
                "bytes=1048580-",
                1_048_580,
                FAR_PART,
                Some("1048580-1048585".into()),
            ),
            ("bytes=-4", -4, 4, Some("1048582-1048585".into())),
            ("bytes=7-3", 7, 0, None),
            ("bytes=2000000-", 2_000_000, FAR_PART, None),
        ] {
            let response = from_far("a.mp4", parse_range(range), &read).unwrap();
            assert_eq!(asked.borrow_mut().pop(), Some((first, count)), "{range}");
            assert_eq!(response.status(), if says.is_some() { 206 } else { 416 });
            let place = says.unwrap_or("*".into());
            let place = format!("bytes {place}/{size}");
            assert_eq!(response.headers()["Content-Range"], *place, "{range}");
        }
        let whole = from_far("a.mp4", None, &read).unwrap();
        assert_eq!(
            (whole.status().as_u16(), whole.body().len() as u64),
            (200, size)
        );
        assert_eq!(whole.headers()["Content-Type"], "video/mp4");
        assert!(from_far("b.mp4", None, &read).is_none());
    }

    #[test]
    fn modules_elsewhere_open_only_their_own_folder() {
        let at = |path: &str| format!("{PAGE_ORIGIN}{PROVIDED}vscode-remote/box/{path}");
        let root = |root: &str, src: &str| far_root(Path::new(&at(root)), &at(src));
        let charts = format!("{PROVIDED}vscode-remote/box/charts/");
        assert_eq!(root("charts/", "charts/a%20b.mjs"), Some(charts.clone()));
        for (folder, src) in [
            ("charts", "charts/a.mjs"),
            ("charts/", "charts/"),
            ("charts/", "other/a.mjs"),
            ("charts/", "charts/../a.mjs"),
            ("charts/", "charts/%2e%2e/a.mjs"),
            ("charts/", "charts/x%5C..%5Ca.mjs"),
            ("charts/", "charts/a.mjs?x"),
        ] {
            assert_eq!(root(folder, src), None, "{folder} {src}");
        }
        let whole = format!("{PAGE_ORIGIN}{PROVIDED}");
        assert_eq!(far_root(Path::new(&whole), &at("charts/a.mjs")), None);
        assert_eq!(far_root(Path::new("C:\\charts"), &at("charts/a.mjs")), None);

        // Pages of extensions may ask for everything, as the extension answers.
        let mut page = Page::default();
        assert!(page.may_ask("/x"));
        page.granted = Some(vec![]);
        assert!(!page.may_ask(&format!("{charts}a.mjs")));
        page.granted = Some(vec![charts.clone()]);
        assert!(page.may_ask(&format!("{charts}a.mjs")));
        assert!(!page.may_ask(&charts.replace("charts", "other")));
    }

    #[test]
    fn page_accepts_only_its_own_document_messages() {
        let page = Page {
            url: "current".into(),
            ..Default::default()
        };
        let reply = page
            .message(r#"{"url":"current","message":42,"buffers":["AQID"]}"#)
            .unwrap();
        assert_eq!(reply.message, 42);
        assert_eq!(reply.buffers, ["AQID"]);
        for body in [
            r#"{"url":"previous","message":42,"buffers":["AQID"]}"#,
            r#"{"message":42}"#,
            r#"{"url":"current","message":42,"buffers":["!!!"]}"#,
        ] {
            assert!(page.message(body).is_none());
        }
    }

    #[test]
    fn panel_state_distinguishes_null_clear_and_stale_document_revisions() {
        let mut page = Page {
            url: "current".into(),
            ..Default::default()
        };
        page.set_state("current\nnull");
        page.set_state("previous\n42");
        assert_eq!(page.state.as_deref(), Some("null"));
        page.set_state("current\n");
        assert!(page.state.is_none());
        page.set_state("current\n{\"value\":2}");
        assert!(page.state.is_some());
        page.set_state(&format!("current\n\"{}\"", "x".repeat(MAX_STATE_BYTES)));
        assert!(page.state.is_none());
    }

    #[test]
    fn validates_encoded_buffers_before_crossing_the_webview_bridge() {
        assert!(valid_buffers(&[
            "".into(),
            "AQIDBA==".into(),
            "+/8=".into()
        ]));
        for bad in ["A", "A===", "A=AA", "🔥", "abcd?"] {
            assert!(!valid_buffers(&[bad.into()]));
        }
        assert!(!valid_buffers(&vec![String::new(); MAX_BUFFERS + 1]));
        assert!(!valid_buffers(&["AAAA".repeat(MAX_BUFFER_BYTES / 4 + 1)]));
    }

    #[test]
    fn module_grants_require_the_local_origin_and_the_contributing_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("renderer");
        #[cfg(windows)]
        let root = dunce::simplified(&root).to_path_buf();
        fs::create_dir(&root).unwrap();
        let module = root.join("runner script.mjs");
        fs::write(&module, "export const x = 1;").unwrap();
        let outside = dir.path().join("outside.mjs");
        fs::write(&outside, "export const y = 2;").unwrap();
        let source = |file: &Path| {
            format!(
                "{PAGE_ORIGIN}{}",
                url::Url::from_file_path(file).unwrap().path()
            )
        };
        let src = source(&module);
        assert_eq!(module_root(&root, &src), Some(root.canonicalize().unwrap()));
        assert!(module_root(&root, &source(&outside)).is_none());
        assert!(module_root(&root, &src.replace(PAGE_ORIGIN, "https://invalid.example")).is_none());
        assert!(
            module_root(
                &root,
                &src.replace(PAGE_ORIGIN, &format!("{PAGE_ORIGIN}.invalid"))
            )
            .is_none()
        );
        #[cfg(unix)]
        {
            let swapped = dir.path().canonicalize().unwrap().join("swapped");
            std::os::unix::fs::symlink(&root, &swapped).unwrap();
            assert!(module_root(&swapped, &source(&swapped.join("runner script.mjs"))).is_none());
            let link = root.join("linked.mjs");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            assert!(module_root(&root, &source(&link)).is_none());
        }
    }

    #[test]
    fn local_resources_require_an_allowed_canonical_path() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("assets");
        let other = tmp.path().join("assets-other");
        fs::create_dir(&root).unwrap();
        fs::create_dir(&other).unwrap();
        let file = root.join("img 你好.svg");
        fs::write(&file, "<svg/>").unwrap();
        fs::write(other.join("secret"), "private").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&other, root.join("linked")).unwrap();

        let roots = [root.canonicalize().unwrap()];
        let uri = |path: &Path| -> Uri {
            let url = url::Url::from_file_path(path).unwrap();
            format!("vscode-resource://local{}?v=1", url.path())
                .parse()
                .unwrap()
        };
        let response = resource(&uri(&file), None, &roots).unwrap();
        assert_eq!(response.headers()["content-type"], "image/svg+xml");
        assert_eq!(response.body(), b"<svg/>");
        for (range, bytes, part) in [
            ("bytes=0-", &b"<svg/>"[..], "bytes 0-5/6"),
            ("bytes=1-3", b"svg", "bytes 1-3/6"),
            ("bytes=4-90", b"/>", "bytes 4-5/6"),
            ("bytes=-2", b"/>", "bytes 4-5/6"),
            ("bytes=6-", b"", "bytes */6"),
            ("bytes=3-1", b"", "bytes */6"),
        ] {
            let response = resource(&uri(&file), parse_range(range), &roots).unwrap();
            let status = if bytes.is_empty() { 416 } else { 206 };
            assert_eq!(response.status(), status, "{range}");
            assert_eq!(response.headers()["content-range"], part, "{range}");
            assert_eq!(response.body(), bytes, "{range}");
            let part = provided("text/plain", b"<svg/>".to_vec(), parse_range(range)).unwrap();
            assert_eq!(part.status(), status);
            assert_eq!(part.body(), bytes);
        }
        let whole = provided("text/plain", b"all".to_vec(), None).unwrap();
        assert_eq!((whole.status().as_u16(), whole.body().len()), (200, 3));
        assert!(file_address(Path::new("a.mp3")).is_none());
        #[cfg(windows)]
        assert!(file_address(Path::new(r"\\other\share\a.mp3")).is_none());
        let (origin, address) = file_address(&file).unwrap();
        let address = address.replace(origin, RESOURCE_ORIGIN).parse().unwrap();
        let found = resource(&address, None, &[file.canonicalize().unwrap()]);
        let kind = |mime| typed(found.clone(), mime).unwrap().headers()["content-type"].clone();
        assert_eq!(kind(Some("application/pdf")), "application/pdf");
        assert_eq!(
            kind(None),
            found.as_ref().unwrap().headers()["content-type"]
        );
        assert!(typed(None, Some("application/pdf")).is_none());
        for odd in ["bytes=-", "bytes=0-1,3-4", "lines=1-2", "bytes=a-"] {
            let response = resource(&uri(&file), parse_range(odd), &roots).unwrap();
            assert_eq!(
                (response.status().as_u16(), response.body().len()),
                (200, 6)
            );
        }
        assert!(resource(&uri(&other.join("secret")), Some((Some(0), None)), &roots).is_none());
        assert!(resource(&uri(&file), None, &[]).is_none());
        assert!(resource(&uri(&root), None, &roots).is_none());
        assert!(resource(&uri(&other.join("secret")), None, &roots).is_none());
        #[cfg(unix)]
        assert!(resource(&uri(&root.join("linked/secret")), None, &roots).is_none());

        let traversal = format!(
            "vscode-resource://local{}/%2e%2e/assets-other/secret",
            url::Url::from_file_path(&root).unwrap().path()
        );
        assert!(resource(&traversal.parse().unwrap(), None, &roots).is_none());
        let remote = uri(&file).to_string().replace("://local/", "://remote/");
        assert!(resource(&remote.parse().unwrap(), None, &roots).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn only_absolute_windows_drive_paths_are_local() {
        assert_eq!(local_path("/c:/dir/a"), Some(Path::new("c:/dir/a")));
        for bad in [
            "/dir/a",
            "/c:a",
            "/c:/a:stream",
            "//server/share",
            "/\\\\?\\C:\\file",
            "/1:/file",
        ] {
            assert!(local_path(bad).is_none(), "{bad}");
        }
    }
}
