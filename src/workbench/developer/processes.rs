//! Process Explorer: what Code GPUI runs, as a tree with CPU and memory.
use super::*;
use crate::processes::{self, Before, Process};
use gpui::Task;
use std::{collections::BTreeSet, time::Duration};

pub(in crate::workbench) const OPEN: &str = "workbench.action.openProcessExplorer";

const APP: &str = "Code GPUI";
const HOST: &str = "extension-host";

#[derive(Default)]
pub(in crate::workbench) struct State {
    pub list: Vec<Process>,
    pub error: Option<String>,
    closed: BTreeSet<u32>,
    ticks: Option<Task<()>>,
}

impl State {
    #[cfg(feature = "smoke")]
    pub fn watching(&self) -> bool {
        self.ticks.is_some()
    }
}

pub(in crate::workbench) struct Row {
    pub id: u32,
    pub name: String,
    pub depth: usize,
    /// Whether the processes below it are shown, if there are any.
    pub open: Option<bool>,
    /// The place in the list.
    pub at: usize,
}

/// The program at the start of a command, without its folder and ending.
fn program(command: &str) -> &str {
    let first = match command.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or(rest),
        // A folder can have spaces, so look for the ending first.
        None => match command.to_ascii_lowercase().find(".exe") {
            Some(end) => &command[..end],
            None => command.split(' ').next().unwrap_or(command),
        },
    };
    let name = first.rsplit(['/', '\\']).next().unwrap_or(first);
    name.strip_suffix(".exe").unwrap_or(name)
}

/// The name in the tree, or the whole command if nothing is known about it.
fn name_of(command: &str) -> String {
    let command = [r"\\?\", r"\??\"]
        .iter()
        .find_map(|prefix| command.strip_prefix(prefix))
        .unwrap_or(command);
    let slashes = command.replace('\\', "/");
    if let Some((_, rest)) = slashes.split_once("/host/dist/host.mjs") {
        // The others have a number and a name of their own.
        let mut more = rest.split(' ').skip_while(|word| *word != "--apart");
        return more.nth(2).unwrap_or(HOST).into();
    }
    let kind = command
        .split_once("--type=")
        .map(|(_, rest)| rest.split([' ', '"']).next().unwrap_or(rest));
    let network = command.contains("--utility-sub-type=network");
    match (program(command), kind) {
        ("msedgewebview2" | "WebKitWebProcess", None) => "web-pages".into(),
        ("conhost" | "OpenConsole", _) if command.contains("--headless") => "conpty-agent".into(),
        (_, Some("renderer")) => "web-page".into(),
        (_, Some("utility")) if network => "utility-network-service".into(),
        (_, Some("utility")) => "utility-process".into(),
        (_, Some(kind)) if !kind.is_empty() => kind.to_owned(),
        _ => command.to_owned(),
    }
}

/// The lines of the tree. The list has each parent before its children.
fn rows(list: &[Process], closed: &BTreeSet<u32>, names: &BTreeMap<u32, String>) -> Vec<Row> {
    let mut depths = BTreeMap::<u32, usize>::new();
    let mut rows = vec![];
    for (at, process) in list.iter().enumerate() {
        let depth = match depths.get(&process.parent) {
            Some(depth) if !closed.contains(&process.parent) => depth + 1,
            _ if at == 0 => 0,
            _ => continue,
        };
        depths.insert(process.id, depth);
        let children = list.iter().skip(1).any(|other| other.parent == process.id);
        let name = match names.get(&process.id) {
            _ if at == 0 => APP.to_owned(),
            Some(name) => name.clone(),
            None => name_of(&process.command),
        };
        rows.push(Row {
            id: process.id,
            name,
            depth,
            open: children.then(|| !closed.contains(&process.id)),
            at,
        });
    }
    rows
}

pub(in crate::workbench) fn megabytes(bytes: u64) -> String {
    (bytes as f64 / 1024. / 1024.).round().to_string()
}

/// Rows as text, for a table or a message.
fn table<'a>(rows: impl Iterator<Item = &'a Row>, list: &[Process]) -> String {
    let mut text = String::from("Process Name\tCPU (%)\tMemory (MB)\tPID");
    for row in rows {
        let process = &list[row.at];
        text += &format!(
            "\n{}{}\t{:.0}\t{}\t{}",
            "  ".repeat(row.depth),
            row.name,
            process.load,
            megabytes(process.memory),
            row.id
        );
    }
    text
}

/// The same without arguments: a report must not have them by accident.
fn summary(rows: &[Row], list: &[Process]) -> String {
    let mut text = String::from("CPU %\tMem MB\t   PID\tProcess");
    for row in rows {
        let process = &list[row.at];
        let known = row.name != process.command;
        let name = if known {
            &row.name
        } else {
            program(&process.command)
        };
        text += &format!(
            "\n{:5.0}\t{:>6}\t{:6}\t{}{name}",
            process.load,
            megabytes(process.memory),
            row.id,
            "  ".repeat(row.depth),
        );
    }
    text
}

/// How a debugger reaches a Node.js process: by its port, or else by its id.
fn debug_config(process: &Process) -> Option<Value> {
    let command = &process.command;
    let port_after = |flag: &str| {
        let (_, rest) = command.split_once(flag)?;
        let value = rest.split([' ', '"']).next()?;
        value.rsplit(':').next()?.parse::<u16>().ok()
    };
    let flags = [
        "--inspect-port=",
        "--debug-port=",
        "--inspect=",
        "--inspect-brk=",
    ];
    let port = flags.iter().find_map(|flag| port_after(flag));
    let port = port.or_else(|| command.contains("--inspect").then_some(9229));
    if port.is_none() && program(command) != "node" || port == Some(0) {
        return None;
    }
    let mut config = json!({
        "type":"node", "request":"attach", "name":format!("process {}", process.id)
    });
    match port {
        Some(port) => config["port"] = port.into(),
        None => config["processId"] = process.id.to_string().into(),
    }
    Some(config)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Kill { force: bool },
    Copy,
    CopyAll,
    Debug,
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct ProcessAction(Step, u32);

/// The whole tree for a terminal.
pub(super) fn text(list: &[Process], names: &BTreeMap<u32, String>) -> String {
    summary(&rows(list, &BTreeSet::new(), names), list)
}

impl Workbench {
    pub(super) fn show_processes(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.show_tool(tool::Kind::Processes, w, cx);
        self.watch_processes(cx);
    }

    /// Looks each second while the page is visible.
    pub(super) fn watch_processes(&mut self, cx: &mut Context<Self>) {
        if self.developer.processes.ticks.is_some() {
            return;
        }
        self.developer.processes.ticks = Some(cx.spawn(async move |this, cx| {
            let mut before = Before::default();
            loop {
                let shown = this.update(cx, |app, _| {
                    let shown = app.tool_shown(tool::Kind::Processes);
                    if !shown {
                        app.developer.processes.ticks = None;
                    }
                    shown
                });
                if !matches!(shown, Ok(true)) {
                    break;
                }
                let look = cx.background_spawn(async move {
                    let found = processes::list(std::process::id(), &mut before);
                    (found, before)
                });
                let found;
                (found, before) = look.await;
                let _ = this.update(cx, |app, cx| {
                    let state = &mut app.developer.processes;
                    match found {
                        Ok(list) => {
                            state.closed.retain(|id| list.iter().any(|p| p.id == *id));
                            (state.list, state.error) = (list, None);
                        }
                        Err(error) => state.error = Some(format!("{error:#}")),
                    }
                    cx.notify();
                });
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        }));
    }

    pub(super) fn process_summary(&self, list: &[Process], cx: &App) -> String {
        text(list, &self.process_names(cx))
    }

    pub(super) fn process_names(&self, cx: &App) -> BTreeMap<u32, String> {
        let names = self.terminals.processes(cx).into_iter();
        let host = self.host.as_ref().and_then(|host| host.process_id());
        let names = names
            .map(|(id, name)| (id, format!("terminal: {name}")))
            .chain(host.map(|id| (id, HOST.to_owned())));
        names.collect()
    }

    pub(in crate::workbench) fn process_rows(&self, cx: &App) -> Vec<Row> {
        let state = &self.developer.processes;
        rows(&state.list, &state.closed, &self.process_names(cx))
    }

    /// Opens or closes the part below a process. Says if there was one.
    pub(in crate::workbench) fn fold_process(
        &mut self,
        id: u32,
        open: Option<bool>,
        cx: &mut Context<Self>,
    ) -> bool {
        let closed = &mut self.developer.processes.closed;
        let open = open.unwrap_or(closed.contains(&id));
        let changed = match open {
            true => closed.remove(&id),
            false => closed.insert(id),
        };
        cx.notify();
        changed
    }

    pub(super) fn process_menu(
        &mut self,
        id: &str,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let list = &self.developer.processes.list;
        let Some(process) = list.iter().find(|p| p.id.to_string() == id) else {
            return;
        };
        let action = |step| Box::new(ProcessAction(step, process.id));
        let app = process.id == std::process::id();
        let mut menu = NativeMenu::new().menu_with_disabled(
            "Kill Process…",
            app,
            action(Step::Kill { force: false }),
        );
        // Windows knows only one way.
        if cfg!(unix) {
            let kill = action(Step::Kill { force: true });
            menu = menu.menu_with_disabled("Force Kill Process…", app, kill);
        }
        menu = menu
            .separator()
            .menu("Copy", action(Step::Copy))
            .menu("Copy All", action(Step::CopyAll));
        if debug_config(process).is_some() {
            menu = menu.separator().menu("Debug", action(Step::Debug));
        }
        menu.show(position, w, cx);
    }

    pub(super) fn process_key(
        &mut self,
        row: &str,
        key: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Ok(id) = row.parse() else {
            return false;
        };
        let rows = self.process_rows(cx);
        let Some(at) = rows.iter().position(|row| row.id == id) else {
            return false;
        };
        let step = match key.key.as_str() {
            "e" if key.modifiers == gpui::Modifiers::alt() => Step::Kill { force: false },
            "c" if key.modifiers == gpui::Modifiers::secondary_key(cx) => Step::Copy,
            "left" | "right" if !key.modifiers.modified() => {
                let open = key.key == "right";
                if rows[at].open == Some(!open) {
                    return self.fold_process(id, Some(open), cx);
                }
                let next = match open {
                    true => rows[at].open.and(rows.get(at + 1)),
                    false => rows[..at].iter().rfind(|row| row.depth < rows[at].depth),
                };
                if let Some(next) = next {
                    self.select_tool_row(tool::Kind::Processes, &next.id.to_string(), w, cx);
                }
                return true;
            }
            _ => return false,
        };
        self.process_action(&ProcessAction(step, id), w, cx);
        true
    }

    pub(in crate::workbench) fn process_action(
        &mut self,
        ProcessAction(step, id): &ProcessAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.process_rows(cx);
        let list = &self.developer.processes.list;
        let Some(row) = rows.iter().find(|row| row.id == *id) else {
            return;
        };
        let process = &list[row.at];
        match step {
            Step::Copy | Step::CopyAll => {
                let all = *step == Step::CopyAll;
                let chosen = rows.iter().filter(|row| all || row.id == *id);
                let text = table(chosen, list);
                clipboard::put(gpui::ClipboardItem::new_string(text), cx);
            }
            Step::Debug => {
                if let Some(config) = debug_config(process) {
                    let id = "debug.startFromConfig";
                    self.send(json!({"type":"command","id":id,"args":[config]}));
                }
            }
            Step::Kill { force } => {
                let (name, target, force) = (row.name.clone(), process.clone(), *force);
                self.ask_to_kill(&name, target, force, w, cx);
            }
        }
    }

    fn ask_to_kill(
        &mut self,
        name: &str,
        target: Process,
        force: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let own = std::process::id();
        if target.id == own {
            return self.message("info", "This is Code GPUI itself. Close its window.", cx);
        }
        let short: String = name.chars().take(60).collect();
        let title = format!("Kill the process {short} ({})?", target.id);
        let loss = match name {
            HOST => "All extensions stop, and their panels and terminals close.",
            _ => "It stops at once. What it has not saved is lost.",
        };
        let command: String = target.command.chars().take(400).collect();
        let detail = format!("{loss}\n\n{command}");
        let kill = if force {
            "Force Kill Process"
        } else {
            "Kill Process"
        };
        let buttons = ["Cancel", kill];
        let prompt = w.ask(PromptLevel::Warning, &title, Some(&detail), &buttons, cx);
        cx.spawn_in(w, async move |this, cx| {
            if !matches!(prompt.await, Ok(1)) {
                return;
            }
            let stop = cx.background_spawn(async move { processes::stop(own, &target, force) });
            if let Err(error) = stop.await {
                let _ = this.update(cx, |app, cx| {
                    app.message("error", format!("{error:#}"), cx);
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn process(id: u32, parent: u32, command: &str) -> Process {
        let mut process = Process::default();
        (process.id, process.parent) = (id, parent);
        process.command = command.into();
        process.memory = u64::from(id) * 1024 * 1024;
        process
    }

    #[test]
    fn known_processes_have_short_names() {
        for (command, name) in [
            (
                r#""C:\Program Files\nodejs\node.exe" D:\app\host\dist\host.mjs D:\work"#,
                "extension-host",
            ),
            (
                "node /app/host/dist/host.mjs --apart 2 extension-host-web",
                "extension-host-web",
            ),
            (
                "node /app/host/dist/host.mjs --apart 1 extension-host-2",
                "extension-host-2",
            ),
            (
                r"\??\C:\Windows\system32\conhost.exe --headless --width 80",
                "conpty-agent",
            ),
            (
                r#""C:\Edge\msedgewebview2.exe" --embedded-browser-webview=1"#,
                "web-pages",
            ),
            (
                r#""C:\Edge\msedgewebview2.exe" --type=renderer --x"#,
                "web-page",
            ),
            (
                r#""C:\Edge\msedgewebview2.exe" --type=gpu-process --x"#,
                "gpu-process",
            ),
            (
                "webview --type=utility --utility-sub-type=network.mojom.NetworkService",
                "utility-network-service",
            ),
            ("pwsh -NoLogo", "pwsh -NoLogo"),
        ] {
            assert_eq!(name_of(command), name);
        }
        assert_eq!(program(r"C:\Program Files\Git\bin\bash.exe -i"), "bash");
        assert_eq!(program("/usr/bin/node a.js"), "node");
    }

    #[test]
    fn a_closed_process_hides_all_below_it() {
        let list = [
            process(1, 0, "app"),
            process(2, 1, "zsh"),
            process(3, 2, "node a.js"),
            process(4, 3, "git"),
            process(5, 1, "helper"),
        ];
        let names = BTreeMap::from([(2, "terminal: zsh".to_owned())]);
        let shown = |closed: &[u32]| {
            rows(&list, &closed.iter().copied().collect(), &names)
                .iter()
                .map(|row| format!("{}{}:{:?}", "-".repeat(row.depth), row.name, row.open))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            shown(&[]),
            [
                "Code GPUI:Some(true)",
                "-terminal: zsh:Some(true)",
                "--node a.js:Some(true)",
                "---git:None",
                "-helper:None"
            ]
        );
        assert_eq!(
            shown(&[2]),
            [
                "Code GPUI:Some(true)",
                "-terminal: zsh:Some(false)",
                "-helper:None"
            ]
        );
        assert_eq!(shown(&[1]), ["Code GPUI:Some(false)"]);
        let all = rows(&list, &BTreeSet::new(), &names);
        assert_eq!(
            table(all.iter().take(2), &list),
            "Process Name\tCPU (%)\tMemory (MB)\tPID\nCode GPUI\t0\t1\t1\n  terminal: zsh\t0\t2\t2"
        );
        assert_eq!(
            summary(&all[2..4], &list),
            "CPU %\tMem MB\t   PID\tProcess\n    0\t     3\t     3\t    node\n    0\t     4\t     4\t      git"
        );
    }

    #[test]
    fn a_debugger_uses_the_port_or_the_id() {
        let config = |command| debug_config(&process(7, 1, command));
        assert_eq!(config("pwsh -NoLogo"), None);
        assert_eq!(config("node a.js").unwrap()["processId"], "7");
        assert_eq!(config("node --inspect a.js").unwrap()["port"], 9229);
        assert_eq!(
            config("node --inspect=127.0.0.1:9333 a.js").unwrap()["port"],
            9333
        );
        let both = "node --inspect=9333 --inspect-port=9444 a.js";
        assert_eq!(config(both).unwrap()["port"], 9444);
        assert_eq!(config("node --inspect=0 a.js"), None);
    }
}
