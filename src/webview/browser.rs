//! Ordinary pages have no editor IPC, resource protocol, preload or extension state.
use super::*;
use anyhow::ensure;
use gpui::FocusHandle;
use url::Url;

pub fn browser_url(input: &str) -> Result<String> {
    if input == "about:blank" {
        return Ok(input.into());
    }
    let invalid = "Enter an HTTP or HTTPS address without credentials";
    ensure!(
        input.len() <= 16 * 1024
            && !input.contains(['\\', '\u{2028}', '\u{2029}'])
            && !input.chars().any(char::is_control),
        "{invalid}"
    );
    let authority = input
        .split_once("://")
        .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or_default())
        .unwrap_or_default();
    ensure!(
        !authority.is_empty()
            && !authority.contains('@')
            && !authority.chars().any(char::is_whitespace),
        "{invalid}"
    );
    let url = Url::parse(input)?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.has_host()
            && url.username().is_empty()
            && url.password().is_none(),
        "{invalid}"
    );
    Ok(url.into())
}

pub enum BrowserEvent {
    Load,
    Loaded,
    Location,
    Title(String),
}

#[cfg(any(target_os = "macos", windows))]
mod native {
    use super::*;
    use std::rc::Rc;
    use wry::{NewWindowResponse, PageLoadEvent, WebView, WebViewBuilder};
    #[cfg(windows)]
    use {
        ::windows::core::HSTRING,
        anyhow::Context,
        serde_json::json,
        webview2_com::{
            CallDevToolsProtocolMethodCompletedHandler,
            Microsoft::Web::WebView2::Win32::ICoreWebView2,
        },
        wry::{WebViewBuilderExtWindows, WebViewExtWindows},
    };
    #[cfg(target_os = "macos")]
    use {
        anyhow::Context,
        gpui::{Focusable, IntoElement},
        objc2::{MainThreadMarker, runtime::AnyObject},
        objc2_foundation::{NSError, NSString, ns_string},
        objc2_web_kit::WKContentWorld,
        wry::WebViewExtMacOS,
    };

    /// Ask WebView2 itself. Only the fixed calls in `inspect` use this.
    #[cfg(windows)]
    async fn devtools(view: &ICoreWebView2, method: &str, params: Value) -> Result<Value> {
        let (tx, rx) = async_channel::bounded(1);
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
            move |status, reply: String| {
                let _ = tx.try_send(status.map(|()| reply));
                Ok(())
            },
        ));
        // SAFETY: The view is live on the UI thread and owns its handler.
        unsafe {
            view.CallDevToolsProtocolMethod(
                &HSTRING::from(method),
                &HSTRING::from(params.to_string()),
                &done,
            )?;
        }
        Ok(serde_json::from_str(&rx.recv().await??)?)
    }

    pub struct Browser {
        surface: panel::Surface,
        view: Rc<WebView>,
        #[cfg(windows)]
        _profile: async_channel::Sender<()>,
    }

    impl Browser {
        pub fn new(
            url: &str,
            events: async_channel::Sender<BrowserEvent>,
            window: &mut Window,
            cx: &mut App,
        ) -> Result<Self> {
            let url = browser_url(url)?;
            #[cfg(windows)]
            let (mut context, profile) = windows::profile(cx)?;
            #[cfg(windows)]
            let builder = WebViewBuilder::new_with_web_context(&mut context)
                .with_browser_accelerator_keys(false)
                .with_visible(false);
            #[cfg(target_os = "macos")]
            let builder = WebViewBuilder::new();
            let load = events.clone();
            let view = Rc::new(builder
                .with_focused(false)
                .with_incognito(true)
                .with_devtools(false)
                .with_background_color((31,31,31,255))
                .with_back_forward_navigation_gestures(true)
                .with_navigation_handler(|url| browser_url(&url).is_ok())
                .with_new_window_req_handler(|_,_| NewWindowResponse::Deny)
                .with_download_started_handler(|_,_| false)
                .with_on_page_load_handler(move |event,_| {
                    let _ = load.try_send(BrowserEvent::Load);
                    if matches!(event, PageLoadEvent::Finished) {
                        let _ = load.try_send(BrowserEvent::Loaded);
                    }
                })
                .with_document_title_changed_handler(move |title| {
                    let title = title.chars().filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).take(256).collect();
                    let _ = events.try_send(BrowserEvent::Title(title));
                })
                .with_url(url)
                .build_as_child(window)?);
            let surface = panel::mount(&view, window, cx)?;
            #[cfg(windows)]
            surface.reserve_browser_navigation();
            Ok(Self {
                surface,
                view,
                #[cfg(windows)]
                _profile: profile,
            })
        }
        pub fn element(&self) -> AnyElement {
            #[cfg(target_os = "macos")]
            {
                self.surface.clone().into_any_element()
            }
            #[cfg(windows)]
            self.surface.element(false)
        }
        #[cfg(windows)]
        pub fn exclude_overlay(&self, bounds: gpui::Bounds<gpui::Pixels>) {
            self.surface.exclude_overlay(bounds);
        }
        pub fn focus_handle(&self, cx: &App) -> FocusHandle {
            self.surface.focus_handle(cx)
        }
        pub fn url(&self) -> Result<String> {
            browser_url(&self.view.url()?)
        }
        pub fn navigate(&self, url: &str) -> Result<()> {
            Ok(self.view.load_url(&browser_url(url)?)?)
        }
        pub fn reload(&self) -> Result<()> {
            Ok(self.view.reload()?)
        }
        /// Run one of our own scripts away from the page's scripts. The world
        /// keeps its state until the tab loads another document.
        #[cfg(windows)]
        pub fn inspect(
            &self,
            script: String,
        ) -> Result<impl Future<Output = Result<String>> + use<>> {
            let view = self.view.webview();
            Ok(async move {
                let tree = devtools(&view, "Page.getFrameTree", json!({})).await?;
                let world = devtools(
                    &view,
                    "Page.createIsolatedWorld",
                    json!({"frameId":tree["frameTree"]["frame"]["id"],"worldName":"code-gpui"}),
                )
                .await?;
                let reply = devtools(
                    &view,
                    "Runtime.evaluate",
                    json!({
                        "expression":script,"contextId":world["executionContextId"],
                        "returnByValue":true,"timeout":3000
                    }),
                )
                .await?;
                let text = reply["result"]["value"].as_str();
                Ok(text.context("The page could not be inspected")?.to_owned())
            })
        }
        #[cfg(target_os = "macos")]
        pub fn inspect(
            &self,
            script: String,
        ) -> Result<impl Future<Output = Result<String>> + use<>> {
            let main = MainThreadMarker::new().context("Expected the UI thread")?;
            let (tx, rx) = async_channel::bounded(1);
            let done = block2::RcBlock::new(move |value: *mut AnyObject, _: *mut NSError| {
                // SAFETY: WebKit passes null or an object that outlives this call.
                let text = unsafe { value.as_ref() }
                    .and_then(|value| value.downcast_ref::<NSString>())
                    .map(ToString::to_string);
                let _ = tx.try_send(text);
            });
            // SAFETY: The view is live on the UI thread and copies the block.
            unsafe {
                let world = WKContentWorld::worldWithName(ns_string!("code-gpui"), main);
                self.view
                    .webview()
                    .evaluateJavaScript_inFrame_inContentWorld_completionHandler(
                        &NSString::from_str(&script),
                        None,
                        &world,
                        Some(&done),
                    );
            }
            Ok(async move { rx.recv().await?.context("The page could not be inspected") })
        }
        pub fn history(&self, back: bool) -> Result<()> {
            // SAFETY: Both native handles belong to this live view on the UI thread.
            #[cfg(target_os = "macos")]
            unsafe {
                let view = self.view.webview();
                if back {
                    view.goBack();
                } else {
                    view.goForward();
                }
            }
            #[cfg(windows)]
            unsafe {
                let view = self.view.controller().CoreWebView2()?;
                if back {
                    view.GoBack()?;
                } else {
                    view.GoForward()?;
                }
            }
            Ok(())
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
pub use native::Browser;

#[cfg(not(any(target_os = "macos", windows)))]
pub enum Browser {}

#[cfg(not(any(target_os = "macos", windows)))]
impl Browser {
    pub fn new(
        _: &str,
        _: async_channel::Sender<BrowserEvent>,
        _: &mut Window,
        _: &mut App,
    ) -> Result<Self> {
        anyhow::bail!("Browser tabs require macOS or Windows")
    }
    pub fn element(&self) -> AnyElement {
        match *self {}
    }
    pub fn focus_handle(&self, _: &App) -> FocusHandle {
        match *self {}
    }
    pub fn url(&self) -> Result<String> {
        match *self {}
    }
    pub fn navigate(&self, _: &str) -> Result<()> {
        match *self {}
    }
    pub fn history(&self, _: bool) -> Result<()> {
        match *self {}
    }
    pub fn reload(&self) -> Result<()> {
        match *self {}
    }
    pub fn inspect(&self, _: String) -> Result<std::future::Ready<Result<String>>> {
        match *self {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordinary_browser_navigation_never_inherits_extension_schemes() {
        for url in [
            "file:///etc/hosts",
            "vscode-resource://local/script.js",
            "vscode://extension/command",
            "data:text/html,hello",
            "javascript:alert(1)",
            "blob:https://example.org/id",
            "about:config",
            "https://user:pass@invalid.test",
            "https://@invalid.test",
            "https:///host",
            r"https:\\example.org",
            "https://example.org/\n",
            "https://example.org/\u{2028}",
        ] {
            assert!(browser_url(url).is_err(), "{url}");
        }
        for url in [
            "about:blank",
            "http://127.0.0.1:8123/",
            "https://example.org/test?q=name@example.org#ok",
            "http://[::1]:8080/",
        ] {
            assert_eq!(browser_url(url).unwrap(), url);
        }
        assert_eq!(
            browser_url("https://EXAMPLE.ORG/a b").unwrap(),
            "https://example.org/a%20b"
        );
    }
}
