//! What a debugger starts in a terminal on another computer. Someone has to
//! allow it here as well, but only that computer knows its programs. So it
//! says whether one started, and the debugger hears it then.
use super::{debug, *};
use crate::{
    host::{tasks::Review, terminals::DebugRequest},
    remote::{self, shells::Program},
    terminal::End,
    workbench::distant::{Reach, shells::folder_from},
};
use anyhow::{Context as _, Result, ensure};

#[derive(Default)]
pub(super) struct Debugged {
    plans: BTreeMap<u64, Plan>,
    /// The questions that get the number of a program.
    starting: BTreeMap<u64, u64>,
}

struct Plan {
    config: DebugRequest,
    /// In a folder of the window.
    cwd: PathBuf,
    root: workspace::Folder,
    approved: bool,
}

impl Debugged {
    pub(super) fn answer(&mut self, id: u64, approved: bool) -> bool {
        let Some(plan) = self.plans.get_mut(&id) else {
            return false;
        };
        plan.approved = approved;
        if !approved {
            self.plans.remove(&id);
        }
        true
    }

    /// Whether somebody still reads the review.
    pub(super) fn forget(&mut self, id: u64) -> bool {
        self.starting.remove(&id);
        self.plans.remove(&id).is_some()
    }
}

impl Plan {
    fn new(config: DebugRequest, project: &workspace::Project) -> Option<Self> {
        let first = project.folders.first()?;
        remote::authority(&first.path)?;
        let windows = remote::on_windows(&first.path);
        if !config.far || config.external || !debug::sound(&config, windows) {
            return None;
        }
        let cwd = folder_from(&first.path, config.cwd.to_str()?)?;
        let root = project.folder(&cwd)?.clone();
        Some(Self {
            config,
            cwd,
            root,
            approved: false,
        })
    }

    fn review(&self) -> Box<Review> {
        Box::new(Review {
            debug_terminal: true,
            folder_token: None,
            run: None,
            input_command: false,
            step: 1,
            total: 1,
            more: false,
            name: "Integrated Terminal".into(),
            source: format!("{} · {}", self.config.adapter, self.config.session),
            command: self.config.args.clone(),
            definition: None,
            cwd: remote::label(&self.cwd),
            environment: debug::listed(&self.config.env).collect(),
        })
    }

    fn program(&self) -> Program {
        Program {
            name: None,
            path: self.config.args.first().cloned(),
            args: json!(self.config.args[1..]),
            env: json!(self.config.env),
        }
    }
}

impl Workbench {
    pub(super) fn review_debugged(
        &mut self,
        id: u64,
        config: DebugRequest,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let plans = &self.terminals.debugged.plans;
        let full = plans.len() >= 32 || plans.contains_key(&id);
        if full || !self.require_trust_there(cx) {
            return self.reply(id, false, Value::Null);
        }
        let Some(plan) = Plan::new(config, &self.workspace.project) else {
            self.reply(id, false, Value::Null);
            let text = "Cannot review this debug terminal. Choose a program and a working directory inside a trusted workspace folder.";
            return self.message("warn", text, cx);
        };
        let review = plan.review();
        self.terminals.debugged.plans.insert(id, plan);
        self.review_task(id, review, w, cx);
    }

    pub(super) fn start_debugged(
        &mut self,
        request: u64,
        id: u64,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The first program can come before the other computer has told its system.
        let waits = self.distant.reach() != Reach::Lost
            && self.terminals.debugged.plans.contains_key(&id)
            && self.shells_first(w, cx, move |app, w, cx| {
                app.start_debugged(request, id, w, cx);
            });
        if waits {
            return;
        }
        let plan = self.terminals.debugged.plans.remove(&id);
        let plan = plan.filter(|plan| plan.approved);
        if let Err(error) = self.open_debugged(request, id, plan, w, cx) {
            self.reply(request, false, json!(format!("{error:#}")));
        }
    }

    fn open_debugged(
        &mut self,
        request: u64,
        id: u64,
        plan: Option<Plan>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let plan = plan.context("Debug terminal was not approved.")?;
        ensure!(self.is_trusted(), "You don't trust this folder.");
        let known = self.workspace.project.folder(&plan.cwd);
        ensure!(
            known == Some(&plan.root),
            "The debug terminal no longer matches the review. Start debugging again."
        );
        let mut start = self.start_there(&plan.root, Some(&plan.cwd), plan.program())?;
        start.order.only_own();
        start.order.scripts = false;
        start.again = false;
        let terminal = Terminal::debug_there(&start, w, cx);
        self.configure_terminal(&terminal, cx);
        self.terminals.debugged.starting.insert(id, request);
        let key = Id::Debug(id);
        let pane = Pane {
            _focus: self.track_terminal_focus(key, &terminal, w, cx),
            panel_only: true,
            face: label::Face::new(Some(debug::title(&plan.config)), Some("debug")),
            folder: plan.root.path,
            choice: None,
            terminal,
            fixes: None,
            bell: None,
            task: None,
            added: Default::default(),
            told: Default::default(),
            hidden: None,
        };
        self.terminals.panes.insert(key, pane);
        self.terminals.layout.open(key, None);
        self.terminals.layout.selected = Some(key);
        self.show_bottom(Bottom::Terminal, w, cx);
        Ok(())
    }

    /// The number belongs to the other computer, and so does the debugger
    /// that gets it.
    pub(super) fn debugged_began(&mut self, id: u64, cx: &gpui::App) {
        let pane = self.terminals.panes.get(&Id::Debug(id));
        let number = pane.and_then(|pane| pane.terminal.read(cx).last_number());
        if let Some(number) = number
            && let Some(request) = self.terminals.debugged.starting.remove(&id)
        {
            self.reply(request, true, json!(number));
        }
    }

    /// The debugger tells how its program ended. Only if it never ran, nobody
    /// else knows why.
    pub(super) fn debugged_ended(&mut self, id: u64, end: &End, cx: &gpui::App) {
        self.debugged_began(id, cx);
        if let Some(request) = self.terminals.debugged.starting.remove(&id) {
            let why = end.problem.as_deref();
            let why = why.unwrap_or("The debug terminal could not start.");
            self.reply(request, false, json!(why));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(more: Value) -> DebugRequest {
        let mut all = json!({
            "args": ["node", "two words"], "cwd": "/work/sub", "adapter": "a", "session": "s",
            "title": "", "external": false, "far": true, "env": {"ONE": "1", "GONE": null}
        });
        let fields = all.as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        serde_json::from_value(all).unwrap()
    }

    fn project(folder: &str) -> workspace::Project {
        workspace::Project::single(remote::path("test+box", folder).unwrap())
    }

    #[test]
    fn a_program_stays_in_a_folder_of_the_other_computer() {
        let plan = |more| Plan::new(request(more), &project("/work"));
        let found = plan(json!({})).unwrap();
        assert_eq!(remote::there(&found.cwd).as_deref(), Some("/work/sub"));
        let review = found.review();
        assert_eq!(review.command, ["node", "two words"]);
        assert_eq!(
            review.environment,
            ["Remove  \"GONE\"", "Set  \"ONE\" = \"1\""]
        );
        let program = found.program();
        assert_eq!(program.path.as_deref(), Some("node"));
        assert_eq!(program.args, json!(["two words"]));
        assert_eq!(program.env, json!({"ONE": "1", "GONE": null}));
        for more in [
            json!({"cwd": "/tmp"}),
            json!({"cwd": "/work/../tmp"}),
            json!({"far": false}),
            json!({"external": true}),
            json!({"args": []}),
            json!({"env": {"A=B": "1"}}),
        ] {
            assert!(plan(more.clone()).is_none(), "{more}");
        }
        let here = workspace::Project::single(std::env::temp_dir());
        assert!(Plan::new(request(json!({"cwd": std::env::temp_dir()})), &here).is_none());
    }

    #[test]
    fn names_of_variables_follow_the_other_system() {
        let twice = json!({"cwd": "c:\\work", "env": {"Path": "a", "PATH": "b"}});
        assert!(Plan::new(request(twice), &project("/c:/work")).is_none());
        let twice = json!({"cwd": "/work", "env": {"Path": "a", "PATH": "b"}});
        assert!(Plan::new(request(twice), &project("/work")).is_some());
    }

    #[test]
    fn nothing_starts_without_an_answer_and_only_once() {
        let mut all = Debugged::default();
        let plan = || Plan::new(request(json!({})), &project("/work")).unwrap();
        all.plans.insert(7, plan());
        assert!(!all.plans[&7].approved && !all.answer(6, true));
        assert!(all.answer(7, true) && all.plans.remove(&7).unwrap().approved);
        assert!(!all.answer(7, true));
        all.plans.insert(8, plan());
        assert!(all.answer(8, false) && !all.forget(8));
    }
}
