//! The extensions that started, what they cost, and what the extension host
//! does at the moment.
use super::*;
use crate::workbench::file_dialogs::{Ask, Kind};
use crate::workbench::locale::say;
use crate::workbench::menus::{items::Row, rows::RowMenu};
use gpui::Task;
use host::Running as Extension;
use std::{
    collections::BTreeSet,
    time::{Duration, Instant},
};

pub(in crate::workbench) const OPEN: &str = "workbench.action.showRuntimeExtensions";
pub(in crate::workbench) const START: &str = "workbench.extensions.action.extensionHostProfile";
pub(in crate::workbench) const STOP: &str = "workbench.extensions.action.stopExtensionHostProfile";
/// The same, from the status bar. It opens the page even if nothing runs.
pub(in crate::workbench) const END: &str = "workbench.action.extensionHostProfiler.stop";
pub(in crate::workbench) const SAVE: &str = "workbench.extensions.action.saveExtensionHostProfile";
pub(in crate::workbench) const SHOW: &str = "workbench.extensions.action.openExtensionHostProfile";
pub(in crate::workbench) const DEBUG: &str = "workbench.extensions.action.debugExtensionHost";
pub(in crate::workbench) const LATENCY: &str = "editor.action.measureExtHostLatency";

/// A host that is quiet for this long does not respond.
const PATIENCE: Duration = Duration::from_secs(3);
/// So many warnings about slow extensions are enough for one window.
const WARNINGS: usize = 3;
const PULSES: usize = 5;

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        OPEN | START | STOP | END | SAVE | SHOW | DEBUG | LATENCY
    )
}

/// A CPU profile of the host. The samples stay there until they are saved.
#[derive(Default)]
pub(in crate::workbench) struct Profile {
    pub since: Option<Instant>,
    pub known: bool,
    /// Microseconds for each extension, "self", "program" and "gc".
    pub shares: BTreeMap<String, u64>,
    pub file: Option<PathBuf>,
}

#[derive(Default)]
pub(in crate::workbench) struct State {
    pub list: Vec<Extension>,
    pub profile: Profile,
    /// Where a debugger can attach.
    pub debugger: Option<String>,
    pulse: u64,
    /// The host was asked for a sign of life then.
    asked: Option<Instant>,
    latency: Option<Vec<f64>>,
    /// An extension that kept the host busy: its name.
    pub slow: Option<String>,
    warned: BTreeSet<String>,
    ticks: Option<Task<()>>,
}

impl State {
    /// For how many seconds the host has been quiet, if that is too long.
    pub fn silent(&self) -> Option<u64> {
        let quiet = self.asked?.elapsed();
        (quiet >= PATIENCE).then_some(quiet.as_secs())
    }

    fn host_gone(&mut self) {
        let warned = std::mem::take(&mut self.warned);
        *self = Self {
            warned,
            pulse: self.pulse,
            ticks: self.ticks.take(),
            ..Default::default()
        };
    }
}

/// Who and what started an extension.
pub(in crate::workbench) fn reason(event: &str, by: &str) -> String {
    if event == "*" {
        return format!("Activated by {by} on start-up");
    }
    if event == "onStartupFinished" {
        return format!("Activated by {by} after start-up finished");
    }
    match event.split_once(':') {
        Some(("workspaceContains", file)) if file.contains(['*', '?']) => {
            format!("Activated by {by} because a file matching {file} exists in your workspace")
        }
        Some(("workspaceContains", file)) => {
            format!("Activated by {by} because file {file} exists in your workspace")
        }
        Some(("workspaceContainsTimeout", file)) => {
            format!("Activated by {by} because searching for {file} took too long")
        }
        Some(("onLanguage", language)) => {
            format!("Activated by {by} because you opened a {language} file")
        }
        _ => format!("Activated by {by} on {event}"),
    }
}

impl Extension {
    /// How long the start kept the host busy.
    pub fn busy(&self) -> Option<u64> {
        Some(self.load? + self.call?)
    }

    pub fn time(&self) -> String {
        match (self.busy(), self.startup) {
            (Some(ms), Some(true)) => format!("Startup Activation: {ms}ms"),
            (Some(ms), _) => format!("Activation: {ms}ms"),
            _ if self.status == "Activating" => say("Activating…").into(),
            _ => self.status.clone(),
        }
    }

    pub fn details(&self) -> Option<String> {
        let whole = self.resolve.unwrap_or_default();
        Some(format!(
            "{} ms to load its code, {} ms in activate, {whole} ms until that was done",
            self.load?, self.call?,
        ))
    }

    pub fn reason(&self) -> Option<String> {
        let event = self.event.as_deref().filter(|event| !event.is_empty())?;
        let by = self.requester.as_deref().filter(|by| !by.is_empty());
        Some(reason(event, by.unwrap_or(&self.id)))
    }

    pub fn trouble(&self) -> Option<String> {
        let errors = match self.errors {
            0 => None,
            1 => Some("1 uncaught error".to_owned()),
            count => Some(format!("{count} uncaught errors")),
        };
        let stuck = self.stuck.map(|ms| {
            format!(
                "Unresponsive: kept the extension host busy for {:.1} s",
                ms as f64 / 1000.
            )
        });
        let last = self.last_error.as_deref().filter(|text| !text.is_empty());
        let failed = errors.is_none() && last.is_some();
        let errors = errors.or_else(|| failed.then(|| "Activation failed".to_owned()));
        let errors = errors.map(|text| match last {
            Some(last) => format!("{text}: {last}"),
            None => text,
        });
        let parts: Vec<_> = stuck.into_iter().chain(errors).collect();
        (!parts.is_empty()).then(|| parts.join(" · "))
    }
}

/// The ones that made trouble first, then the slow ones.
pub(super) fn sort(list: &mut [Extension], shares: &BTreeMap<String, u64>) {
    let share = |ext: &Extension| shares.get(&ext.id).copied().unwrap_or_default();
    list.sort_by(|a, b| {
        (b.stuck.is_some().cmp(&a.stuck.is_some()))
            .then_with(|| share(b).cmp(&share(a)))
            .then_with(|| b.busy().cmp(&a.busy()))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

/// The name that Code - OSS offers for a saved profile.
fn file_name(now: jiff::Timestamp) -> String {
    format!("CPU-{}.cpuprofile", now.strftime("%Y%m%dT%H%M%S%.3fZ"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Step {
    Open,
    CopyId,
    Disable,
    Report,
}

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct RunningAction(pub Step, pub String);

impl Workbench {
    pub(super) fn running_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let running = self.developer.running.profile.since.is_some();
        if id == OPEN || (id == END && !running) {
            self.show_tool(tool::Kind::Running, w, cx);
            self.send(json!({"type":"runtimeInfo"}));
            return self.watch_host(cx);
        }
        let state = &mut self.developer.running;
        if id == SHOW {
            if let Some(path) = state.profile.file.clone() {
                self.open_file(&path, None, w, cx);
            }
            return;
        }
        if self.host.is_none() {
            return self.message("info", "The extension host is not running.", cx);
        }
        match id {
            START if state.profile.since.is_none() => {
                self.send(json!({"type":"hostProfile","op":"start"}));
            }
            STOP | END if running => {
                self.send(json!({"type":"hostProfile","op":"stop"}));
                self.running_command(OPEN, w, cx);
            }
            SAVE if state.profile.known => {
                let name = file_name(jiff::Timestamp::now());
                let ask = Ask::new(Kind::Save, self.own_folder()).title("Save Profile");
                let prompt = self.ask_path(ask.name(&name), w, cx);
                cx.spawn_in(w, async move |this, cx| {
                    if let Some(path) = prompt.await {
                        let _ = this.update(cx, |app, _| app.save_host_profile(&path));
                    }
                })
                .detach();
            }
            SAVE => self.message("info", "Record a profile first.", cx),
            DEBUG => self.send(json!({"type":"hostProfile","op":"inspect"})),
            LATENCY if state.latency.is_none() => {
                state.latency = Some(vec![]);
                // A question that is on its way gives the first answer.
                if state.asked.is_none() {
                    self.ask_host();
                }
            }
            _ => {}
        }
        cx.notify();
    }

    pub(in crate::workbench) fn save_host_profile(&self, path: &Path) {
        self.send(json!({"type":"hostProfile","op":"save","path":path}));
    }

    pub(in crate::workbench) fn stop_host_debugger(&self) {
        self.send(json!({"type":"hostProfile","op":"closeInspector"}));
    }

    fn ask_host(&mut self) {
        let state = &mut self.developer.running;
        state.pulse += 1;
        state.asked = Some(Instant::now());
        let id = state.pulse;
        self.send(json!({"type":"pulse","id":id}));
    }

    /// Looks each second while something shows how the host is.
    fn watch_host(&mut self, cx: &mut Context<Self>) {
        if self.developer.running.ticks.is_some() {
            return;
        }
        self.developer.running.ticks = Some(cx.spawn(async move |this, cx| {
            loop {
                let more = this.update(cx, |app, cx| {
                    let page = app.tool_shown(tool::Kind::Running);
                    let state = &app.developer.running;
                    if !page && state.profile.since.is_none() {
                        app.developer.running.ticks = None;
                        return false;
                    }
                    if page && state.asked.is_none() && app.host.is_some() {
                        app.ask_host();
                    }
                    cx.notify();
                    true
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        }));
    }

    pub(in crate::workbench) fn receive_pulse(&mut self, id: u64, cx: &mut Context<Self>) {
        let state = &mut self.developer.running;
        if id != state.pulse {
            return;
        }
        let Some(asked) = state.asked.take() else {
            return;
        };
        let Some(times) = &mut state.latency else {
            return;
        };
        times.push(asked.elapsed().as_secs_f64() * 1000.);
        if times.len() < PULSES {
            return self.ask_host();
        }
        times.sort_by(f64::total_cmp);
        let middle = times[PULSES / 2];
        state.latency = None;
        let text = format!(
            "The extension host answered in {middle:.1} ms (the middle of {PULSES} questions)."
        );
        self.log(text.clone());
        self.message("info", text, cx);
    }

    pub(in crate::workbench) fn receive_running(&mut self, mut list: Vec<Extension>) {
        sort(&mut list, &self.developer.running.profile.shares);
        self.developer.running.list = list;
    }

    pub(in crate::workbench) fn receive_host_profile(
        &mut self,
        news: host::HostProfile,
        cx: &mut Context<Self>,
    ) {
        let state = &mut self.developer.running;
        let profile = &mut state.profile;
        profile.since =
            (news.state == "running").then(|| profile.since.unwrap_or_else(Instant::now));
        if let Some(shares) = news.shares {
            profile.known = true;
            profile.file = news.file;
            sort(&mut state.list, &shares);
            profile.shares = shares;
        }
        if let Some(path) = news.saved {
            let text = format!("Saved {}", name(&path));
            profile.file = Some(path);
            self.message("info", text, cx);
        }
        if let Some(error) = news.error {
            self.message("error", format!("The profile failed. {error}"), cx);
        }
        self.watch_host(cx);
    }

    pub(in crate::workbench) fn receive_host_debugger(
        &mut self,
        address: Option<String>,
        error: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let text = match (&address, error) {
            (_, Some(error)) => format!("The extension host can't be debugged. {error}"),
            (Some(address), _) => {
                format!("A Node.js debugger can attach to the extension host at {address}.")
            }
            _ => "The extension host no longer waits for a debugger.".into(),
        };
        self.developer.running.debugger = address;
        self.log(text.clone());
        self.message("info", text, cx);
    }

    /// An extension kept the host from doing anything else.
    pub(in crate::workbench) fn receive_stuck_host(&mut self, news: host::HostStuck) {
        let state = &mut self.developer.running;
        // Short or unclear ones only show in the list.
        if news.percent >= 95
            && news.took >= 5000
            && state.warned.len() < WARNINGS
            && state.warned.insert(news.id)
        {
            state.slow = Some(news.name);
        }
    }

    pub(super) fn running_host_gone(&mut self) {
        self.developer.running.host_gone();
    }

    pub(in crate::workbench) fn running_menu(
        &mut self,
        id: &str,
        position: gpui::Point<gpui::Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row = |place, title, step| Row {
            place,
            title,
            action: Box::new(RunningAction(step, id.to_owned())),
            enabled: true,
            checked: false,
        };
        let turns = self.is_installed(id) || self.turns_there(id);
        let turns = turns && !self.explicitly_disabled(id);
        let disable = match self.gallery.profile.name() {
            Some(_) => "Disable",
            None => "Disable (Workspace)",
        };
        let copy = format!("Copy id ({id})").into();
        let rows = [
            Some(row(("1_row", 0.), "Show Extension".into(), Step::Open)),
            Some(row(("1_row", 1.), copy, Step::CopyId)),
            (!self.is_builtin(id)).then(|| row(("1_row", 2.), "Report Issue".into(), Step::Report)),
            turns.then(|| row(("2_disable", 0.), disable.into(), Step::Disable)),
        ];
        let saved = self.developer.running.profile.file.is_some();
        let menu = RowMenu::new("ExtensionEditorContextMenu")
            .off([SHOW].into_iter().filter(|_| !saved))
            .more(rows.into_iter().flatten());
        let menu = self.menu_of(menu, None, w, cx);
        self.open_menu_at("running-extension", menu, position, w, cx);
    }

    pub(in crate::workbench) fn running_row_action(
        &mut self,
        RunningAction(step, id): &RunningAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match step {
            Step::Open => self.preview_local(id, w, cx),
            Step::CopyId => {
                clipboard::put(gpui::ClipboardItem::new_string(id.clone()), cx);
            }
            Step::Disable => self.request_enablement(id, w, cx),
            Step::Report => self.open_report(report::OPEN, &json!(id), w, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reason_names_the_event_in_words() {
        for (event, text) in [
            ("*", "Activated by a.b on start-up"),
            (
                "onStartupFinished",
                "Activated by a.b after start-up finished",
            ),
            (
                "workspaceContains:Cargo.toml",
                "Activated by a.b because file Cargo.toml exists in your workspace",
            ),
            (
                "workspaceContains:**/*.csproj",
                "Activated by a.b because a file matching **/*.csproj exists in your workspace",
            ),
            (
                "workspaceContainsTimeout:**/*.sln",
                "Activated by a.b because searching for **/*.sln took too long",
            ),
            (
                "onLanguage:rust",
                "Activated by a.b because you opened a rust file",
            ),
            ("onCommand:a.run", "Activated by a.b on onCommand:a.run"),
        ] {
            assert_eq!(reason(event, "a.b"), text);
        }
    }

    fn extension(id: &str, load: Option<u64>) -> Extension {
        Extension {
            id: id.into(),
            name: id.into(),
            status: "Active".into(),
            load,
            call: load.map(|_| 1),
            ..Default::default()
        }
    }

    #[test]
    fn trouble_comes_first_then_the_profile_then_the_start() {
        let mut stuck = extension("stuck", Some(1));
        stuck.stuck = Some(3200);
        let mut list = [
            extension("quick", Some(1)),
            extension("waits", None),
            extension("slow", Some(90)),
            extension("busy", Some(2)),
            stuck,
        ];
        sort(&mut list, &BTreeMap::from([("busy".into(), 500)]));
        let names = list.each_ref().map(|ext| ext.id.as_str());
        assert_eq!(names, ["stuck", "busy", "slow", "quick", "waits"]);
        assert_eq!(
            list[0].trouble().unwrap(),
            "Unresponsive: kept the extension host busy for 3.2 s"
        );
    }

    #[test]
    fn a_row_says_how_long_it_took_and_what_went_wrong() {
        let mut ext = extension("a.b", Some(12));
        assert_eq!(ext.time(), "Activation: 13ms");
        ext.startup = Some(true);
        assert_eq!(ext.time(), "Startup Activation: 13ms");
        assert_eq!(ext.trouble(), None);
        (ext.errors, ext.last_error) = (2, Some("no file".into()));
        assert_eq!(ext.trouble().unwrap(), "2 uncaught errors: no file");
        let failed = Extension {
            status: "Activation failed".into(),
            last_error: Some("no module".into()),
            ..Default::default()
        };
        assert_eq!(failed.time(), "Activation failed");
        assert_eq!(failed.trouble().unwrap(), "Activation failed: no module");
    }

    #[test]
    fn a_profile_is_named_after_its_time() {
        let time = "2026-12-24T01:02:03.004Z".parse().unwrap();
        assert_eq!(file_name(time), "CPU-20261224T010203.004Z.cpuprofile");
    }
}
