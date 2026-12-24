//! The questions of WebView2: permissions, downloads and clearing what sites
//! stored. The workbench answers later, so each of them keeps a deferral.
use super::*;

/// Every other permission is refused without a question, as nothing here can
/// show or take back what it allows.
fn right_of(kind: COREWEBVIEW2_PERMISSION_KIND) -> Option<Right> {
    Some(match kind {
        COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => Right::Location,
        COREWEBVIEW2_PERMISSION_KIND_CAMERA => Right::Camera,
        COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => Right::Microphone,
        COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS => Right::Sensors,
        COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => Right::Clipboard,
        COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => Right::Notifications,
        _ => return None,
    })
}

fn kind_of(right: Right) -> COREWEBVIEW2_PERMISSION_KIND {
    match right {
        Right::Location => COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION,
        Right::Camera => COREWEBVIEW2_PERMISSION_KIND_CAMERA,
        Right::Microphone => COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
        Right::Sensors => COREWEBVIEW2_PERMISSION_KIND_OTHER_SENSORS,
        Right::Clipboard => COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ,
        Right::Notifications => COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS,
    }
}

/// Without a decision the site has to ask again.
pub(in crate::webview) fn set_right(
    view: &ICoreWebView2,
    origin: &str,
    right: Right,
    decision: Option<bool>,
) -> Result<()> {
    let state = match decision {
        Some(true) => COREWEBVIEW2_PERMISSION_STATE_ALLOW,
        Some(false) => COREWEBVIEW2_PERMISSION_STATE_DENY,
        None => COREWEBVIEW2_PERMISSION_STATE_DEFAULT,
    };
    let done = SetPermissionStateCompletedHandler::create(Box::new(|_| Ok(())));
    // SAFETY: The view is live on the UI thread and owns its handler.
    unsafe {
        view.cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile4>()?
            .SetPermissionState(kind_of(right), &HSTRING::from(origin), state, &done)?;
    }
    Ok(())
}

pub(super) unsafe fn watch_permissions(core: &ICoreWebView2, state: &Rc<State>) -> Result<()> {
    let state = state.clone();
    let asked = PermissionRequestedEventHandler::create(Box::new(move |_, args| {
        let args = args.ok_or(E_POINTER)?;
        // SAFETY: The arguments are valid while the handler runs, and longer
        // with the deferral.
        unsafe {
            args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
            let more = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>()?;
            more.SetSavesInProfile(false)?;
            let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
            args.PermissionKind(&mut kind)?;
            if matches!(
                kind,
                // Each download has a question of its own.
                COREWEBVIEW2_PERMISSION_KIND_MULTIPLE_AUTOMATIC_DOWNLOADS
                    | COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY
            ) {
                return args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW);
            }
            let url = text(|out| args.Uri(out))?;
            let (Some(right), Some(origin)) = (right_of(kind), origin(&url)) else {
                return Ok(());
            };
            let deferral = args.GetDeferral()?;
            let request = Request::new(origin, right, move |verdict| {
                if matches!(verdict, Verdict::Allow | Verdict::Once(true)) {
                    let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW);
                }
                // The page can then see the decision before it asks.
                let _ = more.SetSavesInProfile(!matches!(verdict, Verdict::Once(_)));
                let _ = deferral.Complete();
            });
            state.reporter.ask(Ask::Permission(request));
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: See `attach`.
    unsafe { core.add_PermissionRequested(&asked, &mut token)? };
    Ok(())
}

pub(super) unsafe fn watch_downloads(core: &ICoreWebView2, state: &Rc<State>) -> Result<()> {
    let state = state.clone();
    let starts = DownloadStartingEventHandler::create(Box::new(move |_, args| {
        let args = args.ok_or(E_POINTER)?;
        // SAFETY: As above.
        unsafe {
            // WebView2 would show a list of its own.
            args.SetHandled(true)?;
            args.SetCancel(true)?;
            let operation = args.DownloadOperation()?;
            let url = text(|out| operation.Uri(out))?;
            let path = PathBuf::from(text(|out| args.ResultFilePath(out))?);
            let mut size = 0;
            operation.TotalBytesToReceive(&mut size)?;
            let size = u64::try_from(size).ok().filter(|size| *size > 0);
            let deferral = args.GetDeferral()?;
            let reporter = state.reporter.clone();
            let download = Download::new(url, path, size, move |path| {
                if let Some(path) = path
                    && begin(&args, &operation, path, reporter).is_ok()
                {
                    let _ = args.SetCancel(false);
                }
                let _ = deferral.Complete();
            });
            state.reporter.ask(Ask::Download(download));
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: See `attach`.
    unsafe {
        core.cast::<ICoreWebView2_4>()?
            .add_DownloadStarting(&starts, &mut token)?;
    }
    Ok(())
}

unsafe fn begin(
    args: &ICoreWebView2DownloadStartingEventArgs,
    operation: &ICoreWebView2DownloadOperation,
    path: &Path,
    reporter: Reporter,
) -> Result<()> {
    // WebView2 takes only the separators of Windows.
    let target: PathBuf = path.components().collect();
    let file = HSTRING::from(target.as_os_str());
    let changed = StateChangedEventHandler::create(Box::new(move |operation, _| {
        let operation = operation.ok_or(E_POINTER)?;
        let mut now = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
        // SAFETY: The operation is valid while the handler runs.
        unsafe { operation.State(&mut now)? };
        if now != COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
            reporter.ask(Ask::Downloaded {
                path: target.clone(),
                complete: now == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED,
            });
        }
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: The caller has both objects alive on the UI thread.
    unsafe {
        args.SetResultFilePath(&file)?;
        operation.add_StateChanged(&changed, &mut token)?;
    }
    Ok(())
}

/// WebView2 keeps its permissions when everything else is deleted.
async fn forget_rights(view: &ICoreWebView2) -> Result<()> {
    let (tx, rx) = async_channel::bounded(1);
    let listed =
        GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(move |status, list| {
            let _ = tx.try_send(status.map(|()| list));
            Ok(())
        }));
    // SAFETY: The view is live on the UI thread and owns its handler.
    let profile = unsafe {
        let profile = view.cast::<ICoreWebView2_13>()?.Profile()?;
        let profile = profile.cast::<ICoreWebView2Profile4>()?;
        profile.GetNonDefaultPermissionSettings(&listed)?;
        profile
    };
    let Some(list) = rx.recv().await?? else {
        return Ok(());
    };
    let (tx, rx) = async_channel::unbounded();
    let mut count = 0;
    // SAFETY: The list belongs to this thread and has `count` items.
    unsafe {
        list.Count(&mut count)?;
        for at in 0..count {
            let setting = list.GetValueAtIndex(at)?;
            let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
            setting.PermissionKind(&mut kind)?;
            let origin = text(|out| setting.PermissionOrigin(out))?;
            let tx = tx.clone();
            let done = SetPermissionStateCompletedHandler::create(Box::new(move |status| {
                let _ = tx.try_send(status);
                Ok(())
            }));
            let usual = COREWEBVIEW2_PERMISSION_STATE_DEFAULT;
            profile.SetPermissionState(kind, &HSTRING::from(origin), usual, &done)?;
        }
    }
    for _ in 0..count {
        rx.recv().await??;
    }
    Ok(())
}

/// Cookies, files and everything else that sites keep, and what they may use.
pub(in crate::webview) async fn clear(view: &ICoreWebView2) -> Result<()> {
    let rights = forget_rights(view).await;
    let (tx, rx) = async_channel::bounded(1);
    let done = ClearBrowsingDataCompletedHandler::create(Box::new(move |status| {
        let _ = tx.try_send(status);
        Ok(())
    }));
    // SAFETY: The view is live on the UI thread and owns its handler.
    unsafe {
        view.cast::<ICoreWebView2_13>()?
            .Profile()?
            .cast::<ICoreWebView2Profile2>()?
            .ClearBrowsingDataAll(&done)?;
    }
    rx.recv().await??;
    rights
}
