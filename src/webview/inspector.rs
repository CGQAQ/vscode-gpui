//! The developer tools of WebKit. Only Safari has a public way to show them, so
//! this first asks whether this macOS still knows the other one.
use anyhow::{Context as _, Result, ensure};
use objc2::{
    MainThreadMarker, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObjectProtocol as _},
    sel,
};
use objc2_app_kit::NSView;
use objc2_web_kit::WKWebView;
use std::cell::OnceCell;

thread_local! {
    /// No page is in this view. WebKit does not keep it, so the app does.
    static NOWHERE: OnceCell<Retained<NSView>> = const { OnceCell::new() };
}

/// WebKit then has them in the menu of the page, and Safari in its own.
pub fn allow(view: &WKWebView) {
    // SAFETY: This is the UI thread. The method takes a yes or a no.
    unsafe {
        view.setInspectable(true);
        let preferences = view.configuration().preferences();
        if preferences.respondsToSelector(sel!(_setDeveloperExtrasEnabled:)) {
            let _: () = msg_send![&*preferences, _setDeveloperExtrasEnabled: true];
        }
    }
}

/// Show them in a window of their own, which stays open.
pub fn show(view: &WKWebView) -> Result<()> {
    allow(view);
    ensure!(
        view.respondsToSelector(sel!(_inspector)),
        "This version of macOS only has them in the Develop menu of Safari"
    );
    let main = MainThreadMarker::new().context("Expected the UI thread")?;
    // SAFETY: This is the UI thread. The view knows both methods, which take
    // and give such objects.
    unsafe {
        // GPUI places the page, so there is no room for the tools beside it.
        // They only go beside a view that is large enough.
        if view.respondsToSelector(sel!(_setInspectorAttachmentView:)) {
            NOWHERE.with(|nowhere| {
                let nowhere = nowhere.get_or_init(|| NSView::new(main));
                let _: () = msg_send![view, _setInspectorAttachmentView: &**nowhere];
            });
        }
        let tools: Option<Retained<AnyObject>> = msg_send![view, _inspector];
        let tools = tools.context("The page has none")?;
        let _: () = msg_send![&*tools, show];
    }
    Ok(())
}
