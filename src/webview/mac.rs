//! GPUI places a WKWebView below its own view, and gives it back when the last
//! handle goes. So a page leaves one window before another one shows it.
use super::*;
use anyhow::Context as _;
use gpui::{Action, FocusHandle, Focusable, IntoElement, NativeView, WindowId, rgb};
use std::{any::TypeId, cell::RefCell, collections::HashMap, ptr::NonNull, rc::Rc};
use wry::{WebView, WebViewExtMacOS};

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
