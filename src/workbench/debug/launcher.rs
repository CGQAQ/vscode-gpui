//! What Run and Debug starts next, and new configurations.
use super::*;
use host::debug::Launch;

/// Extensions that can debug.
const DEBUGGERS: &str = "@category:debuggers";
pub(in crate::workbench) const INSTALL: &str = "debug.installAdditionalDebuggers";

impl Debugger {
    /// Whether the title of Run and Debug can start a program.
    pub(in crate::workbench) fn has_launcher(&self, hides: bool) -> bool {
        match self.status {
            Status::Idle => self.launch.is_some() && self.can_launch,
            _ => !hides,
        }
    }

    pub(super) fn receive_launch(&mut self, launch: Option<Launch>) {
        self.can_launch = launch.is_some();
        // While launch.json has a mistake, the last choice is still the choice.
        if launch.is_some() {
            self.launch = launch;
        }
    }

    /// The programs that the toolbar can switch between, and the name of the one it controls.
    pub(in crate::workbench) fn toolbar_sessions(&self, shows_children: bool) -> (usize, &str) {
        if shows_children {
            return (self.sessions.len(), &self.name);
        }
        let parent = |session: &host::debug::Session| {
            let parent = session.parent.as_ref()?;
            self.sessions.iter().find(|other| other.id == *parent)
        };
        let roots = self.sessions.iter().filter(|s| parent(s).is_none()).count();
        let Some(mut session) = self.active_session() else {
            return (roots, &self.name);
        };
        // Broken parents must not hang the window.
        for _ in 0..self.sessions.len() {
            match parent(session) {
                Some(next) => session = next,
                None => break,
            }
        }
        (roots, &session.name)
    }
}

impl Workbench {
    /// A setting of the debugger that is on or off.
    pub(in crate::workbench) fn debug_flag(&self, key: &str) -> bool {
        self.settings.get(key, "") == true
    }

    /// Ask what can start. The answer names the choice of the last time, if it is still there.
    pub(in crate::workbench) fn refresh_launch(&self) {
        if self.host.is_some() {
            self.send(json!({"type":"debug","action":"launch","recent":self.debug.launch}));
        }
    }

    /// Start what the title of Run and Debug shows, also next to other programs.
    pub(in crate::workbench) fn start_launch(&mut self, cx: &mut Context<Self>) {
        if self.can_start_there(cx) {
            self.send(
                json!({"type":"debug","action":"start","file":self.active_path(),"wanted":self.debug.launch}),
            );
        }
    }

    /// The list with everything that can start.
    pub(in crate::workbench) fn browse_launches(
        &mut self,
        query: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.host.is_none() {
            return self.debug_action("selectAndStart", window, cx);
        }
        if self.can_start_there(cx) {
            self.send(
                json!({"type":"debug","action":"start","file":self.active_path(),"browses":true,"query":query}),
            );
        }
    }

    pub(in crate::workbench) fn find_debuggers(
        &mut self,
        text: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let query = match text {
            Some(text) => format!("{DEBUGGERS} {text}"),
            None => DEBUGGERS.to_owned(),
        };
        self.search_for_extensions(&query, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(name: &str) -> Launch {
        serde_json::from_value(json!({ "name": name, "folder": "file:///app" })).unwrap()
    }

    #[test]
    fn the_title_starts_a_program_only_when_there_is_one() {
        let mut debug = Debugger::default();
        assert!(!debug.has_launcher(false));
        debug.receive_launch(Some(launch("App")));
        assert!(debug.has_launcher(true));
        debug.receive_launch(None);
        assert_eq!(debug.launch, Some(launch("App")));
        assert!(!debug.has_launcher(false));
        debug.status = Status::Running;
        assert!(debug.has_launcher(false));
        assert!(!debug.has_launcher(true));
    }

    #[test]
    fn the_toolbar_names_the_program_of_a_sub_session() {
        let mut debug = Debugger {
            name: "Worker".into(),
            session_id: Some("c".into()),
            sessions: serde_json::from_value(json!([
                {"id":"a","name":"Server","status":"running"},
                {"id":"b","name":"Child","status":"running","parent":"a"},
                {"id":"c","name":"Worker","status":"paused","parent":"b"},
            ]))
            .unwrap(),
            ..Default::default()
        };
        assert_eq!(debug.toolbar_sessions(false), (1, "Server"));
        assert_eq!(debug.toolbar_sessions(true), (3, "Worker"));
        debug.sessions.remove(0);
        assert_eq!(debug.toolbar_sessions(false), (1, "Child"));
        debug.sessions[0].parent = Some("c".into());
        assert_eq!(debug.toolbar_sessions(false).0, 0);
    }
}
