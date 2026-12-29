//! What WebKit does for browser tabs beyond what Wry passes on: places where
//! the data of sites stays, and the name that sites get.
use super::*;
use block2::RcBlock;
use objc2::{MainThreadMarker, MainThreadOnly as _, rc::Retained};
use objc2_foundation::{NSBundle, NSDate, NSProcessInfo, NSString, NSURL, NSUUID, ns_string};
use objc2_web_kit::{
    WKUserScript, WKUserScriptInjectionTime, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore,
};
use std::cell::OnceCell;

#[path = "webkit/devices.rs"]
mod devices;
#[path = "webkit/downloads.rs"]
mod downloads;
#[path = "webkit/loads.rs"]
mod loads;
#[path = "webkit/location.rs"]
mod location;
#[path = "webkit/panels.rs"]
mod panels;
#[path = "webkit/sign_in.rs"]
mod sign_in;
#[path = "webkit/wishes.rs"]
mod wishes;
pub(super) use devices::tell_device;
pub(super) use loads::{Loads, address};

/// Show a file that can use the others of a folder, and nothing else.
pub fn load_file(view: &WKWebView, url: &str, folder: &Path) -> Result<()> {
    let page = NSURL::URLWithString(&NSString::from_str(url));
    let page = page.context("This file has no address")?;
    let folder = NSURL::from_directory_path(folder).context("This folder has no address")?;
    // SAFETY: This is the UI thread.
    let load = unsafe { view.loadFileURL_allowingReadAccessToURL(&page, &folder) };
    load.context("WebKit does not show this file").map(drop)
}

/// Whether this answers for a browser tab.
pub fn asks(delegate: &objc2::runtime::AnyObject) -> bool {
    delegate.downcast_ref::<panels::Panels>().is_some()
}

/// Where sites store data. All tabs with the same storage share it.
#[derive(Default)]
pub(super) struct Store {
    /// Those of private tabs have none, and forget everything.
    number: Option<[u8; 16]>,
    open: OnceCell<Retained<WKWebsiteDataStore>>,
    pub rights: wishes::Rights,
}

impl Store {
    pub fn numbered(number: [u8; 16]) -> Self {
        Self {
            number: Some(number),
            ..Self::default()
        }
    }

    fn open(&self, main: MainThreadMarker) -> &WKWebsiteDataStore {
        self.open.get_or_init(|| {
            let system = NSProcessInfo::processInfo().operatingSystemVersion();
            // Before macOS 14 there is only one place that lasts. There, pages
            // share theirs until the app quits.
            let number = self.number.filter(|_| system.majorVersion >= 14);
            // SAFETY: This is the UI thread, and the system knows both calls.
            unsafe {
                match number {
                    Some(number) => WKWebsiteDataStore::dataStoreForIdentifier(
                        &NSUUID::from_bytes(number),
                        main,
                    ),
                    None => WKWebsiteDataStore::nonPersistentDataStore(main),
                }
            }
        })
    }

    /// What a page with this storage starts with.
    pub fn empty(&self) -> Result<Retained<WKWebViewConfiguration>> {
        let main = MainThreadMarker::new().context("Expected the UI thread")?;
        // SAFETY: This is the UI thread, and nothing uses the new object yet.
        unsafe {
            let configuration = WKWebViewConfiguration::new(main);
            configuration.setWebsiteDataStore(self.open(main));
            Ok(configuration)
        }
    }

    /// The same for a new tab, which has a name for the sites.
    pub fn configuration(&self) -> Result<Retained<WKWebViewConfiguration>> {
        let configuration = self.empty()?;
        // SAFETY: This is the UI thread, and nothing uses the object yet.
        unsafe {
            configuration.setApplicationNameForUserAgent(Some(&NSString::from_str(&agent())));
        }
        Ok(configuration)
    }

    /// Allow or block something for a site, from its next page on. The app itself
    /// knows it at once.
    pub fn set_right(&self, origin: &str, right: Right, decision: Option<bool>) {
        wishes::set(&self.rights, (origin.to_owned(), right), decision);
    }

    /// Delete cookies, files and everything else that sites keep.
    pub fn clear(&self) -> Result<Work> {
        self.rights.borrow_mut().clear();
        let main = MainThreadMarker::new().context("Expected the UI thread")?;
        let (tx, rx) = async_channel::bounded(1);
        let done = RcBlock::new(move || {
            let _ = tx.try_send(());
        });
        // SAFETY: This is the UI thread, and WebKit copies the block.
        unsafe {
            let kinds = WKWebsiteDataStore::allWebsiteDataTypes(main);
            let ever = NSDate::distantPast();
            (self.open(main))
                .removeDataOfTypes_modifiedSince_completionHandler(&kinds, &ever, &done);
        }
        Ok(Box::pin(async move { Ok(rx.recv().await?) }))
    }
}

/// Put one of our own scripts in the place of the one from before. Pages run it
/// before their own.
fn exchange(view: &WKWebView, is_old: impl Fn(&str) -> bool, new: Option<&str>) -> Result<()> {
    let main = MainThreadMarker::new().context("Expected the UI thread")?;
    // SAFETY: This is the UI thread, and pages get only scripts of the app.
    unsafe {
        // WebKit can only forget all of them.
        let scripts = view.configuration().userContentController();
        let others = scripts.userScripts();
        scripts.removeAllUserScripts();
        for other in &others {
            if !is_old(&other.source().to_string()) {
                scripts.addUserScript(&other);
            }
        }
        if let Some(script) = new {
            let own = WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
                WKUserScript::alloc(main),
                &NSString::from_str(script),
                WKUserScriptInjectionTime::AtDocumentStart,
                false,
            );
            scripts.addUserScript(&own);
        }
    }
    Ok(())
}

/// The end of the name that sites get. Some turn away a WebKit that does not
/// say which Safari it belongs to.
fn agent() -> String {
    let safari = NSBundle::bundleWithPath(ns_string!("/Applications/Safari.app"));
    let version = safari.and_then(|app| {
        let version = app.objectForInfoDictionaryKey(ns_string!("CFBundleShortVersionString"))?;
        Some(version.downcast_ref::<NSString>()?.to_string())
    });
    let known = version
        .filter(|text| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit() || b == b'.'));
    let version = known.as_deref().unwrap_or("18.0");
    format!("Version/{version} Safari/605.1.15")
}
