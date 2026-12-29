//! Find in a page. WebView2 searches by itself and marks every match. For
//! others and an old runtime a script does so.
use super::*;

const SCRIPT: &str = include_str!("find.js");
#[cfg(all(windows, feature = "smoke"))]
thread_local! {
    /// Workflows can try the script here, too.
    pub static WITHOUT_NATIVE_FIND: Cell<bool> = const { Cell::new(false) };
}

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

fn script(request: serde_json::Value) -> String {
    format!("{}({request})", SCRIPT.trim_end())
}

fn hits(answer: &str) -> Hits {
    let read = |text: &str| serde_json::from_str::<serde_json::Value>(text).unwrap_or_default();
    let answer = match read(answer) {
        // Wry gives the text of the script as JSON.
        serde_json::Value::String(text) => read(&text),
        answer => answer,
    };
    let number = |key: &str| answer[key].as_u64().unwrap_or_default() as usize;
    Hits {
        at: number("at"),
        count: number("count"),
    }
}

/// A page that can be searched.
pub(in crate::webview) trait Runs {
    /// Run a script, on macOS and Linux where the page can't see or change it.
    fn beside(&self, script: &str, heard: impl Fn(String) + Send + 'static) -> Result<()>;

    #[cfg(windows)]
    fn view(&self) -> Option<&wry::WebView>;
}

#[cfg(native_pages)]
impl Runs for wry::WebView {
    fn beside(&self, script: &str, heard: impl Fn(String) + Send + 'static) -> Result<()> {
        #[cfg(target_os = "macos")]
        mac::evaluate(&wry::WebViewExtMacOS::webview(self), script, move |text| {
            heard(text.unwrap_or_default())
        })?;
        #[cfg(windows)]
        self.evaluate_script_with_callback(script, heard)?;
        Ok(())
    }

    #[cfg(windows)]
    fn view(&self) -> Option<&wry::WebView> {
        Some(self)
    }
}

fn run(view: &impl Runs, script: &str, heard: impl Fn(Hits) + Send + 'static) -> Result<()> {
    view.beside(script, move |answer| heard(hits(&answer)))
}

impl Finder {
    pub fn search(
        &self,
        view: &impl Runs,
        text: &str,
        how: Search,
        case: bool,
        heard: impl Fn(Hits) + Clone + Send + 'static,
    ) -> Result<()> {
        #[cfg(windows)]
        if let Some(finder) = self.native.get_or_init(|| {
            #[cfg(feature = "smoke")]
            if WITHOUT_NATIVE_FIND.get() {
                return None;
            }
            native::Finder::new(view.view()?, heard.clone()).ok()
        }) {
            return finder.search(text, how, case);
        }
        let how = match how {
            Search::Text => "text",
            Search::Next => "next",
            Search::Previous => "previous",
        };
        let request = serde_json::json!({"how":how,"text":text,"case":case});
        run(view, &script(request), heard)
    }

    /// The marks go away. What is selected can stay.
    pub fn stop(&self, view: &impl Runs, keep: bool) -> Result<()> {
        #[cfg(windows)]
        if let Some(Some(finder)) = self.native.get() {
            finder.stop()?;
            if !keep {
                view.beside("getSelection().removeAllRanges()", |_| {})?;
            }
            return Ok(());
        }
        let request = serde_json::json!({"how":"stop","keep":keep});
        run(view, &script(request), |_| {})
    }
}

impl Panel {
    /// The answer comes as `PageEvent::Found`.
    pub fn search(&self, text: &str, how: Search) -> Result<()> {
        let Some(events) = self.page.borrow().events.clone() else {
            return Ok(());
        };
        (self.finder).search(&*self.browser, text, how, false, move |hits| {
            let _ = events.try_send(PageEvent::Found(hits.count > 0));
        })
    }

    pub fn end_search(&self, keep: bool) -> Result<()> {
        self.finder.stop(&*self.browser, keep)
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
        pub fn new(browser: &wry::WebView, heard: impl Fn(Hits) + 'static) -> Result<Self> {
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
        let request = serde_json::json!({"how":"text","text":"a\"}); alert(1); (\"\u{2028}"});
        let text = script(request.clone());
        let data = text.strip_prefix(SCRIPT.trim_end()).unwrap();
        let data = data
            .strip_prefix('(')
            .and_then(|data| data.strip_suffix(')'));
        let data: serde_json::Value = serde_json::from_str(data.unwrap()).unwrap();
        assert_eq!(data, request);
    }

    #[test]
    fn an_answer_is_two_numbers() {
        let two = Hits { at: 2, count: 5 };
        assert_eq!(hits(r#"{"at":2,"count":5}"#), two);
        assert_eq!(hits(r#""{\"at\":2,\"count\":5}""#), two);
        for nothing in ["", "null", "{}", r#""text""#, r#"{"at":-1,"count":"9"}"#] {
            assert_eq!(hits(nothing), Hits::default(), "{nothing}");
        }
    }
}
