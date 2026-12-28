//! Look for text in the PDF viewer of WebKit. It does so only if the file is
//! the whole page, and tells no more than whether there is a match.
use super::*;
use anyhow::Context as _;
use block2::RcBlock;
use objc2::{MainThreadMarker, msg_send, rc::Retained, runtime::NSObjectProtocol as _, sel};
use objc2_foundation::NSString;
use objc2_web_kit::{WKFindConfiguration, WKFindResult, WKWebView};
use std::{cell::Cell, ptr::NonNull, rc::Rc};
use wry::{WebView, WebViewExtMacOS};

/// The number of the current match, and how many there are.
pub type Found = (i32, i32);

/// There is a match, but nobody knows which one of how many.
const SOME: Found = (-1, 1);

pub struct Finder {
    view: Retained<WKWebView>,
    /// The number of the last search. Answers to the others don't count.
    last: Rc<Cell<u64>>,
    tell: async_channel::Sender<Found>,
}

impl Finder {
    pub(super) fn new(browser: &WebView, tell: async_channel::Sender<Found>) -> Result<Self> {
        Ok(Self {
            view: browser.webview().into_super(),
            last: Rc::default(),
            tell,
        })
    }

    /// Go to the next match, or back.
    pub fn find(&self, text: &str, back: Option<bool>) -> Result<()> {
        if text.is_empty() {
            return self.stop();
        }
        let main = MainThreadMarker::new().context("Expected the UI thread")?;
        let number = self.last.get() + 1;
        self.last.set(number);
        let (last, tell) = (self.last.clone(), self.tell.clone());
        let done = RcBlock::new(move |result: NonNull<WKFindResult>| {
            // SAFETY: WebKit passes an object that outlives this call.
            let found = unsafe { result.as_ref().matchFound() };
            if last.get() == number {
                let _ = tell.try_send(if found { SOME } else { (0, 0) });
            }
        });
        // SAFETY: The view is live on the UI thread and copies the block.
        unsafe {
            let how = WKFindConfiguration::new(main);
            how.setBackwards(back == Some(true));
            how.setCaseSensitive(false);
            how.setWraps(true);
            self.view.findString_withConfiguration_completionHandler(
                &NSString::from_str(text),
                Some(&how),
                &done,
            );
        }
        Ok(())
    }

    /// The last match stays selected, as in other pages.
    pub fn stop(&self) -> Result<()> {
        self.last.set(self.last.get() + 1);
        // SAFETY: The view is live on the UI thread and knows the method, which
        // takes and gives nothing.
        unsafe {
            if self.view.respondsToSelector(sel!(_hideFindUI)) {
                let _: () = msg_send![&*self.view, _hideFindUI];
            }
        }
        Ok(())
    }
}
