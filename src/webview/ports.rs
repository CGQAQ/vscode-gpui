//! Addresses of this computer in the pages of extensions. A page can know a
//! server by a port that is always the same, wherever the server listens.
use url::Url;

/// Pairs of the port that a page names and the one that it gets.
pub(super) type Ports = Vec<(u16, u16)>;

const HERE: [&str; 3] = ["localhost", "127.0.0.1", "0.0.0.0"];

pub(super) fn mapped(address: &str, ports: &[(u16, u16)]) -> Option<String> {
    let mut url = Url::parse(address).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !HERE.contains(&url.host_str()?) {
        return None;
    }
    let named = url.port()?;
    let &(_, real) = ports.iter().find(|(port, _)| *port == named)?;
    if real == named {
        return None;
    }
    url.set_port(Some(real)).ok()?;
    Some(url.into())
}

/// Send the requests of a page to the other ports. The page doesn't notice.
pub(super) fn attach(browser: &wry::WebView, ports: Ports) -> anyhow::Result<()> {
    use ::windows::Win32::Foundation::E_POINTER;
    use ::windows::core::{HSTRING, Interface, PWSTR};
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::{
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL, ICoreWebView2_22,
        },
        WebResourceRequestedEventHandler, take_pwstr,
    };
    use wry::WebViewExtWindows;
    if ports.is_empty() {
        return Ok(());
    }
    let core = browser.webview();
    for (port, _) in &ports {
        for (scheme, host) in ["http", "https"]
            .into_iter()
            .flat_map(|scheme| HERE.map(|host| (scheme, host)))
        {
            let filter = HSTRING::from(format!("{scheme}://{host}:{port}/*"));
            // SAFETY: Called on the UI thread with a live browser.
            unsafe {
                if let Ok(core) = core.cast::<ICoreWebView2_22>() {
                    core.AddWebResourceRequestedFilterWithRequestSourceKinds(
                        &filter,
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                        COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
                    )?;
                } else {
                    core.AddWebResourceRequestedFilter(
                        &filter,
                        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    )?;
                }
            }
        }
    }
    let change = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
        let args = args.ok_or(E_POINTER)?;
        // SAFETY: The arguments are valid while the handler runs.
        unsafe {
            let request = args.Request()?;
            let mut address = PWSTR::null();
            request.Uri(&mut address)?;
            if let Some(address) = mapped(&take_pwstr(address), &ports) {
                request.SetUri(&HSTRING::from(address))?;
            }
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: The browser belongs to the UI thread and owns its handler.
    unsafe { core.add_WebResourceRequested(&change, &mut token)? };
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_named_ports_of_this_computer_become_others() {
        fn there(address: &str) -> Option<String> {
            mapped(address, &[(3000, 4711), (80, 81), (5000, 5000)])
        }
        assert_eq!(
            there("http://localhost:3000/a%20b?c=1#d").as_deref(),
            Some("http://localhost:4711/a%20b?c=1#d")
        );
        for host in ["127.0.0.1", "0.0.0.0"] {
            let real = format!("https://{host}:4711/");
            assert_eq!(there(&format!("https://{host}:3000")), Some(real));
        }
        for other in [
            "http://localhost:5000/",
            "http://localhost:3001/",
            "http://localhost/",
            "http://example.com:3000/",
            "http://localhost.example.com:3000/",
            "ws://localhost:3000/",
            "nonsense",
        ] {
            assert_eq!(there(other), None, "{other}");
        }
    }
}
