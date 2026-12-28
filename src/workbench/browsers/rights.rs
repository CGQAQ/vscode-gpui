//! What sites may use, and the files that they offer. A page waits until
//! someone answers.
use super::*;
use crate::webview::{Download, Request, Right, Verdict, origin};
use crate::workbench::file_dialogs::{Ask, Kind};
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
        let (title, detail, buttons) = text(&question);
        // Nobody can press a button of a hidden window.
        #[cfg(feature = "smoke")]
        let scripted = services::smoke_test().then(|| {
            self.browsers.asked.push(title.clone());
            self.browsers.answer
        });
        #[cfg(not(feature = "smoke"))]
        let scripted: Option<usize> = None;
        let prompt = scripted
            .is_none()
            .then(|| w.ask(PromptLevel::Info, &title, Some(&detail), &buttons, cx));
        let task = cx.spawn_in(w, {
            let id = id.to_owned();
            async move |this, cx| {
                let answer = match (scripted, prompt) {
                    (Some(answer), _) => answer,
                    (None, Some(prompt)) => prompt.await.unwrap_or(2),
                    (None, None) => 2,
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
                    Question::Download(_) => {}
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
