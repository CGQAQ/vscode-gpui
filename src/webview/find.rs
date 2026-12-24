//! Find in a page. WebView2 searches by itself and marks every match. An old
//! runtime and WebKit only select one match after another.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Search {
    /// The text changed, so the match at the cursor may stay.
    Text,
    Next,
    Previous,
}

#[derive(Default)]
pub(in crate::webview) struct Finder {
    #[cfg(windows)]
    native: OnceCell<Option<native::Finder>>,
}

fn script(text: &str, how: Search, case: bool) -> Result<String> {
    let text = serde_json::to_string(text)?;
    let stay = how == Search::Text;
    let back = how == Search::Previous;
    Ok(format!(
        "(() => {{ const at = getSelection(); if ({stay} && at.rangeCount) at.collapseToStart(); \
         return window.find({text}, {case}, {back}, true); }})()"
    ))
}

impl Finder {
    pub fn search(
        &self,
        view: &WebView,
        text: &str,
        how: Search,
        case: bool,
        heard: impl Fn(Hits) + Clone + Send + 'static,
    ) -> Result<()> {
        #[cfg(windows)]
        if let Some(finder) =
            (self.native).get_or_init(|| native::Finder::new(view, heard.clone()).ok())
        {
            return finder.search(text, how, case);
        }
        view.evaluate_script_with_callback(&script(text, how, case)?, move |found| {
            let count = usize::from(found == "true");
            heard(Hits { at: 0, count });
        })?;
        Ok(())
    }

    /// The marks go away. What is selected can stay.
    pub fn stop(&self, view: &WebView, keep: bool) -> Result<()> {
        #[cfg(windows)]
        if let Some(Some(finder)) = self.native.get() {
            finder.stop()?;
        }
        if !keep {
            view.evaluate_script("getSelection().removeAllRanges()")?;
        }
        Ok(())
    }
}

impl Panel {
    /// The answer comes as `PageEvent::Found`.
    pub fn search(&self, text: &str, how: Search) -> Result<()> {
        let Some(events) = self.page.borrow().events.clone() else {
            return Ok(());
        };
        (self.finder).search(&self.browser, text, how, false, move |hits| {
            let _ = events.try_send(PageEvent::Found(hits.count > 0));
        })
    }

    pub fn end_search(&self, keep: bool) -> Result<()> {
        self.finder.stop(&self.browser, keep)
    }
}

#[cfg(windows)]
mod native {
    use super::*;
    use ::windows::core::{HSTRING, Interface};
    use webview2_com::{
        FindActiveMatchIndexChangedEventHandler, FindMatchCountChangedEventHandler,
        FindStartCompletedHandler,
        Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_2, ICoreWebView2_28, ICoreWebView2Environment15, ICoreWebView2Find,
            ICoreWebView2FindOptions,
        },
    };
    use wry::WebViewExtWindows;

    /// Tells how many matches there are. A search tells it at least once.
    type Heard = Rc<dyn Fn()>;

    pub(super) struct Finder {
        find: ICoreWebView2Find,
        options: ICoreWebView2FindOptions,
        /// What was searched, and whether capital letters counted.
        text: RefCell<Option<(String, bool)>>,
        tell: Heard,
    }

    fn hits(find: &ICoreWebView2Find) -> Hits {
        let (mut at, mut count) = (0, 0);
        // SAFETY: a live object of this thread writes to local variables.
        unsafe {
            let _ = find.MatchCount(&mut count);
            let _ = find.ActiveMatchIndex(&mut at);
        }
        let number = |value: i32| usize::try_from(value).unwrap_or(0);
        let count = number(count);
        Hits {
            at: number(at).min(count),
            count,
        }
    }

    impl Finder {
        pub fn new(browser: &WebView, heard: impl Fn(Hits) + 'static) -> Result<Self> {
            // SAFETY: all objects belong to the browser of this thread. The
            // handlers keep none of them.
            unsafe {
                let view = browser.controller().CoreWebView2()?;
                let find = view.cast::<ICoreWebView2_28>()?.Find()?;
                let options = (view.cast::<ICoreWebView2_2>()?.Environment()?)
                    .cast::<ICoreWebView2Environment15>()?
                    .CreateFindOptions()?;
                options.SetSuppressDefaultFindDialog(true)?;
                options.SetShouldHighlightAllMatches(true)?;
                let heard = Rc::new(heard);
                let changed = heard.clone();
                let handler =
                    FindMatchCountChangedEventHandler::create(Box::new(move |find, _| {
                        changed(find.as_ref().map(hits).unwrap_or_default());
                        Ok(())
                    }));
                find.add_MatchCountChanged(&handler, &mut 0)?;
                let moved = heard.clone();
                let handler =
                    FindActiveMatchIndexChangedEventHandler::create(Box::new(move |find, _| {
                        moved(find.as_ref().map(hits).unwrap_or_default());
                        Ok(())
                    }));
                find.add_ActiveMatchIndexChanged(&handler, &mut 0)?;
                let own = find.clone();
                Ok(Self {
                    find,
                    options,
                    text: RefCell::default(),
                    tell: Rc::new(move || heard(hits(&own))),
                })
            }
        }

        pub fn search(&self, text: &str, how: Search, case: bool) -> Result<()> {
            let wanted = Some((text.to_owned(), case));
            // SAFETY: as above.
            unsafe {
                if *self.text.borrow() == wanted && how != Search::Text {
                    if how == Search::Previous {
                        self.find.FindPrevious()?;
                    } else {
                        self.find.FindNext()?;
                    }
                    (self.tell)();
                    return Ok(());
                }
                self.text.replace(wanted);
                self.options.SetFindTerm(&HSTRING::from(text))?;
                self.options.SetIsCaseSensitive(case)?;
                let tell = self.tell.clone();
                let handler = FindStartCompletedHandler::create(Box::new(move |_| {
                    tell();
                    Ok(())
                }));
                self.find.Start(&self.options, &handler)?;
            }
            Ok(())
        }

        pub fn stop(&self) -> Result<()> {
            if self.text.take().is_some() {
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
        let text = script("a\"); alert(1); (\"\u{2028}", Search::Previous, false).unwrap();
        assert!(text.contains(r#"window.find("a\"); alert(1); (\""#));
        assert!(text.contains(", false, true, true)"));
        assert!(text.contains("if (false &&"));
        assert!(
            script("a", Search::Text, true)
                .unwrap()
                .contains("if (true &&")
        );
    }
}
