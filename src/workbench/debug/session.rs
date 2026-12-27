//! The life of a program: what the window does when it stops, starts again or
//! ends, and the commands that leave a program or a thread.
use super::*;
use stack::StackRow;

/// A command for a program or a thread that need not have the focus. A program
/// with one thread also does what a thread does.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct StackCommand {
    pub id: &'static str,
    pub session: String,
    pub thread: Option<i64>,
}

/// What the host calls a command for a thread, or for a whole program.
fn told(id: &str) -> Option<(bool, &'static str)> {
    Some(match id {
        "debug.pause" => (true, "pause"),
        "debug.continue" => (true, "continue"),
        "debug.next" => (true, "next"),
        "debug.stepIn" => (true, "stepIn"),
        "debug.stepOut" => (true, "stepOut"),
        "debug.restart" => (false, "workbench.action.debug.restart"),
        "debug.stop" => (false, "workbench.action.debug.stop"),
        "debug.disconnect" => (false, "workbench.action.debug.disconnect"),
        "debug.disconnectAndSuspend" => (false, "workbench.action.debug.disconnectAndSuspend"),
        _ => return None,
    })
}

fn exit_question(programs: usize) -> Option<&'static str> {
    match programs {
        0 => None,
        1 => Some("There is an active debug session, are you sure you want to stop it?"),
        _ => Some("There are active debug sessions, are you sure you want to stop them?"),
    }
}

impl Debugger {
    /// Whether a command that depends on the debugger can work now.
    pub(in crate::workbench) fn offers(&self, id: &str) -> bool {
        let session = self.active_session();
        match id {
            "debug.disconnect" => session.is_some_and(|s| s.detaches),
            "debug.disconnectAndSuspend" => session.is_some_and(|s| s.suspends),
            disassembly::OPEN => self.offers_disassembly(),
            "debug.terminateThread" => self.ends_threads && self.ending_thread().is_some(),
            _ => true,
        }
    }

    /// The chosen thread, or the one whose frames are shown.
    fn ending_thread(&self) -> Option<i64> {
        let chosen = match self.stack.chosen {
            Some(StackRow::Thread(id)) => Some(id),
            _ => self.thread_id,
        };
        chosen.filter(|id| self.threads.iter().any(|thread| thread.id == *id))
    }
}

impl Workbench {
    pub(in crate::workbench) fn run_in_row(
        &mut self,
        command: &StackCommand,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let StackCommand {
            id,
            session,
            thread,
        } = command;
        // The menu can be older than the end of the program.
        let mut sessions = self.debug.sessions.iter();
        let is_here = self.debug.session_id.as_ref() == Some(session)
            || sessions.any(|other| other.id == *session);
        if !is_here || !self.require_trust_in_folder(cx) {
            return;
        }
        let revision = self.debug.thread_revision;
        match (told(id), thread) {
            (Some((true, does)), _) => self.send(json!({"type":"debug","action":"row",
                "session":session,"does":does,"id":thread,"revision":revision})),
            (Some((false, id)), _) => self.send(json!({"type":"command","id":id,
                "args":[null, {"sessionId":session}]})),
            // Only the threads of the chosen program have rows.
            (None, Some(thread)) => self.debug_thread_action(id, *thread, revision),
            (None, None) => {}
        }
    }

    pub(super) fn end_thread(&mut self, cx: &mut Context<Self>) {
        match self
            .debug
            .ending_thread()
            .filter(|_| self.debug.ends_threads)
        {
            Some(id) => self.debug_thread_action("terminateThread", id, self.debug.thread_revision),
            None => self.message(
                "info",
                "Select a thread in a debugger that can end single threads.",
                cx,
            ),
        }
    }

    /// Whether the editor with the line of a stop takes the focus.
    pub(super) fn stop_takes_focus(&self) -> bool {
        self.settings.get("debug.focusEditorOnBreak", "") != false
    }

    /// Come to the front when a program stops behind another application.
    pub(super) fn raise_at_stop(&self, window: &Window, cx: &mut gpui::App) {
        let is_here = self.is_in_use(window);
        if !is_here
            && !services::smoke_test()
            && self.settings.get("debug.focusWindowOnBreak", "") != false
        {
            crate::workbench::front::bring_app(window, cx);
        }
    }

    /// The tabs with source of programs that are gone.
    pub(super) fn ended_sources(&self) -> Vec<String> {
        if self.settings.get("debug.closeReadonlyTabsOnEnd", "") != true {
            return vec![];
        }
        let sessions = &self.debug.sessions;
        let tabs = self.tabs.iter().filter(|tab| {
            let Tab::Virtual(doc) = tab else {
                return false;
            };
            let owner = doc.debug_session.as_ref();
            owner.is_some_and(|owner| !sessions.iter().any(|s| &s.id == owner))
        });
        tabs.map(Tab::tab_id).collect()
    }

    /// The Explorer comes back after the last program. The focus stays.
    pub(super) fn explore_after_debugging(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.sidebar_visible {
            return;
        }
        let focus = window.focused(cx);
        self.show_side(Sidebar::Explorer, window, cx);
        if let Some(focus) = focus {
            window.focus(&focus, cx);
        }
    }

    /// What to ask before the window goes and its programs end.
    pub(in crate::workbench) fn debug_exit_question(&self) -> Option<&'static str> {
        if self.settings.get("debug.confirmOnExit", "") != "always" {
            return None;
        }
        let sessions = self.debug.sessions.iter();
        exit_question(sessions.filter(|s| s.parent.is_none()).count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use host::debug::Session;

    fn session(extra: Value) -> Session {
        let mut row = json!({"id":"a","name":"App","status":"running"});
        row.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(row).unwrap()
    }

    #[test]
    fn the_host_knows_every_command_of_a_row() {
        use crate::workbench::menus::{
            items::{Facts, flag},
            rows::tools,
        };
        let facts = Facts::default().with([
            ("callStackItemType", "session".into()),
            ("callStackSessionHasOneThread", flag(true)),
        ]);
        let tools = tools("DebugCallStackContext", &facts);
        assert_eq!(tools.len(), 6);
        assert!(tools.iter().all(|tool| told(tool.id).is_some()));
        assert_eq!(told("debug.next"), Some((true, "next")));
        assert_eq!(told("debug.restartFrame"), None);
    }

    #[test]
    fn commands_follow_the_debugger_and_the_chosen_thread() {
        let mut debug = Debugger::default();
        let hidden = |debug: &Debugger| {
            ["disconnect", "disconnectAndSuspend", "terminateThread"]
                .into_iter()
                .filter(|id| !debug.offers(&format!("debug.{id}")))
                .collect::<Vec<_>>()
        };
        assert_eq!(hidden(&debug).len(), 3);
        assert!(debug.offers("debug.restart"));
        debug.sessions = vec![session(json!({"detaches":true}))];
        debug.session_id = Some("a".into());
        debug.status = Status::Running;
        assert_eq!(hidden(&debug), ["disconnectAndSuspend", "terminateThread"]);
        let row = |id: i64| json!({"id":id,"name":"Worker","paused":false});
        debug.threads = serde_json::from_value(json!([row(1), row(2)])).unwrap();
        debug.thread_id = Some(1);
        debug.ends_threads = true;
        assert_eq!(debug.ending_thread(), Some(1));
        debug.stack.chosen = Some(StackRow::Thread(2));
        assert_eq!(debug.ending_thread(), Some(2));
        debug.stack.chosen = Some(StackRow::Thread(3));
        assert_eq!(debug.ending_thread(), None);
    }

    #[test]
    fn leaving_asks_about_one_program_or_about_all() {
        assert_eq!(exit_question(0), None);
        assert!(exit_question(1).unwrap().ends_with("stop it?"));
        assert!(exit_question(3).unwrap().ends_with("stop them?"));
    }
}
