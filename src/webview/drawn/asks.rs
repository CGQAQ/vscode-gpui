//! What a page of a browser tab asks people: rights, messages, and names with
//! passwords. The browser itself has no window for that.
use super::{
    super::super::asks::{End, Message, Notice, Request, SignIn, Speech},
    *,
};

/// More of a message would not fit on the screen.
const MOST_LETTERS: usize = 2000;

/// The names that the browser has for a right.
fn names(right: Right) -> &'static [&'static str] {
    match right {
        Right::Location => &["geolocation"],
        Right::Camera => &["camera"],
        Right::Microphone => &["microphone"],
        Right::Sensors => &["accelerometer", "gyroscope"],
        Right::Clipboard => &["clipboard-read"],
        Right::Notifications => &["notifications"],
    }
}

fn words(text: &str) -> String {
    let hidden = |c: &char| c.is_control() && !matches!(c, '\n' | '\t');
    let shown = text.chars().filter(|c| !hidden(c));
    shown.take(MOST_LETTERS).collect()
}

/// A picture that a page copies.
fn png(text: &str) -> Option<ClipboardItem> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let bytes = STANDARD.decode(text).ok()?;
    let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes);
    Some(ClipboardItem::new_image(&image))
}

impl Page {
    /// Without a decision the site has to ask again.
    pub fn set_right(&self, origin: &str, right: Right, decision: Option<bool>) {
        let Some(tab) = self.tab() else {
            return;
        };
        let place = (origin.to_owned(), right);
        tab.store.rights.borrow_mut().insert(place, decision);
        if self.session.borrow().is_some() {
            self.tell_right(origin, right, decision);
        }
    }

    pub fn tell_right(&self, origin: &str, right: Right, decision: Option<bool>) {
        let setting = match decision {
            Some(true) => "granted",
            Some(false) => "denied",
            None if right.is_free() => "granted",
            None => "prompt",
        };
        let site = match origin.starts_with("file:") {
            true => "file:///",
            false => origin,
        };
        let engine = self.engine.borrow();
        for name in names(right) {
            let mut wish =
                json!({"permission": {"name": name}, "setting": setting, "origin": site});
            if let Some(context) = self.context() {
                wish["browserContextId"] = context.into();
            }
            if let Some(engine) = &*engine {
                engine.call(None, "Browser.setPermission", wish, None);
            }
        }
    }

    /// The site of a frame that asks. A file asks for itself.
    fn site_of(&self, tab: &Tab, session: &str, frame: &Value) -> Option<String> {
        let place = (session.to_owned(), frame.as_u64()?);
        let from = tab.sites.borrow().get(&place)?.clone();
        match from.starts_with("file:") {
            true => origin(&self.address.borrow()),
            false => origin(&from),
        }
    }

    /// A script of the page wants what only the app can give.
    pub fn asked(
        self: &Rc<Self>,
        tab: &Tab,
        session: &str,
        wish: &Value,
        frame: &Value,
        cx: &mut App,
    ) {
        let site = self.site_of(tab, session, frame);
        let (page, session, id) = (Rc::downgrade(self), session.to_owned(), wish["id"].clone());
        let place = frame.clone();
        let answer = move |answer: Value| {
            if let Some(page) = page.upgrade()
                && let Some(engine) = &*page.engine.borrow()
            {
                let script = format!("window[{}]?.({id}, {answer})", json!(page.word));
                let run = json!({"expression": script, "contextId": place});
                engine.call(Some(&session), "Runtime.evaluate", run, None);
            }
        };
        let is_used = self.focused.get() && tab.last_use().is_some();
        match wish["type"].as_str() {
            Some("right") => {
                let right = serde_json::from_value::<Right>(wish["right"].clone());
                let (Ok(right), Some(site)) = (right, site) else {
                    return answer(false.into());
                };
                let page = Rc::downgrade(self);
                let request = Request::new(site.clone(), right, move |verdict| {
                    let decision = verdict.decision();
                    if let Some(page) = page.upgrade() {
                        page.set_right(&site, right, decision);
                    }
                    answer(json!(decision));
                });
                tab.reporter.ask(Ask::Permission(request));
            }
            Some("notify") => {
                let Some(site) = site else {
                    return answer(json!(End::Error));
                };
                let notice = Notice::new(site, wish, move |end| answer(json!(end)));
                tab.reporter.ask(Ask::Notify(notice));
            }
            Some("unnotify") => {
                let key = wish["key"].as_str().unwrap_or_default().to_owned();
                tab.reporter.ask(Ask::Unnotify(key));
                answer(Value::Null);
            }
            Some("copy") => {
                let text = |key: &str| wish[key].as_str();
                let item = text("text").map(|text| ClipboardItem::new_string(text.to_owned()));
                let item = item.or_else(|| png(text("image")?));
                let item = item.filter(|_| is_used);
                answer(item.is_some().into());
                if let Some(item) = item {
                    copy(item, cx);
                }
            }
            Some("paste") => {
                let may = site.is_some_and(|site| {
                    let place = (site, Right::Clipboard);
                    tab.store.rights.borrow().get(&place) == Some(&Some(true))
                });
                let text = (may && self.focused.get())
                    .then(|| clipboard_text(cx).and_then(|item| item.text()));
                answer(json!(text.map(Option::unwrap_or_default)));
            }
            _ => {}
        }
    }

    /// The page waits until someone has read its message.
    pub fn ask_message(self: &Rc<Self>, tab: &Tab, params: &Value) {
        let text = |key: &str| words(params[key].as_str().unwrap_or_default());
        let kind = match params["type"].as_str() {
            Some("confirm") => Speech::Asks,
            Some("prompt") => Speech::Wants(text("defaultPrompt")),
            Some("beforeunload") => Speech::Leaves,
            _ => Speech::Says,
        };
        let (page, stays) = (Rc::downgrade(self), kind == Speech::Leaves);
        let answer = move |text: Option<String>, quiet: bool| {
            let Some(page) = page.upgrade() else {
                return;
            };
            if let Some(tab) = page.tab() {
                if quiet {
                    tab.talked.set(Some(false));
                }
                if stays && text.is_none() {
                    // Nothing else says that the load has ended.
                    tab.give_up();
                }
            }
            let mut answer = json!({"accept": text.is_some()});
            if let Some(text) = text {
                answer["promptText"] = text.into();
            }
            page.tell("Page.handleJavaScriptDialog", answer);
        };
        let again = match tab.talked.get() {
            // Someone had enough of them.
            Some(false) if kind != Speech::Leaves => return answer(None, false),
            talked => talked.is_some(),
        };
        if kind != Speech::Leaves {
            tab.talked.set(Some(true));
        }
        let from = origin(params["url"].as_str().unwrap_or_default());
        let message = Message::new(from, kind, text("message"), again, answer);
        tab.reporter.ask(Ask::Message(message));
    }

    /// A site wants a name and a password before it sends a page.
    pub fn ask_sign_in(self: &Rc<Self>, tab: &Tab, session: &str, params: &Value) {
        let asks = &params["authChallenge"];
        let from = asks["origin"].as_str().unwrap_or_default().to_owned();
        let (page, id) = (Rc::downgrade(self), params["requestId"].clone());
        let (place, session) = (from.clone(), session.to_owned());
        let answer = move |account: Option<(String, String)>| {
            let Some(page) = page.upgrade() else {
                return;
            };
            let response = match account {
                Some((name, password)) => {
                    if let Some(tab) = page.tab() {
                        tab.signed.borrow_mut().insert(place);
                    }
                    json!({"response": "ProvideCredentials", "username": name,
                        "password": password})
                }
                None => json!({"response": "CancelAuth"}),
            };
            let answer = json!({"requestId": id, "authChallengeResponse": response});
            page.tell_in(&session, "Fetch.continueWithAuth", answer);
        };
        let mut sign_in = SignIn::new(from.clone(), answer);
        sign_in.is_proxy = asks["source"] == "Proxy";
        sign_in.is_secure = from.starts_with("https:");
        sign_in.again = tab.signed.borrow().contains(&from);
        tab.reporter.ask(Ask::SignIn(sign_in));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::v1::test;

    #[test]
    fn messages_are_plain_and_not_endless() {
        assert_eq!(words("a\u{7}b\nc\td"), "ab\nc\td");
        assert_eq!(words(&"x".repeat(5000)).len(), MOST_LETTERS);
        assert!(png("no picture!").is_none());
        for right in Right::ALL {
            assert!(!names(right).is_empty());
        }
    }
}
