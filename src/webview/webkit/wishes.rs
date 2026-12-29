//! What pages of browser tabs want that WebKit does not give them on macOS: the
//! location, notifications, and the clipboard without another click. A script of
//! ours takes the place of these functions and asks here.
use super::{location::Finder, panels::site, *};
use crate::webview::{Ask, End, Notice, Paste, Reporter, Request, Right};
use block2::DynBlock;
use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_web_kit::{
    WKContentWorld, WKScriptMessage, WKScriptMessageHandlerWithReply, WKUserContentController,
};
use serde_json::{Value, json};
use std::{cell::RefCell, collections::BTreeMap, ptr, rc::Rc};

const SCRIPT: &str = include_str!("../site.js");
/// Pages find our script under this name.
const NAME: &str = "gpuiAsk";

/// What sites may do, and what not. All tabs with the same storage share it.
pub type Rights = Rc<RefCell<BTreeMap<(String, Right), bool>>>;

/// The script with what it has to know before the page runs.
fn script(rights: &BTreeMap<(String, Right), bool>) -> String {
    let mut known: BTreeMap<&str, BTreeMap<Right, bool>> = BTreeMap::new();
    for ((origin, right), yes) in rights {
        known.entry(origin).or_default().insert(*right, *yes);
    }
    format!("{}(null, {});", SCRIPT.trim_end(), json!(known))
}

pub struct State {
    reporter: Reporter,
    rights: Rights,
    finder: Retained<Finder>,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CodeGpuiTabWishes"]
    #[ivars = State]
    struct Port;

    unsafe impl NSObjectProtocol for Port {}

    unsafe impl WKScriptMessageHandlerWithReply for Port {
        #[unsafe(method(userContentController:didReceiveScriptMessage:replyHandler:))]
        fn hears(
            &self,
            _: &WKUserContentController,
            message: &WKScriptMessage,
            answer: &DynBlock<dyn Fn(*mut AnyObject, *mut NSString)>,
        ) {
            let answer = answer.copy();
            self.asked(message, move |value| {
                let text = NSString::from_str(&value.to_string());
                let text: *const NSString = Retained::as_ptr(&text);
                answer.call((text.cast_mut().cast(), ptr::null_mut()));
            });
        }
    }
);

/// Whether somebody works in this page.
fn is_used(view: &WKWebView) -> bool {
    let window = view.window().filter(|window| window.isKeyWindow());
    let first = window.and_then(|window| window.firstResponder());
    first.is_some_and(|first| ptr::addr_eq(Retained::as_ptr(&first), view))
}

impl Port {
    fn asked(&self, message: &WKScriptMessage, answer: impl FnOnce(Value) + 'static) {
        let state = self.ivars();
        // SAFETY: This is the UI thread.
        let (body, view, from) = unsafe {
            let from = message.frameInfo().securityOrigin();
            (message.body(), message.webView(), from)
        };
        let wish = body.downcast_ref::<NSString>().map(ToString::to_string);
        let wish: Value = serde_json::from_str(&wish.unwrap_or_default()).unwrap_or_default();
        let key = || wish["key"].as_str().unwrap_or_default().to_owned();
        let site = view.as_ref().and_then(|view| site(&from, view));
        let (Some(view), Some(site)) = (view, site) else {
            return answer(Value::Null);
        };
        match wish["type"].as_str() {
            Some("right") => {
                let right = serde_json::from_value::<Right>(wish["right"].clone()).ok();
                // WebKit itself asks for the others.
                let ours = [Right::Location, Right::Clipboard, Right::Notifications];
                let Some(right) = right.filter(|right| ours.contains(right)) else {
                    return answer(Value::Null);
                };
                let (rights, place) = (state.rights.clone(), (site.clone(), right));
                let request = Request::new(site, right, move |verdict| {
                    let decision = verdict.decision();
                    set(&rights, place, decision);
                    answer(json!(decision));
                });
                state.reporter.ask(Ask::Permission(request));
            }
            Some("place") => {
                let may = state.rights.borrow().get(&(site, Right::Location)) == Some(&true);
                match may {
                    true => {
                        let after = wish["after"].as_f64().unwrap_or_default();
                        state.finder.find(key(), after, answer);
                    }
                    false => answer(json!({"code": 1, "message": "User denied Geolocation"})),
                }
            }
            Some("noplace") => {
                let key = key();
                state.finder.forget(|known| known == key);
                answer(Value::Null);
            }
            Some("notify") => {
                let notice = Notice::new(site, &wish, move |end: End| answer(json!(end)));
                state.reporter.ask(Ask::Notify(notice));
            }
            Some("unnotify") => {
                state.reporter.ask(Ask::Unnotify(key()));
                answer(Value::Null);
            }
            Some("paste") if is_used(&view) => {
                let paste = Paste::new(site, move |text| answer(json!(text)));
                state.reporter.ask(Ask::Paste(paste));
            }
            _ => answer(Value::Null),
        }
    }
}

/// Without a decision the site has to ask again.
pub fn set(rights: &Rights, place: (String, Right), decision: Option<bool>) {
    let mut rights = rights.borrow_mut();
    match decision {
        Some(yes) => rights.insert(place, yes),
        None => rights.remove(&place),
    };
}

/// Hears a page as long as it lives.
pub struct Wishes {
    port: Retained<Port>,
    /// The script that the next page starts with.
    script: RefCell<String>,
}

impl Wishes {
    pub fn attach(view: &WKWebView, rights: Rights, reporter: &Reporter) -> Result<Self> {
        let main = MainThreadMarker::new().context("Expected the UI thread")?;
        let port = Port::alloc(main).set_ivars(State {
            reporter: reporter.clone(),
            rights,
            finder: Finder::new(main),
        });
        // SAFETY: This is the UI thread, and `init` of NSObject takes nothing.
        // Pages have the name in their own world, because our script runs there.
        let port = unsafe {
            let port: Retained<Port> = msg_send![super(port), init];
            let scripts = view.configuration().userContentController();
            scripts.addScriptMessageHandlerWithReply_contentWorld_name(
                ProtocolObject::from_ref(&*port),
                &WKContentWorld::pageWorld(main),
                &NSString::from_str(NAME),
            );
            port
        };
        let wishes = Self {
            port,
            script: RefCell::default(),
        };
        wishes.renew(view)?;
        Ok(wishes)
    }

    /// Another page loads. It has to know at once what its site may do.
    pub fn renew(&self, view: &WKWebView) -> Result<()> {
        let script = script(&self.port.ivars().rights.borrow());
        if *self.script.borrow() == script {
            return Ok(());
        }
        exchange(
            view,
            |text| text.starts_with(SCRIPT.trim_end()),
            Some(&script),
        )?;
        self.script.replace(script);
        Ok(())
    }

    /// The page before is gone, with its questions.
    pub fn forget(&self) {
        self.port.ivars().finder.forget(|_| true);
    }

    pub fn detach(&self, view: &WKWebView) {
        self.port.ivars().finder.end_all();
        // SAFETY: This is the UI thread, and `attach` added the name.
        unsafe {
            let scripts = view.configuration().userContentController();
            scripts.removeScriptMessageHandlerForName(&NSString::from_str(NAME));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_starts_with_what_its_site_may_do() {
        let rights = Rights::default();
        let place = |right| ("https://a.test".to_owned(), right);
        set(&rights, place(Right::Location), Some(true));
        set(&rights, place(Right::Notifications), Some(false));
        set(&rights, place(Right::Clipboard), Some(true));
        set(&rights, place(Right::Clipboard), None);
        let script = script(&rights.borrow());
        let end = r#"(null, {"https://a.test":{"location":true,"notifications":false}});"#;
        assert!(script.ends_with(end), "{}", &script[script.len() - 200..]);
    }
}
