use super::*;
#[cfg(target_os = "macos")]
use gpui::{Focusable, IntoElement, NativeView, rgb};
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
#[cfg(target_os = "macos")]
use {std::ptr::NonNull, wry::WebViewExtMacOS};

#[allow(dead_code)] // The standalone example has no find widget.
#[path = "find.rs"]
mod find;
#[cfg(target_os = "macos")]
#[path = "guard.rs"]
mod guard;
pub(in crate::webview) use find::Finder;
pub use find::Search;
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
    native: Surface,
    browser: Rc<WebView>,
    #[cfg(windows)]
    _profile: async_channel::Sender<()>,
    page: Rc<RefCell<Page>>,
    scripts: bool,
    finder: find::Finder,
    origin: Rc<Cell<gpui::Point<gpui::Pixels>>>,
    _theme: gpui::Subscription,
}

#[cfg(target_os = "macos")]
pub(super) type Surface = NativeView;
#[cfg(windows)]
pub(super) type Surface = windows::Child;

// Only placement is shared with ordinary browser tabs. They never inherit
// the extension builder's script bridge, resource scheme or permissions.
pub(super) fn mount(browser: &Rc<WebView>, window: &mut Window, cx: &mut App) -> Result<Surface> {
    #[cfg(target_os = "macos")]
    {
        let view = browser.webview();
        guard::guard(&view)?;
        view.removeFromSuperview();
        // SAFETY: Wry retains this WKWebView. It has just been detached from
        // the initial parent on the UI thread. GPUI now owns its placement.
        let native = unsafe { NativeView::new(NonNull::from(&*view).cast(), window, cx)? };
        native.set_background(rgb(crate::theme::palette(cx).editor), cx);
        Ok(native)
    }
    #[cfg(windows)]
    windows::Child::new(browser, window, cx)
}

#[derive(Default)]
struct Page {
    activity: Option<async_channel::Sender<()>>,
    events: Option<async_channel::Sender<PageEvent>>,
    files: Option<async_channel::Sender<FileAsk>>,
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

impl Page {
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
        enable_scripts: bool,
        roots: Vec<PathBuf>,
        links: async_channel::Sender<String>,
        on_message: impl Fn(Value) + 'static,
    ) -> Result<Self> {
        let access = Access {
            enable_scripts,
            enable_forms: true,
            roots,
            ..Default::default()
        };
        let options = Options {
            access,
            state: None,
            offline: Some(links),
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
        // WebKit also asks about the frames of a page.
        let frames = cfg!(target_os = "macos") && offline.is_some();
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
                move |url| page.borrow().url == url || frames && url.starts_with(RESOURCE_ORIGIN)
            })
            .with_asynchronous_custom_protocol("vscode-resource".into(), {
                let page = page.clone();
                move |_, request, responder| {
                    if request.method() != Method::GET {
                        responder.respond(missing());
                    } else if request.uri() == page.borrow().resource_url.as_str() {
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
                        if let Some(files) = &page.borrow().files {
                            let _ = files.try_send(ask);
                        }
                    } else {
                        let roots = page.borrow().roots.clone();
                        executor
                            .spawn(async move {
                                let found = resource(request.uri(), range_of(&request), &roots);
                                responder.respond(found.unwrap_or_else(missing));
                            })
                            .detach();
                    }
                }
            });

        if enable_scripts {
            builder = builder
                .with_initialization_script(include_str!("bridge.js").replace(
                    "/*initial-state*/null",
                    &serde_json::to_string(&page.borrow().state)?,
                ))
                .with_ipc_handler({
                    let page = page.clone();
                    let browser = weak_browser.clone();
                    move |request| {
                        // Native callbacks can outlive a disposed panel. A new
                        // browser for the same extension handle starts at /1.
                        let Some(browser) = browser.get().and_then(Weak::upgrade) else {
                            return;
                        };
                        if request.uri() != page.borrow().url.as_str()
                            || request.body().len() > MAX_MESSAGE_BYTES
                        {
                            return;
                        }
                        if let Some(url) = request.body().strip_prefix("activity:") {
                            let page = page.borrow();
                            if url == page.url
                                && let Some(tx) = &page.activity
                            {
                                let _ = tx.try_send(());
                            }
                            return;
                        }
                        if let Some(payload) = request.body().strip_prefix("state:") {
                            let mut page = page.borrow_mut();
                            page.set_state(payload);
                            if let Some(tx) = &page.events {
                                let _ = tx.try_send(PageEvent::State);
                            }
                            return;
                        }
                        if let Some(payload) = request.body().strip_prefix("page:") {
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
                        if request.body() != &page.borrow().url {
                            let message = page.borrow().message(request.body());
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
                });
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
            windows::guard(&browser, is_offline)?;
            if is_offline {
                windows::simplify(&browser)?;
            }
        }
        #[cfg(windows)]
        ports::attach(&browser, ports)?;
        // WebKit has no way to send requests to another port.
        #[cfg(not(windows))]
        let _ = ports;
        weak_browser.set(Rc::downgrade(&browser)).unwrap();
        let native = mount(&browser, window, cx)?;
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
            browser,
            page,
            scripts: enable_scripts,
            finder: Default::default(),
            origin: Default::default(),
        };
        panel.set_html(html)?;
        Ok(panel)
    }

    #[cfg(target_os = "macos")]
    pub fn native(&self) -> &NativeView {
        &self.native
    }

    #[allow(dead_code)] // The standalone example does not request focus.
    pub fn focus_handle(&self, cx: &App) -> gpui::FocusHandle {
        self.native.focus_handle(cx)
    }

    pub fn element(&self) -> AnyElement {
        #[cfg(target_os = "macos")]
        let native = self.native().clone().into_any_element();
        #[cfg(windows)]
        let native = self.native.element(false);
        self.placed(native)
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

    #[cfg(windows)]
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
        #[cfg(not(windows))]
        anyhow::bail!("They are only available on Windows")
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

/// What a page gets of a file that is in memory.
fn provided(mime: &str, bytes: Vec<u8>, range: Option<Range>) -> Option<Response<Vec<u8>>> {
    let Some(range) = range else {
        return Some(content(mime, bytes));
    };
    let size = bytes.len() as u64;
    partial(mime, std::io::Cursor::new(bytes), size, range).ok()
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
    if start >= end {
        let response = Response::builder().status(416);
        let response = response.header("Content-Range", format!("bytes */{size}"));
        return Ok(response.body(Vec::new()).unwrap());
    }
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::new();
    file.take((end - start).min(MAX_PART))
        .read_to_end(&mut bytes)?;
    // The file can be shorter by now.
    let last = (start + bytes.len() as u64).max(start + 1) - 1;
    let mut response = content(mime, bytes);
    *response.status_mut() = wry::http::StatusCode::PARTIAL_CONTENT;
    let range = format!("bytes {start}-{last}/{size}").parse().unwrap();
    response.headers_mut().insert("Content-Range", range);
    Ok(response)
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
        assert!(resource(&address, None, &[file.canonicalize().unwrap()]).is_some());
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
