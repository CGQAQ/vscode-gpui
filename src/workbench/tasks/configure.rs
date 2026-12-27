//! Native task configuration. No task is resolved or executed just by opening
//! a configuration file. Provider discovery is a separate, explicit choice.
pub(super) mod automatic;
mod edit;
mod source;
use super::*;
use anyhow::{Context as _, Result, ensure};
use gpui::App;
pub(in crate::workbench) use source::{Source, Target};

const LIMIT: usize = 2 * 1024 * 1024;
pub(in crate::workbench) const CONFIGURE: &str = "workbench.action.tasks.configureTaskRunner";
pub(in crate::workbench) const DEFAULT_BUILD: &str =
    "workbench.action.tasks.configureDefaultBuildTask";
pub(in crate::workbench) const DEFAULT_TEST: &str =
    "workbench.action.tasks.configureDefaultTestTask";

enum Choice {
    Target(Target),
    Open,
    Existing(usize),
    Clear,
    Create(&'static str),
    Detect,
    Import(Value),
    Save,
    Cancel,
}

enum Step {
    Pick,
    Label(&'static str),
    Command(&'static str, String),
    Detect(u64),
    Confirm(String, Pos),
}

pub(in crate::workbench) struct Config {
    project: workspace::Project,
    revision: u64,
    group: Option<&'static str>,
    step: Step,
    source: Option<Source>,
    prompt: String,
    items: Vec<(String, String, Choice)>,
}

fn safe_label(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
}

// An extension can supply arbitrary definitions. Import only data properties
// that would be sent back to that provider. No shell/process overrides,
// implicit dependencies, inputs, task execution options or platform settings.
fn provider_task(item: &Value) -> Option<Value> {
    let label = item["label"].as_str()?;
    let mut data = item["definition"].as_object()?.clone();
    let kind = data.get("type")?.as_str()?;
    if !safe_label(label)
        || !safe_label(kind)
        || matches!(kind, "shell" | "process")
        || item.to_string().len() > 2048
    {
        return None;
    }
    for (key, value) in &data {
        if !safe_label(key)
            || matches!(
                key.as_str(),
                "command"
                    | "args"
                    | "label"
                    | "detail"
                    | "group"
                    | "options"
                    | "presentation"
                    | "problemMatcher"
                    | "runOptions"
                    | "isBackground"
                    | "dependsOn"
                    | "dependsOrder"
                    | "windows"
                    | "linux"
                    | "osx"
                    | "hide"
                    | "__proto__"
                    | "prototype"
                    | "constructor"
            )
            || value.is_array()
            || value.is_object()
            || value
                .as_str()
                .is_some_and(|s| s.contains("${") || s.chars().any(char::is_control))
        {
            return None;
        }
    }
    data.insert("label".into(), json!(label));
    Some(Value::Object(data))
}

impl Config {
    fn new(app: &Workbench, group: Option<&'static str>) -> Box<Self> {
        Box::new(Self {
            project: app.workspace.project.clone(),
            revision: app.folder_changes.revision,
            group,
            step: Step::Pick,
            source: None,
            prompt: "Select a folder or workspace for task configuration".into(),
            items: vec![],
        })
    }
    pub(in crate::workbench) fn prompt(&self) -> &str {
        &self.prompt
    }
    pub(in crate::workbench) fn is_input(&self) -> bool {
        matches!(
            self.step,
            Step::Label(_) | Step::Command(..) | Step::Detect(_)
        )
    }
    pub(in crate::workbench) fn choices(&self) -> impl Iterator<Item = (&str, &str)> {
        self.items
            .iter()
            .map(|(name, detail, _)| (name.as_str(), detail.as_str()))
    }
    fn add(&mut self, name: impl Into<String>, detail: impl Into<String>, choice: Choice) {
        self.items.push((name.into(), detail.into(), choice));
    }
    fn valid(&self, app: &Workbench) -> Result<()> {
        ensure!(
            !app.folder_changes.pending
                && app.folder_changes.revision == self.revision
                && app.workspace.project == self.project,
            "Workspace changed. Reopen Configure Task."
        );
        Ok(())
    }

    /// Show the tasks of a file. One of another computer comes here first.
    fn show(
        mut self: Box<Self>,
        target: Target,
        app: &mut Workbench,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        if target.is_away() {
            let path = [target.path.clone()];
            return app.with_newest(&path, w, cx, |app, w, cx| self.show(target, app, w, cx));
        }
        match (self.valid(app)).and_then(|()| self.select(target, app, cx)) {
            Ok(()) => app.pick(Picker::TaskConfig(self), w, cx),
            Err(error) => {
                app.message("error", format!("Cannot configure task. {error:#}"), cx);
            }
        }
    }

    fn select(&mut self, target: Target, app: &Workbench, cx: &App) -> Result<()> {
        self.items.clear();
        let source = Source::open(target, app, cx)?;
        let path = workspace::full_label(&source.target.path);
        self.prompt = match self.group {
            Some(kind) => format!("Select the default {kind} task"),
            None => "Select a task to configure".to_owned(),
        };
        match source.file() {
            Ok(file) => {
                let mut clear = false;
                for (index, entry) in file.entries.iter().enumerate() {
                    clear |= entry.default && self.group == entry.group.as_deref();
                    if self.group.is_some() && entry.hidden {
                        continue;
                    }
                    let detail = format!(
                        "{}{}{} · {}",
                        entry.kind,
                        entry
                            .group
                            .as_ref()
                            .map(|g| format!(" · {g}"))
                            .unwrap_or_default(),
                        if entry.default { " (default)" } else { "" },
                        path
                    );
                    self.add(&entry.label, detail, Choice::Existing(index));
                }
                if clear && self.group.is_some() {
                    self.add("Clear Default", &path, Choice::Clear);
                }
                self.add("Create Shell Task…", &path, Choice::Create("shell"));
                self.add("Create Process Task…", &path, Choice::Create("process"));
                if !app.disable_extensions {
                    self.add(
                        "Configure Detected Task…",
                        "Ask enabled extensions for task definitions",
                        Choice::Detect,
                    );
                }
            }
            Err(error) => self.prompt = format!("Cannot configure tasks automatically.\n{error}"),
        }
        if source.existing() {
            self.add("Open Configuration File", &path, Choice::Open);
        }
        self.source = Some(source);
        Ok(())
    }

    fn review(&mut self, selected: Option<usize>, new: Option<Value>) -> Result<()> {
        let source = self.source.as_ref().context("Select a configuration")?;
        let file = source.file()?;
        let change = file.change(self.group, selected, new.clone())?;
        let after = edit::File::parse(&change, source.target.folder.is_none())?;
        let index = selected.unwrap_or(0);
        let position = after.position(index);
        let action = if let Some(data) = new {
            format!(
                "Add task {}{}",
                data,
                self.group
                    .map(|g| format!(" as the default {g} task"))
                    .unwrap_or_default()
            )
        } else if let Some(i) = selected {
            let entry = &file.entries[i];
            let previous = entry
                .group
                .as_ref()
                .filter(|g| Some(g.as_str()) != self.group)
                .map(|old| format!(" (replaces {old} group)"))
                .unwrap_or_default();
            format!(
                "Set {} as the default {} task{previous}",
                json!(entry.label),
                self.group.unwrap()
            )
        } else {
            format!("Clear the default {} task", self.group.unwrap())
        };
        self.prompt = format!(
            "{action}\n{}\nOnly this configuration will change. No task will run.",
            workspace::full_label(&source.target.path)
        );
        self.step = Step::Confirm(change, position);
        self.items.clear();
        self.add("Cancel", "", Choice::Cancel);
        self.add("Save Task Configuration", "", Choice::Save);
        Ok(())
    }

    pub(in crate::workbench) fn submit(
        self: Box<Self>,
        app: &mut Workbench,
        item: Option<usize>,
        query: &str,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) {
        if !app.require_trust_in_folder(cx) {
            return;
        }
        if let Err(err) = self.accept(app, item, query, w, cx) {
            app.message("error", format!("Cannot configure task. {err:#}"), cx);
        }
    }

    fn accept(
        mut self: Box<Self>,
        app: &mut Workbench,
        item: Option<usize>,
        query: &str,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) -> Result<()> {
        self.valid(app)?;
        let step = std::mem::replace(&mut self.step, Step::Pick);
        let action = item
            .and_then(|i| std::mem::take(&mut self.items).into_iter().nth(i))
            .map(|(_, _, action)| action);
        match (step, action) {
            (Step::Pick, Some(Choice::Target(target))) => {
                self.show(target, app, w, cx);
                return Ok(());
            }
            (Step::Pick, Some(Choice::Existing(index))) if self.group.is_none() => {
                let source = self.source.as_ref().unwrap();
                return source.reveal(None, Some(source.file()?.position(index)), app, w, cx);
            }
            (Step::Pick, Some(Choice::Open)) => {
                return self.source.as_ref().unwrap().reveal(None, None, app, w, cx);
            }
            (Step::Pick, Some(Choice::Existing(index))) => self.review(Some(index), None)?,
            (Step::Pick, Some(Choice::Clear)) => self.review(None, None)?,
            (Step::Pick, Some(Choice::Import(task))) => self.review(None, Some(task))?,
            (Step::Pick, Some(Choice::Create(kind))) => {
                self.prompt = "Enter a unique task label".into();
                self.step = Step::Label(kind);
            }
            (Step::Label(kind), _) => {
                let label = query.trim();
                ensure!(safe_label(label), "Enter a task label of up to 256 bytes");
                self.prompt = if kind == "shell" {
                    "Enter a shell command"
                } else {
                    "Enter an executable path or name, without arguments"
                }
                .into();
                self.step = Step::Command(kind, label.into());
            }
            (Step::Command(kind, label), _) => {
                ensure!(
                    !query.trim().is_empty()
                        && query.len() <= 4096
                        && !query.chars().any(char::is_control),
                    "Enter a single-line command of up to 4096 bytes"
                );
                self.review(
                    None,
                    Some(json!({"label":label,"type":kind,"command":query})),
                )?;
            }
            (Step::Pick, Some(Choice::Detect)) => {
                let source = self.source.as_ref().unwrap();
                source.verify(app, cx)?;
                if app.host.is_none() && !app.start_host(w, cx) {
                    return Ok(());
                }
                app.tasks.discovery += 1;
                let token = app.tasks.discovery;
                self.prompt = "Detecting tasks… (Esc to cancel)".into();
                self.step = Step::Detect(token);
                app.send(json!({"type":"task","op":"detect","token":token,"folder":source.target.folder}));
            }
            (Step::Detect(token), _) => self.step = Step::Detect(token),
            (Step::Confirm(text, position), Some(Choice::Save)) => {
                return self.source.as_ref().unwrap().reveal(
                    Some(text),
                    Some(position),
                    app,
                    w,
                    cx,
                );
            }
            _ => return Ok(()),
        }
        app.pick(Picker::TaskConfig(self), w, cx);
        Ok(())
    }
}

impl Workbench {
    pub(in crate::workbench) fn configure_task(
        &mut self,
        command: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.require_trust_in_folder(cx) {
            return;
        }
        let project = self.workspace.project.clone();
        let group = match command {
            DEFAULT_BUILD => Some("build"),
            DEFAULT_TEST => Some("test"),
            _ => None,
        };
        let mut menu = Config::new(self, group);
        if project.file.is_none() && project.folders.len() == 1 {
            return menu.show(Target::new(&project, Some(0)), self, w, cx);
        } else {
            let active = self.editor_file();
            let active = active.as_deref().and_then(|path| project.folder(path));
            let mut folders = project.with_tasks().collect::<Vec<_>>();
            folders.sort_by_key(|(_, folder)| Some(*folder) != active);
            for (i, folder) in folders {
                menu.add(
                    &folder.name,
                    workspace::full_label(&folder.path),
                    Choice::Target(Target::new(&project, Some(i))),
                );
            }
            if let Some(path) = &project.file {
                menu.add(
                    "Workspace",
                    workspace::full_label(path),
                    Choice::Target(Target::new(&project, None)),
                );
            }
        }
        self.pick(Picker::TaskConfig(menu), w, cx);
    }

    /// Go to the tasks in the workspace file, or begin with the first one.
    pub(super) fn open_workspace_tasks(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.workspace.project.file.clone() else {
            return self.message("info", "Save the workspace to a file first.", cx);
        };
        let mut menu = Config::new(self, None);
        let target = Target::new(&menu.project, None);
        let found = menu.select(target, self, cx).and_then(|_| {
            let file = menu.source.as_ref().unwrap().file()?;
            Ok((!file.entries.is_empty()).then(|| file.position(0)))
        });
        let position = match found {
            Ok(None) => return self.pick(Picker::TaskConfig(menu), w, cx),
            // A file with a mistake opens too, so that it can be corrected.
            found => found.ok().flatten(),
        };
        let placement = host::Placement {
            preview: Some(false),
            ..Default::default()
        };
        self.open_file_as(&path, position, false, placement, w, cx);
    }

    pub(super) fn detected_tasks(
        &mut self,
        token: u64,
        items: Vec<Value>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(&self.picker,Some(Picker::TaskConfig(menu)) if matches!(menu.step,Step::Detect(id) if id==token))
        {
            return;
        }
        let Some(Picker::TaskConfig(mut menu)) = self.picker.take() else {
            return;
        };
        self.focus_editor(w, cx);
        if !self.require_trust_in_folder(cx) {
            return;
        }
        if let Err(err) = menu
            .valid(self)
            .and_then(|_| menu.source.as_ref().unwrap().verify(self, cx))
        {
            self.message("warn", format!("Cannot configure task. {err:#}"), cx);
            return;
        }
        for task in items.iter().take(200).filter_map(provider_task) {
            menu.add(
                task["label"].as_str().unwrap().to_string(),
                task["type"].as_str().unwrap().to_string(),
                Choice::Import(task),
            );
        }
        if menu.items.is_empty() {
            self.message(
                "info",
                "No importable task definitions found in this scope.",
                cx,
            );
            return;
        }
        menu.prompt = "Select a detected task to review".into();
        menu.step = Step::Pick;
        self.pick(Picker::TaskConfig(menu), w, cx);
    }
}
