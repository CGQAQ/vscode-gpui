//! The context menu of a page comes from the workbench, so it needs to know
//! where the page is, and does for it what the menu of the browser did.
use super::*;
#[cfg(target_os = "macos")]
use crate::webview::zoom as zoom_of;
use gpui::{Pixels, Point, canvas, div, prelude::*};

/// Without this, a page keeps the menu of the browser.
pub(super) const START: &str = "window.__gpuiMenu?.()";

impl Panel {
    pub(super) fn placed(&self, native: AnyElement) -> AnyElement {
        let origin = self.origin.clone();
        #[cfg(target_os = "macos")]
        let (browser, zoom) = (self.browser.clone(), self.zoom.clone());
        let place = canvas(
            move |bounds, _window, _| {
                origin.set(bounds.origin);
                // WebKit doesn't know that the window is larger than usual.
                #[cfg(target_os = "macos")]
                {
                    let wanted = zoom_of(_window);
                    if zoom.replace(wanted) != wanted
                        && let Ok(view) = browser.native()
                        && let Err(error) = view.zoom(wanted)
                    {
                        eprintln!("Webview zoom failed: {error}");
                    }
                }
            },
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
        #[cfg(drawn_pages)]
        if let Some(page) = self.browser.page() {
            page.edit(match what {
                Clipboard::Cut => "cut",
                Clipboard::Copy => "copy",
                Clipboard::Paste => "paste",
            });
            return Ok(());
        }
        #[cfg(native_pages)]
        let browser = self.browser.native()?;
        #[cfg(native_pages)]
        browser.focus()?;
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
                browser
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
            let view = browser.webview();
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
