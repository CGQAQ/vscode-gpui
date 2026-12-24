//! Look for text in the PDF viewer of WebView2.
use super::*;
use ::windows::core::{HSTRING, Interface};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use webview2_com::{
    FindActiveMatchIndexChangedEventHandler, FindMatchCountChangedEventHandler,
    FindStartCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_2, ICoreWebView2_28, ICoreWebView2Environment15, ICoreWebView2Find,
    },
};
use wry::{WebView, WebViewExtWindows};

/// The number of the current match, and how many there are.
pub type Found = (i32, i32);

pub struct Finder {
    environment: ICoreWebView2Environment15,
    find: ICoreWebView2Find,
    text: RefCell<String>,
    /// The last search, and the one that has started. Each has a number.
    last: Cell<u64>,
    runs: Rc<Cell<u64>>,
    tell: async_channel::Sender<Found>,
}

fn tell(find: &ICoreWebView2Find, to: &async_channel::Sender<Found>) {
    let (mut index, mut count) = (0, 0);
    // SAFETY: The handlers of a page run on its thread.
    let read = unsafe {
        find.ActiveMatchIndex(&mut index)
            .and_then(|()| find.MatchCount(&mut count))
    };
    if read.is_ok() {
        let _ = to.try_send((index, count));
    }
}

impl Finder {
    pub(super) fn new(browser: &WebView, to: async_channel::Sender<Found>) -> Result<Self> {
        let page = browser.webview();
        // SAFETY: Called on the UI thread with a live browser. The page owns
        // the handlers, and they own only the channel.
        unsafe {
            let find = page.cast::<ICoreWebView2_28>()?.Find()?;
            let environment = page.cast::<ICoreWebView2_2>()?.Environment()?.cast()?;
            let mut token = 0;
            let count = to.clone();
            find.add_MatchCountChanged(
                &FindMatchCountChangedEventHandler::create(Box::new(move |find, _| {
                    find.iter().for_each(|find| tell(find, &count));
                    Ok(())
                })),
                &mut token,
            )?;
            let index = to.clone();
            find.add_ActiveMatchIndexChanged(
                &FindActiveMatchIndexChangedEventHandler::create(Box::new(move |find, _| {
                    find.iter().for_each(|find| tell(find, &index));
                    Ok(())
                })),
                &mut token,
            )?;
            Ok(Self {
                environment,
                find,
                text: RefCell::default(),
                last: Cell::new(1),
                runs: Rc::default(),
                tell: to,
            })
        }
    }

    /// Start to look for a text, or go to its next match, or back.
    pub fn find(&self, text: &str, back: Option<bool>) -> Result<()> {
        let turn = |find: &ICoreWebView2Find, back| {
            // SAFETY: Called on the thread of the page.
            unsafe {
                if back {
                    find.FindPrevious()
                } else {
                    find.FindNext()
                }
            }
        };
        if text.is_empty() {
            return self.stop();
        }
        if let Some(back) = back
            && self.runs.get() == self.last.get()
            && *self.text.borrow() == text
        {
            return Ok(turn(&self.find, back)?);
        }
        self.text.replace(text.to_owned());
        let number = self.last.get() + 1;
        self.last.set(number);
        let (find, runs, to) = (self.find.clone(), self.runs.clone(), self.tell.clone());
        // SAFETY: Called on the UI thread with a live browser.
        unsafe {
            let options = self.environment.CreateFindOptions()?;
            options.SetFindTerm(&HSTRING::from(text))?;
            options.SetShouldHighlightAllMatches(true)?;
            options.SetSuppressDefaultFindDialog(true)?;
            let started = move |result: ::windows::core::Result<()>| {
                result?;
                runs.set(number);
                tell(&find, &to);
                back.map_or(Ok(()), |back| turn(&find, back))
            };
            self.find.Start(
                &options,
                &FindStartCompletedHandler::create(Box::new(started)),
            )?;
        }
        Ok(())
    }

    pub fn stop(&self) -> Result<()> {
        // One that starts only now does not count.
        self.last.set(self.last.get() + 1);
        // SAFETY: Called on the UI thread.
        unsafe { self.find.Stop()? };
        Ok(())
    }
}
