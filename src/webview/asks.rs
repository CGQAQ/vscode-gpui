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
        let devices = [Self::Camera, Self::Microphone];
        let all = Self::ALL.into_iter();
        all.filter(move |right| cfg!(windows) || devices.contains(right))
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::RefCell, rc::Rc};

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
