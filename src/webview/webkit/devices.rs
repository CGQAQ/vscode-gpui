//! Pages on another device. WebKit can draw them with other dots, and a script
//! tells them the rest.
use super::*;
use crate::webview::device;
use objc2::{MainThreadOnly as _, msg_send, runtime::NSObjectProtocol as _, sel};
use objc2_web_kit::{WKUserScript, WKUserScriptInjectionTime};
use serde_json::Value;

/// From now on, and in the page that is there. `None` is as usual.
pub fn tell_device(view: &WKWebView, facts: Option<&Value>) -> Result<()> {
    let main = MainThreadMarker::new().context("Expected the UI thread")?;
    let ratio = facts.and_then(|facts| facts["ratio"].as_f64());
    let script = NSString::from_str(&device::script(facts));
    // SAFETY: This is the UI thread. The method takes a number, and 0 is as
    // usual. Pages get only scripts of the app.
    unsafe {
        if view.respondsToSelector(sel!(_setOverrideDeviceScaleFactor:)) {
            let ratio = ratio.unwrap_or(0.);
            let _: () = msg_send![view, _setOverrideDeviceScaleFactor: ratio];
        }
        // WebKit can only forget all of them.
        let scripts = view.configuration().userContentController();
        let others = scripts.userScripts();
        scripts.removeAllUserScripts();
        for other in &others {
            if !device::is_script(&other.source().to_string()) {
                scripts.addUserScript(&other);
            }
        }
        if facts.is_some() {
            let own = WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(main),
                &script,
                WKUserScriptInjectionTime::AtDocumentStart,
                false,
            );
            scripts.addUserScript(&own);
        }
        view.evaluateJavaScript_completionHandler(&script, None);
    }
    Ok(())
}
