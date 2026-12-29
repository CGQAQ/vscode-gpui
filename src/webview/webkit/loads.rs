//! How the loads of a browser tab go: where a page may lead, what went wrong,
//! and certificates that are not valid. Wry tells none of this on macOS.
use super::{
    super::{Files, Phase, Trust, certificates, now, stays},
    downloads,
    panels::{Panels, Place, Reply, keys},
    sign_in,
    wishes::{Rights, Wishes},
    *,
};
use crate::webview::{Ask, Certificate, Failure, Reporter};
use block2::DynBlock;
use objc2::{
    ClassType, DefinedClass, MainThreadOnly, define_class, msg_send,
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{
    NSDictionary, NSError, NSHTTPURLResponse, NSKeyValueChangeKey, NSKeyValueObservingOptions,
    NSNumber, NSObjectNSKeyValueObserverRegistration, NSURLAuthenticationChallenge,
    NSURLAuthenticationMethodServerTrust, NSURLCredential, NSURLResponse,
    NSURLSessionAuthChallengeDisposition, NSUnderlyingErrorKey,
};
use objc2_security::{SecCertificate, SecTrust};
use objc2_web_kit::{
    WKDownload, WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate,
    WKNavigationResponse, WKNavigationResponsePolicy, WKNavigationType, WKWebView,
};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    ffi::c_void,
    ptr,
    rc::Rc,
};

/// What changes in a page that no load tells of.
const WATCHED: [&str; 3] = ["URL", "canGoBack", "canGoForward"];
/// The numbers of WebKit for loads that end because something else came.
const REPLACED: [isize; 2] = [102, 204];
const CANCELED: isize = -999;

struct State {
    files: Option<Files>,
    trust: Rc<Trust>,
    reporter: Reporter,
    panels: Retained<Panels>,
    wishes: Wishes,
    /// The one of Wry. It runs the scripts that came before the first page.
    before: Option<Retained<ProtocolObject<dyn WKNavigationDelegate>>>,
    /// Whether this page of a file already led to another one.
    followed: Cell<bool>,
    /// The load that counts. Others were given up for it.
    current: Cell<*const WKNavigation>,
    url: RefCell<String>,
    /// The certificates of this load, by their hosts.
    seen: RefCell<BTreeMap<String, Certificate>>,
}

fn place(load: Option<&WKNavigation>) -> *const WKNavigation {
    load.map_or(ptr::null(), ptr::from_ref)
}

/// The address of a page, if there is one. A tab whose first page did not load
/// has none, and Wry would end the app.
pub fn address(view: &WKWebView) -> Option<String> {
    // SAFETY: This is the UI thread.
    let url = unsafe { view.URL() }?.absoluteString()?;
    Some(url.to_string()).filter(|url| !url.is_empty())
}

/// Where a click leads.
pub fn link(action: &WKNavigationAction) -> Option<String> {
    // SAFETY: This is the UI thread.
    let url = unsafe { action.request() }.URL()?.absoluteString()?;
    Some(url.to_string())
}

/// Whether a site wants a page or a picture to be saved instead of shown.
fn is_attached(response: &NSURLResponse) -> bool {
    let name = NSString::from_str("Content-Disposition");
    let web = response.downcast_ref::<NSHTTPURLResponse>();
    let kind = web.and_then(|web| web.valueForHTTPHeaderField(&name));
    kind.is_some_and(|kind| {
        let kind = kind.to_string().trim_start().to_ascii_lowercase();
        kind.starts_with("attachment")
    })
}

/// What the system calls the reason, if a connection could not be made.
fn reason(error: &NSError) -> Option<i64> {
    let info = error.userInfo();
    let number = |key: &str| {
        let value = info.objectForKey(&NSString::from_str(key))?;
        Some(value.downcast_ref::<NSNumber>()?.as_i64())
    };
    // The first kind has the numbers of POSIX.
    if number("_kCFStreamErrorDomainKey") == Some(1) {
        return number("_kCFStreamErrorCodeKey");
    }
    // SAFETY: A constant of the system.
    let below = info.objectForKey(unsafe { NSUnderlyingErrorKey })?;
    let below = below.downcast_ref::<NSError>()?;
    if below.domain().to_string() == "NSPOSIXErrorDomain" {
        return Some(below.code() as i64);
    }
    reason(below)
}

/// What the first certificate of a server says, for this host.
fn first(trust: &SecTrust, host: String) -> Option<Certificate> {
    let host = match host.contains(':') && !host.starts_with('[') {
        true => format!("[{host}]"),
        false => host,
    };
    // SAFETY: All of a chain are certificates.
    let bytes = unsafe {
        let all = trust.certificate_chain()?;
        let first = all.cast_unchecked::<SecCertificate>().get(0)?;
        first.data().to_vec()
    };
    Some(certificates::read(&host, &bytes, now()))
}

fn host(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    Some(url.host_str()?.to_owned())
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CodeGpuiTabLoads"]
    #[ivars = State]
    struct Watcher;

    unsafe impl NSObjectProtocol for Watcher {}

    impl Watcher {
        #[unsafe(method(observeValueForKeyPath:ofObject:change:context:))]
        fn changed(
            &self,
            _: Option<&NSString>,
            _: Option<&AnyObject>,
            _: Option<&NSDictionary<NSKeyValueChangeKey, AnyObject>>,
            _: *mut c_void,
        ) {
            self.ivars().reporter.tell(|_| {});
        }
    }

    unsafe impl WKNavigationDelegate for Watcher {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn leads(
            &self,
            _: &WKWebView,
            action: &WKNavigationAction,
            answer: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            answer.call((self.policy(action),));
        }

        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn answers(
            &self,
            _: &WKWebView,
            response: &WKNavigationResponse,
            answer: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            // SAFETY: This is the UI thread.
            let shows = unsafe { response.canShowMIMEType() && !is_attached(&response.response()) };
            answer.call((match shows {
                true => WKNavigationResponsePolicy::Allow,
                false => WKNavigationResponsePolicy::Download,
            },));
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn saves_link(&self, _: &WKWebView, _: &WKNavigationAction, download: &WKDownload) {
            downloads::save(download, &self.ivars().reporter);
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn saves_page(&self, _: &WKWebView, _: &WKNavigationResponse, download: &WKDownload) {
            downloads::save(download, &self.ivars().reporter);
        }

        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn starts(&self, view: &WKWebView, load: Option<&WKNavigation>) {
            self.ivars().current.set(place(load));
            self.ivars().seen.borrow_mut().clear();
            self.ivars().panels.listen();
            self.ivars().followed.set(false);
            let _ = self.ivars().wishes.renew(view);
            self.loads(view);
        }

        #[unsafe(method(webView:didReceiveServerRedirectForProvisionalNavigation:))]
        fn is_led(&self, view: &WKWebView, _: Option<&WKNavigation>) {
            self.loads(view);
        }

        #[unsafe(method(webView:didCommitNavigation:))]
        fn comes(&self, view: &WKWebView, load: Option<&WKNavigation>) {
            if let (Some(before), Some(_)) = (&self.ivars().before, load) {
                // SAFETY: The one of Wry has this method.
                unsafe { before.webView_didCommitNavigation(view, load) };
            }
            self.ivars().wishes.forget();
            self.ivars().reporter.tell(|news| news.load = true);
            self.look(view);
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn finishes(&self, _: &WKWebView, load: Option<&WKNavigation>) {
            if self.ivars().current.get() == place(load) {
                self.ivars().reporter.tell(|news| {
                    news.load = true;
                    news.phase = Some(Phase::Done);
                    news.loads += 1;
                });
            }
        }

        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn fails(&self, view: &WKWebView, load: Option<&WKNavigation>, error: &NSError) {
            self.failed(view, load, error, true);
        }

        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn breaks_off(&self, view: &WKWebView, load: Option<&WKNavigation>, error: &NSError) {
            self.failed(view, load, error, false);
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn ends(&self, view: &WKWebView) {
            let failure = Failure {
                url: address(view).unwrap_or_else(|| self.ivars().url.borrow().clone()),
                code: "RESULT_CODE_KILLED".into(),
                certificate: None,
                kept: false,
            };
            self.tell(Phase::Failed(failure));
        }

        #[unsafe(method(webView:didReceiveAuthenticationChallenge:completionHandler:))]
        fn is_asked(
            &self,
            view: &WKWebView,
            challenge: &NSURLAuthenticationChallenge,
            answer: &DynBlock<dyn Fn(NSURLSessionAuthChallengeDisposition, *mut NSURLCredential)>,
        ) {
            let answer = answer.copy();
            let answer = Reply::new(move |credential: Option<Retained<NSURLCredential>>| {
                match credential {
                    Some(credential) => answer.call((
                        NSURLSessionAuthChallengeDisposition::UseCredential,
                        Retained::as_ptr(&credential).cast_mut(),
                    )),
                    None => answer.call((
                        NSURLSessionAuthChallengeDisposition::PerformDefaultHandling,
                        ptr::null_mut(),
                    )),
                }
            });
            // A picture of another site gets no name and no password.
            let space = challenge.protectionSpace();
            let own = host(&self.ivars().url.borrow());
            let own = own.is_some_and(|own| own.trim_matches(['[', ']']) == space.host().to_string());
            match sign_in::is_wanted(challenge) && (own || space.isProxy()) {
                true => sign_in::ask(view, challenge, answer),
                false => answer.give(self.exception(challenge)),
            }
        }
    }
);

impl Watcher {
    fn tell(&self, phase: Phase) {
        self.ivars().reporter.tell(|news| news.phase = Some(phase));
    }

    fn loads(&self, view: &WKWebView) {
        let url = address(view).unwrap_or_default();
        self.ivars().url.replace(url.clone());
        self.tell(Phase::Loading(url));
    }

    /// Where a page may lead. Its frames can show whatever they want, and a new
    /// window asks for itself.
    fn policy(&self, action: &WKNavigationAction) -> WKNavigationActionPolicy {
        // SAFETY: This is the UI thread.
        let (saves, frame) = unsafe { (action.shouldPerformDownload(), action.targetFrame()) };
        let url = link(action);
        if saves {
            return WKNavigationActionPolicy::Download;
        }
        if let (Some(place), Some(url)) = (keys(action), &url) {
            let behind = place == Place::Behind;
            let url = url.clone();
            self.ivars().reporter.ask(Ask::Open { url, behind });
            return WKNavigationActionPolicy::Cancel;
        }
        // SAFETY: This is the UI thread.
        let main = frame.is_some_and(|frame| unsafe { frame.isMainFrame() });
        let state = self.ivars();
        let files = state.files.as_ref();
        let Some(url) = url else {
            return WKNavigationActionPolicy::Cancel;
        };
        let may = match main {
            true => stays(files, &url),
            false => !url.starts_with("file:") || files.is_some_and(|files| files.allows(&url)),
        };
        if may {
            return WKNavigationActionPolicy::Allow;
        }
        // A file keeps its tab. Its scripts may open one other page, a click
        // always does.
        // SAFETY: This is the UI thread.
        let clicked = unsafe { action.navigationType() } == WKNavigationType::LinkActivated;
        let first = !state.followed.replace(true);
        if main && files.is_some() && (first || clicked) {
            state.reporter.ask(Ask::Follow(url));
        }
        WKNavigationActionPolicy::Cancel
    }

    /// The right to go on, for a bad certificate that the user accepted.
    fn exception(
        &self,
        challenge: &NSURLAuthenticationChallenge,
    ) -> Option<Retained<NSURLCredential>> {
        let space = challenge.protectionSpace();
        // SAFETY: A constant of the system.
        let method = unsafe { NSURLAuthenticationMethodServerTrust };
        if !space.authenticationMethod().isEqualToString(method) {
            return None;
        }
        // SAFETY: Such a question comes with the certificates of the server.
        let trust: Option<Retained<SecTrust>> = unsafe { msg_send![&*space, serverTrust] };
        let trust = trust?;
        let certificate = first(&trust, space.host().to_string())?;
        let state = self.ivars();
        let accepted = state.trust.accepts(&certificate, now());
        (state.seen.borrow_mut()).insert(certificate.host.clone(), certificate);
        accepted.then(|| {
            // SAFETY: This method takes what the question came with.
            unsafe { msg_send![NSURLCredential::class(), credentialForTrust: &*trust] }
        })
    }

    /// WebKit asks only once for each connection. A page can come through an
    /// old one after the user took the exception back.
    fn look(&self, view: &WKWebView) {
        let state = self.ivars();
        // SAFETY: This is the UI thread.
        let trust: Option<Retained<SecTrust>> = unsafe { msg_send![view, serverTrust] };
        let url = address(view).unwrap_or_default();
        let certificate = trust
            .zip(host(&url))
            .and_then(|(trust, host)| first(&trust, host));
        let Some(certificate) = certificate.filter(|it| state.trust.refuses(it, now())) else {
            return;
        };
        state.current.set(ptr::null());
        // SAFETY: This is the UI thread.
        unsafe { view.stopLoading() };
        self.tell(Phase::Failed(Failure {
            url,
            code: certificate.error.clone(),
            certificate: Some(certificate),
            kept: false,
        }));
    }

    fn failed(&self, view: &WKWebView, load: Option<&WKNavigation>, error: &NSError, early: bool) {
        let state = self.ivars();
        if state.current.get() != place(load) {
            return;
        }
        let (number, domain) = (error.code(), error.domain().to_string());
        let web = domain == "NSURLErrorDomain";
        let replaced = domain == "WebKitErrorDomain" && REPLACED.contains(&number);
        if replaced || web && number == CANCELED {
            return self.tell(Phase::Done);
        }
        let url = state.url.borrow().clone();
        let bad = web && certificates::is_certificate(number);
        let certificate =
            (host(&url).filter(|_| bad)).and_then(|host| state.seen.borrow().get(&host).cloned());
        if let Some(certificate) = &certificate {
            state.trust.note(certificate.clone());
        }
        let code = match &certificate {
            Some(certificate) => certificate.error.clone(),
            None if web => certificates::code(number, reason(error)).to_owned(),
            None => "ERR_FAILED".to_owned(),
        };
        self.tell(Phase::Failed(Failure {
            kept: early && address(view).is_some_and(|shown| shown != url),
            url,
            code,
            certificate,
        }));
    }
}

/// Hears of the loads of a page as long as it lives.
pub struct Loads {
    view: Retained<WKWebView>,
    watcher: Retained<Watcher>,
}

impl Loads {
    pub fn new(
        view: Retained<WKWebView>,
        files: Option<Files>,
        trust: Rc<Trust>,
        rights: &Rights,
        reporter: &Reporter,
    ) -> Result<Self> {
        let panels = Panels::attach(&view, reporter)?;
        let wishes = Wishes::attach(&view, rights.clone(), reporter)?;
        let main = MainThreadMarker::new().context("Expected the UI thread")?;
        // SAFETY: This is the UI thread. WebKit does not keep the delegate, and
        // `Drop` ends the watch before it goes away.
        unsafe {
            let watcher = Watcher::alloc(main).set_ivars(State {
                files,
                trust,
                reporter: reporter.clone(),
                panels,
                wishes,
                before: view.navigationDelegate(),
                followed: Cell::new(false),
                current: Cell::new(ptr::null()),
                url: RefCell::default(),
                seen: RefCell::default(),
            });
            let watcher: Retained<Watcher> = msg_send![super(watcher), init];
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*watcher)));
            for path in WATCHED {
                view.addObserver_forKeyPath_options_context(
                    &watcher,
                    &NSString::from_str(path),
                    NSKeyValueObservingOptions::empty(),
                    ptr::null_mut(),
                );
            }
            Ok(Self { view, watcher })
        }
    }

    /// The address that was loaded last, whether it came or not.
    pub fn last(&self) -> String {
        self.watcher.ivars().url.borrow().clone()
    }
}

impl Drop for Loads {
    fn drop(&mut self) {
        // SAFETY: This is the UI thread, and `new` added the same ones.
        unsafe {
            for path in WATCHED {
                (self.view).removeObserver_forKeyPath(&self.watcher, &NSString::from_str(path));
            }
            self.view.setNavigationDelegate(None);
        }
        self.watcher.ivars().wishes.detach(&self.view);
    }
}
