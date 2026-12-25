//! The welcome page: the start page as a tab, and walkthroughs that show step
//! by step what there is. Extensions bring walkthroughs of their own.
use super::*;
use crate::host::{Placement, StatusPart};
use developer::tool::Kind;
use empty_view::{Line, Look, Node};
use gpui::App;
pub(super) use memory::News;
use memory::{Memory, now};
pub(super) use own::{NOTEBOOKS, lines};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(super) mod art;
mod memory;
mod own;

pub(super) const OPEN: &str = "workbench.action.openWalkthrough";
pub(crate) const BACK: &str = "welcome.goBack";
pub(super) const LIST: &str = "welcome.showAllWalkthroughs";
pub(super) const RESET: &str = "resetGettingStartedProgress";
pub(super) const ACCESS: &str = "workbench.action.getStartedWithAccessibilityFeatures";
/// These need to be told which step.
const STEP: &str = "walkthroughs.selectStep";
const DONE: &str = "welcome.markStepComplete";
const UNDONE: &str = "welcome.markStepIncomplete";
pub(super) const ON_INSTALL: &str = "workbench.welcomePage.walkthroughs.openOnInstall";
/// How many walkthroughs the start page shows.
pub(super) const SHOWN: usize = 5;

pub(super) fn handles(id: &str) -> bool {
    matches!(id, OPEN | BACK | LIST | RESET | ACCESS)
}

pub(super) fn takes_step(id: &str) -> bool {
    matches!(id, STEP | DONE | UNDONE)
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Guide {
    /// The extension, `#` and the name of the walkthrough there.
    pub id: String,
    pub title: String,
    pub(super) description: Vec<Line>,
    /// Who made it.
    pub source: String,
    pub icon: Option<PathBuf>,
    /// The extension says that it is for the files of this project.
    pub featured: bool,
    pub steps: Vec<Step>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Step {
    pub id: String,
    pub title: String,
    pub(super) lines: Vec<Line>,
    pub(super) media: Option<Media>,
    /// Any of these completes the step.
    pub(super) events: Vec<String>,
    /// A condition that completes the step is true.
    pub(super) met: bool,
    /// Only for windows with a folder, or only for those without one.
    #[serde(skip)]
    folder: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub(super) enum Media {
    Image {
        files: Option<Files>,
        alt: Option<String>,
    },
    Svg {
        files: Option<Files>,
        alt: Option<String>,
    },
    Markdown {
        files: Option<Files>,
        /// The folder of the extension.
        root: PathBuf,
    },
    Video {
        files: Option<Files>,
        poster: Option<Files>,
        alt: Option<String>,
    },
    /// Commands with their keys, and what they do.
    #[serde(skip)]
    Keys(&'static [(&'static str, &'static str)]),
}

/// The same thing for each kind of theme.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Files {
    dark: Option<PathBuf>,
    light: Option<PathBuf>,
    hc: Option<PathBuf>,
    hc_light: Option<PathBuf>,
}

impl Files {
    pub fn pick(&self, theme: &str) -> Option<&Path> {
        let (first, second) = match theme {
            "light" => (&self.light, &self.dark),
            "hc" => (&self.hc, &self.dark),
            "hcLight" => (&self.hc_light, &self.light),
            _ => (&self.dark, &self.light),
        };
        first.as_deref().or(second.as_deref())
    }
}

pub(super) struct Guides {
    own: Vec<Guide>,
    others: Vec<Guide>,
    memory: Memory,
    /// Whether a setting offers the one with layouts for notebooks.
    layouts: bool,
    /// The walkthrough on the page. Without one it is the start page.
    open: Option<String>,
    /// The start page lists all walkthroughs.
    pub all: bool,
    /// Extensions that somebody just installed, until their walkthrough is here.
    installed: BTreeSet<String>,
    /// The walkthrough that goes on in this folder.
    waiting: Option<String>,
    /// The values that settings had, if a step waits for a change.
    settings: BTreeMap<String, Value>,
    pub glyphs: BTreeMap<char, Vec<u8>>,
    pub art: art::Art,
    pub scroll: gpui::ScrollHandle,
    /// The open step may be outside of what is visible.
    pub reveal: std::rc::Rc<std::cell::Cell<bool>>,
}

impl Default for Guides {
    fn default() -> Self {
        Self {
            own: own::guides(),
            others: Vec::new(),
            memory: Memory::load(),
            layouts: false,
            open: None,
            all: false,
            installed: BTreeSet::new(),
            waiting: None,
            settings: BTreeMap::new(),
            glyphs: BTreeMap::new(),
            art: Default::default(),
            scroll: Default::default(),
            reveal: Default::default(),
        }
    }
}

impl Guides {
    pub fn all(&self) -> impl Iterator<Item = &Guide> {
        let own = self.own.iter();
        own.filter(|guide| self.layouts || guide.id != NOTEBOOKS)
            .chain(&self.others)
    }

    /// Whether the layouts for notebooks were never on the screen.
    pub fn offers_layouts(&self) -> bool {
        self.layouts && !self.memory.has_opened(NOTEBOOKS)
    }

    pub fn find(&self, id: &str) -> Option<&Guide> {
        self.all().find(|guide| guide.id.eq_ignore_ascii_case(id))
    }

    pub fn current(&self) -> Option<&Guide> {
        self.open.as_deref().and_then(|id| self.find(id))
    }

    pub fn is_done(&self, step: &Step) -> bool {
        step.met || self.memory.is_done(&step.id)
    }

    pub fn news(&self, guide: &Guide) -> Option<News> {
        self.memory.news(guide, now())
    }

    /// Whether the user has hidden every one of them.
    pub fn all_hidden(&self) -> bool {
        self.all().all(|guide| self.memory.is_hidden(&guide.id))
    }

    /// The walkthroughs for the start page, the most useful ones first.
    pub fn list(&self) -> Vec<&Guide> {
        let now = now();
        let mut list: Vec<_> = (self.all())
            .filter(|guide| !self.memory.is_hidden(&guide.id))
            .map(|guide| {
                let news = match self.memory.news(guide, now) {
                    Some(News::New) => 3.,
                    Some(News::Updated) => 2.,
                    None => 0.,
                };
                let featured = if guide.featured { 7. } else { 0. };
                let recency = self.memory.recency(&guide.id, now);
                (featured + news + recency, guide)
            })
            .collect();
        list.sort_by(|a, b| b.0.total_cmp(&a.0));
        list.into_iter().map(|(_, guide)| guide).collect()
    }

    /// The walkthrough after this one that still has something to do.
    fn next(&self, id: &str, folder: bool) -> Option<&Guide> {
        let list = self.list();
        let at = list.iter().position(|guide| guide.id == id);
        let (before, after) = list.split_at(at.map_or(0, |at| at + 1));
        let mut rest = after.iter().chain(before);
        rest.find(|guide| guide.id != id && !guide.shown(folder).all(|step| self.is_done(step)))
            .copied()
    }

    /// All steps that this completes and that are not done yet.
    fn completes(&self, event: &str) -> Vec<String> {
        let steps = self.all().flat_map(|guide| &guide.steps);
        steps
            .filter(|step| step.events.iter().any(|own| same_event(own, event)))
            .filter(|step| !self.is_done(step))
            .map(|step| step.id.clone())
            .collect()
    }

    /// What the events with this start are about, for steps that are not done.
    fn waits_for(&self, start: &str) -> BTreeSet<String> {
        let steps = self.all().flat_map(|guide| &guide.steps);
        let events = (steps.filter(|step| !self.is_done(step))).flat_map(|step| &step.events);
        let found = events.filter_map(|event| event.strip_prefix(start));
        found.map(str::to_owned).collect()
    }

    fn measure(&mut self) {
        let lines = self.others.iter().flat_map(|guide| {
            let steps = guide.steps.iter().flat_map(|step| &step.lines);
            guide.description.iter().chain(steps)
        });
        let nodes = lines.flat_map(|line| &line.nodes);
        self.glyphs = view::status::glyphs(nodes.flat_map(|node| &node.parts));
    }
}

impl Guide {
    /// One line for lists.
    pub fn about(&self) -> String {
        let text = first_line(&self.description);
        match text.is_empty() {
            true => self.source.clone(),
            false => format!("{} · {text}", self.source),
        }
    }

    fn outline(&self) -> Vec<String> {
        self.steps.iter().map(|step| step.id.clone()).collect()
    }

    /// The steps that fit the window.
    pub fn shown(&self, folder: bool) -> impl Iterator<Item = &Step> {
        self.steps
            .iter()
            .filter(move |step| step.folder.is_none_or(|own| own == folder))
    }
}

impl Guide {
    fn introduction(&self) -> String {
        let lines = self.description.iter().map(Line::text);
        let lines: Vec<_> = lines.filter(|line| !line.is_empty()).collect();
        let title = format!("Title: {}", self.title);
        match lines.is_empty() {
            true => title,
            false => format!("{title}\nDescription: {}", lines.join("\n")),
        }
    }
}

impl Step {
    /// All that the page says about the step.
    fn words(&self, keys: &dyn Fn(&str) -> String) -> String {
        let mut lines = vec![self.title.clone()];
        lines.extend(self.lines.iter().map(Line::text));
        match &self.media {
            Some(Media::Keys(commands)) => {
                let commands = commands.iter().map(|(id, text)| (text, keys(id)));
                lines.extend(commands.map(|(text, key)| match key.is_empty() {
                    true => format!("- {text}"),
                    false => format!("- {text}: {key}"),
                }));
            }
            Some(Media::Image { alt, .. } | Media::Svg { alt, .. }) => {
                lines.extend(alt.as_ref().map(|alt| format!("Image: {alt}")));
            }
            Some(Media::Video { alt, .. }) => {
                lines.extend(alt.as_ref().map(|alt| format!("Video: {alt}")));
            }
            Some(Media::Markdown { .. }) | None => {}
        }
        lines.retain(|line| !line.trim().is_empty());
        lines.join("\n")
    }
}

pub(super) fn first_line(lines: &[Line]) -> String {
    let nodes = lines.first().into_iter().flat_map(|line| &line.nodes);
    let parts = nodes.flat_map(|node| &node.parts);
    let texts = parts.filter_map(|part| match part {
        StatusPart::Text { text } => Some(text.as_str()),
        StatusPart::Icon { .. } => None,
    });
    texts.collect()
}

/// Commands have two names here, their own and the one of VS Code.
fn same_event(own: &str, event: &str) -> bool {
    use menus::user::canonical;
    let command = |event| str::strip_prefix(event, "onCommand:").map(canonical);
    match (command(own), command(event)) {
        (Some(own), Some(id)) => own == id,
        _ => own == event,
    }
}

/// What a command asks to open: a walkthrough, or one of its steps.
#[derive(Debug, Default, PartialEq)]
struct Wish {
    guide: Option<String>,
    step: Option<String>,
    aside: bool,
    inactive: bool,
}

impl Wish {
    fn read(arg: &Value) -> Self {
        // The host packs all arguments of the command into one.
        let (what, how) = match &arg["walkthrough"] {
            Value::Null => (arg, &Value::Null),
            what => (what, &arg["options"]),
        };
        let text = |value: &Value| value.as_str().map(str::to_owned);
        let guide = text(what).or_else(|| text(&what["category"]));
        let step = text(&what["step"]).map(|step| match &guide {
            // Extensions may leave out where the step belongs.
            Some(guide) if !step.contains('#') => format!("{guide}#{step}"),
            _ => step,
        });
        Self {
            guide,
            step,
            aside: *how == true || how["toSide"] == true,
            inactive: how["inactive"] == true,
        }
    }
}

impl Workbench {
    pub(super) fn has_folder(&self) -> bool {
        !self.workspace.project.is_empty()
    }

    pub(super) fn guides_context(&self) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        [("inWelcome", self.on_welcome_page())].into_iter()
    }

    pub(super) fn on_welcome_page(&self) -> bool {
        matches!(self.tabs.get(self.active), Some(Tab::Tool(page)) if page.kind == Kind::Welcome)
    }

    pub(super) fn guides_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        match id {
            OPEN => self.open_guide(Wish::default(), w, cx),
            ACCESS => {
                let guide = Some(own::ACCESSIBLE.to_owned());
                self.open_guide(
                    Wish {
                        guide,
                        ..Default::default()
                    },
                    w,
                    cx,
                )
            }
            BACK => self.leave_guide(w, cx),
            LIST => self.choose_guide(w, cx),
            RESET => {
                self.remember_guides(|memory| *memory = Memory::default(), cx);
                self.guides.all = false;
            }
            _ => {}
        }
    }

    /// Commands with an argument, from an extension or from a shortcut.
    pub(super) fn guide_command_with(
        &mut self,
        id: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let step = arg.as_str().or_else(|| arg["id"].as_str());
        match id {
            OPEN => self.open_guide(Wish::read(arg), w, cx),
            STEP => {
                if let Some(step) = step {
                    self.select_guide_step(step, w, cx);
                }
            }
            _ => {
                if let Some(step) = step {
                    self.finish_step(step, id == DONE, cx);
                }
            }
        }
    }

    fn open_guide(&mut self, wish: Wish, w: &mut Window, cx: &mut Context<Self>) {
        let folder = self.has_folder();
        let found = wish.guide.as_deref().and_then(|id| self.guides.find(id));
        if found.is_none()
            && let Some(id) = &wish.guide
        {
            let text = format!("There is no walkthrough with the ID {id}.");
            self.message("warn", text, cx);
            return;
        }
        let page = found.map(|guide| {
            let step = wish.step.as_ref();
            let step = step.and_then(|id| guide.shown(folder).find(|step| step.id == *id));
            // The first one that is not done yet.
            let step = step
                .or_else(|| guide.shown(folder).find(|step| !self.guides.is_done(step)))
                .or_else(|| guide.shown(folder).next());
            (guide.id.clone(), step.map(|step| step.id.clone()))
        });
        // A page that is there already stays in its place.
        let aside = wish.aside && self.tool_page(Kind::Welcome).is_none();
        let ix = self.tool_tab(Kind::Welcome, cx);
        let (guide, step) = page.unzip();
        self.guides.open = guide;
        self.guides.scroll = Default::default();
        if let Some(Tab::Tool(page)) = self.tabs.get_mut(ix) {
            page.selected = step.flatten().unwrap_or_default();
        }
        self.name_guide_tab();
        let quiet = aside || wish.inactive;
        if quiet {
            let placement = Placement {
                column: aside.then_some(-2),
                preserve_focus: true,
                background: wish.inactive,
                ..Default::default()
            };
            self.place_tab(ix, placement, w, cx);
        } else {
            self.activate(ix, w, cx);
            self.focus_tool(w, cx);
        }
        self.guide_opened(cx);
        cx.notify();
    }

    fn name_guide_tab(&mut self) {
        let title = self.guides.current();
        let title = title.map(|guide| format!("Walkthrough: {}", guide.title));
        for tab in &mut self.tabs {
            if let Tab::Tool(page) = tab
                && page.kind == Kind::Welcome
            {
                page.about.clone_from(&title);
            }
        }
    }

    /// Tell the extension, and remember that this one is not new any more.
    fn guide_opened(&mut self, cx: &mut Context<Self>) {
        let Some(guide) = self.guides.current() else {
            return;
        };
        let id = guide.id.clone();
        let steps = guide.outline();
        self.remember_guides(|memory| memory.opened(&id, steps, now()), cx);
        if id.contains('#') {
            self.send(json!({"type":"walkthroughOpened","id":id}));
        }
        let step = self
            .tool_page(Kind::Welcome)
            .map(|page| page.selected.clone());
        if let Some(step) = step.filter(|step| !step.is_empty()) {
            self.guide_event(&format!("stepSelected:{step}"), cx);
        }
    }

    /// Escape goes to the start page, and from there back to the files.
    fn leave_guide(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.on_welcome_page() {
            return;
        }
        if self.guides.open.is_some() {
            self.show_guides(w, cx);
        } else {
            self.close(self.active, w, cx);
        }
    }

    /// The start page in place of the walkthrough.
    pub(super) fn show_guides(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.open_guide(Wish::default(), w, cx);
    }

    pub(super) fn show_guide(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let guide = Some(id.to_owned());
        self.open_guide(
            Wish {
                guide,
                ..Default::default()
            },
            w,
            cx,
        );
    }

    /// The walkthrough that "Next Section" leads to.
    pub(super) fn next_guide(&self) -> Option<&Guide> {
        let guide = self.guides.current()?;
        self.guides.next(&guide.id, self.has_folder())
    }

    /// Finish all steps of the open walkthrough and go back.
    pub(super) fn finish_guide(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(guide) = self.guides.current() else {
            return;
        };
        let steps: Vec<_> = guide.steps.iter().map(|step| step.id.clone()).collect();
        self.remember_guides(
            move |memory| steps.iter().for_each(|step| memory.set_done(step, true)),
            cx,
        );
        self.show_guides(w, cx);
    }

    pub(super) fn hide_guide(&mut self, id: &str, cx: &mut Context<Self>) {
        self.remember_guides(|memory| memory.hide(id), cx);
    }

    pub(super) fn select_guide_step(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.select_tool_row(Kind::Welcome, id, w, cx);
        self.guides.reveal.set(true);
        self.guide_event(&format!("stepSelected:{id}"), cx);
    }

    pub(super) fn guide_steps(&self) -> Vec<String> {
        let guide = self.guides.current();
        let steps = guide
            .into_iter()
            .flat_map(|guide| guide.shown(self.has_folder()));
        steps.map(|step| step.id.clone()).collect()
    }

    pub(super) fn finish_step(&mut self, id: &str, done: bool, cx: &mut Context<Self>) {
        self.remember_guides(|memory| memory.set_done(id, done), cx);
        if done {
            self.say_completed(&[id.to_owned()], cx);
        }
    }

    pub(super) fn switch_step(&mut self, id: &str, cx: &mut Context<Self>) {
        let steps = self.guides.current().into_iter();
        let step = steps
            .flat_map(|guide| &guide.steps)
            .find(|step| step.id == id);
        if let Some(done) = step.map(|step| self.guides.is_done(step)) {
            self.finish_step(id, !done, cx);
        }
    }

    /// The steps of the open walkthrough as texts, and which one is chosen.
    pub(super) fn guide_texts(&self, cx: &App) -> Option<(Vec<(String, String)>, usize)> {
        let guide = self.guides.current()?;
        let steps: Vec<_> = guide.shown(self.has_folder()).collect();
        let chosen = &self.tool_page(Kind::Welcome)?.selected;
        let at = steps.iter().position(|step| step.id == *chosen);
        let at = at.unwrap_or(0);
        let keys = |id: &str| self.command_keys(id, cx);
        let texts = steps.iter().enumerate().map(|(ix, step)| {
            let about = (ix == at).then(|| guide.introduction());
            let text = [about, Some(step.words(&keys))].into_iter().flatten();
            let text: Vec<_> = text.collect();
            let title = format!("Walkthrough: {}", guide.title);
            (title, text.join("\n"))
        });
        let texts: Vec<_> = texts.collect();
        (!texts.is_empty()).then_some((texts, at))
    }

    /// A check mark appears on the page. Not everybody sees it.
    fn say_completed(&mut self, ids: &[String], cx: &mut Context<Self>) {
        let guide = self.guides.current();
        let guide = guide.filter(|_| self.tool_shown(Kind::Welcome));
        let steps = guide.into_iter().flat_map(|guide| &guide.steps);
        let steps = steps.filter(|step| ids.contains(&step.id));
        let texts: Vec<_> = steps
            .map(|step| format!("Step {} completed", locale::say(&step.title)))
            .collect();
        for text in texts {
            self.announce(locale::phrase(&text).into_owned(), cx);
        }
    }

    /// Something happened that may complete steps.
    pub(super) fn guide_event(&mut self, event: &str, cx: &mut Context<Self>) {
        let steps = self.guides.completes(event);
        if !steps.is_empty() {
            self.remember_guides(
                |memory| steps.iter().for_each(|step| memory.set_done(step, true)),
                cx,
            );
            self.say_completed(&steps, cx);
        }
    }

    /// Follow a link of a step. Gives back what is left to do.
    pub(super) fn follow_guide(
        &mut self,
        href: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> String {
        if self.on_welcome_page() {
            self.guide_event(&format!("onLink:{href}"), cx);
        }
        let Some(command) = href.strip_prefix("command:toSide:") else {
            return href.to_owned();
        };
        // What the command opens goes beside the walkthrough.
        let side = match self.groups.grid_len() {
            1 => "workbench.action.newGroupRight",
            _ => "group.next",
        };
        self.command(&Cmd(side), w, cx);
        format!("command:{command}")
    }

    /// Settings that changed can complete steps.
    pub(super) fn guides_check_settings(&mut self, cx: &mut Context<Self>) {
        self.guides.layouts = self.settings.get(notebook::GUIDED, "") == true;
        let keys = self.guides.waits_for("onSettingChanged:");
        let values = keys.into_iter().map(|key| {
            let value = self.settings.get(&key, "").clone();
            (key, value)
        });
        let new: BTreeMap<_, _> = values.collect();
        let old = std::mem::replace(&mut self.guides.settings, new.clone());
        for (key, value) in new {
            if old.get(&key).is_some_and(|old| *old != value) {
                self.guide_event(&format!("onSettingChanged:{key}"), cx);
            }
        }
    }

    fn remember_guides(&mut self, change: impl FnOnce(&mut Memory), cx: &mut Context<Self>) {
        if let Err(error) = self.guides.memory.change(change) {
            self.log(format!("Could not save the walkthroughs. {error:#}"));
        }
        cx.notify();
    }

    fn choose_guide(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.pick(Picker::Walkthroughs, w, cx);
    }

    /// The window shows this folder next. Go on with the walkthrough there.
    pub(super) fn keep_guide(&mut self, project: &workspace::Project, cx: &mut Context<Self>) {
        let Some(folder) = project.folders.first().map(|folder| folder.path.clone()) else {
            return;
        };
        if !self.tool_shown(Kind::Welcome) {
            return;
        }
        let Some(guide) = self.guides.current().map(|guide| guide.id.clone()) else {
            return;
        };
        self.remember_guides(|memory| memory.resume_in(folder, &guide), cx);
    }

    /// Whether somebody opened this folder from a walkthrough.
    pub(super) fn resume_guide(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let folder = self.workspace.project.folders.first();
        let Some(folder) = folder.map(|folder| folder.path.clone()) else {
            return;
        };
        if self.guides.memory.resumes_in(&folder) {
            let mut guide = None;
            self.remember_guides(|memory| guide = memory.take_resume(), cx);
            match guide {
                Some(id) if self.guides.find(&id).is_some() => self.show_guide(&id, w, cx),
                guide => self.guides.waiting = guide,
            }
        }
    }

    /// The walkthrough came later, with its extension. Somebody may have
    /// opened something else since.
    fn go_on(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let waiting = self.guides.waiting.as_deref();
        if waiting.is_some_and(|id| self.guides.find(id).is_some())
            && let Some(guide) = self.guides.waiting.take()
            && self.tabs.is_empty()
        {
            self.show_guide(&guide, w, cx);
        }
    }

    /// The host found these in the extensions.
    pub(super) fn guides_arrived(
        &mut self,
        items: Vec<Guide>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.guides.others = items;
        self.guides.measure();
        self.guides.art.clear();
        self.name_guide_tab();
        self.guides_check_settings(cx);
        for id in self.guides.waits_for("extensionInstalled:") {
            if self.is_installed(&id) || self.is_loaded(&id) {
                self.guide_event(&format!("extensionInstalled:{id}"), cx);
            }
        }
        let others = self.guides.others.iter();
        let all: Vec<_> = others
            .map(|guide| (guide.id.clone(), guide.outline()))
            .collect();
        self.remember_guides(
            |memory| {
                for (id, steps) in all {
                    memory.note(&id, steps, now());
                }
            },
            cx,
        );
        self.go_on(w, cx);
        self.open_installed_guide(w, cx);
        cx.notify();
    }

    /// Somebody installed an extension. Its walkthrough opens once it is here.
    pub(super) fn guide_installed(&mut self, id: &str, cx: &mut Context<Self>) {
        self.guide_event(&format!("extensionInstalled:{}", id.to_lowercase()), cx);
        if self.settings.get(ON_INSTALL, "") != false {
            self.guides.installed.insert(id.to_lowercase());
        }
    }

    pub(super) fn open_installed_guide(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let installed = &self.guides.installed;
        let owner = |guide: &Guide| guide.id.split('#').next().unwrap_or("").to_lowercase();
        let found = (self.guides.others.iter()).find(|guide| installed.contains(&owner(guide)));
        let Some(guide) = found.map(|guide| guide.id.clone()) else {
            return;
        };
        self.guides.installed.clear();
        let busy = self.tabs.get(self.active).and_then(Tab::editor);
        let inactive = busy.is_some_and(|editor| editor.focus_handle(cx).is_focused(w));
        let wish = Wish {
            guide: Some(guide),
            inactive,
            ..Default::default()
        };
        self.open_guide(wish, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guide(id: &str, featured: bool) -> Guide {
        let step = Step {
            id: format!("{id}#1"),
            events: vec!["onCommand:workbench.action.showCommands".into()],
            ..Default::default()
        };
        Guide {
            id: id.into(),
            featured,
            steps: vec![step],
            ..Default::default()
        }
    }

    fn guides() -> Guides {
        Guides {
            own: vec![guide("Setup", false), guide("Beginner", false)],
            others: vec![guide("a.b#c", false), guide("d.e#f", true)],
            memory: Memory::default(),
            ..Default::default()
        }
    }

    fn ids(list: Vec<&Guide>) -> Vec<&str> {
        list.into_iter().map(|guide| guide.id.as_str()).collect()
    }

    #[test]
    fn the_most_useful_walkthroughs_come_first() {
        let mut guides = guides();
        assert_eq!(ids(guides.list()), ["d.e#f", "Setup", "Beginner", "a.b#c"]);
        let new = guide("a.b#c", false);
        guides.memory.note(&new.id, new.outline(), now());
        guides.memory.hide("Beginner");
        assert_eq!(ids(guides.list()), ["d.e#f", "a.b#c", "Setup"]);
        guides.memory.opened(&new.id, new.outline(), 1);
        assert!(guides.memory.recency("a.b#c", now()) > 0.9);
    }

    #[test]
    fn a_step_can_be_read_as_a_text() {
        let line = |text: &str, href: Option<&str>| Line {
            button: href.is_some(),
            nodes: vec![empty_view::Node {
                parts: vec![host::StatusPart::Text { text: text.into() }],
                href: href.map(str::to_owned),
                ..Default::default()
            }],
        };
        let mut step = Step {
            title: "Colors".into(),
            lines: vec![line("Choose them.", None), line("Open", Some("command:a"))],
            media: Some(Media::Keys(&[("a", "The list"), ("b", "Without a key")])),
            ..Default::default()
        };
        let keys = |id: &str| (if id == "a" { "Ctrl+A" } else { "" }).to_owned();
        let expected = "Colors\nChoose them.\nOpen\n- The list: Ctrl+A\n- Without a key";
        assert_eq!(step.words(&keys), expected);
        step.media = Some(Media::Image {
            files: None,
            alt: Some("A window".into()),
        });
        assert!(step.words(&keys).ends_with("Open\nImage: A window"));
        let mut guide = guide("a", false);
        guide.title = "Setup".into();
        assert_eq!(guide.introduction(), "Title: Setup");
        guide.description = vec![line("Two words.", None)];
        assert_eq!(
            guide.introduction(),
            "Title: Setup\nDescription: Two words."
        );
    }

    #[test]
    fn next_section_leads_to_something_unfinished() {
        let mut guides = guides();
        let next = |guides: &Guides, id| guides.next(id, true).map(|guide| guide.id.clone());
        assert_eq!(next(&guides, "Setup").unwrap(), "Beginner");
        assert_eq!(next(&guides, "a.b#c").unwrap(), "d.e#f");
        for id in ["Beginner#1", "a.b#c#1", "d.e#f#1"] {
            guides.memory.set_done(id, true);
        }
        assert_eq!(next(&guides, "Setup"), None);
        assert_eq!(next(&guides, "Beginner").unwrap(), "Setup");
    }

    #[test]
    fn a_command_completes_steps_by_both_of_its_names() {
        let mut guides = guides();
        assert_eq!(guides.completes("onCommand:commands").len(), 4);
        assert_eq!(
            guides
                .completes("onCommand:workbench.action.showCommands")
                .len(),
            4
        );
        assert!(guides.completes("onCommand:quick").is_empty());
        guides.memory.set_done("Setup#1", true);
        guides.others[0].steps[0].met = true;
        assert_eq!(
            guides.completes("onCommand:commands"),
            ["Beginner#1", "d.e#f#1"]
        );
        assert!(same_event("onLink:https://a.b", "onLink:https://a.b"));
        assert!(!same_event("onView:a", "onCommand:a"));
    }

    #[test]
    fn steps_can_depend_on_a_folder() {
        let guides = own::guides();
        let titles = |folder| {
            guides[0]
                .shown(folder)
                .map(|step| step.id.clone())
                .collect::<Vec<_>>()
        };
        assert!(titles(false).contains(&"Setup#folder".into()));
        assert!(!titles(false).contains(&"Setup#file".into()));
        assert!(titles(true).contains(&"Setup#file".into()));
        assert!(!titles(true).contains(&"Setup#folder".into()));
    }

    #[test]
    fn a_command_can_name_a_walkthrough_and_a_step() {
        let read = |value| Wish::read(&value);
        assert_eq!(read(Value::Null), Wish::default());
        assert_eq!(read(json!("a.b#c")).guide.unwrap(), "a.b#c");
        let step = read(json!({"category":"a.b#c","step":"one"}));
        assert_eq!(step.step.unwrap(), "a.b#c#one");
        let step = read(json!({"category":"a.b#c","step":"a.b#c#one"}));
        assert_eq!(step.step.unwrap(), "a.b#c#one");
        let aside = read(json!({"walkthrough":"a.b#c","options":true}));
        assert!(aside.aside && !aside.inactive && aside.guide.is_some());
        let quiet = read(json!({"walkthrough":"a.b#c","options":{"inactive":true}}));
        assert!(!quiet.aside && quiet.inactive);
    }

    #[test]
    fn a_picture_fits_the_theme() {
        let files = Files {
            dark: Some("d".into()),
            light: Some("l".into()),
            ..Default::default()
        };
        let pick = |theme| files.pick(theme).unwrap().to_str().unwrap();
        assert_eq!(
            ["dark", "light", "hc", "hcLight"].map(pick),
            ["d", "l", "d", "l"]
        );
        assert_eq!(Files::default().pick("dark"), None);
    }
}
