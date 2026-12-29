//! Report Issue: a form that collects what helps to find a problem. Nothing
//! leaves this computer before the user copies the text or opens the page.
use super::*;
use crate::workbench::locale::Hint;
use crate::workbench::locale::say;
use crate::{
    processes::{self, Before},
    registry::details::https_link,
};
use gpui_kit::component::input::TextareaState;
use std::{collections::BTreeSet, fmt::Write as _, time::Duration};

mod options;
mod pictures;
pub(in crate::workbench) use options::preferences;
pub(in crate::workbench) use pictures::{LATER, Picture, Pictures, TAKE};

pub(in crate::workbench) const OPEN: &str = "workbench.action.openIssueReporter";
pub(in crate::workbench) const SLOW: &str = "workbench.action.reportPerformanceIssueUsingReporter";
/// The name that extensions use.
const API: &str = "vscode.openIssueReporter";

const APP: &str = "Code GPUI";
/// Where reports about Code GPUI itself go.
const HOME: &str = "https://github.com/CGQAQ/vscode-gpui/issues/new";
/// The name of this repository.
const OWN: &str = "CGQAQ/vscode-gpui";
/// Windows opens no longer address, and GitHub reads not much more.
const LONGEST: usize = if cfg!(windows) { 2081 } else { 7500 };
const LOG_LINES: usize = 100;
/// A title from the description is no longer.
const TITLE: usize = 80;
/// More than this from an extension is no text to read.
const MOST: usize = 50_000;

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, OPEN | SLOW | API)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::workbench) enum Class {
    #[default]
    Bug,
    Slow,
    Feature,
}

impl Class {
    pub const ALL: [Self; 3] = [Self::Bug, Self::Slow, Self::Feature];

    pub fn title(self) -> &'static str {
        match self {
            Self::Bug => "Bug",
            Self::Slow => "Performance Issue",
            Self::Feature => "Feature Request",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Bug => "What did you do, what did you expect, and what happened instead?",
            Self::Slow => "When does it get slow, and is it always so?",
            Self::Feature => "What would you like to do that you can't do now?",
        }
    }
}

/// What a report can have besides the words of the user.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(in crate::workbench) enum Part {
    Data,
    System,
    Processes,
    Workspace,
    Extensions,
    Log,
}

impl Part {
    const ALL: [Self; 6] = [
        Self::Data,
        Self::System,
        Self::Processes,
        Self::Workspace,
        Self::Extensions,
        Self::Log,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Data => "Include additional extension info",
            Self::System => "Include my system information",
            Self::Processes => "Include my currently running processes",
            Self::Workspace => "Include the number and types of my files",
            Self::Extensions => "Include my enabled extensions",
            Self::Log => "Include the last lines of the log",
        }
    }
}

/// What the app and the extension host know, without the home folder.
#[derive(Default)]
struct Facts {
    os: String,
    api: Option<String>,
    restricted: bool,
    system: Vec<(&'static str, String)>,
    processes: String,
    workspace: String,
    /// Name, ID and version.
    extensions: Vec<[String; 3]>,
    log: String,
}

/// The extension that has the problem.
#[derive(Clone, Default, PartialEq)]
struct Target {
    id: String,
    name: String,
    version: String,
    page: Option<Page>,
}

#[derive(Clone, Debug, PartialEq)]
enum Page {
    /// A new issue on GitHub. Its address can hold the text.
    Form(String),
    Other(String),
}

impl Page {
    fn address(&self) -> &str {
        match self {
            Self::Form(address) | Self::Other(address) => address,
        }
    }
}

/// Where an extension takes reports: the links to its problems and its code.
fn page_of(links: &[String]) -> Option<Page> {
    let link = |text: &String| {
        let text = text.strip_prefix("git+").unwrap_or(text);
        https_link(text)
    };
    let form = |link: &String| {
        let url = url::Url::parse(link).ok()?;
        let parts: Vec<_> = url
            .path_segments()?
            .filter(|part| !part.is_empty())
            .collect();
        let (owner, name) = match parts[..] {
            [owner, name] | [owner, name, "issues"] | [owner, name, "issues", "new"] => {
                (owner, name.strip_suffix(".git").unwrap_or(name))
            }
            _ => return None,
        };
        (url.host_str() == Some("github.com"))
            .then(|| Page::Form(format!("https://github.com/{owner}/{name}/issues/new")))
    };
    let links: Vec<_> = links.iter().filter_map(link).collect();
    let found = links.iter().find_map(form);
    found.or_else(|| links.into_iter().next().map(Page::Other))
}

fn fill(address: &str, title: &str, body: &str) -> String {
    let Ok(mut url) = url::Url::parse(address) else {
        return address.to_owned();
    };
    url.query_pairs_mut()
        .append_pair("title", title)
        .append_pair("body", body);
    url.into()
}

/// Leaves out the home folder: its name is often that of a person.
fn tidy(text: &str, home: Option<&Path>) -> String {
    let Some(home) = home.map(|home| home.to_string_lossy().into_owned()) else {
        return text.to_owned();
    };
    if home.len() < 4 {
        return text.to_owned();
    }
    // Both slashes, also doubled as in JSON, and as part of an address.
    let mut pattern = String::from(if cfg!(windows) { "(?i)" } else { "" });
    for (ix, part) in home.split(['/', '\\']).enumerate() {
        if ix > 0 {
            pattern += r"(?:\\\\|\\|/)";
        }
        pattern += &regex::escape(part).replace(':', "(?::|%3A)");
    }
    match regex::Regex::new(&(pattern + r"\b")) {
        Ok(pattern) => pattern.replace_all(text, "~").into_owned(),
        Err(_) => text.to_owned(),
    }
}

/// Text between two lines of ticks. It cannot end the block.
fn block(title: &str, text: &str) -> String {
    let text = text.replace("```", "'''");
    format!("<details>\n<summary>{title}</summary>\n\n```\n{text}\n```\n\n</details>\n")
}

fn cell(text: &str) -> String {
    text.replace(['\r', '\n'], " ").replace('|', "\\|")
}

struct Report<'a> {
    class: Class,
    target: Option<&'a Target>,
    words: &'a str,
    data: &'a str,
    off: &'a BTreeSet<Part>,
    facts: &'a Facts,
}

impl Report<'_> {
    fn parts(&self) -> impl Iterator<Item = Part> {
        let (class, target) = (self.class, self.target.is_some());
        let data = target && !self.data.is_empty();
        Part::ALL.into_iter().filter(move |part| match part {
            Part::Data => data,
            Part::System | Part::Log => class != Class::Feature,
            Part::Processes | Part::Workspace => class == Class::Slow,
            Part::Extensions => class != Class::Feature && !target,
        })
    }

    /// The same form as in Code - OSS, so that tools can read it.
    fn text(&self) -> String {
        let mut text = format!(
            "\nType: <b>{}</b>\n\n{}\n\n",
            self.class.title(),
            self.words.trim()
        );
        if let Some(target) = self.target {
            let _ = writeln!(text, "Extension version: {}", target.version);
        }
        let _ = writeln!(text, "{APP} version: {}", env!("CARGO_PKG_VERSION"));
        if let Some(api) = &self.facts.api {
            let _ = writeln!(text, "VS Code API version: {api}");
        }
        let modes = if self.facts.restricted {
            " Restricted"
        } else {
            ""
        };
        let _ = writeln!(text, "OS version: {}\nModes:{modes}\n", self.facts.os);
        for part in self.parts().filter(|part| !self.off.contains(part)) {
            text += &self.part(part);
        }
        text + "<!-- generated by issue reporter -->"
    }

    fn part(&self, part: Part) -> String {
        let facts = self.facts;
        match part {
            Part::Data => block("Extension Data", self.data),
            Part::System => {
                let rows = facts.system.iter();
                let rows = rows.map(|(name, value)| format!("|{name}|{}|\n", cell(value)));
                format!(
                    "<details>\n<summary>System Info</summary>\n\n|Item|Value|\n|---|---|\n{}</details>\n",
                    rows.collect::<String>()
                )
            }
            Part::Processes => block("Process Info", &facts.processes),
            Part::Workspace => block("Workspace Info", &facts.workspace),
            Part::Extensions if facts.extensions.is_empty() => "Extensions: none\n".into(),
            Part::Extensions => {
                let rows = facts.extensions.iter();
                let rows = rows.map(|[name, id, version]| {
                    let author = id.split('.').next().unwrap_or_default();
                    format!("{}|{id}|{author}|{}\n", cell(name), cell(version))
                });
                format!(
                    "<details><summary>Extensions ({})</summary>\n\nName|Identifier|Author|Version\n---|---|---|---\n{}\n</details>\n",
                    facts.extensions.len(),
                    rows.collect::<String>()
                )
            }
            Part::Log => block("Log", &facts.log),
        }
    }
}

/// Describes the files, of which there can be more than `most`.
fn count_files(files: &[PathBuf], most: usize) -> String {
    let more = if files.len() > most { "more than " } else { "" };
    let files = &files[..files.len().min(most)];
    format!(
        "Files: {more}{}\nFile types: {}",
        files.len(),
        file_types(files)
    )
}

/// The most frequent endings, such as `rs(12)`.
pub(super) fn file_types(files: &[PathBuf]) -> String {
    let mut kinds = BTreeMap::<String, usize>::new();
    for file in files {
        if let Some(kind) = file.extension() {
            *kinds
                .entry(kind.to_string_lossy().to_lowercase())
                .or_default() += 1;
        }
    }
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let kinds = kinds.iter().take(10);
    let kinds: Vec<_> = kinds
        .map(|(kind, count)| format!("{kind}({count})"))
        .collect();
    kinds.join(" ")
}

/// A title for a report without one: how the description begins.
fn title_of(words: &str) -> String {
    let mut lines = words
        .lines()
        .map(|line| line.trim_start_matches(['#', '>', '-', '*', ' ']));
    let line = lines.find(|line| !line.trim().is_empty());
    let line = line.unwrap_or_default().trim();
    let ends = [". ", "! ", "? "].map(|end| line.find(end));
    let line = match ends.into_iter().flatten().min() {
        Some(end) => &line[..end + 1],
        None => line,
    };
    let line = line.strip_suffix('.').unwrap_or(line);
    let Some((cut, _)) = line.char_indices().nth(TITLE) else {
        return line.to_owned();
    };
    // Not in the middle of a word, if there are words.
    let cut = line[..cut].rfind(' ').unwrap_or(cut);
    format!("{}…", line[..cut].trim_end())
}

/// The form. It stays while the window is open, also without its tab.
pub(in crate::workbench) struct Form {
    /// It asks for less. This stays as it was when the report began.
    pub simple: bool,
    pub class: Class,
    target: Option<Target>,
    /// The repositories for a report about the app, besides its own.
    places: Vec<String>,
    place: Option<String>,
    pub pictures: Pictures,
    pub scroll: gpui::ScrollHandle,
    pub title: Entity<InputState>,
    pub words: Entity<TextareaState>,
    data: String,
    off: BTreeSet<Part>,
    facts: Facts,
    /// Somebody tried to open the page: say what is missing.
    pub tried: bool,
    #[cfg(feature = "smoke")]
    pub opened: Option<String>,
}

impl Form {
    fn new(simple: bool, w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let hint = match simple {
            true => "Leave empty to generate a title from the description",
            false => "Please enter a title.",
        };
        let title = cx.new(|cx| InputState::new(w, cx).hint(hint, w, cx));
        let words = cx.new(|cx| TextareaState::new(w, cx).hint("", w, cx));
        // The text below shows each change.
        cx.observe(&title, |_, _, cx| cx.notify()).detach();
        cx.observe(&words, |_, _, cx| cx.notify()).detach();
        Self {
            simple,
            class: Class::Bug,
            target: None,
            places: vec![],
            place: None,
            pictures: Default::default(),
            scroll: gpui::ScrollHandle::new(),
            title,
            words,
            data: String::new(),
            // Its lines can name files that nobody else should know.
            off: BTreeSet::from([Part::Log]),
            facts: Facts::default(),
            tried: false,
            #[cfg(feature = "smoke")]
            opened: None,
        }
    }

    fn report<'a>(&'a self, words: &'a str) -> Report<'a> {
        Report {
            class: self.class,
            target: self.target.as_ref(),
            words,
            data: &self.data,
            off: &self.off,
            facts: &self.facts,
        }
    }

    /// The title, also if only the description is there.
    pub fn heading(&self, cx: &App) -> String {
        let title = self.title.read(cx).value().trim().to_owned();
        if title.is_empty() && self.simple {
            return title_of(&self.words.read(cx).value());
        }
        title
    }

    fn hint(&self) -> &'static str {
        match self.simple {
            true => "Describe what you saw. A sentence or two is enough.",
            false => self.class.hint(),
        }
    }

    /// Where the user begins to write.
    pub fn first(&self, cx: &App) -> FocusHandle {
        match self.simple {
            true => self.words.focus_handle(cx),
            false => self.title.focus_handle(cx),
        }
    }

    fn begun(&self, cx: &App) -> bool {
        !self.title.read(cx).value().trim().is_empty()
            || !self.words.read(cx).value().trim().is_empty()
            || !self.pictures.list.is_empty()
    }

    pub fn text(&self, cx: &App) -> String {
        self.report(&self.words.read(cx).value()).text()
    }

    /// The parts for this kind of report, and whether each is in.
    pub fn parts(&self) -> Vec<(Part, bool)> {
        let report = self.report("");
        let parts = report.parts().map(|part| (part, !self.off.contains(&part)));
        parts.collect()
    }

    /// Whether any of the parts is in, or nothing if this kind has none.
    pub fn facts(&self) -> Option<bool> {
        let parts = self.parts();
        (!parts.is_empty()).then(|| parts.iter().any(|(_, on)| *on))
    }

    pub fn subject(&self) -> &str {
        self.target.as_ref().map_or(APP, |target| &target.name)
    }

    fn page(&self) -> Option<Page> {
        match &self.target {
            Some(target) => target.page.clone(),
            None => Some(Page::Form(match &self.place {
                Some(place) => format!("https://github.com/{place}/issues/new"),
                None => HOME.into(),
            })),
        }
    }

    pub fn address(&self) -> Option<String> {
        self.page().map(|page| page.address().to_owned())
    }

    /// What is wrong with the title and with the description.
    pub fn missing(&self, cx: &App) -> [Option<&'static str>; 2] {
        let title = self.title.read(cx).value();
        let words = self.words.read(cx).value();
        [
            (title.trim().is_empty() && !self.simple).then_some(say("A title is required.")),
            match words.trim().chars().count() {
                0 => Some(say("A description is required.")),
                1..10 => Some(say("Please provide a longer description.")),
                _ => None,
            },
        ]
    }
}

/// What the report is about: the app, with the repositories that take reports
/// about it, or an extension.
pub(in crate::workbench) struct Menu {
    places: Vec<String>,
    /// ID and name.
    extensions: Vec<(String, String)>,
}

impl Menu {
    pub const TITLE: &str = "Select what has the problem";

    pub fn choices(&self, mut add: impl FnMut(usize, &str, &str)) {
        add(0, APP, if self.places.is_empty() { "" } else { OWN });
        let places = self.places.iter().map(|place| (place, APP));
        let extensions = self.extensions.iter().map(|(id, name)| (name, id.as_str()));
        for (ix, (name, detail)) in places.chain(extensions).enumerate() {
            add(ix + 1, name, detail);
        }
    }

    pub fn submit(self, item: usize, app: &mut Workbench, cx: &mut Context<Workbench>) {
        let at = item.checked_sub(1);
        let place = at.and_then(|at| self.places.get(at)).cloned();
        let id = at.and_then(|at| self.extensions.get(at.checked_sub(self.places.len())?));
        app.set_report_target(id.map(|(id, _)| id.as_str()), cx);
        if let Some(form) = &mut app.developer.report {
            form.place = place;
        }
        if let Some((id, _)) = id {
            app.runs_reporter(id);
        }
    }
}

impl Workbench {
    /// Opens the form. An extension can fill in a part of it.
    pub(in crate::workbench) fn open_report(
        &mut self,
        id: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let form = self.developer.report.as_ref();
        let words = ["issueTitle", "issueBody"]
            .iter()
            .any(|key| arg[*key].is_string());
        if !words || !form.is_some_and(|form| form.begun(cx)) {
            return self.fill_report(id, arg, w, cx);
        }
        let question = "Replace the report that you have begun?";
        let detail = "An extension wants to fill in the form for a report about itself.";
        let buttons = ["Cancel", "Replace"];
        let prompt = w.ask(PromptLevel::Warning, question, Some(detail), &buttons, cx);
        let (id, arg) = (id.to_owned(), arg.clone());
        cx.spawn_in(w, async move |this, cx| {
            if matches!(prompt.await, Ok(1)) {
                let _ = this.update_here(cx, |app, w, cx| {
                    app.drop_report(cx);
                    app.fill_report(&id, &arg, w, cx);
                });
            }
        })
        .detach();
    }

    fn fill_report(&mut self, id: &str, arg: &Value, w: &mut Window, cx: &mut Context<Self>) {
        let ready = self.developer.report.is_some() || !crate::window_picture::HERE;
        if ready || !self.reports_are_simple() {
            return self.show_report(id, arg, None, w, cx);
        }
        // The window as it is, before the form covers it.
        let picture = pictures::take(w, Duration::ZERO, cx);
        let (id, arg) = (id.to_owned(), arg.clone());
        cx.spawn_in(w, async move |app, cx| {
            let picture = picture.await;
            let _ = app.update_here(cx, |app, w, cx| {
                let picture = picture.inspect_err(|error| {
                    app.log(format!("There is no screenshot for the report. {error:#}"))
                });
                app.show_report(&id, &arg, picture.ok(), w, cx);
            });
        })
        .detach();
    }

    fn drop_report(&mut self, cx: &mut Context<Self>) {
        if let Some(form) = self.developer.report.take() {
            form.pictures.forget(cx);
        }
        self.drop_owned(notices::model::Owner::Report, cx);
    }

    fn show_report(
        &mut self,
        id: &str,
        arg: &Value,
        picture: Option<Vec<u8>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let places = self.report_places(cx);
        let mut form = match self.developer.report.take() {
            Some(form) => form,
            None => {
                let mut form = Form::new(self.reports_are_simple(), w, cx);
                if let Some(png) = picture {
                    form.pictures.add(png);
                }
                Box::new(form)
            }
        };
        form.place = form.place.take().filter(|place| places.contains(place));
        form.places = places;
        let text = |key: &str| {
            let text = arg[key].as_str().filter(|text| !text.is_empty())?;
            Some(text.chars().take(MOST).collect::<String>())
        };
        let own = arg.as_str().map(str::to_owned);
        let extension = own.or_else(|| text("extensionId"));
        form.class = match arg["issueType"].as_u64() {
            _ if id == SLOW => Class::Slow,
            Some(0) => Class::Bug,
            Some(1) => Class::Slow,
            Some(2) => Class::Feature,
            _ => form.class,
        };
        if let Some(title) = text("issueTitle") {
            form.title
                .update(cx, |input, cx| input.set_value(title, w, cx));
        }
        if let Some(words) = text("issueBody") {
            form.words
                .update(cx, |input, cx| input.set_value(words, w, cx));
        }
        form.tried = false;
        self.developer.report = Some(form);
        if let Some(extension) = extension {
            self.set_report_target(Some(&extension), cx);
            if let Some(form) = &mut self.developer.report {
                let data = text("data").unwrap_or_default();
                form.data = tidy(&data, std::env::home_dir().as_deref());
            }
        }
        self.place_report(w, cx);
        self.sync_report_hint(w, cx);
        self.collect_facts(w, cx);
    }

    /// Everything here comes from this computer, and stays on it.
    fn collect_facts(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let home = std::env::home_dir();
        let from = self.output.len().saturating_sub(LOG_LINES);
        let log: Vec<_> = self.output.iter().skip(from).map(String::as_str).collect();
        let mut facts = Facts {
            os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
            restricted: !self.is_trusted(),
            log: tidy(&log.join("\n"), home.as_deref()),
            processes: "Looking…".into(),
            workspace: "Counting…".into(),
            extensions: self.reported_extensions(),
            ..Default::default()
        };
        if let Some(gpu) = w.gpu_specs() {
            let kind = if gpu.is_software_emulated {
                ", emulated"
            } else {
                ""
            };
            let text = format!("{} ({}{kind})", gpu.device_name, gpu.driver_info);
            facts.system.push(("GPU", text));
        }
        if let Some(form) = &mut self.developer.report {
            form.facts = facts;
        }
        self.send(json!({"type":"systemInfo"}));

        let project = self.workspace.project.clone();
        let excludes = self.workspace.excludes.clone();
        let most = self.report_files();
        let files = cx.background_spawn(async move {
            // One more tells that there are more.
            let some = most.saturating_add(1);
            count_files(
                &crate::workspace::some_files(&project, &excludes, some),
                most,
            )
        });
        cx.spawn(async move |this, cx| {
            let mut before = Before::default();
            let own = std::process::id();
            let first = cx.background_spawn(async move {
                let _ = processes::list(own, &mut before);
                before
            });
            let mut before = first.await;
            // The load is what happens between two looks.
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let second = cx.background_spawn(async move { processes::list(own, &mut before) });
            let (list, files) = (second.await, files.await);
            let _ = this.update(cx, |app, cx| {
                let text = match list {
                    Ok(list) => app.process_summary(&list, cx),
                    Err(error) => format!("{error:#}"),
                };
                if let Some(form) = &mut app.developer.report {
                    form.facts.processes = text;
                    form.facts.workspace = files;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::workbench) fn receive_system_info(
        &mut self,
        info: host::SystemInfo,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = &mut self.developer.report else {
            return;
        };
        let facts = &mut form.facts;
        facts.os = info.os;
        facts.api = Some(info.api);
        let gpu = facts.system.iter().position(|(name, _)| *name == "GPU");
        let gpu = gpu.map(|at| facts.system.remove(at));
        let rows = [("CPUs", info.cpus), ("Load (avg)", info.load)];
        facts.system = rows
            .into_iter()
            .chain([("Memory (System)", Some(info.memory))])
            .filter_map(|(name, value)| Some((name, value?)))
            .chain(gpu)
            .collect();
        cx.notify();
    }

    /// Another host may have other extensions.
    pub(super) fn report_gets_host(&mut self) {
        let extensions = self.reported_extensions();
        if let Some(form) = &mut self.developer.report {
            form.facts.extensions = extensions;
            self.send(json!({"type":"systemInfo"}));
        }
    }

    fn reported_extensions(&self) -> Vec<[String; 3]> {
        let list = self.extensions.iter();
        let list = list.map(|ext| [ext.name.clone(), ext.id.clone(), ext.version.clone()]);
        let mut list: Vec<_> = list.collect();
        list.sort();
        list
    }

    pub(in crate::workbench) fn set_report_target(
        &mut self,
        id: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        // Built-in extensions belong to the app.
        let found = id.filter(|id| !self.is_builtin(id));
        let found = found.and_then(|id| self.local_info(id));
        let target = found.map(|ext| Target {
            id: ext.id.clone(),
            name: ext.name.clone(),
            version: ext.version.clone(),
            page: page_of(&ext.links),
        });
        if let Some(form) = &mut self.developer.report {
            if form.target != target {
                form.data.clear();
            }
            form.target = target;
        }
        cx.notify();
    }

    pub(in crate::workbench) fn pick_report_target(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let all = self.extensions.iter().chain(&self.gallery.inactive);
        let mut all: Vec<_> = all.map(|ext| (ext.id.clone(), ext.name.clone())).collect();
        all.sort_by_key(|(_, name)| name.to_lowercase());
        let form = self.developer.report.as_ref();
        let places = form.map_or(vec![], |form| form.places.clone());
        let menu = Menu {
            places,
            extensions: all,
        };
        self.pick(Picker::ReportTarget(menu), w, cx);
    }

    pub(in crate::workbench) fn set_report_class(
        &mut self,
        class: Class,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(form) = &mut self.developer.report {
            form.class = class;
        }
        self.sync_report_hint(w, cx);
        cx.notify();
    }

    fn sync_report_hint(&self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(form) = &self.developer.report {
            let hint = form.hint();
            form.words
                .update(cx, |input, cx| input.change_hint(hint, w, cx));
        }
    }

    pub(in crate::workbench) fn toggle_report_part(&mut self, part: Part, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.developer.report
            && !form.off.remove(&part)
        {
            form.off.insert(part);
        }
        cx.notify();
    }

    /// All parts at once. The log stays out: it can name files that nobody
    /// else should know.
    pub(in crate::workbench) fn toggle_report_facts(&mut self, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.developer.report {
            form.off = match form.facts() {
                Some(true) => BTreeSet::from(Part::ALL),
                _ => BTreeSet::from([Part::Log]),
            };
        }
        cx.notify();
    }

    pub(in crate::workbench) fn copy_report(&mut self, cx: &mut Context<Self>) {
        if let Some(form) = &self.developer.report {
            let text = form.text(cx);
            self.copy_text(text, cx);
        }
    }

    /// Empties the form.
    pub(in crate::workbench) fn clear_report(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.drop_report(cx);
        self.show_report(OPEN, &Value::Null, None, w, cx);
    }

    /// Opens the page in the browser, with the text in its address if that is
    /// possible. Sending it there is up to the user.
    pub(in crate::workbench) fn open_report_page(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(form) = &mut self.developer.report else {
            return;
        };
        form.tried = true;
        cx.notify();
        let Some(page) = form.page() else {
            return;
        };
        if form.missing(cx).iter().any(Option::is_some) {
            return;
        }
        let title = form.heading(cx);
        let text = form.text(cx);
        let (reason, next) = match &page {
            Page::Form(address) => {
                let whole = fill(address, &title, &text);
                if whole.len() <= LONGEST {
                    return self.open_report_address(whole, cx);
                }
                let note = "We have written the needed data into your clipboard because it was too large to send. Please paste.";
                (
                    "The report is too long for the address of the page.",
                    fill(address, &title, note),
                )
            }
            Page::Other(address) => ("This page can't be filled in from here.", address.clone()),
        };
        let detail = format!(
            "{reason} {APP} copies the text of the report to the clipboard. Paste it into the page.\n\n{}",
            page.address()
        );
        let buttons = ["Cancel", "Copy and Open Page"];
        let question = "Copy the report and open the page?";
        let prompt = w.ask(PromptLevel::Info, question, Some(&detail), &buttons, cx);
        cx.spawn_in(w, async move |this, cx| {
            if matches!(prompt.await, Ok(1)) {
                let _ = this.update(cx, |app, cx| {
                    clipboard::put(gpui::ClipboardItem::new_string(text), cx);
                    app.open_report_address(next, cx);
                });
            }
        })
        .detach();
    }

    fn open_report_address(&mut self, address: String, cx: &mut Context<Self>) {
        let form = self.developer.report.as_ref();
        if form.is_some_and(|form| !form.pictures.list.is_empty()) {
            let text = "Your screenshots are not on the page yet. Copy each one from the report and paste it there.";
            let text = notices::text::Text::plain(text);
            let notice = notices::model::Notice::new(notices::model::Level::Info, text);
            self.replace_notice(notice, notices::model::Owner::Report, cx);
        }
        // A check must not reach the browser.
        #[cfg(feature = "smoke")]
        if services::smoke_test() {
            if let Some(form) = &mut self.developer.report {
                form.opened = Some(address);
            }
            return;
        }
        external::open(&address, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> Facts {
        Facts {
            os: "Windows_NT x64 10.0.26300".into(),
            api: Some("1.140.0".into()),
            restricted: true,
            system: vec![("CPUs", "Fast | faster (8 x 3000)".into())],
            processes: "CPU\tName".into(),
            workspace: "Files: 1".into(),
            extensions: vec![["One".into(), "local.one".into(), "1.0.0".into()]],
            log: "a line\n```\nanother".into(),
        }
    }

    #[test]
    fn a_report_has_what_is_ticked_and_nothing_else() {
        let (facts, mut off) = (facts(), BTreeSet::from([Part::Log]));
        let mut report = Report {
            class: Class::Bug,
            target: None,
            words: " It fails. ",
            data: "",
            off: &off,
            facts: &facts,
        };
        let version = env!("CARGO_PKG_VERSION");
        assert_eq!(
            report.text(),
            format!(
                "\nType: <b>Bug</b>\n\nIt fails.\n\nCode GPUI version: {version}\n\
                 VS Code API version: 1.140.0\nOS version: Windows_NT x64 10.0.26300\n\
                 Modes: Restricted\n\n<details>\n<summary>System Info</summary>\n\n\
                 |Item|Value|\n|---|---|\n|CPUs|Fast \\| faster (8 x 3000)|\n</details>\n\
                 <details><summary>Extensions (1)</summary>\n\nName|Identifier|Author|Version\n\
                 ---|---|---|---\nOne|local.one|local|1.0.0\n\n</details>\n\
                 <!-- generated by issue reporter -->"
            )
        );
        report.class = Class::Slow;
        let text = report.text();
        assert!(text.contains("Process Info") && text.contains("Files: 1"));
        report.class = Class::Feature;
        assert!(!report.text().contains("<details>"));

        off.clear();
        off.insert(Part::System);
        let target = Target {
            version: "2.1.0".into(),
            ..Default::default()
        };
        let report = Report {
            class: Class::Bug,
            target: Some(&target),
            words: "",
            data: "more",
            off: &off,
            facts: &facts,
        };
        let text = report.text();
        assert!(text.contains("Extension version: 2.1.0\n"));
        assert!(text.contains("<summary>Extension Data</summary>\n\n```\nmore\n```"));
        assert!(!text.contains("System Info") && !text.contains("local.one"));
        assert!(text.contains("a line\n'''\nanother"), "{text}");
    }

    #[test]
    fn only_https_pages_take_reports() {
        let page = |links: &[&str]| {
            let links: Vec<_> = links.iter().map(|link| (*link).to_owned()).collect();
            page_of(&links)
        };
        let form = Some(Page::Form("https://github.com/a/b/issues/new".into()));
        for link in [
            "https://github.com/a/b",
            "https://github.com/a/b.git",
            "git+https://github.com/a/b.git",
            "https://github.com/a/b/issues",
            "https://github.com/a/b/issues/",
        ] {
            assert_eq!(page(&[link]), form, "{link}");
        }
        assert_eq!(
            page(&["https://bugs.dev/b", "https://github.com/a/b"]),
            form,
            "A page that can be filled in is better"
        );
        assert_eq!(
            page(&["https://bugs.dev/b"]),
            Some(Page::Other("https://bugs.dev/b".into()))
        );
        for link in [
            "file:///c:/x.exe",
            "http://github.com/a/b",
            "https://localhost/a",
            "javascript:x",
            "",
        ] {
            assert_eq!(page(&[link]), None, "{link}");
        }
    }

    #[test]
    fn an_address_keeps_every_character() {
        let filled = fill(HOME, "a & b", "1 + 1 = 2 #x\nend");
        let url = url::Url::parse(&filled).unwrap();
        let pairs: Vec<_> = url.query_pairs().into_owned().collect();
        assert_eq!(
            pairs,
            [
                ("title".to_owned(), "a & b".to_owned()),
                ("body".to_owned(), "1 + 1 = 2 #x\nend".to_owned())
            ]
        );
        assert!(filled.starts_with(HOME) && url.fragment().is_none());
    }

    #[test]
    fn the_home_folder_is_left_out() {
        let home = if cfg!(windows) {
            Path::new(r"C:\Users\Kim Lee")
        } else {
            Path::new("/home/Kim Lee")
        };
        let text = home.join("a.txt").display().to_string();
        let own = tidy(&text, Some(home));
        assert!(own == r"~\a.txt" || own == "~/a.txt", "{own}");
        let other = format!("{}2/a", home.display());
        assert_eq!(tidy(&other, Some(home)), other);
        assert_eq!(tidy("x", None), "x");
        assert_eq!(tidy("/ and /a", Some(Path::new("/"))), "/ and /a");
        if cfg!(windows) {
            for text in [
                r"c:\users\kim lee\a",
                "C:/Users/Kim Lee/a",
                r"C:\\Users\\Kim Lee\a",
                "c%3A/Users/Kim Lee/a",
            ] {
                assert!(tidy(text, Some(home)).starts_with('~'), "{text}");
            }
        }
    }

    #[test]
    fn files_are_counted_by_type() {
        let files = ["a.rs", "b.RS", "c.md", "LICENSE"].map(PathBuf::from);
        assert_eq!(count_files(&files, 4), "Files: 4\nFile types: rs(2) md(1)");
        assert_eq!(count_files(&[], 4), "Files: 0\nFile types: ");
        assert_eq!(
            count_files(&files, 3),
            "Files: more than 3\nFile types: rs(2) md(1)"
        );
    }

    #[test]
    fn a_title_is_how_the_description_begins() {
        for (words, title) in [
            ("", ""),
            ("Lines are red.", "Lines are red"),
            ("\n\n# It fails! Always.\nMore", "It fails!"),
            ("Version 1.2 fails. So does 1.3.", "Version 1.2 fails"),
        ] {
            assert_eq!(title_of(words), title);
        }
        let title = title_of(&"word ".repeat(40));
        assert_eq!(title, format!("{}…", "word ".repeat(16).trim_end()));
        assert_eq!(title_of(&"ü".repeat(90)), format!("{}…", "ü".repeat(80)));
    }

    #[test]
    fn the_menu_has_the_app_first_then_its_repositories() {
        let list = |places: &[&str]| {
            let menu = Menu {
                places: places.iter().map(|place| (*place).to_owned()).collect(),
                extensions: vec![("a.b".into(), "B".into())],
            };
            let mut rows = vec![];
            menu.choices(|ix, name, detail| rows.push(format!("{ix} {name} {detail}")));
            rows
        };
        assert_eq!(list(&[]), ["0 Code GPUI ", "1 B a.b"]);
        assert_eq!(
            list(&["c/d"]),
            [
                "0 Code GPUI CGQAQ/vscode-gpui",
                "1 c/d Code GPUI",
                "2 B a.b"
            ]
        );
        assert!(HOME.contains(OWN));
    }
}
