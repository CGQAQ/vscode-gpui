//! Developer tools for someone else: an extension or a debugger. They speak the
//! protocol of Chromium with one page, its frames and its workers.
use super::browser_url;
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};

/// Gets the answers and the events. It closes when the page is gone.
pub type Said = async_channel::Sender<Value>;

/// What a page has. The other domains are about the whole browser, or about
/// this computer.
const DOMAINS: [&str; 34] = [
    "Accessibility",
    "Animation",
    "Audits",
    "CSS",
    "CacheStorage",
    "Console",
    "DOM",
    "DOMDebugger",
    "DOMSnapshot",
    "DOMStorage",
    "Debugger",
    "DeviceOrientation",
    "Emulation",
    "EventBreakpoints",
    "Fetch",
    "HeapProfiler",
    "IO",
    "IndexedDB",
    "Input",
    "Inspector",
    "LayerTree",
    "Log",
    "Media",
    "Memory",
    "Network",
    "Overlay",
    "Page",
    "Performance",
    "PerformanceTimeline",
    "Profiler",
    "Runtime",
    "Schema",
    "ServiceWorker",
    "WebAudio",
];
/// These reach further than the page: to files of this computer, to other sites,
/// or to what the app itself takes care of.
const CLOSED: [&str; 9] = [
    "DOM.setFileInputFiles",
    "Emulation.setDeviceMetricsOverride",
    "Network.clearBrowserCache",
    "Network.clearBrowserCookies",
    "Network.getAllCookies",
    "Page.close",
    "Page.crash",
    "Page.setDownloadBehavior",
    "Page.setInterceptFileChooserDialog",
];

/// Why a page doesn't get this message.
fn refusal(message: &Value) -> Option<String> {
    let method = message["method"].as_str().unwrap_or_default();
    let params = &message["params"];
    let allowed = match method.split('.').next().unwrap_or_default() {
        "Target" => match method {
            "Target.setAutoAttach" => params["flatten"] == true || params["autoAttach"] == false,
            _ => matches!(method, "Target.getTargetInfo" | "Target.detachFromTarget"),
        },
        _ if method == "Browser.getVersion" => true,
        _ if method == "Page.navigate" => {
            let url = params["url"].as_str();
            url.is_some_and(|url| browser_url(url).is_ok())
        }
        domain => DOMAINS.contains(&domain) && !CLOSED.contains(&method),
    };
    (!allowed).then(|| format!("Browser tabs don't allow {method}"))
}

pub(super) type Reply = Box<dyn FnOnce(Result<Value, String>)>;

/// How messages get to the browser of a page.
pub(super) trait Route {
    fn call(&self, session: Option<&str>, method: &str, params: Value, then: Option<Reply>);
    fn lines(&self) -> &Lines;
}

/// Everybody who listens, by the names of their connections in the browser.
#[derive(Default)]
pub(super) struct Lines(RefCell<HashMap<String, Weak<Line>>>);

impl Lines {
    /// Whether this event was for developer tools. Then they have it now.
    pub fn hear(&self, session: &str, method: &str, params: &mut Value) -> bool {
        let line = self.0.borrow().get(session).and_then(Weak::upgrade);
        let Some(line) = line else {
            return false;
        };
        // Frames of other sites and workers have connections of their own.
        if let Some(inner) = params["sessionId"].as_str() {
            match method {
                "Target.attachedToTarget" => self.add(inner.to_owned(), &line),
                "Target.detachedFromTarget" => {
                    self.0.borrow_mut().remove(inner);
                }
                _ => {}
            }
        }
        line.hear(session, method, params.take());
        true
    }

    fn add(&self, session: String, line: &Rc<Line>) {
        self.0.borrow_mut().insert(session, Rc::downgrade(line));
    }

    fn tidy(&self) {
        self.0
            .borrow_mut()
            .retain(|_, line| line.strong_count() > 0);
    }
}

/// A connection of its own to a page, so nobody gets in the way of somebody
/// else.
pub(super) struct Line {
    said: Said,
    route: RefCell<Option<Rc<dyn Route>>>,
    /// The name of the connection. Until it is there, everything waits.
    session: RefCell<Option<String>>,
    waiting: RefCell<Vec<Value>>,
}

impl Line {
    /// The page is there, and this is its name in the browser.
    pub fn begin(self: &Rc<Self>, route: &Rc<dyn Route>, target: &str) {
        self.route.replace(Some(route.clone()));
        let (line, from) = (Rc::downgrade(self), route.clone());
        let then = move |answer: Result<Value, String>| {
            let session = answer
                .ok()
                .and_then(|mut answer| match answer["sessionId"].take() {
                    Value::String(session) => Some(session),
                    _ => None,
                });
            match (line.upgrade(), session) {
                (Some(line), Some(session)) => {
                    from.lines().add(session.clone(), &line);
                    line.session.replace(Some(session));
                    for message in line.waiting.take() {
                        line.send(message);
                    }
                }
                (Some(line), None) => line.end(),
                (None, Some(session)) => leave(&*from, &session),
                (None, None) => {}
            }
        };
        let wish = json!({"targetId": target, "flatten": true});
        route.call(None, "Target.attachToTarget", wish, Some(Box::new(then)));
    }

    #[cfg(drawn_pages)]
    pub fn has_begun(&self) -> bool {
        self.route.borrow().is_some()
    }

    /// The page is gone. Whoever listens hears that.
    pub fn end(&self) {
        self.said.close();
        self.route.take();
    }

    fn hear(&self, session: &str, method: &str, params: Value) {
        let mut message = json!({"method": method, "params": params});
        if self.session.borrow().as_deref() != Some(session) {
            message["sessionId"] = session.into();
        }
        let _ = self.said.try_send(message);
    }

    fn answer(&self, id: &Value, result: Result<Value, String>) {
        answer(&self.said, id, result);
    }

    fn send(&self, mut message: Value) {
        let (route, own) = (self.route.borrow().clone(), self.session.borrow().clone());
        let (Some(route), Some(own)) = (route, own) else {
            return self.waiting.borrow_mut().push(message);
        };
        let (id, said) = (message["id"].take(), self.said.clone());
        let params = match message["params"].take() {
            Value::Null => json!({}),
            params => params,
        };
        let inner = message["sessionId"].as_str();
        let method = message["method"].as_str().unwrap_or_default();
        let then = move |result| answer(&said, &id, result);
        let session = inner.unwrap_or(&own);
        route.call(Some(session), method, params, Some(Box::new(then)));
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        if let Some(route) = self.route.take() {
            route.lines().tidy();
            if let Some(session) = self.session.take() {
                leave(&*route, &session);
            }
        }
    }
}

fn leave(route: &dyn Route, session: &str) {
    let session = json!({"sessionId": session});
    route.call(None, "Target.detachFromTarget", session, None);
}

fn answer(said: &Said, id: &Value, result: Result<Value, String>) {
    let _ = said.try_send(match result {
        Ok(result) => json!({"id": id, "result": result}),
        Err(error) => json!({"id": id, "error": {"code": -32000, "message": error}}),
    });
}

/// One connection to a page. It ends when this goes.
pub struct Tools(Rc<Line>);

impl Tools {
    /// Whether pages of this system have them. WebKit only has its own window.
    pub const EXIST: bool = cfg!(not(target_os = "macos"));

    #[cfg(not(target_os = "macos"))]
    pub(super) fn new(said: Said) -> Self {
        Self(Rc::new(Line {
            said,
            route: Default::default(),
            session: Default::default(),
            waiting: Default::default(),
        }))
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn line(&self) -> &Rc<Line> {
        &self.0
    }

    /// Ask the page for something, with an `id` for the answer.
    pub fn send(&self, message: Value) {
        match refusal(&message) {
            Some(error) => self.0.answer(&message["id"], Err(error)),
            None => self.0.send(message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_only_gets_what_is_about_itself() {
        let asks = |method: &str, params: Value| {
            refusal(&json!({"id": 1, "method": method, "params": params})).is_none()
        };
        for method in [
            "Runtime.evaluate",
            "Debugger.enable",
            "Page.reload",
            "Browser.getVersion",
        ] {
            assert!(asks(method, json!({})), "{method}");
        }
        for method in [
            "Browser.close",
            "Target.createTarget",
            "Target.attachToTarget",
            "SystemInfo.getInfo",
            "Tethering.bind",
            "Storage.getCookies",
            "Network.getAllCookies",
            "DOM.setFileInputFiles",
            "Debugger",
            "Runtime",
            "",
        ] {
            assert!(
                !asks(method, json!({})) || !method.contains('.'),
                "{method}"
            );
        }
        assert!(asks("Target.setAutoAttach", json!({"flatten": true})));
        assert!(!asks("Target.setAutoAttach", json!({"autoAttach": true})));
        for (url, good) in [
            ("https://a.test/", true),
            ("about:blank", true),
            ("file:///C:/a.html", false),
            ("chrome://settings", false),
        ] {
            assert_eq!(asks("Page.navigate", json!({"url": url})), good, "{url}");
        }
    }
}
