//! What a page wants that needs a yes: to use a device of the computer, or to
//! save a file. A question that nobody answers is a no.
use std::path::{Path, PathBuf};

/// What a site can be allowed to use.
#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Right {
    Location,
    Camera,
    Microphone,
    Sensors,
    Clipboard,
    Notifications,
}

impl Right {
    pub const ALL: [Self; 6] = [
        Self::Location,
        Self::Camera,
        Self::Microphone,
        Self::Sensors,
        Self::Clipboard,
        Self::Notifications,
    ];

    /// What the pages of this system can ask for.
    pub fn offered() -> impl Iterator<Item = Self> {
        let drawn = super::draws();
        let all = Self::ALL.into_iter();
        all.filter(move |right| match right {
            Self::Camera | Self::Microphone => true,
            // A browser without a window shows none.
            Self::Notifications => cfg!(windows) && !drawn,
            _ => cfg!(windows) || drawn,
        })
    }

    /// Sites have it as long as nobody takes it away.
    pub fn is_free(self) -> bool {
        self == Self::Sensors
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Block,
    /// Yes or no, but only this time.
    Once(bool),
}

/// What rights belong to: a site, or a single file.
pub fn origin(url: &str) -> Option<String> {
    let mut url = url::Url::parse(url).ok()?;
    match url.scheme() {
        "http" | "https" => Some(url.origin().ascii_serialization()),
        "file" => {
            url.set_query(None);
            url.set_fragment(None);
            Some(url.into())
        }
        _ => None,
    }
}

pub struct Request {
    /// The site, or the address of a file.
    pub origin: String,
    pub right: Right,
    answer: Option<Box<dyn FnOnce(Verdict)>>,
}

impl Request {
    pub fn new(origin: String, right: Right, answer: impl FnOnce(Verdict) + 'static) -> Self {
        Self {
            origin,
            right,
            answer: Some(Box::new(answer)),
        }
    }

    pub fn answer(mut self, verdict: Verdict) {
        if let Some(answer) = self.answer.take() {
            answer(verdict);
        }
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        if let Some(answer) = self.answer.take() {
            answer(Verdict::Once(false));
        }
    }
}

type Save = Box<dyn FnOnce(Option<&Path>)>;

/// A file that a page wants to save.
pub struct Download {
    pub url: String,
    /// Where the system would save it.
    pub path: PathBuf,
    pub size: Option<u64>,
    save: Option<Save>,
}

impl Download {
    pub fn new(
        url: String,
        path: PathBuf,
        size: Option<u64>,
        save: impl FnOnce(Option<&Path>) + 'static,
    ) -> Self {
        Self {
            url,
            path,
            size,
            save: Some(Box::new(save)),
        }
    }

    pub fn save(mut self, path: &Path) {
        if let Some(save) = self.save.take() {
            save(Some(path));
        }
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        if let Some(save) = self.save.take() {
            save(None);
        }
    }
}

/// What kind of message a page has for people.
#[derive(Clone, Debug, PartialEq)]
pub enum Speech {
    Says,
    Asks,
    /// It wants a text, and suggests this one.
    Wants(String),
    /// Something on it could get lost.
    Leaves,
}

type Reply = Box<dyn FnOnce(Option<String>, bool)>;

/// A message of a page, which waits for the answer.
pub struct Message {
    pub from: Option<String>,
    pub kind: Speech,
    pub text: String,
    /// It is not the first one of this page.
    pub again: bool,
    answer: Option<Reply>,
}

impl Message {
    pub fn new(
        from: Option<String>,
        kind: Speech,
        text: String,
        again: bool,
        answer: impl FnOnce(Option<String>, bool) + 'static,
    ) -> Self {
        Self {
            from,
            kind,
            text,
            again,
            answer: Some(Box::new(answer)),
        }
    }

    /// Nothing is a no. The page shows no more messages if it shall be `quiet`.
    pub fn answer(mut self, text: Option<String>, quiet: bool) {
        if let Some(answer) = self.answer.take() {
            answer(text, quiet);
        }
    }
}

impl Drop for Message {
    fn drop(&mut self) {
        if let Some(answer) = self.answer.take() {
            answer(None, false);
        }
    }
}

type Account = Box<dyn FnOnce(Option<(String, String)>)>;

/// A site or a proxy lets nobody in without a name and a password.
pub struct SignIn {
    pub place: String,
    pub is_proxy: bool,
    pub is_secure: bool,
    /// The last ones were wrong.
    pub again: bool,
    answer: Answers,
}

/// Says no when it goes away.
struct Answers(Option<Account>);

impl Drop for Answers {
    fn drop(&mut self) {
        if let Some(answer) = self.0.take() {
            answer(None);
        }
    }
}

impl SignIn {
    pub fn new(place: String, answer: impl FnOnce(Option<(String, String)>) + 'static) -> Self {
        Self {
            place,
            is_proxy: false,
            is_secure: false,
            again: false,
            answer: Answers(Some(Box::new(answer))),
        }
    }

    pub fn answer(mut self, name: String, password: String) {
        if let Some(answer) = self.answer.0.take() {
            answer(Some((name, password)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn a_page_never_waits_for_ever() {
        let heard = Rc::new(RefCell::new(vec![]));
        let say = || {
            let heard = heard.clone();
            let answer = move |text, quiet| heard.borrow_mut().push((text, quiet));
            Message::new(None, Speech::Asks, "Sure?".into(), false, answer)
        };
        say().answer(Some(String::new()), true);
        drop(say());
        assert_eq!(
            *heard.borrow(),
            [(Some(String::new()), true), (None, false)]
        );
        let accounts = Rc::new(RefCell::new(vec![]));
        let ask = || {
            let accounts = accounts.clone();
            SignIn::new("http://a.test".into(), move |account| {
                accounts.borrow_mut().push(account);
            })
        };
        ask().answer("me".into(), "word".into());
        drop(ask());
        assert_eq!(
            *accounts.borrow(),
            [Some(("me".into(), "word".into())), None]
        );
    }

    #[test]
    fn a_question_without_an_answer_is_a_no() {
        let heard = Rc::new(RefCell::new(vec![]));
        let ask = || {
            let heard = heard.clone();
            Request::new("http://a.test".into(), Right::Camera, move |verdict| {
                heard.borrow_mut().push(verdict);
            })
        };
        ask().answer(Verdict::Allow);
        ask().answer(Verdict::Block);
        drop(ask());
        assert_eq!(
            *heard.borrow(),
            [Verdict::Allow, Verdict::Block, Verdict::Once(false)]
        );
        let saved = Rc::new(RefCell::new(vec![]));
        let offer = || {
            let saved = saved.clone();
            Download::new("http://a.test/b".into(), "b".into(), None, move |path| {
                saved.borrow_mut().push(path.map(Path::to_owned));
            })
        };
        offer().save(Path::new("c"));
        drop(offer());
        assert_eq!(*saved.borrow(), [Some("c".into()), None]);
    }
}
