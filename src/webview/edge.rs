//! What WebView2 says about a page beyond what Wry passes on: how a load
//! ended, bad certificates, icons, menus, and the files a page asks for.
use super::*;
use crate::webview::{Download, Request, Right, Verdict, origin};
use ::windows::{
    Win32::{Foundation::E_POINTER, System::Com::IStream, UI::Shell::SHCreateMemStream},
    core::{BOOL, HSTRING, Interface, PWSTR, w},
};
use anyhow::Result;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use wry::{WebView, WebViewExtWindows};

/// The switches of Wry, and no hidden attempts to load a page again.
pub(super) const ARGS: &str =
    "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --disable-auto-reload";
const MOST_ICON_BYTES: usize = 256 * 1024;

type Reply = ::windows::core::Result<()>;

#[path = "edge/asks.rs"]
mod asks;
pub(in crate::webview) use asks::{clear, set_right};
#[path = "edge/tools.rs"]
mod tools;
pub(in crate::webview) use tools::open as tools;

/// Ask WebView2 itself. Only our own fixed calls use this.
pub(in crate::webview) async fn ask(
    view: &ICoreWebView2,
    method: &str,
    params: Value,
) -> Result<Value> {
    let (tx, rx) = async_channel::bounded(1);
    call(view, method, &params, move |reply| {
        let _ = tx.try_send(reply);
    })?;
    Ok(serde_json::from_str(&rx.recv().await??)?)
}

/// The same without waiting for an answer.
pub(in crate::webview) fn tell(view: &ICoreWebView2, method: &str, params: &Value) -> Result<()> {
    call(view, method, params, |_| {})
}

/// Try the script for WebKit. Each page runs all of them, and the last counts.
#[cfg(feature = "smoke")]
pub(super) fn tell_device(view: &ICoreWebView2, facts: Option<&Value>) -> Result<()> {
    let script = HSTRING::from(crate::webview::device::script(facts));
    // SAFETY: The view is live on the UI thread and copies the text.
    unsafe {
        view.AddScriptToExecuteOnDocumentCreated(&script, None)?;
        view.ExecuteScript(&script, None)?;
    }
    Ok(())
}

fn call(
    view: &ICoreWebView2,
    method: &str,
    params: &Value,
    done: impl FnOnce(::windows::core::Result<String>) + 'static,
) -> Result<()> {
    let done =
        CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |status, reply| {
            done(status.map(|()| reply));
            Ok(())
        }));
    // SAFETY: The view is live on the UI thread and owns its handler.
    unsafe {
        view.CallDevToolsProtocolMethod(
            &HSTRING::from(method),
            &HSTRING::from(params.to_string()),
            &done,
        )?;
    }
    Ok(())
}

/// The number of a page in the history of its tab, and its address.
pub(super) async fn entry(view: &ICoreWebView2) -> Result<(i64, String)> {
    let history = ask(view, "Page.getNavigationHistory", json!({})).await?;
    let current = history["currentIndex"].as_u64().unwrap_or_default();
    let entry = &history["entries"][current as usize];
    let id = entry["id"].as_i64().context("The tab has no page")?;
    Ok((id, entry["url"].as_str().unwrap_or_default().to_owned()))
}

pub(super) fn ways(view: &ICoreWebView2) -> Result<(bool, bool)> {
    let (mut back, mut forward) = (BOOL(0), BOOL(0));
    // SAFETY: The view is live on the UI thread.
    unsafe {
        view.CanGoBack(&mut back)?;
        view.CanGoForward(&mut forward)?;
    }
    Ok((back.as_bool(), forward.as_bool()))
}

/// The name of this browser, as sites get it.
pub(super) fn agent(view: &ICoreWebView2) -> Result<String> {
    // SAFETY: The view is live on the UI thread.
    unsafe {
        let settings = view.Settings()?.cast::<ICoreWebView2Settings2>()?;
        Ok(text(|out| settings.UserAgent(out))?)
    }
}

pub(super) fn set_agent(view: &ICoreWebView2, agent: &str) -> Result<()> {
    // SAFETY: The view is live on the UI thread.
    unsafe {
        let settings = view.Settings()?.cast::<ICoreWebView2Settings2>()?;
        settings.SetUserAgent(&HSTRING::from(agent))?;
    }
    Ok(())
}

pub(super) fn title(view: &ICoreWebView2) -> Option<String> {
    // SAFETY: The view is live on the UI thread.
    unsafe { text(|out| view.DocumentTitle(out)).ok() }
}

pub(super) fn forget_certificates(view: &ICoreWebView2) -> Result<()> {
    let done = ClearServerCertificateErrorActionsCompletedHandler::create(Box::new(|_| Ok(())));
    // SAFETY: The view is live on the UI thread and owns its handler.
    unsafe {
        view.cast::<ICoreWebView2_14>()?
            .ClearServerCertificateErrorActions(&done)?;
    }
    Ok(())
}

fn text(read: impl FnOnce(&mut PWSTR) -> Reply) -> ::windows::core::Result<String> {
    let mut text = PWSTR::null();
    read(&mut text)?;
    Ok(take_pwstr(text))
}

/// The names that Chromium gives to what WebView2 tells apart.
fn code(status: COREWEBVIEW2_WEB_ERROR_STATUS) -> &'static str {
    match status {
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT => {
            "ERR_CERT_COMMON_NAME_INVALID"
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED => "ERR_CERT_DATE_INVALID",
        COREWEBVIEW2_WEB_ERROR_STATUS_CLIENT_CERTIFICATE_CONTAINS_ERRORS => {
            "ERR_BAD_SSL_CLIENT_AUTH_CERT"
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED => "ERR_CERT_REVOKED",
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID => "ERR_CERT_AUTHORITY_INVALID",
        COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE => "ERR_ADDRESS_UNREACHABLE",
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => "ERR_CONNECTION_TIMED_OUT",
        COREWEBVIEW2_WEB_ERROR_STATUS_ERROR_HTTP_INVALID_SERVER_RESPONSE => {
            "ERR_INVALID_HTTP_RESPONSE"
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET => "ERR_CONNECTION_RESET",
        COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED => "ERR_INTERNET_DISCONNECTED",
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT => "ERR_CONNECTION_FAILED",
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => "ERR_NAME_NOT_RESOLVED",
        COREWEBVIEW2_WEB_ERROR_STATUS_REDIRECT_FAILED => "ERR_TOO_MANY_REDIRECTS",
        _ => "ERR_FAILED",
    }
}

fn certificate(
    url: &str,
    status: COREWEBVIEW2_WEB_ERROR_STATUS,
    from: &ICoreWebView2Certificate,
) -> ::windows::core::Result<Certificate> {
    let (mut start, mut end) = (0., 0.);
    // SAFETY: The certificate belongs to the event that is being handled.
    let (pem, issuer, subject) = unsafe {
        from.ValidFrom(&mut start)?;
        from.ValidTo(&mut end)?;
        (
            text(|out| from.ToPemEncoding(out))?,
            text(|out| from.Issuer(out))?,
            text(|out| from.Subject(out))?,
        )
    };
    let body: String = (pem.lines())
        .filter(|line| !line.starts_with("-----"))
        .flat_map(|line| line.trim().chars())
        .collect();
    let digest = Sha256::digest(STANDARD.decode(body).unwrap_or_else(|_| pem.into_bytes()));
    let host = Url::parse(url).ok();
    Ok(Certificate {
        host: (host.as_ref().and_then(Url::host_str))
            .unwrap_or_default()
            .to_owned(),
        fingerprint: (digest.iter())
            .map(|byte| format!("{byte:02X}"))
            .collect::<Vec<_>>()
            .join(":"),
        error: code(status).to_owned(),
        issuer: plain(&issuer),
        subject: plain(&subject),
        from: start as i64,
        until: end as i64,
    })
}

/// The bytes of a picture, unless it is too large for an icon.
fn read(stream: &IStream) -> Option<Vec<u8>> {
    let mut bytes = vec![0; MOST_ICON_BYTES + 1];
    let mut size = 0;
    while size < bytes.len() {
        let mut got = 0;
        let rest = &mut bytes[size..];
        // SAFETY: The buffer has room for as many bytes as the call may write.
        let status =
            unsafe { stream.Read(rest.as_mut_ptr().cast(), rest.len() as u32, Some(&mut got)) };
        if status.is_err() {
            return None;
        }
        if got == 0 {
            break;
        }
        size += got as usize;
    }
    bytes.truncate(size);
    (8..=MOST_ICON_BYTES).contains(&size).then_some(bytes)
}

/// The page of Chromium for an error knows its exact name.
const ERROR_NAME: &str =
    "location.protocol === 'chrome-error:' ? String((window.loadTimeDataRaw || {}).errorCode) : ''";

fn error_name(reply: &str) -> Option<String> {
    let reply: Value = serde_json::from_str(reply).ok()?;
    let name = reply["result"]["value"].as_str()?;
    let known = name.starts_with("ERR_")
        && name.len() < 64
        && (name.bytes()).all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
    known.then(|| name.to_owned())
}

struct State {
    files: Option<Files>,
    /// A file led to another page since it was loaded.
    followed: Cell<bool>,
    trust: Rc<Trust>,
    reporter: Reporter,
    /// The load that counts. Others were given up for it.
    current: Cell<u64>,
    url: RefCell<String>,
    refused: RefCell<Option<Certificate>>,
}

pub(super) fn attach(
    view: &WebView,
    files: Option<Files>,
    trust: Rc<Trust>,
    reporter: &Reporter,
) -> Result<()> {
    let core = view.webview();
    let state = Rc::new(State {
        files,
        followed: Cell::default(),
        trust,
        reporter: reporter.clone(),
        current: Cell::new(0),
        url: RefCell::default(),
        refused: RefCell::default(),
    });
    // SAFETY: The view and all handlers live on the window thread. A handler
    // gets the view as an argument, none of them keeps it alive.
    unsafe {
        watch_loads(&core, &state)?;
        watch_certificates(&core, &state)?;
        watch_icon(&core, &state)?;
        watch_files(&core, view.environment(), &state)?;
        watch_menu(&core, &state)?;
        watch_windows(&core, &state)?;
        asks::watch_permissions(&core, &state)?;
        asks::watch_downloads(&core, &state)
    }
}

unsafe fn watch_loads(core: &ICoreWebView2, state: &Rc<State>) -> Result<()> {
    let mut token = 0;
    let starts = state.clone();
    let start = NavigationStartingEventHandler::create(Box::new(move |_, args| {
        let args = args.ok_or(E_POINTER)?;
        let (mut id, mut clicked) = (0, BOOL(0));
        // SAFETY: The arguments are valid while the handler runs.
        let url = unsafe {
            args.NavigationId(&mut id)?;
            args.IsUserInitiated(&mut clicked)?;
            text(|out| args.Uri(out))?
        };
        if !stays(starts.files.as_ref(), &url) {
            // Wry already turned this away. A file keeps its tab. Its scripts
            // may open one other page, a click always does.
            let first = !starts.followed.replace(true);
            if starts.files.is_some() && (first || clicked.as_bool()) {
                starts.reporter.ask(Ask::Follow(url));
            }
            return Ok(());
        }
        starts.followed.set(false);
        starts.current.set(id);
        starts.refused.take();
        starts.url.replace(url.clone());
        starts
            .reporter
            .tell(|news| news.phase = Some(Phase::Loading(url)));
        Ok(())
    }));
    let ends = state.clone();
    let end = NavigationCompletedEventHandler::create(Box::new(move |view, args| {
        let (view, args) = (view.ok_or(E_POINTER)?, args.ok_or(E_POINTER)?);
        let (mut id, mut good) = (0, BOOL(0));
        let mut status = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
        // SAFETY: Both arguments are valid while the handler runs.
        let source = unsafe {
            args.NavigationId(&mut id)?;
            args.IsSuccess(&mut good)?;
            args.WebErrorStatus(&mut status)?;
            text(|out| view.Source(out))?
        };
        if id != ends.current.get() && ends.current.get() != 0 {
            return Ok(());
        }
        let refused = ends.refused.take();
        let given_up = matches!(
            status,
            COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
                | COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED
        );
        if good.as_bool() || (given_up && refused.is_none()) {
            ends.reporter.tell(|news| {
                news.phase = Some(Phase::Done);
                news.loads += u64::from(good.as_bool());
            });
            return Ok(());
        }
        let url = ends.url.borrow().clone();
        let failure = Failure {
            kept: source != url,
            code: match &refused {
                Some(certificate) => certificate.error.clone(),
                None => code(status).to_owned(),
            },
            certificate: refused,
            url,
        };
        if failure.certificate.is_some() {
            ends.reporter
                .tell(|news| news.phase = Some(Phase::Failed(failure)));
            return Ok(());
        }
        // Another page may load before the answer comes.
        let state = ends.clone();
        let answer = move |reply: ::windows::core::Result<String>| {
            if state.current.get() != id {
                return;
            }
            let mut failure = failure;
            if let Some(name) = reply.ok().and_then(|reply| error_name(&reply)) {
                failure.code = name;
            }
            state
                .reporter
                .tell(|news| news.phase = Some(Phase::Failed(failure)));
        };
        let query = json!({"expression":ERROR_NAME,"returnByValue":true,"timeout":1000});
        let _ = call(&view, "Runtime.evaluate", &query, answer);
        Ok(())
    }));
    let changed = state.clone();
    let source = SourceChangedEventHandler::create(Box::new(move |_, _| {
        changed.reporter.tell(|_| {});
        Ok(())
    }));
    let moved = state.clone();
    let history = HistoryChangedEventHandler::create(Box::new(move |_, _| {
        moved.reporter.tell(|_| {});
        Ok(())
    }));
    // SAFETY: See `attach`.
    unsafe {
        core.add_NavigationStarting(&start, &mut token)?;
        core.add_NavigationCompleted(&end, &mut token)?;
        core.add_SourceChanged(&source, &mut token)?;
        core.add_HistoryChanged(&history, &mut token)?;
    }
    Ok(())
}

/// A bad certificate stops the load, unless the user accepted it.
unsafe fn watch_certificates(core: &ICoreWebView2, state: &Rc<State>) -> Result<()> {
    let state = state.clone();
    let check = ServerCertificateErrorDetectedEventHandler::create(Box::new(move |_, args| {
        let args = args.ok_or(E_POINTER)?;
        // SAFETY: The arguments are valid while the handler runs.
        unsafe {
            args.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_CANCEL)?;
            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
            args.ErrorStatus(&mut status)?;
            let url = text(|out| args.RequestUri(out))?;
            let certificate = certificate(&url, status, &args.ServerCertificate()?)?;
            state.trust.note(certificate.clone());
            if state.trust.accepts(&certificate, now()) {
                args.SetAction(COREWEBVIEW2_SERVER_CERTIFICATE_ERROR_ACTION_ALWAYS_ALLOW)?;
            } else if *state.url.borrow() == url {
                state.refused.replace(Some(certificate));
            }
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: See `attach`.
    unsafe {
        core.cast::<ICoreWebView2_14>()?
            .add_ServerCertificateErrorDetected(&check, &mut token)?;
    }
    Ok(())
}

unsafe fn watch_icon(core: &ICoreWebView2, state: &Rc<State>) -> Result<()> {
    let state = state.clone();
    let changed = FaviconChangedEventHandler::create(Box::new(move |view, _| {
        let view: ICoreWebView2_15 = view.ok_or(E_POINTER)?.cast()?;
        // SAFETY: The view is valid while the handler runs.
        let named = unsafe { text(|out| view.FaviconUri(out)) };
        if named.is_ok_and(|url| url.is_empty()) {
            state.reporter.tell(|news| news.icon = Some(None));
            return Ok(());
        }
        let reporter = state.reporter.clone();
        let done = GetFaviconCompletedHandler::create(Box::new(move |status, stream| {
            let png = status.ok().and(stream).as_ref().and_then(read);
            reporter.tell(|news| news.icon = Some(png));
            Ok(())
        }));
        // SAFETY: The view is valid while the handler runs.
        unsafe { view.GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &done) }
    }));
    let mut token = 0;
    // SAFETY: See `attach`.
    unsafe {
        core.cast::<ICoreWebView2_15>()?
            .add_FaviconChanged(&changed, &mut token)?;
    }
    Ok(())
}

/// Chromium keeps pages of the web away from files. A page that is a file
/// itself gets only what is in the folders that the user trusts.
unsafe fn watch_files(
    core: &ICoreWebView2,
    environment: ICoreWebView2Environment,
    state: &Rc<State>,
) -> Result<()> {
    let state = state.clone();
    let check = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
        let args = args.ok_or(E_POINTER)?;
        // SAFETY: The arguments are valid while the handler runs.
        unsafe {
            let url = text(|out| args.Request()?.Uri(out)).unwrap_or_default();
            if !(state.files.as_ref()).is_some_and(|files| files.allows(&url)) {
                let body = SHCreateMemStream(Some(b"This file is not in a folder that you trust."));
                args.SetResponse(&environment.CreateWebResourceResponse(
                    body.as_ref(),
                    403,
                    w!("Forbidden"),
                    w!("Content-Type: text/plain"),
                )?)?;
            }
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: See `attach`.
    unsafe {
        if let Ok(core) = core.cast::<ICoreWebView2_22>() {
            core.AddWebResourceRequestedFilterWithRequestSourceKinds(
                w!("file://*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
            )?;
        } else {
            core.AddWebResourceRequestedFilter(
                w!("file://*"),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            )?;
        }
        core.add_WebResourceRequested(&check, &mut token)?;
    }
    Ok(())
}

/// The workbench shows the menu, so WebView2 does not.
unsafe fn watch_menu(core: &ICoreWebView2, state: &Rc<State>) -> Result<()> {
    let state = state.clone();
    let asked = ContextMenuRequestedEventHandler::create(Box::new(move |_, args| {
        let args = args.ok_or(E_POINTER)?;
        // SAFETY: The arguments are valid while the handler runs.
        unsafe {
            args.SetHandled(true)?;
            let target = args.ContextMenuTarget()?;
            let mut linked = BOOL(0);
            let (mut selected, mut editable) = (BOOL(0), BOOL(0));
            target.HasLinkUri(&mut linked)?;
            target.HasSelection(&mut selected)?;
            target.IsEditable(&mut editable)?;
            let mut kind = COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_PAGE;
            target.Kind(&mut kind)?;
            // WebView2 says that images have no source, but it knows it.
            let image = kind == COREWEBVIEW2_CONTEXT_MENU_TARGET_KIND_IMAGE;
            let mut at = Default::default();
            args.Location(&mut at)?;
            let menu = PageMenu {
                x: at.x,
                y: at.y,
                link: (linked.as_bool())
                    .then(|| text(|out| target.LinkUri(out)))
                    .transpose()?,
                image: image
                    .then(|| text(|out| target.SourceUri(out)).ok())
                    .flatten()
                    .filter(|url| !url.is_empty()),
                selection: selected.as_bool(),
                editable: editable.as_bool(),
            };
            state.reporter.ask(Ask::Menu(menu));
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: See `attach`.
    unsafe {
        core.cast::<ICoreWebView2_11>()?
            .add_ContextMenuRequested(&asked, &mut token)?;
    }
    Ok(())
}

/// Links for a new window get a tab, if someone clicked. Wry turns the
/// window away.
unsafe fn watch_windows(core: &ICoreWebView2, state: &Rc<State>) -> Result<()> {
    let opens = state.clone();
    let open = NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
        let args = args.ok_or(E_POINTER)?;
        let mut clicked = BOOL(0);
        // SAFETY: The arguments are valid while the handler runs.
        let url = unsafe {
            args.IsUserInitiated(&mut clicked)?;
            text(|out| args.Uri(out))?
        };
        if clicked.as_bool() {
            opens.reporter.ask(Ask::Open {
                url,
                behind: windows::behind(),
            });
        }
        Ok(())
    }));
    let closes = state.clone();
    let close = WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
        closes.reporter.ask(Ask::Close);
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: See `attach`.
    unsafe {
        core.add_NewWindowRequested(&open, &mut token)?;
        core.add_WindowCloseRequested(&close, &mut token)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_of_errors_are_shown() {
        let name = |value: &str| error_name(&json!({"result":{"value":value}}).to_string());
        assert_eq!(
            name("ERR_CONNECTION_REFUSED").as_deref(),
            Some("ERR_CONNECTION_REFUSED")
        );
        for other in ["", "undefined", "ERR_<b>", "HTTP ERROR 500"] {
            assert_eq!(name(other), None, "{other}");
        }
        assert_eq!(error_name("{"), None);
    }
}
