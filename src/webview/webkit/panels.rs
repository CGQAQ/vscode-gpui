//! What a page of a browser tab asks people on macOS: its messages, files to
//! send, the camera and the microphone, and where its links open.
use super::loads::{address, link};
use super::*;
use crate::webview::{Ask, Reporter, Request, Right, Verdict, origin};
use block2::DynBlock;
use objc2::{
    DefinedClass, MainThreadOnly, Message as _, define_class, msg_send,
    runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSEventModifierFlags, NSModalResponse, NSModalResponseOK,
    NSOpenPanel, NSTextField,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSURL};
use objc2_web_kit::{
    WKFrameInfo, WKMediaCaptureType, WKNavigationAction, WKNavigationType, WKOpenPanelParameters,
    WKPermissionDecision, WKSecurityOrigin, WKUIDelegate, WKWebView, WKWebViewConfiguration,
    WKWindowFeatures,
};
use std::{cell::Cell, ptr};

/// More of a message would not fit on the screen.
const MOST_LETTERS: usize = 2000;
/// WebKit counts the buttons of the mouse in bits.
const MIDDLE: isize = 4;

pub struct State {
    reporter: Reporter,
    /// Whether the page or one of its frames showed a message before, and may
    /// show another one.
    talked: Cell<Option<bool>>,
}

type Decide = RcBlock<dyn Fn(WKPermissionDecision)>;

/// Ask for one right after the other. The page gets all of them or none.
fn ask_rights(reporter: Reporter, site: String, rights: &'static [Right], decide: Decide) {
    let Some((right, others)) = rights.split_first() else {
        return decide.call((WKPermissionDecision::Grant,));
    };
    let (asks, from) = (reporter.clone(), site.clone());
    let request = Request::new(site, *right, move |verdict| match verdict {
        Verdict::Allow | Verdict::Once(true) => ask_rights(reporter, from, others, decide),
        Verdict::Block | Verdict::Once(false) => decide.call((WKPermissionDecision::Deny,)),
    });
    asks.ask(Ask::Permission(request));
}

/// The site that asks. A file asks for itself.
pub fn site(asks: &WKSecurityOrigin, view: &WKWebView) -> Option<String> {
    // SAFETY: This is the UI thread.
    let (scheme, host, port) = unsafe { (asks.protocol(), asks.host(), asks.port()) };
    let url = match (scheme.to_string().as_str(), port) {
        ("file", _) => address(view)?,
        (scheme, 0) => format!("{scheme}://{host}/"),
        (scheme, port) => format!("{scheme}://{host}:{port}/"),
    };
    origin(&url)
}

fn text(message: &NSString) -> String {
    let message = message.to_string();
    let hidden = |c: &char| c.is_control() && !matches!(c, '\n' | '\t');
    message
        .chars()
        .filter(|c| !hidden(c))
        .take(MOST_LETTERS)
        .collect()
}

/// Hears what somebody chose. WebKit ends the app if a page gets no answer,
/// as when its window closes. So this says no when it goes away.
pub struct Reply<T: Default>(Cell<Option<Box<dyn FnOnce(T)>>>);

impl<T: Default> Reply<T> {
    pub fn new(hear: impl FnOnce(T) + 'static) -> Self {
        Self(Cell::new(Some(Box::new(hear))))
    }

    pub fn give(&self, value: T) {
        if let Some(hear) = self.0.take() {
            hear(value);
        }
    }
}

impl<T: Default> Drop for Reply<T> {
    fn drop(&mut self) {
        self.give(T::default());
    }
}

/// Whether it was the first button, and what is in the field.
type Chosen = Reply<(bool, Option<String>)>;

struct Message<'a> {
    text: &'a NSString,
    /// Whether there is a second button.
    asks: bool,
    /// What is in the field, if there is one.
    field: Option<String>,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CodeGpuiTabPanels"]
    #[ivars = State]
    pub struct Panels;

    unsafe impl NSObjectProtocol for Panels {}

    unsafe impl WKUIDelegate for Panels {
        // A window of its own would be outside of the editor.
        #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn opens(
            &self,
            _: &WKWebView,
            _: &WKWebViewConfiguration,
            action: &WKNavigationAction,
            _: &WKWindowFeatures,
        ) -> Option<Retained<WKWebView>> {
            if let Some(url) = link(action) {
                let behind = keys(action) == Some(Place::Behind);
                self.ivars().reporter.ask(Ask::Open { url, behind });
            }
            None
        }

        #[unsafe(method(webViewDidClose:))]
        fn closes(&self, _: &WKWebView) {
            self.ivars().reporter.ask(Ask::Close);
        }

        #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn says(
            &self,
            view: &WKWebView,
            text: &NSString,
            frame: &WKFrameInfo,
            answer: &DynBlock<dyn Fn()>,
        ) {
            let answer = answer.copy();
            let message = Message {
                text,
                asks: false,
                field: None,
            };
            let chosen = Reply::new(move |_| answer.call(()));
            self.show(view, frame, message, chosen);
        }

        #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
        fn asks(
            &self,
            view: &WKWebView,
            text: &NSString,
            frame: &WKFrameInfo,
            answer: &DynBlock<dyn Fn(Bool)>,
        ) {
            let answer = answer.copy();
            let message = Message {
                text,
                asks: true,
                field: None,
            };
            let chosen = Reply::new(move |(yes, _)| answer.call((Bool::new(yes),)));
            self.show(view, frame, message, chosen);
        }

        #[unsafe(method(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:))]
        fn asks_for_text(
            &self,
            view: &WKWebView,
            text: &NSString,
            before: Option<&NSString>,
            frame: &WKFrameInfo,
            answer: &DynBlock<dyn Fn(*mut NSString)>,
        ) {
            let answer = answer.copy();
            let field = Some(before.map(ToString::to_string).unwrap_or_default());
            let message = Message {
                text,
                asks: true,
                field,
            };
            let chosen = Reply::new(move |(yes, text): (bool, Option<String>)| {
                let text = text.filter(|_| yes).map(|text| NSString::from_str(&text));
                let text = text.as_ref().map_or(ptr::null(), Retained::as_ptr);
                answer.call((text.cast_mut(),));
            });
            self.show(view, frame, message, chosen);
        }

        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn sends_files(
            &self,
            view: &WKWebView,
            wanted: &WKOpenPanelParameters,
            _: &WKFrameInfo,
            answer: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>,
        ) {
            let (Some(window), Some(main)) = (view.window(), MainThreadMarker::new()) else {
                return answer.call((ptr::null_mut(),));
            };
            let panel = NSOpenPanel::openPanel(main);
            // SAFETY: This is the UI thread.
            unsafe {
                panel.setAllowsMultipleSelection(wanted.allowsMultipleSelection());
                panel.setCanChooseDirectories(wanted.allowsDirectories());
            }
            panel.setCanChooseFiles(true);
            let (answer, shown) = (answer.copy(), panel.clone());
            let chosen = Reply::new(move |files: Option<Retained<NSArray<NSURL>>>| {
                let files = files.as_ref().map_or(ptr::null(), Retained::as_ptr);
                answer.call((files.cast_mut(),));
            });
            let done = RcBlock::new(move |response: NSModalResponse| {
                chosen.give((response == NSModalResponseOK).then(|| shown.URLs()));
            });
            panel.beginSheetModalForWindow_completionHandler(&window, &done);
        }

        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn wants(
            &self,
            view: &WKWebView,
            asks: &WKSecurityOrigin,
            _: &WKFrameInfo,
            what: WKMediaCaptureType,
            answer: &DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            let Some(site) = site(asks, view) else {
                return answer.call((WKPermissionDecision::Deny,));
            };
            let wanted: &'static [Right] = match what {
                WKMediaCaptureType::Camera => &[Right::Camera],
                WKMediaCaptureType::Microphone => &[Right::Microphone],
                _ => &[Right::Camera, Right::Microphone],
            };
            ask_rights(self.ivars().reporter.clone(), site, wanted, answer.copy());
        }
    }
);

#[derive(Clone, Copy, PartialEq)]
pub enum Place {
    Front,
    Behind,
}

/// Where the tab goes that a click with Cmd or the middle button wants.
pub fn keys(action: &WKNavigationAction) -> Option<Place> {
    // SAFETY: This is the UI thread.
    let (kind, keys, button) = unsafe {
        let kind = action.navigationType();
        (kind, action.modifierFlags(), action.buttonNumber())
    };
    let wants = keys.contains(NSEventModifierFlags::Command) || button == MIDDLE;
    let front = keys.contains(NSEventModifierFlags::Shift);
    (kind == WKNavigationType::LinkActivated && wants).then_some(match front {
        true => Place::Front,
        false => Place::Behind,
    })
}

impl Panels {
    /// WebKit does not keep it, so somebody has to.
    pub fn attach(view: &WKWebView, reporter: &Reporter) -> Result<Retained<Self>> {
        let main = MainThreadMarker::new().context("Expected the UI thread")?;
        let panels = Self::alloc(main).set_ivars(State {
            reporter: reporter.clone(),
            talked: Cell::new(None),
        });
        // SAFETY: This is the UI thread, and `init` of NSObject takes nothing.
        unsafe {
            let panels: Retained<Self> = msg_send![super(panels), init];
            view.setUIDelegate(Some(ProtocolObject::from_ref(&*panels)));
            Ok(panels)
        }
    }

    /// Another page may speak again.
    pub fn listen(&self) {
        self.ivars().talked.take();
    }

    /// The window waits until somebody answers, and so does the page.
    fn show(&self, view: &WKWebView, frame: &WKFrameInfo, message: Message<'_>, chosen: Chosen) {
        let (Some(window), Some(main)) = (view.window(), MainThreadMarker::new()) else {
            return;
        };
        // SAFETY: This is the UI thread.
        let from = unsafe { frame.securityOrigin() };
        let from = site(&from, view);
        let from = from.unwrap_or_else(|| "This page".into());
        let from = from.split_once("://").map_or(&*from, |(_, host)| host);
        let again = match self.ivars().talked.get() {
            Some(false) => return,
            talked => talked.is_some(),
        };
        self.ivars().talked.set(Some(true));
        let alert = NSAlert::new(main);
        alert.setMessageText(&NSString::from_str(&format!("{from} says")));
        alert.setInformativeText(&NSString::from_str(&text(message.text)));
        alert.addButtonWithTitle(&NSString::from_str("OK"));
        if message.asks {
            alert.addButtonWithTitle(&NSString::from_str("Cancel"));
        }
        let field = message.field.map(|text| {
            let place = NSRect::new(NSPoint::new(0., 0.), NSSize::new(260., 24.));
            let field = NSTextField::initWithFrame(NSTextField::alloc(main), place);
            field.setStringValue(&NSString::from_str(&text));
            alert.setAccessoryView(Some(&field));
            alert.window().setInitialFirstResponder(Some(&field));
            field
        });
        // A page could go on forever.
        alert.setShowsSuppressionButton(again);
        let quiet = alert.suppressionButton();
        if let Some(quiet) = &quiet {
            quiet.setTitle(&NSString::from_str("Don't show more messages of this page"));
        }
        let this: Retained<Self> = self.retain();
        let done = RcBlock::new(move |response: NSModalResponse| {
            if again && quiet.as_ref().is_some_and(|quiet| quiet.state() != 0) {
                this.ivars().talked.set(Some(false));
            }
            let text = field.as_ref().map(|field| field.stringValue().to_string());
            chosen.give((response == NSAlertFirstButtonReturn, text));
        });
        alert.beginSheetModalForWindow_completionHandler(&window, Some(&done));
    }
}
