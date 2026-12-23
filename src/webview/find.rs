//! Find in a page. WebView2 searches by itself and marks every match. An old
//! runtime and WebKit only select one match after another.
use super::*;
use async_channel::Sender;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Search {
    /// The text changed, so the match at the cursor may stay.
    Text,
    Next,
    Previous,
}

#[derive(Default)]
pub(super) struct Finder {
    #[cfg(windows)]
    native: OnceCell<Option<native::Finder>>,
}

fn script(text: &str, how: Search) -> Result<String> {
    let text = serde_json::to_string(text)?;
    let stay = how == Search::Text;
    let back = how == Search::Previous;
    Ok(format!(
        "(() => {{ const at = getSelection(); if ({stay} && at.rangeCount) at.collapseToStart(); \
         return window.find({text}, false, {back}, true); }})()"
    ))
}

impl Panel {
    /// The answer comes as `PageEvent::Found`.
    pub fn search(&self, text: &str, how: Search) -> Result<()> {
        let Some(events) = self.page.borrow().events.clone() else {
            return Ok(());
        };
        #[cfg(windows)]
        if let Some(finder) = (self.finder.native)
            .get_or_init(|| native::Finder::new(&self.browser, events.clone()).ok())
        {
            return finder.search(text, how, events);
        }
        self.search_with_script(text, how, events)
    }

    fn search_with_script(&self, text: &str, how: Search, events: Sender<PageEvent>) -> Result<()> {
        self.browser
            .evaluate_script_with_callback(&script(text, how)?, move |found| {
                let _ = events.try_send(PageEvent::Found(found == "true"));
            })?;
        Ok(())
    }

    /// The marks go away. What is selected can stay.
    pub fn end_search(&self, keep: bool) -> Result<()> {
        #[cfg(windows)]
        if let Some(Some(finder)) = self.finder.native.get() {
            finder.stop()?;
        }
        if !keep {
            self.browser
                .evaluate_script("getSelection().removeAllRanges()")?;
        }
        Ok(())
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use ::windows::core::{HSTRING, Interface};
    use std::cell::Cell;
    use webview2_com::{
        FindMatchCountChangedEventHandler, FindStartCompletedHandler,
        Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_2, ICoreWebView2_28, ICoreWebView2Environment15, ICoreWebView2Find,
            ICoreWebView2FindOptions,
        },
    };
    use wry::WebViewExtWindows;

    pub(super) struct Finder {
        find: ICoreWebView2Find,
        options: ICoreWebView2FindOptions,
        text: RefCell<Option<String>>,
        count: Rc<Cell<i32>>,
    }

    fn matches(find: &ICoreWebView2Find) -> i32 {
        let mut count = 0;
        // SAFETY: a live object of this thread writes to a local variable.
        let _ = unsafe { find.MatchCount(&mut count) };
        count
    }

    impl Finder {
        pub fn new(browser: &WebView, events: Sender<PageEvent>) -> Result<Self> {
            let count = Rc::new(Cell::new(0));
            // SAFETY: all objects belong to the browser of this thread. The
            // handler keeps none of them.
            unsafe {
                let view = browser.controller().CoreWebView2()?;
                let find = view.cast::<ICoreWebView2_28>()?.Find()?;
                let options = (view.cast::<ICoreWebView2_2>()?.Environment()?)
                    .cast::<ICoreWebView2Environment15>()?
                    .CreateFindOptions()?;
                options.SetSuppressDefaultFindDialog(true)?;
                options.SetShouldHighlightAllMatches(true)?;
                let changed = count.clone();
                let handler =
                    FindMatchCountChangedEventHandler::create(Box::new(move |find, _| {
                        let now = find.as_ref().map_or(0, matches);
                        if (changed.replace(now) > 0) != (now > 0) {
                            let _ = events.try_send(PageEvent::Found(now > 0));
                        }
                        Ok(())
                    }));
                find.add_MatchCountChanged(&handler, &mut 0)?;
                Ok(Self {
                    find,
                    options,
                    text: RefCell::default(),
                    count,
                })
            }
        }

        pub fn search(&self, text: &str, how: Search, events: Sender<PageEvent>) -> Result<()> {
            // SAFETY: as above.
            unsafe {
                if self.text.borrow().as_deref() == Some(text) && how != Search::Text {
                    if how == Search::Previous {
                        self.find.FindPrevious()?;
                    } else {
                        self.find.FindNext()?;
                    }
                    let _ = events.try_send(PageEvent::Found(matches(&self.find) > 0));
                    return Ok(());
                }
                self.text.replace(Some(text.into()));
                self.options.SetFindTerm(&HSTRING::from(text))?;
                let find = self.find.clone();
                let count = self.count.clone();
                let handler = FindStartCompletedHandler::create(Box::new(move |_| {
                    count.set(matches(&find));
                    let _ = events.try_send(PageEvent::Found(count.get() > 0));
                    Ok(())
                }));
                self.find.Start(&self.options, &handler)?;
            }
            Ok(())
        }

        pub fn stop(&self) -> Result<()> {
            if self.text.take().is_some() {
                self.count.set(0);
                // SAFETY: as above.
                unsafe { self.find.Stop()? };
            }
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_reaches_a_page_as_data() {
        let text = script("a\"); alert(1); (\"\u{2028}", Search::Previous).unwrap();
        assert!(text.contains(r#"window.find("a\"); alert(1); (\""#));
        assert!(text.contains(", false, true, true)"));
        assert!(text.contains("if (false &&"));
        assert!(script("a", Search::Text).unwrap().contains("if (true &&"));
    }
}
