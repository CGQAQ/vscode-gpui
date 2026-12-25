//! The context menu of a page comes from the workbench, so it needs to know
//! where the page is, and does for it what the menu of the browser did.
use super::*;
use gpui::{Pixels, Point, canvas, div, prelude::*};

/// Without this, a page keeps the menu of the browser.
pub(super) const START: &str = "window.__gpuiMenu?.()";

impl Panel {
    pub(super) fn placed(&self, native: AnyElement) -> AnyElement {
        let origin = self.origin.clone();
        let place = canvas(
            move |bounds, _, _| origin.set(bounds.origin),
            |_, (), _, _| {},
        );
        (div().relative().size_full())
            .child(place.absolute().size_full())
            .child(native)
            .into_any_element()
    }

    /// Where the page was drawn in the window.
    pub fn origin(&self) -> Point<Pixels> {
        self.origin.get()
    }

    /// Scripts may not read the clipboard, so this goes to the browser.
    pub fn clipboard(&self, what: Clipboard) -> Result<()> {
        self.browser.focus()?;
        #[cfg(windows)]
        {
            use ::windows::core::HSTRING;
            use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
            use wry::WebViewExtWindows;
            let command = match what {
                Clipboard::Cut => "cut",
                Clipboard::Copy => "copy",
                Clipboard::Paste => "paste",
            };
            let event = serde_json::json!({"type":"rawKeyDown","commands":[command]});
            let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|status, _| {
                if let Err(error) = status {
                    eprintln!("Webview command failed: {error}");
                }
                Ok(())
            }));
            // SAFETY: the view is live on the UI thread and owns its handler.
            unsafe {
                self.browser
                    .controller()
                    .CoreWebView2()?
                    .CallDevToolsProtocolMethod(
                        &HSTRING::from("Input.dispatchKeyEvent"),
                        &HSTRING::from(event.to_string()),
                        &done,
                    )?;
            }
        }
        #[cfg(target_os = "macos")]
        {
            use objc2::{msg_send, runtime::AnyObject};
            use wry::WebViewExtMacOS;
            let view = self.browser.webview();
            let sender: Option<&AnyObject> = None;
            // SAFETY: WKWebView has the edit actions of a responder. They
            // take any sender and return nothing.
            unsafe {
                let _: () = match what {
                    Clipboard::Cut => msg_send![&*view, cut: sender],
                    Clipboard::Copy => msg_send![&*view, copy: sender],
                    Clipboard::Paste => msg_send![&*view, paste: sender],
                };
            }
        }
        Ok(())
    }
}
