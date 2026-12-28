//! Files that a page of a browser tab wants to save on macOS. Nothing comes to
//! the disk before somebody says where.
use super::super::places::{beside, last_name};
use super::*;
use crate::webview::{Ask, Download, Reporter};
use block2::DynBlock;
use objc2::{
    DefinedClass, MainThreadOnly, Message as _, define_class, msg_send,
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{
    NSData, NSDictionary, NSError, NSURL, NSURLQuarantinePropertiesKey, NSURLResponse,
};
use objc2_web_kit::{WKDownload, WKDownloadDelegate};
use std::{
    cell::{Cell, RefCell},
    path::{Path, PathBuf},
    ptr,
};

thread_local! {
    /// WebKit does not keep the objects that hear of a file. A file goes on
    /// when its tab closes.
    static OPEN: RefCell<Vec<Retained<Saver>>> = const { RefCell::new(vec![]) };
}

struct State {
    reporter: Reporter,
    url: RefCell<String>,
    /// Where the file is until it is complete, and where it belongs.
    places: RefCell<Option<(PathBuf, PathBuf)>>,
    over: Cell<bool>,
}

define_class!(
    // SAFETY: NSObject asks nothing of its subclasses, and this has no `Drop`.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "CodeGpuiTabDownload"]
    #[ivars = State]
    struct Saver;

    unsafe impl NSObjectProtocol for Saver {}

    unsafe impl WKDownloadDelegate for Saver {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn asks(
            &self,
            _: &WKDownload,
            response: &NSURLResponse,
            name: &NSString,
            answer: &DynBlock<dyn Fn(*mut NSURL)>,
        ) {
            self.ask(response, name, answer.copy());
        }

        #[unsafe(method(downloadDidFinish:))]
        fn finishes(&self, _: &WKDownload) {
            self.ends(true);
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn fails(&self, _: &WKDownload, _: &NSError, _: Option<&NSData>) {
            self.ends(false);
        }
    }
);

/// macOS then asks before it opens a program from the internet.
fn mark(path: &Path, url: &str) {
    let texts = [
        ("LSQuarantineType", "LSQuarantineTypeWebDownload"),
        ("LSQuarantineAgentName", "Code GPUI"),
        ("LSQuarantineDataURL", url),
    ];
    let names = texts.map(|(name, _)| NSString::from_str(name));
    let values = texts.map(|(_, value)| NSString::from_str(value));
    let names: Vec<&NSString> = names.iter().map(|name| &**name).collect();
    let values: Vec<&NSString> = values.iter().map(|value| &**value).collect();
    let marks = NSDictionary::from_slices(&names, &values);
    let marks: &AnyObject = &marks;
    if let Some(file) = NSURL::from_file_path(path) {
        // SAFETY: This key wants a dictionary with these names.
        let _ = unsafe {
            file.setResourceValue_forKey_error(Some(marks), NSURLQuarantinePropertiesKey)
        };
    }
}

impl Saver {
    fn ask(&self, response: &NSURLResponse, name: &NSString, answer: RcBlock<dyn Fn(*mut NSURL)>) {
        let url = response.URL().and_then(|url| url.absoluteString());
        let url = url.map(|url| url.to_string()).unwrap_or_default();
        self.ivars().url.replace(url.clone());
        let size = u64::try_from(response.expectedContentLength()).ok();
        let folder = std::env::home_dir().unwrap_or_default().join("Downloads");
        let path = folder.join(last_name(&name.to_string()));
        let this = self.retain();
        let save = move |target: Option<&Path>| {
            // WebKit wants a file that is not there yet.
            let place = target.map(|target| (beside(target), target.to_owned()));
            let file = place
                .as_ref()
                .and_then(|(before, _)| NSURL::from_file_path(before));
            this.ivars().places.replace(place);
            answer.call((file
                .as_ref()
                .map_or(ptr::null(), Retained::as_ptr)
                .cast_mut(),));
            if file.is_none() {
                this.forget();
            }
        };
        let size = size.filter(|size| *size > 0);
        let download = Download::new(url, path, size, save);
        self.ivars().reporter.ask(Ask::Download(download));
    }

    fn ends(&self, complete: bool) {
        let state = self.ivars();
        if let Some((before, path)) = state.places.take() {
            let complete = complete && {
                mark(&before, &state.url.borrow());
                std::fs::rename(&before, &path).is_ok()
            };
            if !complete {
                let _ = std::fs::remove_file(&before);
            }
            state.reporter.ask(Ask::Downloaded { path, complete });
        }
        self.forget();
    }

    fn forget(&self) {
        if !self.ivars().over.replace(true) {
            // The last handle can be the one that runs this.
            let this = self.retain();
            let is_other = |saver: &Retained<Self>| !std::ptr::eq(&**saver, &*this);
            OPEN.with_borrow_mut(|open| open.retain(is_other));
        }
    }
}

/// Ask where a file belongs.
pub fn save(download: &WKDownload, reporter: &Reporter) {
    let Some(main) = MainThreadMarker::new() else {
        return;
    };
    let saver = Saver::alloc(main).set_ivars(State {
        reporter: reporter.clone(),
        url: RefCell::default(),
        places: RefCell::default(),
        over: Cell::new(false),
    });
    // SAFETY: This is the UI thread, and `init` of NSObject takes nothing.
    unsafe {
        let saver: Retained<Saver> = msg_send![super(saver), init];
        download.setDelegate(Some(ProtocolObject::from_ref(&*saver)));
        OPEN.with_borrow_mut(|open| open.push(saver));
    }
}
