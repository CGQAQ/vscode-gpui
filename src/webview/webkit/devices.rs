//! Pages on another device. WebKit can draw them with other dots, and a script
//! tells them the rest.
use super::*;
use crate::webview::device;
use objc2::{msg_send, runtime::NSObjectProtocol as _, sel};
use serde_json::Value;

/// From now on, and in the page that is there. `None` is as usual.
pub fn tell_device(view: &WKWebView, facts: Option<&Value>) -> Result<()> {
    let ratio = facts.and_then(|facts| facts["ratio"].as_f64());
    let script = device::script(facts);
    exchange(view, device::is_script, facts.map(|_| &*script))?;
    // SAFETY: This is the UI thread. The method takes a number, and 0 is as
    // usual. Pages get only scripts of the app.
    unsafe {
        if view.respondsToSelector(sel!(_setOverrideDeviceScaleFactor:)) {
            let ratio = ratio.unwrap_or(0.);
            let _: () = msg_send![view, _setOverrideDeviceScaleFactor: ratio];
        }
        view.evaluateJavaScript_completionHandler(&NSString::from_str(&script), None);
    }
    Ok(())
}
