//! New versions of the app. All windows share what is known about them. The
//! app asks GitHub only when the user or a setting wants it to, and nothing
//! that it downloads starts without a click.
use super::*;
use crate::releases::{self, Kept, Problem, Progress, Release, Source};
use gpui::{App, Global, WindowId};
use notices::model::{Act, Button, Level, Notice, Owner};
use semver::Version;
use setup::Origin;
use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering::Relaxed},
    },
    time::Instant,
};
use stored::Stored;

pub(super) mod amounts;
pub(super) mod info;
pub(super) mod notes;
#[cfg(feature = "smoke")]
pub(super) mod probe;
mod setup;
mod stored;

pub(super) const CHECK: &str = "update.checkForUpdate";
pub(super) const DOWNLOAD: &str = "update.downloadUpdate";
pub(super) const INSTALL: &str = "update.installUpdate";
pub(super) const RESTART: &str = "update.restartToUpdate";
pub(super) const NOTES: &str = "update.showCurrentReleaseNotes";
pub(super) const INFO: &str = "update.showUpdateInfo";
pub(super) const PAGE: &str = "workbench.action.download";
/// The same steps for menus and buttons, which the palette does not list.
pub(super) const CHECK_NOW: &str = "update.check";
pub(super) const DOWNLOAD_NOW: &str = "update.downloadNow";
pub(super) const INSTALL_NOW: &str = "update.install";
pub(super) const RESTART_NOW: &str = "update.restart";
pub(super) const NEW_NOTES: &str = "update.showUpdateReleaseNotes";
pub(super) const INDICATOR: &str = "workbench.actions.updateIndicator";

const MODE: &str = "update.mode";
const BACKGROUND: &str = "update.enableWindowsBackgroundUpdates";
const TITLE_BAR: &str = "update.titleBar";
pub(super) const SHOW_NOTES: &str = "update.showReleaseNotes";
const SHOW_INFO: &str = "update.showPostInstallInfo";
const REMINDER: &str = "update.showOutdatedBuildReminder";

/// The first check waits until the app has started in peace.
const START: Duration = Duration::from_secs(30);
const AGAIN: Duration = Duration::from_secs(60 * 60);
/// How often the progress of a download is drawn.
const BEAT: Duration = Duration::from_millis(500);
const DAY: u64 = 24 * 60 * 60;
/// After so many days an app is old.
const OLD: u64 = 60;
const REMIND_AGAIN: u64 = 30;

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        CHECK
            | DOWNLOAD
            | INSTALL
            | RESTART
            | NOTES
            | INFO
            | PAGE
            | CHECK_NOW
            | DOWNLOAD_NOW
            | INSTALL_NOW
            | RESTART_NOW
            | NEW_NOTES
            | INDICATOR
    )
}

/// What a workspace says about these does not count.
pub(super) fn preferences() -> impl Iterator<Item = host::Preference> {
    let row = |key: &str, title: &str, help: &str, default: Value| host::Preference {
        key: key.into(),
        title: format!("Update · {title}"),
        help: help.into(),
        kind: "boolean".into(),
        scope: "application".into(),
        default,
        ..Default::default()
    };
    let help = "When Code GPUI looks on GitHub for a new version of itself: never (none), only when you ask it to (manual), once after each start (start), or after the start and then every hour (default).";
    let mode = host::Preference {
        kind: "native".into(),
        choices: ["manual", "none", "start", "default"]
            .map(Value::from)
            .into(),
        ..row(MODE, "Mode", help, json!("manual"))
    };
    let rows = [
        (
            BACKGROUND,
            "Enable Windows Background Updates",
            "Download a new version as soon as a check has found it. While this is off, you start the download yourself. Nothing is ever installed without a click.",
            true,
        ),
        (
            TITLE_BAR,
            "Title Bar",
            "Show a button in the title bar while there is a new version, and what went wrong with an update.",
            true,
        ),
        (
            SHOW_NOTES,
            "Show Release Notes",
            "Show the release notes in an editor when the app starts for the first time after an update.",
            true,
        ),
        (
            SHOW_INFO,
            "Show Post Install Info",
            "Show a small card with what is new after an update, instead of the release notes.",
            false,
        ),
        (
            REMINDER,
            "Show Outdated Build Reminder",
            "Say so when an installed version is more than two months old, at most once a month. This does not go online.",
            true,
        ),
    ];
    let rows = rows.map(|(key, title, help, on)| row(key, title, help, json!(on)));
    [mode].into_iter().chain(rows)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Mode {
    Off,
    #[default]
    Manual,
    Start,
    Always,
}

impl Mode {
    fn read(value: &Value) -> Self {
        match value.as_str() {
            Some("none") => Self::Off,
            Some("start") => Self::Start,
            Some("default") => Self::Always,
            _ => Self::Manual,
        }
    }
}

#[derive(Clone)]
pub(super) enum State {
    /// Why there are no updates.
    Off(Why),
    /// Nothing happens, and what the last check said if somebody asked for it.
    Idle(Option<Result<(), Problem>>),
    Checking,
    Available(Release),
    Downloading {
        release: Release,
        progress: Arc<Progress>,
        since: Instant,
        /// Somebody waits for it.
        asked: bool,
    },
    /// The user has to finish it by hand.
    Downloaded(Release, Arc<Kept>),
    /// The last look at the package before it is used.
    Installing(Release),
    Ready(Release, Arc<Kept>),
    Cancelling,
    Restarting(Release, Arc<Kept>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Why {
    Chosen,
    /// By an option of this start.
    Started,
    /// By a policy.
    Organization,
    Administrator,
}

impl State {
    /// Its name for the conditions of shortcuts and menus.
    fn name(&self) -> &'static str {
        match self {
            Self::Off(_) => "disabled",
            Self::Idle(_) => "idle",
            Self::Checking => "checking for updates",
            Self::Available(_) => "available for download",
            Self::Downloading { .. } => "downloading",
            Self::Downloaded(..) => "downloaded",
            Self::Installing(_) => "updating",
            Self::Ready(..) => "ready",
            Self::Cancelling => "cancelling",
            Self::Restarting(..) => "restarting",
        }
    }

    pub fn release(&self) -> Option<&Release> {
        match self {
            Self::Off(_) | Self::Idle(_) | Self::Checking | Self::Cancelling => None,
            Self::Available(release)
            | Self::Downloading { release, .. }
            | Self::Downloaded(release, _)
            | Self::Installing(release)
            | Self::Ready(release, _)
            | Self::Restarting(release, _) => Some(release),
        }
    }

    /// The user can do something now.
    pub fn waits(&self) -> bool {
        matches!(
            self,
            Self::Available(_) | Self::Downloaded(..) | Self::Ready(..)
        )
    }

    /// The next step: its name in a menu, the command, and whether it can run.
    fn step(&self) -> Option<(&'static str, &'static str, bool)> {
        Some(match self {
            Self::Off(_) | Self::Restarting(..) => return None,
            Self::Idle(_) => ("Check for Updates...", CHECK_NOW, true),
            Self::Checking => ("Checking for Updates...", CHECK_NOW, false),
            Self::Available(_) => ("Download Update", DOWNLOAD_NOW, true),
            Self::Downloading { .. } => ("Downloading Update...", DOWNLOAD_NOW, false),
            Self::Downloaded(..) => ("Install Update...", INSTALL_NOW, true),
            Self::Installing(_) => ("Installing Update...", INSTALL_NOW, false),
            Self::Cancelling => ("Cancelling Update...", CHECK_NOW, false),
            Self::Ready(..) => ("Restart to Update", RESTART_NOW, true),
        })
    }

    /// What the button at the end of the activity bar says about it, and
    /// whether that takes a while.
    fn badge(&self) -> Option<(&'static str, bool)> {
        Some(match self {
            Self::Off(_) | Self::Idle(_) | Self::Restarting(..) => return None,
            Self::Checking => ("Checking for Code GPUI updates...", true),
            Self::Downloading { .. } => ("Downloading Code GPUI update...", true),
            Self::Installing(_) => ("Updating Code GPUI...", true),
            Self::Cancelling => ("Cancelling Code GPUI update...", true),
            _ => ("New Code GPUI update available.", false),
        })
    }
}

/// What the Help menu shows. Menus are made without a look at the app.
static STEP: AtomicU8 = AtomicU8::new(0);
const STEPS: [Option<(&str, &str, bool)>; 9] = [
    Some(("Check for Updates…", CHECK_NOW, true)),
    Some(("Checking for Updates…", CHECK_NOW, false)),
    Some(("Download Update", DOWNLOAD_NOW, true)),
    Some(("Downloading Update…", DOWNLOAD_NOW, false)),
    Some(("Install Update…", INSTALL_NOW, true)),
    Some(("Installing Update…", INSTALL_NOW, false)),
    Some(("Cancelling Update…", CHECK_NOW, false)),
    Some(("Restart to Update", RESTART_NOW, true)),
    None,
];

/// The next step for the Help menu, as `State::step` tells it.
pub(super) fn menu_step() -> Option<(&'static str, &'static str, bool)> {
    STEPS[usize::from(STEP.load(Relaxed)).min(STEPS.len() - 1)]
}

/// What all windows know.
pub(super) struct Updates {
    state: State,
    mode: Mode,
    /// Whether a version that was found is downloaded without a question.
    eager: bool,
    source: Source,
    origin: Origin,
    current: Version,
    /// The version that ran before this one, right after an update.
    before: Option<Version>,
    /// What the window that asked has to tell.
    news: Option<(WindowId, Result<(), Problem>)>,
    work: Option<Task<()>>,
    timer: Option<Task<()>>,
    /// The connection costs by volume, and whether something waits for that to
    /// end.
    metered: bool,
    waits: bool,
    #[cfg(feature = "smoke")]
    record: probe::Record,
}

impl Global for Updates {}

/// What a window shows of it.
#[derive(Default)]
pub(super) struct Shown {
    pub card: Card,
    pub info: Option<view::update_button::InfoCard>,
    pub page: Option<view::release_notes::Page>,
}

/// The card below the button in the title bar.
#[derive(Default)]
pub(super) struct Card {
    pub open: Option<Opened>,
    pub timer: Option<Task<()>>,
    pub focus: Option<FocusHandle>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Opened {
    /// It goes away with the mouse.
    Hovered,
    Kept,
}

fn state(cx: &App) -> &State {
    static NOTHING: State = State::Idle(None);
    (cx.try_global::<Updates>()).map_or(&NOTHING, |updates| &updates.state)
}

pub(super) fn state_name(cx: &App) -> &'static str {
    state(cx).name()
}

/// Whether the update that is ready is a big one.
pub(super) fn is_big(cx: &App) -> bool {
    let updates = cx.try_global::<Updates>();
    updates.is_some_and(|updates| match &updates.state {
        State::Ready(release, _) => notes::is_big(&updates.current, &release.version),
        _ => false,
    })
}

/// Whether the palette lists a command now.
pub(super) fn offers(id: &str, cx: &App) -> bool {
    let state = state(cx);
    match id {
        CHECK => matches!(state, State::Idle(_)),
        DOWNLOAD => matches!(state, State::Available(_)),
        INSTALL => matches!(state, State::Downloaded(..)),
        RESTART => matches!(state, State::Ready(..)),
        _ => matches!(id, NOTES | INFO | PAGE) || !handles(id),
    }
}

/// The entries at the end of the gear menu.
pub(super) fn menu(cx: &App) -> Vec<(String, &'static str, bool)> {
    let state = state(cx);
    let step = state.step().map(|(title, id, runs)| {
        let count = if state.waits() { " (1)" } else { "" };
        (format!("{title}{count}"), id, runs)
    });
    let notes = is_big(cx).then(|| ("Show Update Release Notes".into(), NEW_NOTES, true));
    step.into_iter().chain(notes).collect()
}

fn set(state: State, cx: &mut App) {
    let updates = cx.global_mut::<Updates>();
    updates.state = state;
    let step = updates.state.step();
    let same = |one: &Option<(&str, &str, bool)>| {
        one.map(|(_, id, runs)| (id, runs)) == step.map(|(_, id, runs)| (id, runs))
    };
    // Two of them have the same command and don't run either.
    let step = match updates.state {
        State::Cancelling => Some(6),
        _ => STEPS.iter().position(same),
    };
    let step = step.unwrap_or(STEPS.len() - 1) as u8;
    if STEP.swap(step, Relaxed) != step {
        main_menu::publish(cx);
    }
}

fn stored(cx: &App, change: impl FnOnce(&mut Stored)) -> Stored {
    let done = recent::profile(cx).and_then(|dir| stored::change(&dir, change));
    done.unwrap_or_else(|error| {
        eprintln!("The state of updates was not stored. {error:#}");
        Default::default()
    })
}

/// Whether an update has closed the app. All windows open again then.
pub(super) fn returns(cx: &App) -> bool {
    let known = recent::profile(cx).is_ok_and(|dir| stored::load(&dir).returns);
    known && stored(cx, |stored| stored.returns = false).returns
}

/// A check that nobody asked for says nothing in a window.
fn log(problem: &Problem) {
    eprintln!("There is no update. {problem}");
}

fn check(asker: Option<WindowId>, cx: &mut App) {
    let updates = cx.global::<Updates>();
    if !matches!(updates.state, State::Idle(_)) {
        return;
    }
    if asker.is_none() && updates.metered {
        cx.global_mut::<Updates>().waits = true;
        return;
    }
    let (source, current) = (updates.source.clone(), updates.current.clone());
    set(State::Checking, cx);
    let found = cx.background_spawn(async move { releases::newer(&source, &current) });
    let work = cx.spawn(async move |cx| {
        let found = found.await;
        cx.update(|cx| checked(found, asker, cx));
    });
    cx.global_mut::<Updates>().work = Some(work);
}

fn checked(found: Result<Option<Release>, Problem>, asker: Option<WindowId>, cx: &mut App) {
    let updates = cx.global::<Updates>();
    if updates.mode == Mode::Off {
        return settle(Ok(()), None, cx);
    }
    let said = match found {
        Ok(Some(release)) => {
            let goes = updates.eager && updates.origin == Origin::Setup;
            let goes = goes && release.package.is_some();
            let waits = goes && updates.metered;
            set(State::Available(release), cx);
            if waits {
                cx.global_mut::<Updates>().waits = true;
            } else if goes {
                download(asker, cx);
            }
            return;
        }
        Ok(None) => Ok(()),
        Err(problem) => {
            // Nothing is wrong without a release, so the log of an app that
            // looks by itself stays quiet.
            if problem != Problem::NoReleases {
                log(&problem);
            }
            Err(problem)
        }
    };
    settle(said, asker, cx);
}

/// Every window says whether the connection costs by volume now. What had to
/// wait goes on afterwards.
pub(super) fn connection(metered: bool, cx: &mut App) {
    let known = cx.try_global::<Updates>().map(|updates| updates.metered);
    if known.is_none_or(|known| known == metered) {
        return;
    }
    let updates = cx.global_mut::<Updates>();
    updates.metered = metered;
    if metered || !std::mem::take(&mut updates.waits) {
        return;
    }
    if !matches!(updates.mode, Mode::Start | Mode::Always) {
        return;
    }
    match updates.state {
        State::Idle(_) => check(None, cx),
        State::Available(_) if updates.eager => download(None, cx),
        _ => {}
    }
}

/// Who switched updates off in the settings.
fn chosen() -> Why {
    match policies::current().get(MODE) {
        Some(_) => Why::Organization,
        None if crate::cli::session().stays_as_it_is => Why::Started,
        None => Why::Chosen,
    }
}

/// Nothing goes on any more. Only the window that asked says so.
fn settle(said: Result<(), Problem>, asker: Option<WindowId>, cx: &mut App) {
    let updates = cx.global_mut::<Updates>();
    updates.news = asker.map(|asker| (asker, said.clone()));
    let off = updates.mode == Mode::Off;
    set(
        match off {
            true => State::Off(chosen()),
            false => State::Idle(asker.map(|_| said)),
        },
        cx,
    );
}

fn download(asker: Option<WindowId>, cx: &mut App) {
    let updates = cx.global::<Updates>();
    let State::Available(release) = &updates.state else {
        return;
    };
    let release = release.clone();
    let package = release.package.clone();
    let Some(package) = package.filter(|_| updates.origin != Origin::Loose) else {
        // The browser goes on, as with VS Code on Linux.
        open_outside(&release.page, cx);
        return set(State::Idle(None), cx);
    };
    let source = updates.source.clone();
    let folder = recent::profile(cx).map(|dir| dir.join("updates"));
    let progress = Arc::new(Progress::default());
    let state = State::Downloading {
        release: release.clone(),
        progress: progress.clone(),
        since: Instant::now(),
        asked: asker.is_some(),
    };
    set(state, cx);
    let done = cx.background_spawn(async move {
        let folder = folder.map_err(|error| Problem::Disk(format!("{error:#}")))?;
        releases::fetch(&source, &package, &folder, &progress)
    });
    let work = cx.spawn(async move |cx| {
        let beats = cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(BEAT).await;
                cx.update(|cx| {
                    // Everybody who watches draws the progress.
                    cx.global_mut::<Updates>();
                });
            }
        });
        let done = done.await;
        drop(beats);
        cx.update(|cx| downloaded(done, release, asker, cx));
    });
    cx.global_mut::<Updates>().work = Some(work);
}

fn downloaded(
    done: Result<Kept, Problem>,
    release: Release,
    asker: Option<WindowId>,
    cx: &mut App,
) {
    match done {
        // A setting stopped it when it was as good as done.
        Ok(_) | Err(Problem::Stopped) if matches!(state(cx), State::Cancelling) => {
            settle(Ok(()), None, cx);
        }
        Ok(kept) => {
            let kept = Arc::new(kept);
            let state = match cx.global::<Updates>().origin {
                Origin::Setup => State::Ready(release, kept),
                _ => State::Downloaded(release, kept),
            };
            set(state, cx);
        }
        Err(problem) => {
            log(&problem);
            settle(Err(problem), asker, cx);
        }
    }
}

/// Looks at the package once more, away from the window, and goes on with it.
fn use_package(
    release: Release,
    kept: Arc<Kept>,
    asker: WindowId,
    cx: &mut App,
    then: impl FnOnce(Release, Arc<Kept>, &mut App) + 'static,
) {
    set(State::Installing(release.clone()), cx);
    let same = kept.clone();
    let checked = cx.background_spawn(async move { same.check() });
    let work = cx.spawn(async move |cx| {
        let checked = checked.await;
        cx.update(|cx| match checked {
            Ok(()) => then(release, kept, cx),
            Err(problem) => settle(Err(problem), Some(asker), cx),
        });
    });
    cx.global_mut::<Updates>().work = Some(work);
}

/// The package is all right. Windows ends the app and runs the setup program.
fn restart(asker: WindowId, cx: &mut App) {
    let State::Ready(release, kept) = state(cx).clone() else {
        return;
    };
    use_package(release, kept, asker, cx, |release, kept, cx| {
        set(State::Restarting(release, kept), cx);
        windows::quit(cx);
    });
}

/// The last window has closed. Nothing can stop the update any more.
pub(super) fn closed(cx: &mut App) {
    let Some(updates) = cx.try_global::<Updates>() else {
        return;
    };
    let State::Restarting(_, kept) = &updates.state else {
        return;
    };
    let kept = kept.clone();
    let started = start(&kept, cx);
    stored(cx, |stored| match started {
        Ok(()) => stored.returns = true,
        // The next start has a window that can say it.
        Err(error) => stored.failed = Some(error.to_string()),
    });
}

/// A window stays open, for example because of unsaved text.
pub(super) fn stayed(cx: &mut App) {
    if let Some(updates) = cx.try_global::<Updates>()
        && let State::Restarting(release, kept) = &updates.state
    {
        let state = State::Ready(release.clone(), kept.clone());
        set(state, cx);
    }
}

fn start(kept: &Kept, _cx: &mut App) -> std::io::Result<()> {
    #[cfg(feature = "smoke")]
    if let Some(record) = probe::record(_cx) {
        record.started.push(kept.path().to_owned());
        return Ok(());
    }
    setup::start(kept)
}

/// Whether another process has the files of the app open. The setup program
/// can't replace them then.
fn others(_cx: &mut App) -> bool {
    #[cfg(feature = "smoke")]
    if probe::record(_cx).is_some() {
        return false;
    }
    setup::others().unwrap_or(0) > 0
}

fn open_outside(url: &str, cx: &mut App) {
    #[cfg(feature = "smoke")]
    if let Some(record) = probe::record(cx) {
        record.opened.push(url.to_owned());
        return;
    }
    crate::external::open(url, cx);
}

/// Checks by itself if the user wants that.
fn schedule(cx: &mut App) {
    let mode = cx.global::<Updates>().mode;
    let start = START;
    #[cfg(feature = "smoke")]
    let start = probe::record(cx).map_or(start, |_| BEAT);
    let timer = matches!(mode, Mode::Start | Mode::Always).then(|| {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(start).await;
            loop {
                cx.update(|cx| check(None, cx));
                if mode == Mode::Start {
                    return;
                }
                cx.background_executor().timer(AGAIN).await;
            }
        })
    });
    cx.global_mut::<Updates>().timer = timer;
}

fn set_mode(mode: Mode, cx: &mut App) {
    let updates = cx.global_mut::<Updates>();
    let off = State::Off(chosen());
    if updates.mode == mode {
        // Somebody else can decide the same.
        if let (State::Off(old), State::Off(new)) = (&updates.state, &off)
            && *old != Why::Administrator
            && old != new
        {
            set(off, cx);
        }
        return;
    }
    updates.mode = mode;
    let next = match (&updates.state, mode) {
        (State::Off(Why::Chosen | Why::Started | Why::Organization), Mode::Off) => None,
        (State::Off(Why::Chosen | Why::Started | Why::Organization), _) => Some(State::Idle(None)),
        (State::Downloading { progress, .. }, Mode::Off) => {
            progress.stop();
            Some(State::Cancelling)
        }
        // It ends by itself in a moment.
        (State::Checking | State::Installing(_), Mode::Off) => None,
        (State::Off(_) | State::Cancelling | State::Restarting(..), _) => None,
        (_, Mode::Off) => Some(off),
        _ => None,
    };
    if let Some(next) = next {
        set(next, cx);
    }
    schedule(cx);
}

impl Workbench {
    fn update_option(&self, key: &str, usual: bool) -> bool {
        self.settings.user[key].as_bool().unwrap_or(usual)
    }

    /// Call this once for each window. The first one starts everything.
    pub(super) fn watch_updates(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let first = !cx.has_global::<Updates>();
        if first {
            self.start_updates(cx);
        }
        cx.observe_global_in::<Updates>(w, |app, w, cx| app.updates_changed(w, cx))
            .detach();
        cx.observe_window_activation(w, |app, w, cx| {
            if w.is_window_active() {
                app.remind_of_updates(cx);
            }
        })
        .detach();
        if first {
            cx.defer_here(w, |app, w, cx| app.show_update_result(w, cx));
        }
    }

    fn start_updates(&mut self, cx: &mut Context<Self>) {
        let current = releases::current();
        let version = current.to_string();
        let before = stored(cx, |stored| {
            stored.version = Some(version);
        });
        let before = before.version.and_then(|version| version.parse().ok());
        let origin = Origin::find();
        let state = match origin == Origin::Setup && setup::is_administrator() {
            true => State::Off(Why::Administrator),
            false => State::Idle(None),
        };
        cx.set_global(Updates {
            state,
            mode: Mode::default(),
            eager: true,
            source: source(),
            origin,
            before: before.filter(|before| *before < current),
            current,
            news: None,
            work: None,
            timer: None,
            metered: false,
            waits: false,
            #[cfg(feature = "smoke")]
            record: Default::default(),
        });
        self.read_update_settings(cx);
    }

    /// Call this when the settings have changed.
    pub(super) fn read_update_settings(&mut self, cx: &mut Context<Self>) {
        if !cx.has_global::<Updates>() {
            return;
        }
        let eager = self.update_option(BACKGROUND, true);
        if cx.global::<Updates>().eager != eager {
            cx.global_mut::<Updates>().eager = eager;
        }
        connection(self.is_metered(), cx);
        let mode = match crate::cli::session().stays_as_it_is {
            true => Mode::Off,
            false => Mode::read(self.settings.personal(MODE)),
        };
        set_mode(mode, cx);
        if !self.update_option(REMINDER, true) {
            self.drop_owned(Owner::Version, cx);
        }
    }

    /// What came of the last update. Only the first window tells it.
    fn show_update_result(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let failed = recent::profile(cx).is_ok_and(|dir| stored::load(&dir).failed.is_some());
        if failed && let Some(why) = stored(cx, |stored| stored.failed = None).failed {
            let text = format!("The update could not be started. {why}");
            self.message("error", text, cx);
        }
        let updates = cx.global::<Updates>();
        let Some(before) = updates.before.clone() else {
            return;
        };
        if !notes::is_big(&before, &updates.current) {
            return;
        }
        if self.update_option(SHOW_INFO, false) {
            self.show_update_info("", w, cx);
        } else if self.update_option(SHOW_NOTES, true) {
            let current = updates.current.clone();
            self.show_changes(&current, Some(before), w, cx);
        }
    }

    fn updates_changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let own = w.window_handle().window_id();
        let updates = cx.global::<Updates>();
        if updates.news.as_ref().is_some_and(|news| news.0 == own) {
            let news = cx.global_mut::<Updates>().news.take();
            if let Some((_, said)) = news {
                self.tell_update_news(said, w, cx);
            }
        }
        if self.notices.list.owned(Owner::Version).is_some() {
            self.renew_update_reminder(cx);
        }
        cx.notify();
    }

    fn tell_update_news(
        &mut self,
        said: Result<(), Problem>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = match said {
            Ok(()) => "There are currently no updates available.".to_owned(),
            Err(Problem::NoReleases) => return Self::tell_no_release(w, cx),
            Err(problem) => {
                if self.update_option(TITLE_BAR, true) {
                    self.open_update_card(w, cx);
                } else {
                    self.message("error", problem.to_string(), cx);
                }
                return cx.notify();
            }
        };
        Self::tell_in_dialog(&text, None, w, cx);
    }

    fn tell_no_release(w: &mut Window, cx: &mut Context<Self>) {
        let detail = format!(
            "GitHub shows no public release of Code GPUI. New versions will be at {}. If the project is private, only people who are signed in and may read it see them there.",
            releases::LIST
        );
        let buttons = ["Open Releases Page", "OK"];
        let answer = w.ask(
            PromptLevel::Info,
            "No release found.",
            Some(&detail),
            &buttons,
            cx,
        );
        cx.spawn(async move |_, cx| {
            if answer.await == Ok(0) {
                cx.update(|cx| open_outside(releases::LIST, cx));
            }
        })
        .detach();
    }

    fn tell_in_dialog(text: &str, detail: Option<&str>, w: &mut Window, cx: &mut Context<Self>) {
        let answer = w.ask(PromptLevel::Info, text, detail, &["OK"], cx);
        cx.spawn(async move |_, _| {
            let _ = answer.await;
        })
        .detach();
    }

    /// The reminder has the buttons that fit now.
    fn reminder_buttons(cx: &App) -> Option<Vec<Button>> {
        let button = |label: &str, id| Button {
            label: label.into(),
            act: Act::Update(id),
        };
        let page = || button("Open Download Page", PAGE);
        Some(match state(cx) {
            State::Idle(_) => vec![button("Check for Updates", CHECK_NOW), page()],
            State::Available(_) => vec![button("Download Update", DOWNLOAD_NOW)],
            State::Downloaded(..) => vec![button("Install Update", INSTALL_NOW)],
            State::Ready(..) => vec![button("Restart to Update", RESTART_NOW)],
            State::Off(_) => vec![page()],
            _ => return None,
        })
    }

    fn renew_update_reminder(&mut self, cx: &mut Context<Self>) {
        let Some(buttons) = Self::reminder_buttons(cx) else {
            return;
        };
        let id = self.notices.list.owned(Owner::Version);
        if let Some(notice) = id.and_then(|id| self.notices.list.get_mut(id)) {
            notice.buttons = buttons;
        }
    }

    /// An installed app that has got old says so, once in a while.
    fn remind_of_updates(&mut self, cx: &mut Context<Self>) {
        let updates = cx.global::<Updates>();
        if updates.origin == Origin::Loose || !self.update_option(REMINDER, true) {
            return;
        }
        let Some(age) = setup::built().and_then(|built| built.elapsed().ok()) else {
            return;
        };
        self.remind_after(age.as_secs() / DAY, cx);
    }

    fn remind_after(&mut self, days: u64, cx: &mut Context<Self>) {
        if days < OLD {
            return;
        }
        let now = jiff::Timestamp::now().as_second();
        let recent = |stored: &Stored| {
            let passed = stored.reminded.map(|at| now - at);
            passed.is_some_and(|passed| (0..(REMIND_AGAIN * DAY) as i64).contains(&passed))
        };
        // Most of the time a look is enough, and only one window reminds.
        let known = recent::profile(cx).map(|dir| stored::load(&dir));
        if known.is_ok_and(|stored| recent(&stored))
            || recent(&stored(cx, |stored| {
                if !recent(stored) {
                    stored.reminded = Some(now);
                }
            }))
        {
            return;
        }
        let text = format!(
            "This version of {} is {} old. Update to get the latest features and fixes.",
            frame::APP,
            amounts::age(days)
        );
        let mut notice = Notice::new(Level::Info, notices::text::Text::plain(phrase(&text)))
            .with_buttons(Self::reminder_buttons(cx).unwrap_or_default());
        notice.sticky = true;
        self.replace_notice(notice, Owner::Version, cx);
    }

    pub(super) fn update_command(
        &mut self,
        id: &str,
        args: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let own = w.window_handle().window_id();
        match id {
            CHECK | CHECK_NOW => check(Some(own), cx),
            DOWNLOAD | DOWNLOAD_NOW => download(Some(own), cx),
            INSTALL | INSTALL_NOW => self.install_update(own, cx),
            RESTART | RESTART_NOW => self.restart_to_update(w, cx),
            NOTES => {
                let version = args.get(0).unwrap_or(args).as_str();
                self.show_release_notes(version, w, cx);
            }
            NEW_NOTES => {
                let version = (is_big(cx).then(|| state(cx).release()).flatten())
                    .map(|release| release.version.to_string());
                if let Some(version) = version {
                    self.show_release_notes(Some(&version), w, cx);
                }
            }
            INFO if args.get(0).unwrap_or(args).is_string() => {
                let text = args.get(0).unwrap_or(args).as_str().unwrap_or_default();
                self.show_update_info(text, w, cx);
            }
            INFO => {
                let texts = [
                    "Enter markdown to render, or JSON with markdown and buttons",
                    "Leave it empty for what is new in this version",
                ];
                let window = w.window_handle();
                let done = move |_: &mut Self, text: &str, cx: &mut Context<Self>| {
                    let text = text.to_owned();
                    let app = cx.weak_entity();
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, w, cx| {
                            app.update(cx, |app, cx| app.show_update_info(&text, w, cx))
                        });
                    });
                };
                self.ask_line(texts, None, |_| None, done, w, cx);
            }
            PAGE => open_outside(releases::PAGE, cx),
            INDICATOR => self.press_update_button(w, cx),
            _ => {}
        }
        self.updates.card.open = match id {
            INDICATOR => self.updates.card.open,
            _ => None,
        };
        cx.notify();
    }

    /// The same for an extension. The user decides whether something is
    /// installed, so these commands ask first.
    pub(super) fn call_update_command(
        &mut self,
        id: &str,
        args: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The button in the title bar can stand for one of them.
        let step = state(cx).step().filter(|_| state(cx).waits());
        let id = match step {
            Some((_, step, _)) if id == INDICATOR => step,
            _ => id,
        };
        let (question, button) = match (id, state(cx)) {
            (INSTALL | INSTALL_NOW, State::Downloaded(..)) => {
                ("Install the new version?", "Install")
            }
            (RESTART | RESTART_NOW, State::Ready(..)) => ("Restart to update?", "Restart"),
            _ => return self.update_command(id, args, w, cx),
        };
        let detail = "An extension asks for this.";
        let buttons = ["Cancel", button];
        let answer = w.ask(PromptLevel::Info, question, Some(detail), &buttons, cx);
        let id = id.to_owned();
        cx.spawn_in(w, async move |app, cx| {
            if answer.await == Ok(1) {
                let _ = app.update_here(cx, |app, w, cx| {
                    app.update_command(&id, &Value::Null, w, cx);
                });
            }
        })
        .detach();
    }

    /// What a click on the button in the title bar does.
    fn press_update_button(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let step = state(cx).step().filter(|_| state(cx).waits());
        match step {
            Some((_, id, _)) => {
                self.updates.card.open = None;
                self.update_command(id, &Value::Null, w, cx);
            }
            None => self.open_update_card(w, cx),
        }
    }

    fn install_update(&mut self, own: WindowId, cx: &mut Context<Self>) {
        let State::Downloaded(release, kept) = state(cx).clone() else {
            return;
        };
        let app = cx.weak_entity();
        use_package(release, kept, own, cx, move |release, kept, cx| {
            let done = start(&kept, cx);
            set(State::Downloaded(release, kept), cx);
            let _ = app.update(cx, |app, cx| match done {
                Ok(()) => {
                    let text = "The new version is open in Finder. Quit Code GPUI, drag the new one to the Applications folder, and start it from there.";
                    app.message("info", text, cx);
                }
                Err(error) => {
                    app.message("error", format!("The update could not be opened. {error}"), cx);
                }
            });
        });
    }

    fn restart_to_update(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !matches!(state(cx), State::Ready(..)) {
            return;
        }
        if others(cx) {
            let text = "Code GPUI is still running somewhere else.";
            let detail = "Another window waits for a command, or belongs to another data folder. Close it, and restart to update again.";
            return Self::tell_in_dialog(text, Some(detail), w, cx);
        }
        restart(w.window_handle().window_id(), cx);
    }

    /// Whether the title bar has a button for updates, and what it says.
    pub(super) fn update_button(&self, cx: &App) -> Option<UpdateButton> {
        let state = state(cx);
        let wanted = match state {
            State::Downloading { asked, .. } => *asked,
            State::Installing(_) | State::Cancelling | State::Restarting(..) => true,
            _ => state.waits(),
        };
        let quiet = self.zen_active() || self.debug.status != host::debug::Status::Idle;
        let shown = self.updates.card.open.is_some() || wanted && !quiet;
        if !shown || !self.update_option(TITLE_BAR, true) {
            return None;
        }
        let (label, share) = match state {
            State::Checking => ("Checking...", Some(None)),
            State::Downloading {
                release, progress, ..
            } => {
                let total = release.package.as_ref().map_or(0, |package| package.size);
                let done = amounts::percent(progress.done(), total);
                ("Downloading...", Some(Some(done as f32 / 100.)))
            }
            State::Installing(_) => ("Installing...", Some(None)),
            State::Cancelling => ("Cancelling...", Some(None)),
            State::Restarting(..) => ("Restarting...", Some(None)),
            _ => ("Update", None),
        };
        Some(UpdateButton {
            label,
            share,
            asks: state.waits(),
            off: matches!(state, State::Off(_)),
        })
    }

    /// What the gear says about updates, and whether that takes a while.
    pub(super) fn update_badge(&self, cx: &App) -> Option<(&'static str, bool)> {
        // With the gear in the title bar, one sign there is enough.
        if self.activity_bar().inside() && self.update_button(cx).is_some() {
            return None;
        }
        state(cx).badge()
    }

    /// Everything the card needs.
    pub(super) fn update_facts<'a>(&self, cx: &'a App) -> (&'a State, &'a Version, Mode) {
        let updates = cx.global::<Updates>();
        (&updates.state, &updates.current, updates.mode)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct UpdateButton {
    pub label: &'static str,
    /// Something is under way, and how much of it is done if that is known.
    pub share: Option<Option<f32>>,
    /// The user can do something now.
    pub asks: bool,
    pub off: bool,
}

/// A build for checks must never ask GitHub.
fn source() -> Source {
    #[cfg(feature = "smoke")]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--smoke-test")
    {
        return Source::local(9);
    }
    Source::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_state_has_a_step_for_the_menus() {
        let states = [
            State::Idle(None),
            State::Checking,
            State::Cancelling,
            State::Off(Why::Chosen),
        ];
        let titles = states.map(|state| state.step().map(|step| step.0));
        let wanted = [
            Some("Check for Updates..."),
            Some("Checking for Updates..."),
            Some("Cancelling Update..."),
            None,
        ];
        assert_eq!(titles, wanted);
        for (title, id, _) in STEPS.into_iter().flatten() {
            assert!(handles(id), "{title}");
        }
        assert_eq!(menu_step(), STEPS[0]);
    }

    #[test]
    fn nothing_goes_online_without_a_setting() {
        assert_eq!(Mode::read(&Value::Null), Mode::Manual);
        assert_eq!(Mode::read(&json!("none")), Mode::Off);
        assert_eq!(Mode::read(&json!("start")), Mode::Start);
        assert_eq!(Mode::read(&json!("default")), Mode::Always);
        assert_eq!(Mode::read(&json!("other")), Mode::Manual);
    }
}
