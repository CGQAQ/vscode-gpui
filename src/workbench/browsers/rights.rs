//! What sites may use, and the files that they offer. A page waits until
//! someone answers.
use super::*;
use crate::webview::{Download, Message, Request, Right, SignIn, Speech, Verdict, origin};
use crate::workbench::{
    file_dialogs::{Ask, Kind},
    source_control::flow::{Flow, Step},
};
use gpui::PromptButton;
use std::collections::VecDeque;

/// The name of a right, and what it lets a site do.
pub(super) fn words(right: Right) -> (&'static str, &'static str) {
    match right {
        Right::Location => ("Location", "Access this device's geographic location"),
        Right::Camera => ("Camera", "Capture video from cameras"),
        Right::Microphone => ("Microphone", "Capture audio from microphones"),
        Right::Sensors => ("Sensors", "Read motion and environmental sensors"),
        Right::Clipboard => ("Clipboard", "Read from and write to the system clipboard"),
        Right::Notifications => ("Notifications", "Display desktop notifications"),
    }
}

pub(super) fn state(right: Right, decision: Option<bool>) -> String {
    match decision {
        Some(true) => "Allowed".into(),
        Some(false) => "Blocked".into(),
        None if right.is_free() => "Allowed (default)".into(),
        None => "Ask (default)".into(),
    }
}

/// The part of an origin that people read.
pub(super) fn displayed(origin: &str) -> String {
    match zoom::site(origin) {
        Some(site) => site,
        None => host_label(origin),
    }
}

/// Something that waits for an answer.
pub(super) enum Question {
    Right(Request),
    Download(Download),
    Message(Message),
    SignIn(SignIn),
}

/// The buttons below a message of a page.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Reply {
    Yes,
    No,
    /// No, and the page shall be silent from now on.
    Quiet,
}

fn replies(message: &Message) -> Vec<(&'static str, Reply)> {
    let mut all = match message.kind {
        Speech::Leaves => return vec![("Leave", Reply::Yes), ("Stay", Reply::No)],
        Speech::Says => vec![("OK", Reply::Yes)],
        Speech::Asks | Speech::Wants(_) => vec![("OK", Reply::Yes), ("Cancel", Reply::No)],
    };
    if message.again {
        all.push(("Block More Messages", Reply::Quiet));
    }
    all
}

fn speaker(from: Option<&str>) -> String {
    from.map_or_else(|| "This page".into(), displayed)
}

impl Question {
    /// Someone has to write something.
    fn wants_text(&self) -> bool {
        match self {
            Self::SignIn(_) => true,
            Self::Message(message) => matches!(message.kind, Speech::Wants(_)),
            Self::Right(_) | Self::Download(_) => false,
        }
    }
}

/// Ask for the text that a page wants.
async fn write(message: Message, flow: &mut Flow) -> Step {
    let from = speaker(message.from.as_deref());
    let value = match &message.kind {
        Speech::Wants(text) => text.clone(),
        _ => String::new(),
    };
    let text = message.text.trim();
    let prompt = format!("{from} says: {text}");
    let written = flow.input_from(
        prompt.trim_end_matches([':', ' ']),
        String::new(),
        value,
        None,
        None,
    );
    let written = written.await?;
    message.answer(Some(written), false);
    Ok(())
}

/// Why someone should think before they sign in.
fn sign_in_text(ask: &SignIn) -> String {
    let place = displayed(&ask.place);
    let mut text = match ask.is_proxy {
        true => format!("Sign in to the proxy {place}."),
        false => format!("Sign in to {place}."),
    };
    if ask.again {
        text.push_str(" The last name or password was wrong.");
    }
    if !ask.is_secure {
        text.push_str(" The password goes there without encryption.");
    }
    text
}

async fn sign_in(ask: SignIn, flow: &mut Flow) -> Step {
    let prompt = sign_in_text(&ask);
    let name = flow.input(&prompt, "Name".into()).await?;
    let password = (flow.input_secret(Some(prompt), "Password".into(), true)).await?;
    ask.answer(name, password);
    Ok(())
}

/// The questions of a page come one after another.
#[derive(Default)]
pub(super) struct Questions {
    waiting: VecDeque<Question>,
    open: Option<Task<()>>,
    /// What was dismissed is not asked again before the next page.
    dismissed: BTreeSet<(String, Right)>,
}

impl Questions {
    /// Another page came, and its questions are its own.
    pub fn forget(&mut self) {
        self.waiting.clear();
        self.dismissed.clear();
    }
}

fn text(question: &Question) -> (String, String, Vec<PromptButton>) {
    match question {
        Question::Right(request) => {
            let (label, what) = words(request.right);
            (
                format!("{} wants access to {label}", displayed(&request.origin)),
                format!("• {what}"),
                vec![
                    PromptButton::new("Allow"),
                    PromptButton::new("Block"),
                    PromptButton::cancel("Cancel"),
                ],
            )
        }
        Question::Download(file) => {
            let size = file.size.map(super::super::unopened::size_text);
            let size = size.map_or_else(String::new, |size| format!(" ({size})"));
            let from = origin(&file.url).map(|origin| displayed(&origin));
            (
                format!(
                    "Do you want to save {}{size} from {}?",
                    name(&file.path),
                    from.unwrap_or_else(|| "this page".into())
                ),
                "Only save files from sites that you trust.".into(),
                vec![
                    PromptButton::new("Save As..."),
                    PromptButton::cancel("Cancel"),
                ],
            )
        }
        Question::Message(message) => {
            let (title, detail) = match message.kind {
                Speech::Leaves => (
                    "Leave this page?".into(),
                    "Changes that you made may not be saved.".into(),
                ),
                _ => (
                    format!("{} says", speaker(message.from.as_deref())),
                    message.text.clone(),
                ),
            };
            let buttons = replies(message);
            let buttons = buttons.into_iter().map(|(name, reply)| match reply {
                Reply::No => PromptButton::cancel(name),
                _ => PromptButton::new(name),
            });
            (title, detail, buttons.collect())
        }
        // Someone writes the answer.
        Question::SignIn(ask) => (sign_in_text(ask), String::new(), vec![]),
    }
}

fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

impl Workbench {
    pub(super) fn ask_for_page(
        &mut self,
        id: &str,
        question: Question,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        page.questions.waiting.push_back(question);
        if page.questions.open.is_none() {
            self.next_question(id, w, cx);
        }
    }

    fn next_question(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        loop {
            let Some(page) = self.browser_page_mut(id) else {
                return;
            };
            page.questions.open = None;
            let Some(question) = page.questions.waiting.pop_front() else {
                return;
            };
            let Question::Right(request) = question else {
                return self.ask_question(id, question, w, cx);
            };
            let (origin, right) = (request.origin.clone(), request.right);
            let dismissed = page.questions.dismissed.contains(&(origin.clone(), right));
            let scope = page.shared.key.clone();
            match self.browsers.store.right(&scope, &origin, right) {
                Some(true) => request.answer(Verdict::Allow),
                Some(false) => request.answer(Verdict::Block),
                None if right.is_free() => request.answer(Verdict::Once(true)),
                None if dismissed => request.answer(Verdict::Once(false)),
                None => return self.ask_question(id, Question::Right(request), w, cx),
            }
        }
    }

    fn ask_question(
        &mut self,
        id: &str,
        question: Question,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if question.wants_text() {
            #[cfg(feature = "smoke")]
            self.browsers.asked.push(text(&question).0);
            let task = cx.spawn_in(w, {
                let id = id.to_owned();
                async move |this, cx| {
                    let mut flow = Flow::beside(this.clone(), cx.clone());
                    let _ = match question {
                        Question::Message(message) => write(message, &mut flow).await,
                        Question::SignIn(ask) => sign_in(ask, &mut flow).await,
                        Question::Right(_) | Question::Download(_) => Ok(()),
                    };
                    let _ = this.update_here(cx, |app, w, cx| app.next_question(&id, w, cx));
                }
            });
            if let Some(page) = self.browser_page_mut(id) {
                page.questions.open = Some(task);
            }
            return;
        }
        let (title, detail, buttons) = text(&question);
        // Nobody can press a button of a hidden window.
        #[cfg(feature = "smoke")]
        let scripted = services::smoke_test().then(|| {
            self.browsers.asked.push(title.clone());
            self.browsers.answer
        });
        #[cfg(not(feature = "smoke"))]
        let scripted: Option<usize> = None;
        let prompt = scripted.is_none().then(|| {
            let detail = (!detail.is_empty()).then_some(&*detail);
            w.ask(PromptLevel::Info, &title, detail, &buttons, cx)
        });
        let task = cx.spawn_in(w, {
            let id = id.to_owned();
            async move |this, cx| {
                let answer = match (scripted, prompt) {
                    (Some(answer), _) => answer,
                    (None, Some(prompt)) => prompt.await.unwrap_or(usize::MAX),
                    (None, None) => usize::MAX,
                };
                match question {
                    Question::Right(request) => {
                        let _ = this.update(cx, |app, cx| {
                            app.decide(&id, request, answer, cx);
                        });
                    }
                    Question::Download(file) if answer == 0 => {
                        let folder = file.path.parent().unwrap_or(Path::new("")).to_owned();
                        let name = name(&file.path);
                        let target = match scripted {
                            // A workflow leaves the folders of the user alone.
                            Some(_) => store::dir().map(|dir| dir.join(&name)),
                            None => {
                                let dialog = this.update_here(cx, |app, w, cx| {
                                    let ask = Ask::new(Kind::Save, folder).name(&name);
                                    app.ask_path(ask.title("Save As"), w, cx)
                                });
                                match dialog {
                                    Ok(dialog) => dialog.await,
                                    Err(_) => None,
                                }
                            }
                        };
                        if let Some(target) = target {
                            file.save(&target);
                        }
                    }
                    Question::Message(message) => {
                        let reply = replies(&message).get(answer).map(|reply| reply.1);
                        let text = (reply == Some(Reply::Yes)).then(String::new);
                        message.answer(text, reply == Some(Reply::Quiet));
                    }
                    Question::Download(_) | Question::SignIn(_) => {}
                }
                let _ = this.update_here(cx, |app, w, cx| app.next_question(&id, w, cx));
            }
        });
        if let Some(page) = self.browser_page_mut(id) {
            page.questions.open = Some(task);
        }
    }

    fn decide(&mut self, id: &str, request: Request, answer: usize, cx: &mut Context<Self>) {
        let Some(page) = self.browser_page_mut(id) else {
            return;
        };
        let (origin, right) = (request.origin.clone(), request.right);
        let decision = match answer {
            0 => true,
            1 => false,
            _ => {
                page.questions.dismissed.insert((origin, right));
                return;
            }
        };
        let scope = page.shared.key.clone();
        request.answer(if decision {
            Verdict::Allow
        } else {
            Verdict::Block
        });
        let edit = store::Edit::Right {
            scope,
            origin,
            right,
            decision: Some(decision),
        };
        self.change_browser_store(edit, cx);
    }

    /// Change what a site may use, for all pages with the same storage.
    pub(super) fn set_rights(
        &mut self,
        shared: &Rc<storage::Shared>,
        origin: &str,
        changes: &BTreeMap<Right, Option<bool>>,
        cx: &mut Context<Self>,
    ) {
        for tab in &self.tabs {
            if let Tab::Browser(page) = tab
                && Rc::ptr_eq(&page.shared, shared)
                && !page.browser.sleeps()
            {
                for (right, decision) in changes {
                    page.browser.set_right(origin, *right, *decision);
                }
                break;
            }
        }
        for (right, decision) in changes {
            let edit = store::Edit::Right {
                scope: shared.key.clone(),
                origin: origin.to_owned(),
                right: *right,
                decision: *decision,
            };
            self.change_browser_store(edit, cx);
        }
    }

    pub(super) fn downloaded(&mut self, path: &Path, complete: bool, cx: &mut Context<Self>) {
        let name = name(path);
        match complete {
            true => self.message("info", format!("Saved {name}."), cx),
            false => self.message("warn", format!("{name} was not saved completely."), cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_talks_too_much_can_be_silenced() {
        let say = |kind: Speech, again: bool| {
            let from = Some("https://a.test".to_owned());
            Message::new(from, kind, "Hello".into(), again, |_, _| {})
        };
        let names = |message: Message| -> Vec<_> {
            replies(&message).into_iter().map(|reply| reply.0).collect()
        };
        assert_eq!(names(say(Speech::Says, false)), ["OK"]);
        assert_eq!(
            names(say(Speech::Asks, true)),
            ["OK", "Cancel", "Block More Messages"]
        );
        assert_eq!(names(say(Speech::Leaves, true)), ["Leave", "Stay"]);
        let (title, detail, buttons) = text(&Question::Message(say(Speech::Asks, false)));
        assert_eq!((&*title, &*detail), ("a.test says", "Hello"));
        assert!(buttons[1].is_cancel() && !buttons[0].is_cancel());
        assert!(Question::Message(say(Speech::Wants("x".into()), false)).wants_text());
    }

    #[test]
    fn a_sign_in_says_what_is_wrong() {
        let ask = SignIn::new("http://a.test:81".into(), |_| {});
        assert_eq!(
            sign_in_text(&ask),
            "Sign in to a.test:81. The password goes there without encryption."
        );
        let mut ask = ask;
        (ask.is_secure, ask.again, ask.is_proxy) = (true, true, true);
        assert_eq!(
            sign_in_text(&ask),
            "Sign in to the proxy a.test:81. The last name or password was wrong."
        );
    }

    #[test]
    fn rights_belong_to_a_site_or_a_file() {
        for (url, expected, shown) in [
            ("https://a.test/b?c#d", "https://a.test", "a.test"),
            (
                "http://127.0.0.1:81/",
                "http://127.0.0.1:81",
                "127.0.0.1:81",
            ),
            (
                "file:///C:/a%20b.html?c#d",
                "file:///C:/a%20b.html",
                "a b.html",
            ),
        ] {
            let found = origin(url).unwrap();
            assert_eq!(found, expected);
            assert_eq!(displayed(&found), shown);
        }
        for url in ["about:blank", "data:text/html,a", "null", ""] {
            assert_eq!(origin(url), None, "{url}");
        }
    }

    #[test]
    fn questions_name_the_site_and_the_file() {
        let request = Request::new("https://a.test".into(), Right::Camera, |_| ());
        let (title, detail, _) = text(&Question::Right(request));
        assert_eq!(title, "a.test wants access to Camera");
        assert_eq!(detail, "• Capture video from cameras");
        let url = "https://a.test/b".to_owned();
        let file = Download::new(url, "/x/b.zip".into(), Some(1536), |_| ());
        let (title, ..) = text(&Question::Download(file));
        assert_eq!(title, "Do you want to save b.zip (1.50KB) from a.test?");
    }

    #[test]
    fn a_state_says_what_happens() {
        assert_eq!(state(Right::Camera, None), "Ask (default)");
        assert_eq!(state(Right::Sensors, None), "Allowed (default)");
        assert_eq!(state(Right::Sensors, Some(false)), "Blocked");
    }
}
