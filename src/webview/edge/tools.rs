//! The developer tools of WebView2 for someone else.
use crate::webview::tools::{Lines, Reply, Route, Said, Tools};
use ::windows::core::{HSTRING, Interface, PWSTR};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::{Rc, Weak},
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};

/// WebView2 only tells about events that somebody has named.
const EVENTS: [(&str, &str); 24] = [
    ("Accessibility", "loadComplete nodesUpdated"),
    (
        "Animation",
        "animationCanceled animationCreated animationStarted animationUpdated",
    ),
    ("Audits", "issueAdded"),
    (
        "CSS",
        "computedStyleUpdated fontsUpdated mediaQueryResultChanged styleSheetAdded \
            styleSheetChanged styleSheetRemoved",
    ),
    ("Console", "messageAdded"),
    (
        "DOM",
        "attributeModified attributeRemoved characterDataModified childNodeCountUpdated \
            childNodeInserted childNodeRemoved distributedNodesUpdated documentUpdated \
            inlineStyleInvalidated pseudoElementAdded pseudoElementRemoved scrollableFlagUpdated \
            setChildNodes shadowRootPopped shadowRootPushed topLayerElementsUpdated",
    ),
    (
        "DOMStorage",
        "domStorageItemAdded domStorageItemRemoved domStorageItemUpdated domStorageItemsCleared",
    ),
    (
        "Debugger",
        "breakpointResolved paused resumed scriptFailedToParse scriptParsed",
    ),
    ("Emulation", "virtualTimeBudgetExpired"),
    ("Fetch", "authRequired requestPaused"),
    (
        "HeapProfiler",
        "addHeapSnapshotChunk heapStatsUpdate lastSeenObjectId reportHeapSnapshotProgress \
            resetProfiles",
    ),
    ("Input", "dragIntercepted"),
    (
        "Inspector",
        "detached targetCrashed targetReloadedAfterCrash workerScriptLoaded",
    ),
    ("LayerTree", "layerPainted layerTreeDidChange"),
    ("Log", "entryAdded"),
    (
        "Media",
        "playerCreated playerErrorsRaised playerEventsAdded playerMessagesLogged \
            playerPropertiesChanged",
    ),
    (
        "Network",
        "dataReceived eventSourceMessageReceived loadingFailed loadingFinished policyUpdated \
            requestServedFromCache requestWillBeSent requestWillBeSentExtraInfo \
            resourceChangedPriority responseReceived responseReceivedEarlyHints \
            responseReceivedExtraInfo signedExchangeReceived trustTokenOperationDone \
            webSocketClosed webSocketCreated webSocketFrameError webSocketFrameReceived \
            webSocketFrameSent webSocketHandshakeResponseReceived \
            webSocketWillSendHandshakeRequest webTransportClosed \
            webTransportConnectionEstablished webTransportCreated",
    ),
    (
        "Overlay",
        "inspectModeCanceled inspectNodeRequested nodeHighlightRequested screenshotRequested",
    ),
    (
        "Page",
        "backForwardCacheNotUsed compilationCacheProduced documentOpened domContentEventFired \
            downloadProgress downloadWillBegin fileChooserOpened frameAttached \
            frameClearedScheduledNavigation frameDetached frameNavigated \
            frameRequestedNavigation frameResized frameScheduledNavigation \
            frameStartedLoading frameStartedNavigating frameStoppedLoading \
            frameSubtreeWillBeDetached interstitialHidden interstitialShown \
            javascriptDialogClosed javascriptDialogOpening lifecycleEvent loadEventFired \
            navigatedWithinDocument screencastFrame screencastVisibilityChanged windowOpen",
    ),
    ("Performance", "metrics"),
    ("PerformanceTimeline", "timelineEventAdded"),
    (
        "Profiler",
        "consoleProfileFinished consoleProfileStarted preciseCoverageDeltaUpdate",
    ),
    (
        "Runtime",
        "bindingCalled consoleAPICalled exceptionRevoked exceptionThrown \
            executionContextCreated executionContextDestroyed executionContextsCleared \
            inspectRequested",
    ),
    (
        "ServiceWorker",
        "workerErrorReported workerRegistrationUpdated workerVersionUpdated",
    ),
];
const TARGETS: &str = "attachedToTarget detachedFromTarget receivedMessageFromTarget \
    targetCrashed targetCreated targetDestroyed targetInfoChanged";

fn events(domain: &str) -> impl Iterator<Item = &'static str> + use<> {
    let known = EVENTS.iter().find(|(name, _)| *name == domain);
    let names = match domain {
        "Target" => TARGETS,
        _ => known.map_or("", |(_, names)| names),
    };
    names.split_whitespace()
}

type Heard = (ICoreWebView2DevToolsProtocolEventReceiver, i64);

/// A page, and everybody who has a connection to it.
struct Shared {
    view: ICoreWebView2,
    lines: Lines,
    /// Those of a domain come once somebody has asked it for something.
    heard: RefCell<HashMap<String, Vec<Heard>>>,
    this: Weak<Self>,
}

thread_local! {
    static OPEN: RefCell<Vec<Weak<Shared>>> = const { RefCell::new(Vec::new()) };
}

pub(in crate::webview) fn open(view: ICoreWebView2, said: Said) -> Tools {
    let shared = OPEN.with_borrow_mut(|open| {
        open.retain(|shared| shared.strong_count() > 0);
        let known = open.iter().filter_map(Weak::upgrade);
        let mut known = known.filter(|shared| shared.view == view);
        known.next().unwrap_or_else(|| {
            let shared = Rc::new_cyclic(|this| Shared {
                view,
                lines: Default::default(),
                heard: Default::default(),
                this: this.clone(),
            });
            open.push(Rc::downgrade(&shared));
            shared
        })
    });
    shared.listen("Target");
    let tools = Tools::new(said);
    let (line, route) = (Rc::downgrade(tools.line()), shared.clone());
    let then = move |info: std::result::Result<Value, String>| {
        let Some(line) = line.upgrade() else {
            return;
        };
        let info = info.unwrap_or_default();
        match info["targetInfo"]["targetId"].as_str() {
            Some(target) => line.begin(&(route as Rc<dyn Route>), target),
            None => line.end(),
        }
    };
    shared.call(
        None,
        "Target.getTargetInfo",
        json!({}),
        Some(Box::new(then)),
    );
    tools
}

impl Shared {
    fn listen(&self, domain: &str) {
        if self.heard.borrow().contains_key(domain) {
            return;
        }
        let mut heard = vec![];
        for event in events(domain) {
            let method = format!("{domain}.{event}");
            let (this, name) = (self.this.clone(), HSTRING::from(&method));
            let hear = DevToolsProtocolEventReceivedEventHandler::create(Box::new(
                move |_, args: Option<ICoreWebView2DevToolsProtocolEventReceivedEventArgs>| {
                    match this.upgrade().zip(args) {
                        Some((shared, args)) => shared.hear(&method, &args),
                        None => Ok(()),
                    }
                },
            ));
            let mut token = 0;
            // SAFETY: The view is live on the UI thread and owns its handler.
            // An older WebView2 may not know an event.
            unsafe {
                if let Ok(receiver) = self.view.GetDevToolsProtocolEventReceiver(&name)
                    && (receiver.add_DevToolsProtocolEventReceived(&hear, &mut token)).is_ok()
                {
                    heard.push((receiver, token));
                }
            }
        }
        self.heard.borrow_mut().insert(domain.to_owned(), heard);
    }

    fn hear(
        &self,
        method: &str,
        args: &ICoreWebView2DevToolsProtocolEventReceivedEventArgs,
    ) -> ::windows::core::Result<()> {
        let (mut params, mut session) = (PWSTR::null(), PWSTR::null());
        // SAFETY: The arguments are valid while the handler runs, and both
        // texts then belong to us.
        let (params, session) = unsafe {
            let args = args.cast::<ICoreWebView2DevToolsProtocolEventReceivedEventArgs2>()?;
            args.SessionId(&mut session)?;
            args.ParameterObjectAsJson(&mut params)?;
            (take_pwstr(params), take_pwstr(session))
        };
        // Without a name it is the connection that the app itself uses.
        let mut params: Value = serde_json::from_str(&params).unwrap_or_default();
        self.lines.hear(&session, method, &mut params);
        Ok(())
    }

    fn ask(
        &self,
        session: Option<&str>,
        method: &str,
        params: &Value,
        done: &ICoreWebView2CallDevToolsProtocolMethodCompletedHandler,
    ) -> ::windows::core::Result<()> {
        let (method, params) = (HSTRING::from(method), HSTRING::from(params.to_string()));
        // SAFETY: The view is live on the UI thread and owns its handler.
        unsafe {
            match session.map(HSTRING::from) {
                Some(session) => {
                    let view = self.view.cast::<ICoreWebView2_11>()?;
                    view.CallDevToolsProtocolMethodForSession(&session, &method, &params, done)
                }
                None => self.view.CallDevToolsProtocolMethod(&method, &params, done),
            }
        }
    }
}

impl Route for Shared {
    fn call(&self, session: Option<&str>, method: &str, params: Value, then: Option<Reply>) {
        self.listen(method.split('.').next().unwrap_or_default());
        let then = Rc::new(RefCell::new(then));
        let answer = then.clone();
        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
            move |status: ::windows::core::Result<()>, reply: String| {
                let mut reply: Value = serde_json::from_str(&reply).unwrap_or_default();
                let then = answer.take();
                if let Some(then) = then {
                    then(match status {
                        Ok(()) => Ok(reply),
                        // The answer then says what was wrong.
                        Err(error) => Err(match reply["message"].take() {
                            Value::String(said) => said,
                            _ => error.message(),
                        }),
                    });
                }
                Ok(())
            },
        ));
        if let Err(error) = self.ask(session, method, &params, &done)
            && let Some(then) = then.take()
        {
            then(Err(error.message()));
        }
    }

    fn lines(&self) -> &Lines {
        &self.lines
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        for (receiver, token) in self.heard.take().into_values().flatten() {
            // SAFETY: The page may be gone already, and then this does nothing.
            let _ = unsafe { receiver.remove_DevToolsProtocolEventReceived(token) };
        }
    }
}
