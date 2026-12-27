//! Looks for the reason of a problem together with the user: Extension
//! Bisect and Troubleshoot Issue. Only the extension host restarts, and
//! nothing is written to disk before an extension is named.
use super::bisect::{Bisect, Found};
use super::*;

pub(in crate::workbench) const START: &str = "extension.bisect.start";
pub(in crate::workbench) const NEXT: &str = "extension.bisect.next";
pub(in crate::workbench) const STOP: &str = "extension.bisect.stop";
pub(in crate::workbench) const TROUBLE: &str = "workbench.action.troubleshootIssue.start";
pub(in crate::workbench) const TROUBLE_STOP: &str = "workbench.action.troubleshootIssue.stop";

const BISECT: &str = "Extension Bisect";
const ISSUE: &str = "Troubleshoot Issue";
const REPORT: &str = "Report Issue…";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, START | NEXT | STOP | TROUBLE | TROUBLE_STOP)
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Hunt {
    Bisect(Bisect),
    /// Is it an extension at all? All of these are off.
    Extensions(Vec<String>),
    /// Then own settings and shortcuts are off as well.
    Settings(Vec<String>),
}

/// What an answer leads to.
#[derive(Debug, PartialEq)]
enum Next {
    Ask(Hunt),
    Done(End),
}

#[derive(Debug, PartialEq)]
enum End {
    Extension(String),
    Nothing,
    Settings,
    App,
}

impl Hunt {
    fn off(&self) -> &[String] {
        match self {
            Self::Bisect(state) => state.off(),
            Self::Extensions(ids) | Self::Settings(ids) => ids,
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Self::Bisect(_) => BISECT,
            _ => ISSUE,
        }
    }

    fn question(&self) -> String {
        let done = match self {
            Self::Bisect(state) => match state.off().len() {
                1 => "has disabled 1 extension".to_owned(),
                count => format!("has disabled {count} extensions"),
            },
            Self::Extensions(_) => "has disabled all installed extensions for now".into(),
            Self::Settings(_) => {
                "also ignores your own settings and keyboard shortcuts for now".into()
            }
        };
        format!(
            "{} is active and {done}. Check if you can still reproduce the problem.",
            self.name()
        )
    }

    fn next(&self, bad: bool) -> Next {
        let bisect = |state: &Bisect| match state.next(bad) {
            Ok(state) => Next::Ask(Self::Bisect(state)),
            Err(Found::Extension(id)) => Next::Done(End::Extension(id)),
            Err(Found::Nothing) => Next::Done(End::Nothing),
        };
        match self {
            Self::Bisect(state) => bisect(state),
            // It is one of them, and the first question is answered.
            Self::Extensions(ids) if !bad => bisect(&Bisect::new(ids.clone())),
            Self::Extensions(ids) => Next::Ask(Self::Settings(ids.clone())),
            Self::Settings(_) => Next::Done(if bad { End::App } else { End::Settings }),
        }
    }
}

impl Developer {
    /// The extensions that only the search has turned off.
    pub fn hidden(&self) -> &[String] {
        self.hunt.as_ref().map_or(&[], |hunt| hunt.off())
    }

    pub fn hides(&self, id: &str) -> Option<&'static str> {
        let hunt = self.hunt.as_ref()?;
        let found = hunt.off().iter().any(|off| off.eq_ignore_ascii_case(id));
        found.then(|| hunt.name())
    }

    /// Whether own settings and shortcuts are off for a while.
    pub fn is_plain(&self) -> bool {
        matches!(self.hunt, Some(Hunt::Settings(_)))
    }

    pub fn is_bisecting(&self) -> bool {
        matches!(self.hunt, Some(Hunt::Bisect(_)))
    }

    pub fn is_hunting(&self) -> bool {
        self.hunt.is_some()
    }

    pub fn is_troubleshooting(&self) -> bool {
        self.is_hunting() && !self.is_bisecting()
    }

    /// What conditions of shortcuts can ask.
    pub fn keys(&self) -> [(&'static str, &'static str); 4] {
        let yes = |on| if on { "true" } else { "false" };
        let profile = &self.running.profile;
        let state = match profile.since {
            Some(_) => "running",
            None => "none",
        };
        [
            ("isExtensionBisectActive", yes(self.is_bisecting())),
            ("isIssueTroubleshootActive", yes(self.is_troubleshooting())),
            ("profileSessionState", state),
            ("extensionHostProfileRecorded", yes(profile.known)),
        ]
    }

    /// Whether a command makes sense at the moment.
    pub fn offers(&self, id: &str) -> bool {
        match id {
            START | TROUBLE => self.hunt.is_none(),
            NEXT | STOP => self.is_bisecting(),
            TROUBLE_STOP => self.is_troubleshooting(),
            running::START => self.running.profile.since.is_none(),
            running::STOP => self.running.profile.since.is_some(),
            running::END => false,
            running::SAVE => self.running.profile.known,
            running::SHOW => self.running.profile.file.is_some(),
            _ => true,
        }
    }

    /// The user has read which extension was slow.
    pub fn forget_slow(&mut self) {
        self.running.slow = None;
    }

    /// The text of the message in the corner, with its buttons.
    pub fn card(&self) -> Option<(String, Vec<(&'static str, &'static str)>)> {
        if let Some(hunt) = &self.hunt {
            let stop = match hunt {
                Hunt::Bisect(_) => "Stop Bisect",
                _ => "Stop",
            };
            let answers = vec![
                (GOOD, "I Can't Reproduce"),
                (BAD, "I Can Reproduce"),
                (END, stop),
            ];
            return Some((hunt.question(), answers));
        }
        if let Some(text) = self.grammar_card() {
            return Some((text, vec![(grammar_log::STOP, "Stop")]));
        }
        let name = self.running.slow.as_ref()?;
        let text = format!(
            "The extension '{name}' took a very long time for its last operation. Other extensions could not run meanwhile."
        );
        Some((text, vec![(SLOW, "Show Running Extensions")]))
    }
}

const GOOD: &str = "hunt-good";
const BAD: &str = "hunt-bad";
const END: &str = "hunt-stop";
const SLOW: &str = "slow-extension";

impl Workbench {
    pub(super) fn hunt_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if !self.developer.offers(id) {
            return;
        }
        match id {
            START | TROUBLE => self.ask_to_hunt(id == TROUBLE, w, cx),
            NEXT => self.ask_hunt_result(w, cx),
            _ => self.stop_hunt(w, cx),
        }
    }

    pub(in crate::workbench) fn answer_tool_card(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match id {
            GOOD | BAD => self.answer_hunt(id == BAD, w, cx),
            END => self.stop_hunt(w, cx),
            grammar_log::STOP => self.stop_grammar_log(),
            _ => {
                self.developer.running.slow = None;
                if id == SLOW {
                    self.running_command(running::OPEN, w, cx);
                }
            }
        }
        cx.notify();
    }

    fn ask_to_hunt(&mut self, trouble: bool, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_turn_extensions(cx) {
            return;
        }
        let loaded = self.extensions.iter().map(|ext| ext.id.to_lowercase());
        let ids: Vec<_> = loaded.collect();
        if ids.is_empty() && !trouble {
            let text = "No installed extension is active, so none can cause a problem.";
            return self.message("info", text, cx);
        }
        let restarts = "The extension host will restart and close its panels and terminals.";
        let (title, detail) = if trouble {
            let text = "This helps to find the cause of a problem. It can be an extension, your own settings, or Code GPUI itself. The extension host restarts several times, and each time you say if you still see the problem.";
            (ISSUE, format!("{text}\n\n{restarts}"))
        } else {
            let rounds = Bisect::rounds(ids.len());
            let text = format!(
                "This turns off a part of your extensions again and again to find the one that causes a problem. It asks about {rounds} times if you still see the problem."
            );
            (BISECT, format!("{text}\n\n{restarts}"))
        };
        let start = if trouble { ISSUE } else { "Start Bisect" };
        let buttons = ["Cancel", start];
        let prompt = w.ask(PromptLevel::Info, title, Some(&detail), &buttons, cx);
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(prompt.await, Ok(1)) {
                return;
            }
            let _ = this.update_here(cx, |app, w, cx| {
                let hunt = match trouble {
                    false => Hunt::Bisect(Bisect::new(ids)),
                    // Without extensions only the settings are left.
                    true if ids.is_empty() => Hunt::Settings(ids),
                    true => Hunt::Extensions(ids),
                };
                app.set_hunt(Some(hunt), w, cx);
            });
        })
        .detach();
    }

    /// The question of the card for those who use only the keyboard.
    fn ask_hunt_result(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(hunt) = self.developer.hunt.clone() else {
            return;
        };
        let buttons = [
            "Cancel",
            "I Can't Reproduce",
            "I Can Reproduce",
            "Stop Bisect",
        ];
        let text = hunt.question();
        let prompt = w.ask(PromptLevel::Info, hunt.name(), Some(&text), &buttons, cx);
        cx.spawn_in(w, async move |this, cx| {
            let answer = prompt.await;
            let _ = this.update_here(cx, |app, w, cx| {
                if app.developer.hunt.as_ref() != Some(&hunt) {
                    return;
                }
                match answer {
                    Ok(1) => app.answer_hunt(false, w, cx),
                    Ok(2) => app.answer_hunt(true, w, cx),
                    Ok(3) => app.stop_hunt(w, cx),
                    _ => {}
                }
            });
        })
        .detach();
    }

    /// Restarts the host for the next step. Nothing changes if it can't.
    fn set_hunt(&mut self, hunt: Option<Hunt>, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let old = std::mem::replace(&mut self.developer.hunt, hunt);
        let plain = |hunt: &Option<Hunt>| matches!(hunt, Some(Hunt::Settings(_)));
        if !self.start_host(w, cx) {
            self.developer.hunt = old;
            return false;
        }
        if plain(&old) != self.developer.is_plain() {
            self.reload_settings(cx);
            self.reload_user_keys(cx);
        }
        cx.notify();
        true
    }

    fn stop_hunt(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.set_hunt(None, w, cx);
    }

    fn answer_hunt(&mut self, bad: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(hunt) = self.developer.hunt.clone() else {
            return;
        };
        match hunt.next(bad) {
            Next::Ask(next) => {
                self.set_hunt(Some(next), w, cx);
            }
            Next::Done(end) if self.can_turn_extensions(cx) => self.finish_hunt(hunt, end, w, cx),
            Next::Done(_) => {}
        }
    }

    fn finish_hunt(&mut self, hunt: Hunt, end: End, w: &mut Window, cx: &mut Context<Self>) {
        let title = hunt.name();
        let own = match &end {
            End::Extension(id) if self.is_anywhere(id) => Some(id.clone()),
            _ => None,
        };
        let text = match &end {
            End::Extension(id) => {
                let name = self.local_info(id).map_or(id, |ext| &ext.name);
                format!("The extension {name} ({id}) causes the problem.")
            }
            End::Nothing => {
                "No extension was found that causes the problem. It might be Code GPUI itself."
                    .into()
            }
            End::Settings => "Your own settings or keyboard shortcuts cause the problem.".into(),
            End::App => {
                "The problem is with Code GPUI, not with an extension or your settings.".into()
            }
        };
        self.log(format!("{title}: {text}"));
        // The last button of a problem that others should know about.
        let buttons: &[&str] = match (&own, &end) {
            (Some(_), _) => &["Enable Again", "Keep Disabled", REPORT],
            (None, End::Settings) => &["OK"],
            _ => &["OK", REPORT],
        };
        let last = buttons.iter().position(|button| *button == REPORT);
        let subject = match end {
            End::Extension(id) => json!(id),
            _ => Value::Null,
        };
        let prompt = w.ask(PromptLevel::Info, title, Some(&text), buttons, cx);
        cx.spawn_in(w, async move |this, cx| {
            let answer = prompt.await.ok();
            let report = answer.is_some() && answer == last;
            let keep = answer == Some(1) && !report;
            let _ = this.update_here(cx, |app, w, cx| {
                if app.developer.hunt.as_ref() != Some(&hunt) {
                    return;
                }
                if let Some(id) = own.filter(|_| keep) {
                    app.keep_disabled(hunt, &id, w, cx);
                } else {
                    // The form reads about the extension while it is known.
                    if report {
                        app.open_report(super::report::OPEN, &subject, w, cx);
                    }
                    app.set_hunt(None, w, cx);
                }
            });
        })
        .detach();
    }

    fn keep_disabled(&mut self, hunt: Hunt, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let path = self.installed_package(id).cloned();
        self.developer.hunt = None;
        let result = match path {
            Some(path) => {
                let stamp = crate::document::Stamp::read(&path);
                self.change_enablement(&[(path, stamp)], &[], false, w, cx)
            }
            None => self.change_enablement(&[], &[id], false, w, cx),
        };
        if !self.explicitly_disabled(id) {
            self.developer.hunt = Some(hunt);
        }
        if let Err(error) = result {
            let text = format!("Could not disable the extension. {error:#}");
            self.message("error", text, cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn troubleshooting_asks_about_extensions_then_settings() {
        let all = ids(&["a.a", "a.b"]);
        let first = Hunt::Extensions(all.clone());
        assert_eq!(first.off(), all);
        let Next::Ask(second) = first.next(true) else {
            panic!("No second question");
        };
        assert_eq!(second, Hunt::Settings(all.clone()));
        assert_eq!(second.next(false), Next::Done(End::Settings));
        assert_eq!(second.next(true), Next::Done(End::App));
        // An extension causes it: only one half is off now.
        let Next::Ask(Hunt::Bisect(state)) = first.next(false) else {
            panic!("No bisect");
        };
        assert_eq!(state.off(), ["a.b"]);
    }

    #[test]
    fn a_single_extension_is_named_at_once() {
        let next = Hunt::Extensions(ids(&["a.a"])).next(false);
        assert_eq!(next, Next::Done(End::Extension("a.a".into())));
    }

    #[test]
    fn the_card_says_what_is_off() {
        let mut developer = Developer::default();
        assert_eq!(developer.card(), None);
        assert!(developer.offers(START) && !developer.offers(NEXT));
        developer.hunt = Some(Hunt::Bisect(Bisect::new(ids(&["a.a"]))));
        let (text, buttons) = developer.card().unwrap();
        assert_eq!(
            text,
            "Extension Bisect is active and has disabled 1 extension. Check if you can still reproduce the problem."
        );
        assert_eq!(buttons.len(), 3);
        assert_eq!(developer.hides("A.a"), Some(BISECT));
        assert_eq!(developer.hides("a.b"), None);
        assert!(
            !developer.offers(START) && !developer.offers(TROUBLE_STOP) && developer.offers(STOP)
        );
        assert!(!developer.is_plain());
        developer.hunt = Some(Hunt::Settings(vec![]));
        assert!(developer.is_plain() && developer.offers(TROUBLE_STOP) && !developer.offers(NEXT));
    }
}
