//! A web view of the system shows a page, or a browser draws it.
use super::{
    panel::{Parts, Runs},
    *,
};
use gpui::FocusHandle;
#[cfg(drawn_pages)]
use gpui::WindowId;
#[cfg(native_pages)]
use {
    std::rc::Rc,
    wry::{NewWindowResponse, WebView, WebViewBuilder},
};

#[cfg(target_os = "macos")]
use super::mac::Child;
#[cfg(windows)]
use super::windows::Child;

/// Whether a file can be the whole page. In WebView2 it needs a frame.
#[allow(dead_code)] // The standalone example has no such pages.
pub fn shows_files() -> bool {
    #[cfg(all(windows, drawn_pages))]
    return drawn::instead();
    #[cfg(not(all(windows, drawn_pages)))]
    cfg!(not(windows))
}

/// Whether the question where to go is about a frame inside of a page. Only
/// WebKit asks about frames, too.
pub(super) fn in_frame() -> bool {
    #[cfg(target_os = "macos")]
    return guard::in_frame();
    #[cfg(not(target_os = "macos"))]
    false
}

pub(super) enum View {
    #[cfg(native_pages)]
    Native(Native),
    #[cfg(drawn_pages)]
    Drawn(drawn::View),
}

#[cfg(native_pages)]
pub(super) struct Native {
    pub browser: Rc<WebView>,
    /// The folder of a page alone goes away with it.
    #[cfg(windows)]
    _profile: Option<async_channel::Sender<()>>,
    #[cfg(target_os = "macos")]
    _ways: Vec<Rc<ports::ways::Way>>,
}

#[cfg(native_pages)]
impl Native {
    fn open(parts: Parts, ports: ports::Ports, window: &Window, _cx: &App) -> Result<Self> {
        let Parts {
            enable_scripts,
            offline: _offline,
            storage,
            scripts,
            goes,
            opens,
            serve,
            hear,
        } = parts;
        #[cfg(windows)]
        let (mut context, profile) = match &storage {
            Some(storage) => (storage.context(), None),
            None => windows::profile(_cx).map(|(context, open)| (context, Some(open)))?,
        };
        #[cfg(windows)]
        let builder = {
            use wry::WebViewBuilderExtWindows;
            let builder = WebViewBuilder::new_with_web_context(&mut context)
                .with_https_scheme(true)
                .with_browser_accelerator_keys(false)
                .with_focused(false)
                .with_visible(false);
            match _offline {
                true => builder.with_additional_browser_args(windows::OFFLINE),
                false => builder,
            }
        };
        #[cfg(target_os = "macos")]
        let builder = {
            use wry::WebViewBuilderExtMacos;
            let builder = WebViewBuilder::new();
            match &storage {
                Some(storage) => builder.with_webview_configuration(storage.configuration()?),
                None => builder,
            }
        };
        let mut builder = builder
            .with_incognito(storage.is_none())
            .with_general_autofill_enabled(false)
            .with_background_color((31, 31, 31, 255))
            .with_new_window_req_handler(move |url, _| {
                opens(url);
                NewWindowResponse::Deny
            })
            .with_navigation_handler(goes)
            .with_asynchronous_custom_protocol(
                "vscode-resource".into(),
                move |_, request, responder| {
                    serve(request, Box::new(move |file| responder.respond(file)));
                },
            );
        for script in scripts {
            builder = builder.with_initialization_script(script);
        }
        if !enable_scripts {
            builder = builder.with_javascript_disabled();
        }
        #[cfg(target_os = "macos")]
        if enable_scripts {
            builder = builder.with_ipc_handler(move |request| {
                hear(&request.uri().to_string(), request.body());
            });
        }
        let browser = calmly(|| builder.build_as_child(window));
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
            windows::guard(&browser, _offline)?;
            if _offline {
                windows::simplify(&browser)?;
            }
            ports::attach(&browser, ports)?;
        }
        Ok(Self {
            browser,
            #[cfg(windows)]
            _profile: profile,
            #[cfg(target_os = "macos")]
            _ways: ports::ways::open(&ports),
        })
    }
}

impl View {
    pub fn open(parts: Parts, ports: ports::Ports, window: &Window, cx: &mut App) -> Result<Self> {
        #[cfg(drawn_pages)]
        if drawn::instead() {
            return Ok(Self::Drawn(drawn::View::new(parts, &ports, window, cx)?));
        }
        #[cfg(native_pages)]
        return Ok(Self::Native(Native::open(parts, ports, window, cx)?));
        #[cfg(not(native_pages))]
        unreachable!("every page is a drawn one here")
    }

    pub fn place(&self, window: &mut Window, _cx: &mut App) -> Result<Place> {
        match self {
            #[cfg(native_pages)]
            Self::Native(page) => Ok(Place::Native(Child::new(&page.browser, window, _cx)?)),
            #[cfg(drawn_pages)]
            Self::Drawn(_) => Ok(Place::Drawn(window.window_handle().window_id())),
        }
    }

    #[cfg(native_pages)]
    #[allow(dead_code)] // The standalone example does not look for text.
    pub fn native(&self) -> Result<&WebView> {
        match self {
            Self::Native(page) => Ok(&page.browser),
            #[cfg(drawn_pages)]
            Self::Drawn(_) => anyhow::bail!("This page is a drawn one"),
        }
    }

    pub fn load_url(&self, url: &str) -> Result<()> {
        match self {
            #[cfg(native_pages)]
            Self::Native(page) => page.browser.load_url(url)?,
            #[cfg(drawn_pages)]
            Self::Drawn(page) => page.load_url(url),
        }
        Ok(())
    }

    pub fn evaluate_script(&self, script: &str) -> Result<()> {
        match self {
            #[cfg(native_pages)]
            Self::Native(page) => page.browser.evaluate_script(script)?,
            #[cfg(drawn_pages)]
            Self::Drawn(page) => page.run(script, |_| {}),
        }
        Ok(())
    }

    /// The callback gets the result as JSON.
    #[cfg(feature = "smoke")]
    pub fn evaluate_script_with_callback(
        &self,
        script: &str,
        heard: impl Fn(String) + Send + 'static,
    ) -> Result<()> {
        match self {
            #[cfg(native_pages)]
            Self::Native(page) => page.browser.evaluate_script_with_callback(script, heard)?,
            #[cfg(drawn_pages)]
            Self::Drawn(page) => page.run(script, heard),
        }
        Ok(())
    }

    pub fn visible(&self) -> bool {
        match self {
            #[cfg(windows)]
            Self::Native(page) => {
                use wry::WebViewExtWindows;
                let mut visible = Default::default();
                // SAFETY: Called on the UI thread with a live browser and out-parameter.
                let asked = unsafe { page.browser.controller().IsVisible(&mut visible) };
                asked.is_ok() && visible.as_bool()
            }
            #[cfg(target_os = "macos")]
            Self::Native(_) => true,
            #[cfg(drawn_pages)]
            Self::Drawn(page) => page.visible(),
        }
    }

    pub fn tools(&self, said: tools::Said) -> Result<tools::Tools> {
        match self {
            #[cfg(windows)]
            Self::Native(page) => {
                use wry::WebViewExtWindows;
                Ok(super::browser::edge::tools(page.browser.webview(), said))
            }
            #[cfg(target_os = "macos")]
            Self::Native(_) => {
                drop(said);
                anyhow::bail!("Nobody else can have the developer tools of a page on macOS")
            }
            #[cfg(drawn_pages)]
            Self::Drawn(page) => Ok(page.tools(said)),
        }
    }

    pub fn open_tools(&self) -> Result<()> {
        match self {
            #[cfg(windows)]
            Self::Native(page) => {
                use wry::WebViewExtWindows;
                // SAFETY: The page belongs to the UI thread, which calls this.
                unsafe {
                    let page = page.browser.controller().CoreWebView2()?;
                    page.OpenDevToolsWindow()?;
                }
                Ok(())
            }
            #[cfg(target_os = "macos")]
            Self::Native(page) => inspector::show(&wry::WebViewExtMacOS::webview(&*page.browser)),
            #[cfg(drawn_pages)]
            Self::Drawn(_) => anyhow::bail!("They are only available on macOS and Windows"),
        }
    }
}

impl Runs for View {
    fn beside(&self, script: &str, heard: impl Fn(String) + Send + 'static) -> Result<()> {
        match self {
            #[cfg(native_pages)]
            Self::Native(page) => page.browser.beside(script, heard),
            #[cfg(drawn_pages)]
            Self::Drawn(page) => {
                page.beside(script, heard);
                Ok(())
            }
        }
    }

    #[cfg(windows)]
    fn view(&self) -> Option<&WebView> {
        self.native().ok()
    }
}

/// Where a page is in a window.
pub(super) enum Place {
    #[cfg(native_pages)]
    Native(Child),
    #[cfg(drawn_pages)]
    Drawn(WindowId),
}

impl Place {
    pub fn enter(&mut self, view: &View, window: &mut Window, _cx: &mut App) -> Result<bool> {
        match (self, view) {
            #[cfg(native_pages)]
            (Self::Native(child), View::Native(page)) => child.enter(&page.browser, window, _cx),
            #[cfg(drawn_pages)]
            (Self::Drawn(home), _) => {
                let here = window.window_handle().window_id();
                Ok(std::mem::replace(home, here) != here)
            }
            #[cfg(all(native_pages, drawn_pages))]
            (Self::Native(_), View::Drawn(_)) => Ok(false),
        }
    }

    #[cfg(all(windows, feature = "smoke"))]
    #[allow(dead_code)] // The standalone example has no checks.
    pub fn native(&self) -> Option<&Child> {
        match self {
            Self::Native(child) => Some(child),
            #[cfg(drawn_pages)]
            Self::Drawn(_) => None,
        }
    }

    pub fn focus_handle(&self, _view: &View, cx: &App) -> FocusHandle {
        match self {
            #[cfg(native_pages)]
            Self::Native(child) => child.focus_handle(cx),
            #[cfg(drawn_pages)]
            Self::Drawn(_) => _view.drawn().focus_handle(cx),
        }
    }

    pub fn element(&self, _view: &View, _scrolling: bool) -> AnyElement {
        match self {
            #[cfg(native_pages)]
            Self::Native(child) => child.element(_scrolling),
            #[cfg(drawn_pages)]
            Self::Drawn(_) => _view.drawn().element(),
        }
    }
}

#[cfg(drawn_pages)]
impl View {
    pub fn page(&self) -> Option<&drawn::View> {
        match self {
            Self::Drawn(page) => Some(page),
            #[cfg(native_pages)]
            Self::Native(_) => None,
        }
    }

    /// The page of a place that is a drawn one.
    pub fn drawn(&self) -> &drawn::View {
        self.page().expect("a page never changes its kind")
    }
}

/// Keys that a page gives away. macOS has another way for this.
#[cfg(not(target_os = "macos"))]
impl Place {
    pub fn reserve_history(&self, _view: &View) {
        match self {
            #[cfg(windows)]
            Self::Native(child) => child.keeps(|kept| kept.history = true),
            #[cfg(drawn_pages)]
            Self::Drawn(_) => _view.drawn().keeps(|kept| kept.history = true),
        }
    }

    pub fn reserve_find(&self, _view: &View, open: bool) {
        match self {
            #[cfg(windows)]
            Self::Native(child) => child.keeps(|kept| kept.finds = open),
            #[cfg(drawn_pages)]
            Self::Drawn(_) => _view.drawn().keeps(|kept| kept.finds = open),
        }
    }

    #[cfg(windows)]
    pub fn reserve_pdf_find(&self) {
        match self {
            Self::Native(child) => child.keeps(|kept| kept.still = true),
            #[cfg(drawn_pages)]
            Self::Drawn(_) => {}
        }
    }

    /// What is above a drawn page covers it anyway.
    #[cfg(windows)]
    pub fn exclude_overlay(&self, bounds: gpui::Bounds<gpui::Pixels>) {
        match self {
            Self::Native(child) => child.exclude_overlay(bounds),
            #[cfg(drawn_pages)]
            Self::Drawn(_) => {}
        }
    }
}
