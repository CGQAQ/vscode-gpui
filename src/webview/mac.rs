//! GPUI places a WKWebView below its own view, and gives it back when the last
//! handle goes. So a page leaves one window before another one shows it.
use super::*;
use anyhow::Context as _;
use block2::RcBlock;
use gpui::{Action, FocusHandle, Focusable, IntoElement, NativeView, WindowId, rgb};
use objc2::{MainThreadMarker, runtime::AnyObject};
use objc2_foundation::{NSError, NSString, ns_string};
use objc2_web_kit::{WKContentWorld, WKWebView};
use std::{any::TypeId, cell::RefCell, collections::HashMap, ptr::NonNull, rc::Rc};
use wry::{WebView, WebViewExtMacOS};

/// Runs a script beside those of the page, which can't see or change it. The
/// answer is missing if the script did not give a text.
pub(in crate::webview) fn evaluate(
    view: &WKWebView,
    script: &str,
    done: impl Fn(Option<String>) + 'static,
) -> Result<()> {
    let main = MainThreadMarker::new().context("Expected the UI thread")?;
    let done = RcBlock::new(move |value: *mut AnyObject, _: *mut NSError| {
        // SAFETY: WebKit passes null or an object that outlives this call.
        let text = unsafe { value.as_ref() }.and_then(|value| value.downcast_ref::<NSString>());
        done(text.map(ToString::to_string));
    });
    // SAFETY: The view is live on the UI thread and copies the block.
    unsafe {
        let world = WKContentWorld::worldWithName(ns_string!("code-gpui"), main);
        view.evaluateJavaScript_inFrame_inContentWorld_completionHandler(
            &NSString::from_str(script),
            None,
            &world,
            Some(&done),
        );
    }
    Ok(())
}

pub(in crate::webview) struct Child {
    /// Missing only if the page could not go to a window.
    view: Option<NativeView>,
    home: WindowId,
    focus: FocusHandle,
    /// The commands whose keys the page never gets, in any window.
    reserved: RefCell<HashMap<TypeId, fn(&NativeView)>>,
}

fn place(browser: &WebView, window: &mut Window, cx: &mut App) -> Result<NativeView> {
    let view = browser.webview();
    guard::guard(&view)?;
    view.removeFromSuperview();
    // SAFETY: Wry retains this WKWebView. It has just been detached from
    // the initial parent on the UI thread. GPUI now owns its placement.
    let native = unsafe { NativeView::new(NonNull::from(&*view).cast(), window, cx)? };
    native.set_background(rgb(crate::theme::palette(cx).editor), cx);
    Ok(native)
}

impl Child {
    pub fn new(browser: &Rc<WebView>, window: &mut Window, cx: &mut App) -> Result<Self> {
        Ok(Self {
            view: Some(place(browser, window, cx)?),
            home: window.window_handle().window_id(),
            focus: cx.focus_handle(),
            reserved: RefCell::default(),
        })
    }

    /// Show the page in a window. It tells whether that is another one.
    pub fn enter(
        &mut self,
        browser: &Rc<WebView>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<bool> {
        let home = window.window_handle().window_id();
        if self.home == home {
            return Ok(false);
        }
        let had_focus = self.focus_handle(cx).is_focused(window);
        // The last handle takes the page out of its window.
        (self.view, self.home) = (None, home);
        let view = place(browser, window, cx).context("The page can't go to this window")?;
        self.reserved.borrow().values().for_each(|keep| keep(&view));
        if had_focus {
            window.focus(&view.focus_handle(cx), cx);
        }
        self.view = Some(view);
        Ok(true)
    }

    pub fn reserve<A: Action>(&self) {
        let keep = NativeView::reserve_action::<A>;
        self.view.iter().for_each(keep);
        self.reserved.borrow_mut().insert(TypeId::of::<A>(), keep);
    }

    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        let own = self.view.as_ref().map(|view| view.focus_handle(cx));
        own.unwrap_or_else(|| self.focus.clone())
    }

    pub fn element(&self, _scrolling: bool) -> AnyElement {
        match &self.view {
            Some(view) => view.clone().into_any_element(),
            None => gpui::div().into_any_element(),
        }
    }
}
