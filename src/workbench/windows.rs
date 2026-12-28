//! The windows of this process, and the ones that open again next time.
//! Every process keeps a list of its own. A start without arguments takes over
//! the lists that no running process holds.
pub(crate) mod arrivals;
#[cfg(feature = "smoke")]
pub(super) mod probe;
mod store;
mod untitled;
pub(crate) mod wake;

use super::placement::{Mode, Placement};
use super::*;
use crate::{
    cli::{StartupEditor, wait::Reply},
    workbench::file_dialogs::{Ask, Kind},
};
use anyhow::{Context as _, Result};
use gpui::{
    AnyWindowHandle, App, Bounds, Global, TaskExt as _, WeakEntity, WindowBounds, WindowId,
    WindowOptions, div, px, rgb, size,
};
use store::{Earlier, Restore, Saved, Store};
pub(super) use untitled::SavedAs;

pub(crate) const NEW: &str = "workbench.action.newWindow";
pub(super) const CLOSE: &str = "workbench.action.closeWindow";
pub(super) const CLOSE_FOLDER: &str = "workbench.action.closeFolder";
pub(super) const CLOSE_REMOTE: &str = "workbench.action.remote.close";
pub(super) const CLOSE_OTHERS: &str = "workbench.action.closeOtherWindows";
pub(super) const RELOAD: &str = "workbench.action.reloadWindow";
pub(super) const RELOAD_PLAIN: &str = "workbench.action.reloadWindowWithExtensionsDisabled";
pub(super) const SWITCH: &str = "workbench.action.switchWindow";
pub(super) const QUICK_SWITCH: &str = "workbench.action.quickSwitchWindow";
pub(super) const QUIT: &str = "workbench.action.quit";
pub(super) const TOGGLE_QUESTION: &str = "workbench.action.toggleConfirmBeforeClose";

/// The setting for the question before a window closes.
const QUESTION: &str = "window.confirmBeforeClose";

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        NEW | CLOSE
            | CLOSE_FOLDER
            | CLOSE_REMOTE
            | CLOSE_OTHERS
            | RELOAD
            | RELOAD_PLAIN
            | SWITCH
            | QUICK_SWITCH
            | QUIT
            | TOGGLE_QUESTION
    )
}

/// Keys besides the ones in the command list.
pub(crate) fn keys(
    os: gpui::OperatingSystem,
) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mac = os == gpui::OperatingSystem::Mac;
    [
        // Ctrl+Q means something else on Windows.
        (QUIT, "cmd-q", os != gpui::OperatingSystem::Windows),
        (CLOSE, "alt-f4", !mac),
        (SWITCH, "ctrl-w", mac),
    ]
    .into_iter()
    .filter_map(|(id, keys, wanted)| wanted.then_some((id, keys)))
}

/// Changes of size arrive in bursts. Write the list once they stop.
const SETTLE: Duration = Duration::from_millis(300);

struct Open {
    handle: AnyWindowHandle,
    view: WeakEntity<Workbench>,
    saved: Saved,
    profile: profiles::Held,
}

/// The least recently used window comes first.
#[derive(Default)]
struct Windows {
    store: Option<Store>,
    earlier: Vec<Earlier>,
    /// The size and position that the first window takes over.
    last: Option<Placement>,
    open: Vec<Open>,
    /// Closed windows without a folder that still hold unsaved text.
    kept: Vec<Saved>,
    /// Windows left to close one after another.
    closing: Vec<WindowId>,
    quitting: bool,
    saving: Option<Task<()>>,
}

impl Global for Windows {}

/// What happens to a window once its editors may go.
#[derive(Clone)]
pub(super) enum Next {
    Close,
    Open {
        project: Box<workspace::Project>,
        files: Vec<StartupEditor>,
    },
    Reload {
        disable_extensions: bool,
    },
}

impl Next {
    pub(super) fn open(project: workspace::Project) -> Self {
        Self::Open {
            project: Box::new(project),
            files: vec![],
        }
    }
}

/// Which window shows a folder that was picked.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Place {
    /// As the settings say.
    Usual,
    New,
    Same,
}

pub(crate) fn window_id() -> String {
    let id = ring::rand::generate::<[u8; 8]>(&ring::rand::SystemRandom::new())
        .map(|bytes| u64::from_be_bytes(bytes.expose()))
        .unwrap_or_else(|_| u64::from(std::process::id()));
    format!("{id:016x}")
}

/// The user's settings, read before any window can load them.
pub(super) fn preferences(cx: &App) -> Value {
    recent::profile(cx)
        .and_then(|dir| crate::jsonc::read(&dir.join("settings.json"), json!({})))
        .unwrap_or_else(|_| json!({}))
}

/// Opens the windows of a start. `bare` means that nothing was asked for.
pub(crate) fn start(
    launch: Launch,
    ask: profiles::Ask,
    bare: bool,
    startup: Option<std::fs::File>,
    cx: &mut App,
) {
    let settings = preferences(cx);
    crate::unc::configure(&settings);
    // Windows for an extension that somebody works on have a list of their own.
    // Nothing of a test comes back.
    let develop = &crate::cli::session().develop;
    let list = if develop.is_on() {
        "development"
    } else {
        "windows"
    };
    let store = recent::profile(cx).and_then(|dir| Store::open(&dir.join(list)));
    let store = store.map(Some).unwrap_or_else(|error| {
        eprintln!("Open windows are not remembered. {error:#}");
        None
    });
    let mut windows = Windows::default();
    let mut restored = vec![];
    if let Some((store, earlier)) = store.filter(|_| develop.tests.is_none()) {
        windows.last = store::last(&earlier);
        if !store.shared(&earlier) {
            // An update brings back everything, as if nothing had closed.
            let how = match bare && updates::returns(cx) {
                _ if develop.is_on() => Restore::One,
                true => Restore::All,
                false => Restore::read(&settings),
            };
            restored = how.windows(bare, &earlier);
            let known: Vec<_> = restored.iter().filter_map(Saved::empty).collect();
            let lost = match develop.is_on() {
                true => Ok(vec![]),
                false => session::windows_with_drafts(&known),
            };
            match lost {
                Ok(found) => restored.extend(
                    found
                        .into_iter()
                        .filter(|(id, _)| !known.contains(id))
                        .map(|(id, at)| Saved::lost(id, at)),
                ),
                Err(error) => eprintln!("Could not look for unsaved text. {error:#}"),
            }
            windows.earlier = earlier;
        }
        windows.store = Some(store);
    }
    let full = settings["window.restoreFullscreen"] == true;
    cx.set_global(windows);
    wake::listen(cx);
    let restored: Vec<_> = restored
        .into_iter()
        .filter_map(|saved| {
            let project = saved.project()?;
            let ask = match (&ask, saved.profile) {
                (profiles::Ask::Usual, Some(id)) => profiles::Ask::Id(id),
                _ => ask.clone(),
            };
            let mut placement = saved.placement;
            if let Some(place) = &mut placement
                && place.mode == Mode::FullScreen
                && !full
            {
                place.mode = Mode::Windowed;
            }
            let launch = Launch {
                project,
                files: vec![],
                extensions: develop.paths.clone(),
                disable_extensions: launch.disable_extensions,
            };
            Some((launch, ask, placement))
        })
        .collect();
    let asked = !bare || restored.is_empty();
    if asked && crate::cli::session().forgets {
        recent::Quiet::expect(&launch.project, cx);
    }
    for (launch, ask, placement) in restored {
        show(launch, ask, placement, None, None, None, cx);
    }
    if asked {
        open(launch, ask, None, startup, cx);
    }
}

/// Opens one more window, placed as the settings say.
pub(crate) fn open(
    launch: Launch,
    ask: profiles::Ask,
    reply: Option<Reply>,
    startup: Option<std::fs::File>,
    cx: &mut App,
) {
    let settings = preferences(cx);
    crate::unc::configure(&settings);
    let placement = placement(&settings, cx);
    show(launch, ask, placement, reply, startup, None, cx);
}

/// Opens an empty window as a tab of another one.
pub(super) fn open_tab(front: AnyWindowHandle, disable_extensions: bool, cx: &mut App) {
    let open = (cx.try_global::<Windows>()).map_or(&[][..], |windows| &windows.open);
    let open = open.iter().find(|open| open.handle == front);
    // A tab is where the others are, also in full screen.
    let place = open.and_then(|open| open.saved.placement.clone());
    let place = place.map(|place| {
        let mut place = place.with_mode(Mode::Windowed);
        place.on_top = false;
        place
    });
    let launch = Launch::empty(disable_extensions);
    show(
        launch,
        Default::default(),
        place,
        None,
        None,
        Some(front),
        cx,
    );
}

/// The other windows, for what all windows of a profile share.
pub(super) fn others(
    this: gpui::EntityId,
    cx: &App,
) -> Vec<(AnyWindowHandle, WeakEntity<Workbench>)> {
    let windows = cx.try_global::<Windows>().map(|windows| &windows.open);
    (windows.into_iter().flatten())
        .filter(|open| open.view.entity_id() != this)
        .map(|open| (open.handle, open.view.clone()))
        .collect()
}

/// All windows, the one that was used last at the end.
pub(super) fn views(cx: &App) -> Vec<(AnyWindowHandle, WeakEntity<Workbench>)> {
    let windows = cx.try_global::<Windows>().map(|windows| &windows.open);
    let all = windows.into_iter().flatten();
    all.map(|open| (open.handle, open.view.clone())).collect()
}

/// Whether no other window was used after this one.
pub(super) fn is_last(this: gpui::EntityId, cx: &App) -> bool {
    let all = views(cx);
    all.last().is_none_or(|(_, view)| view.entity_id() == this)
}

/// Bring a window to the front, with these editors.
pub(super) fn give(
    handle: AnyWindowHandle,
    view: &WeakEntity<Workbench>,
    editors: Vec<StartupEditor>,
    reply: Option<Reply>,
    cx: &mut App,
) {
    let _ = handle.update(cx, |_, w, cx| {
        crate::workbench::front::bring(w, cx);
        let _ = view.update(cx, |app, cx| app.open_editors(editors, reply, w, cx));
    });
}

fn placement(settings: &Value, cx: &mut App) -> Option<Placement> {
    let windows = cx.try_global::<Windows>()?;
    let Some(current) = windows.open.last() else {
        let others = windows
            .store
            .as_ref()
            .map(Store::others)
            .unwrap_or_default();
        // The first window goes where the last one was.
        let mut place = windows
            .last
            .clone()
            .unwrap_or_else(|| Placement::centered(None, usual(), cx));
        if place.mode == Mode::FullScreen && settings["window.restoreFullscreen"] != true {
            place.mode = Mode::Windowed;
        }
        return Some(place.beside(&others));
    };
    let mut current = current.saved.placement.clone();
    if let Some(place) = &mut current {
        place.on_top = false;
    }
    let others: Vec<_> = windows
        .open
        .iter()
        .filter_map(|open| open.saved.placement.clone())
        .collect();
    let place = match settings["window.newWindowDimensions"].as_str() {
        Some("inherit") => current?,
        Some("offset") => {
            let mut place = current?;
            place.shift();
            place
        }
        Some("maximized") => current?.with_mode(Mode::Maximized),
        Some("fullscreen") => current?.with_mode(Mode::FullScreen),
        _ => Placement::centered(current.as_ref(), usual(), cx),
    };
    Some(place.beside(&others))
}

fn usual() -> gpui::Size<gpui::Pixels> {
    size(px(1260.), px(820.))
}

fn show(
    launch: Launch,
    ask: profiles::Ask,
    placement: Option<Placement>,
    reply: Option<Reply>,
    startup: Option<std::fs::File>,
    tab_of: Option<AnyWindowHandle>,
    cx: &mut App,
) {
    let on_top = placement.as_ref().is_some_and(|place| place.on_top);
    // The other tabs would leave full screen with this one.
    let joins = tab_of.is_none() && !is_first(cx) && frame::tabs::always(cx);
    let placement = placement.map(|place| match place.mode {
        Mode::FullScreen if joins => place.with_mode(Mode::Windowed),
        _ => place,
    });
    let base = match placement {
        Some(place) => place.options(None, cx),
        None => WindowOptions {
            focus: true,
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, usual(), cx))),
            tabbing_identifier: frame::tabs::group(cx),
            ..Default::default()
        },
    };
    let options = WindowOptions {
        focus: true,
        icon: frame::mark::window(),
        app_id: Some(frame::mark::ID.into()),
        window_min_size: Some(size(px(400.), px(270.))),
        titlebar: Some(frame::bar::titlebar(cx)),
        ..base
    };
    // An empty window asks before something opens from another computer.
    let (launch, ask, reply, waiting) = match launch.waits() {
        true => {
            let empty = Launch {
                project: workspace::Project::empty(window_id()),
                files: vec![],
                extensions: vec![],
                disable_extensions: launch.disable_extensions,
            };
            (empty, ask.clone(), None, Some((launch, ask, reply)))
        }
        false => (launch, ask, reply, None),
    };
    #[cfg(feature = "smoke")]
    let options = match super::developer::startup::measured() {
        true => {
            // The folder and the profile belong to the measurement.
            for folder in &launch.project.folders {
                super::trust::trust(&folder.path).expect("the profile can be written");
            }
            WindowOptions {
                focus: false,
                show: false,
                ..options
            }
        }
        false => options,
    };
    // A terminal waits for its window. That one never opens by itself again.
    let recorded = reply.as_ref().is_none_or(Reply::is_there);
    gpui_kit::open_window(options, cx, move |w, cx| {
        system_drag::watch(w, cx);
        let view = cx.new(|cx| Workbench::with_profile(launch, ask, reply, w, cx));
        if let Some((launch, ask, reply)) = waiting {
            view.update(cx, |_, cx| {
                cx.defer_here(w, |app, w, cx| app.open_waiting(launch, ask, reply, w, cx));
            });
        }
        if recorded {
            register(&view, w, cx);
        }
        if let Some(front) = tab_of {
            frame::tabs::join(front, w, cx);
        }
        if on_top {
            let view = view.downgrade();
            frame::on_top::set(true, w, cx, move |w, cx| {
                let _ = view.update(cx, |app, cx| app.sync_window(w, cx));
            });
        }
        // Publish the first recipient before another --reuse-window launch
        // may decide that it, too, should open a workbench.
        drop(startup);
        view
    })
    .detach_and_log_err(cx);
}

fn is_first(cx: &App) -> bool {
    (cx.try_global::<Windows>()).is_none_or(|windows| windows.open.is_empty())
}

fn register(view: &Entity<Workbench>, w: &mut Window, cx: &mut App) {
    if !cx.has_global::<Windows>() {
        return;
    }
    let handle = w.window_handle();
    let saved = Saved::read(view.read(cx), w, cx);
    let profile = view.read(cx).profiles.held();
    let windows = cx.global_mut::<Windows>();
    windows.open.retain(|open| open.handle != handle);
    // Other starts find this process from now on. The lists of earlier ones
    // stay until all windows are open again.
    if windows.open.is_empty()
        && windows.kept.is_empty()
        && let Some(store) = &windows.store
        && let Err(error) = store.write(std::slice::from_ref(&saved))
    {
        eprintln!("Could not remember the open windows. {error:#}");
    }
    windows.open.push(Open {
        handle,
        view: view.downgrade(),
        saved,
        profile,
    });
    save_soon(cx);
}

/// Workflows make their window themselves. This one can get questions.
#[cfg(feature = "smoke")]
pub(super) fn enter(view: &Entity<Workbench>, w: &mut Window, cx: &mut App) {
    cx.default_global::<Windows>();
    register(view, w, cx);
}

/// The profile of the window that was used last.
pub(super) fn last_profile(cx: &App) -> Option<profiles::Held> {
    let last = cx.try_global::<Windows>()?.open.last()?;
    Some(last.profile.clone())
}

pub(super) fn keep_profile(handle: AnyWindowHandle, profile: profiles::Held, cx: &mut App) {
    if cx.has_global::<Windows>()
        && let Some(open) =
            (cx.global_mut::<Windows>().open.iter_mut()).find(|open| open.handle == handle)
    {
        open.profile = profile;
    }
}

fn save_soon(cx: &mut App) {
    let task = cx.spawn(async move |cx| {
        cx.background_executor().timer(SETTLE).await;
        cx.update(save);
    });
    cx.global_mut::<Windows>().saving = Some(task);
}

fn save(cx: &mut App) {
    let Some(windows) = cx.try_global::<Windows>() else {
        return;
    };
    let list: Vec<_> = windows
        .kept
        .iter()
        .chain(windows.open.iter().map(|open| &open.saved))
        .cloned()
        .collect();
    write(&list, cx);
}

fn write(list: &[Saved], cx: &mut App) {
    let windows = cx.global_mut::<Windows>();
    windows.saving = None;
    let Some(store) = &windows.store else {
        return;
    };
    match store.write(list) {
        // The new list now holds what the earlier ones did.
        Ok(()) => windows.earlier.drain(..).for_each(Earlier::forget),
        Err(error) => eprintln!("Could not remember the open windows. {error:#}"),
    }
}

/// End the app.
///
/// Windows hands out the request to quit only once, to whoever takes the next
/// message. After long work, GPUI looks for input in the middle of its tasks,
/// and a web page takes messages while it starts. Both throw the request away.
/// So it is made again until the app has ended.
pub(crate) fn end(cx: &mut App) {
    cx.quit();
    #[cfg(windows)]
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(100))
                .await;
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

/// Call this when windows have closed.
pub(crate) fn closed(cx: &mut App) {
    if !cx.has_global::<Windows>() {
        return;
    }
    let alive: Vec<_> = cx.windows().iter().map(|open| open.window_id()).collect();
    let windows = cx.global_mut::<Windows>();
    let mut gone = vec![];
    windows.open.retain(|open| {
        let here = alive.contains(&open.handle.window_id());
        if !here {
            gone.push(open.saved.clone());
        }
        here
    });
    windows.closing.retain(|id| alive.contains(id));
    if gone.is_empty() {
        return;
    }
    cx.defer(profiles::tidy);
    let windows = cx.global_mut::<Windows>();
    let last = windows.open.is_empty();
    let shared = windows
        .store
        .as_ref()
        .is_some_and(|store| store.shared(&windows.earlier));
    if windows.quitting {
        // The list still has every window that was open.
        if last {
            windows.store = None;
            updates::closed(cx);
        }
    } else {
        for saved in gone {
            if saved.has_drafts() || (last && !shared) {
                windows.kept.push(saved);
            }
        }
        save(cx);
        if last {
            // Another start may take the list over before this process ends.
            cx.global_mut::<Windows>().store = None;
        }
    }
    cx.defer(close_next);
}

fn close_next(cx: &mut App) {
    let Some(windows) = cx.try_global::<Windows>() else {
        return;
    };
    let Some(&id) = windows.closing.first() else {
        return;
    };
    let Some((handle, view)) = windows
        .open
        .iter()
        .find(|open| open.handle.window_id() == id)
        .map(|open| (open.handle, open.view.clone()))
    else {
        cx.global_mut::<Windows>().closing.remove(0);
        return cx.defer(close_next);
    };
    let asked = handle.update(cx, |_, w, cx| {
        view.update(cx, |app, cx| app.leave(Next::Close, w, cx))
    });
    if !matches!(asked, Ok(Ok(()))) {
        stay(cx);
    }
}

/// A window stays open, and so do the ones after it.
pub(super) fn stay(cx: &mut App) {
    let Some(windows) = cx.try_global::<Windows>() else {
        return;
    };
    if windows.closing.is_empty() && !windows.quitting {
        return;
    }
    let windows = cx.global_mut::<Windows>();
    windows.closing.clear();
    windows.quitting = false;
    save(cx);
    updates::stayed(cx);
}

/// Closes all windows, one after another. Each can still ask for something.
pub(super) fn quit(cx: &mut App) {
    if !cx.has_global::<Windows>() {
        return updates::stayed(cx);
    }
    save(cx);
    let windows = cx.global_mut::<Windows>();
    windows.quitting = true;
    let open = windows.open.iter().rev();
    windows.closing = open.map(|open| open.handle.window_id()).collect();
    cx.defer(close_next);
}

/// Whether the process ends with this window.
pub(super) fn ends(w: &Window, cx: &App) -> bool {
    cx.try_global::<Windows>().is_some_and(|windows| {
        windows.quitting
            || windows
                .open
                .iter()
                .all(|open| open.handle == w.window_handle())
    })
}

/// Pick a window for a choice made with these keys held.
pub(super) fn place(keys: gpui::Modifiers, cx: &App) -> Place {
    if keys.secondary(cx) {
        Place::New
    } else if keys.alt {
        Place::Same
    } else {
        Place::Usual
    }
}

/// Folders of extensions come as their addresses.
fn folders(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let paths = paths.into_iter();
    let folder = |path: &PathBuf| crate::remote::provided::folder(path.to_str()?);
    paths.map(|path| folder(&path).unwrap_or(path)).collect()
}

impl Workbench {
    /// Keep the list up to date with this window.
    pub(super) fn sync_window(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let handle = w.window_handle();
        let Some(windows) = cx.try_global::<Windows>() else {
            return;
        };
        let Some(ix) = windows.open.iter().position(|open| open.handle == handle) else {
            return;
        };
        let front = w.is_window_active() && ix + 1 != windows.open.len();
        let saved = Saved::read(self, w, cx);
        if !front && windows.open[ix].saved == saved {
            return;
        }
        let windows = cx.global_mut::<Windows>();
        windows.open[ix].saved = saved;
        if front {
            let open = windows.open.remove(ix);
            windows.open.push(open);
        }
        if !windows.quitting {
            save_soon(cx);
        }
    }

    pub(super) fn watch_placement(&self, w: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_bounds(w, |app, w, cx| app.sync_window(w, cx))
            .detach();
        cx.observe_window_activation(w, |app, w, cx| {
            app.sync_window(w, cx);
            // All windows share the colors, but their profiles can differ.
            if w.is_window_active() && app.picker.is_none() {
                app.refresh_color_themes(None, cx);
            }
        })
        .detach();
    }

    pub(super) fn windows_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        match id {
            NEW => {
                let launch = Launch::empty(self.disable_extensions);
                cx.defer(move |cx| open(launch, Default::default(), None, None, cx));
            }
            CLOSE => self.leave(Next::Close, w, cx),
            CLOSE_FOLDER => {
                if self.workspace.project.is_empty() && self.workspace.project.file.is_none() {
                    return self.message("info", "This window has no folder open.", cx);
                }
                self.leave(Next::open(self.without_folder()), w, cx);
            }
            CLOSE_REMOTE => {
                if self.authority().is_none() && !self.is_virtual() {
                    let text = "This window isn't connected to another computer.";
                    return self.message("info", text, cx);
                }
                let next = workspace::Project::empty(window_id());
                self.leave(Next::open(next), w, cx);
            }
            RELOAD | RELOAD_PLAIN => self.leave(
                Next::Reload {
                    disable_extensions: id == RELOAD_PLAIN,
                },
                w,
                cx,
            ),
            SWITCH | QUICK_SWITCH => self.choose_window(w, cx),
            TOGGLE_QUESTION => {
                let value = match preferences(cx)[QUESTION].as_str() {
                    None | Some("never") => "keyboardOnly",
                    Some(_) => "never",
                };
                self.set_preference(false, QUESTION, json!(value), cx);
            }
            QUIT | CLOSE_OTHERS => {
                let quit = id == QUIT;
                let own = w.window_handle().window_id();
                if !cx.has_global::<Windows>() {
                    if quit {
                        self.leave(Next::Close, w, cx);
                    }
                    return;
                }
                let sure = quit && self.asks_before_closing(w, cx);
                let go = move |cx: &mut App| {
                    if quit {
                        save(cx);
                    }
                    let windows = cx.global_mut::<Windows>();
                    windows.quitting = quit;
                    windows.closing = windows
                        .open
                        .iter()
                        .rev()
                        .map(|open| open.handle.window_id())
                        .filter(|&id| quit || id != own)
                        .collect();
                    close_next(cx);
                };
                if !sure {
                    return cx.defer(go);
                }
                let answer = ask_to_close(true, w, cx);
                cx.spawn(async move |_, cx| {
                    if answer.await {
                        cx.update(go);
                    }
                })
                .detach();
            }
            _ => {}
        }
    }

    fn asks_before_closing(&self, w: &Window, cx: &App) -> bool {
        match preferences(cx)[QUESTION].as_str() {
            Some("always") => true,
            Some("keyboardOnly") => w.modifiers().modified(),
            _ => false,
        }
    }

    /// Call this when an editor has closed.
    pub(super) fn close_when_empty(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.is_empty()
            || !self.workspace.project.is_empty()
            || self.cli_wait.is_some()
            || !cx.has_global::<Windows>()
        {
            return;
        }
        let user = self.user_files().and_then(|files| files.load());
        if user.unwrap_or_default()["window.closeWhenEmpty"] != true {
            return;
        }
        // The same command may open another editor in its place.
        cx.defer_here(w, |app, w, cx| {
            if app.tabs.is_empty() {
                app.leave(Next::Close, w, cx);
            }
        });
    }

    /// Whether to ask before the window closes. Quitting has asked already.
    pub(super) fn confirms(&self, next: &Next, w: &Window, cx: &App) -> bool {
        let quitting = cx
            .try_global::<Windows>()
            .is_some_and(|windows| windows.quitting || !windows.closing.is_empty());
        matches!(next, Next::Close) && !quitting && self.asks_before_closing(w, cx)
    }

    /// Close the window, or show something else in it, once no work is lost.
    pub(super) fn leave(&mut self, next: Next, w: &mut Window, cx: &mut Context<Self>) {
        let Some(question) = self.debug_exit_question() else {
            return self.leave_programs(next, w, cx);
        };
        let buttons = ["Stop Debugging", "Cancel"];
        let answer = w.ask(PromptLevel::Warning, question, None, &buttons, cx);
        cx.spawn_in(w, async move |this, cx| {
            let goes = answer.await == Ok(0);
            let _ = this.update_here(cx, |app, w, cx| {
                if goes {
                    app.leave_programs(next, w, cx);
                } else {
                    stay(cx);
                }
            });
        })
        .detach();
    }

    fn leave_programs(&mut self, next: Next, w: &mut Window, cx: &mut Context<Self>) {
        if self.confirms(&next, w, cx) {
            let answer = ask_to_close(ends(w, cx), w, cx);
            cx.spawn_in(w, async move |this, cx| {
                if answer.await {
                    let _ = this.update_here(cx, |app, w, cx| app.leave_workspace(next, w, cx));
                }
            })
            .detach();
            return;
        }
        self.leave_workspace(next, w, cx);
    }

    /// Only unsaved text can still keep the window.
    pub(super) fn leave_now(&mut self, next: Next, w: &mut Window, cx: &mut Context<Self>) {
        if self.ready_to_leave(&next, w, cx) {
            self.go(next, w, cx);
        }
    }

    /// Whether the next session can take unsaved text, and whether it does so
    /// without a question.
    pub(super) fn keeps_drafts(&self, next: &Next, w: &Window, cx: &App) -> (bool, bool) {
        let mode = &preferences(cx)["files.hotExit"];
        let folder = !self.workspace.project.is_empty() || self.workspace.project.file.is_some();
        // Nothing leads back to a window without a folder, except the list.
        let listed = cx.try_global::<Windows>().is_some_and(|windows| {
            windows.store.is_some()
                && windows
                    .open
                    .iter()
                    .any(|open| open.handle == w.window_handle())
        });
        match next {
            _ if *mode == "off" => (false, false),
            _ if self.saved_as.is_none() && self.leaves_untitled(next, w, cx) => (false, false),
            Next::Reload { .. } => (true, true),
            _ if folder && *mode == "onExitAndWindowClose" => (true, true),
            Next::Close => (folder || listed, listed && ends(w, cx)),
            Next::Open { .. } => (folder, false),
        }
    }

    /// The unsaved text of this window is not wanted any more.
    pub(super) fn forget_drafts(&mut self, w: &Window, cx: &mut App) {
        if let Some(open) = cx
            .has_global::<Windows>()
            .then(|| cx.global_mut::<Windows>())
            .and_then(|windows| {
                windows
                    .open
                    .iter_mut()
                    .find(|open| open.handle == w.window_handle())
            })
        {
            open.saved.discard_drafts();
        }
    }

    /// The editors are safe. Do not come back from here.
    pub(super) fn go(&mut self, next: Next, w: &mut Window, cx: &mut Context<Self>) {
        let untitled = self
            .leaves_untitled(&next, w, cx)
            .then(|| self.workspace.project.clone());
        self.hand_over(cx);
        if let Some(project) = untitled {
            self.discard_untitled(&project, cx);
        }
        self.send_shells(&next, w, cx);
        let mut ask = profiles::Ask::Usual;
        let (project, files, disable_extensions) = match next {
            Next::Close => return w.remove_window(),
            Next::Open { project, files } => (*project, files, self.disable_extensions),
            Next::Reload { disable_extensions } => {
                ask = profiles::Ask::Id(self.profiles.id().into());
                (self.workspace.project.clone(), vec![], disable_extensions)
            }
        };
        let launch = Launch {
            project,
            files,
            extensions: std::mem::take(&mut self.extension_paths),
            disable_extensions,
        };
        self.start_over(launch, ask, None, w, cx);
    }

    /// Show something else in this window.
    pub(super) fn start_over(
        &mut self,
        launch: Launch,
        ask: profiles::Ask,
        reply: Option<Reply>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let profile = self.profiles.held();
        // Release the session and the extension host before the next
        // workbench asks for them.
        self.session = None;
        self.host = None;
        self.host_task = None;
        w.replace_root(cx, |w, cx| {
            let blank = cx.new(|_| Blank);
            gpui_kit::base::Root::new(blank, w, cx)
        });
        w.spawn(cx, async move |cx| {
            let _ = cx.update(|w, cx| {
                // A terminal waits for its window, which never opens again.
                let recorded = reply.as_ref().is_none_or(Reply::is_there);
                let view = cx.new(|cx| Workbench::with_profile(launch, ask, reply, w, cx));
                if recorded {
                    register(&view, w, cx);
                }
                super::terminals::sessions::forget_moving(w, cx);
                // A temporary profile must not go away in between.
                drop(profile);
                w.replace_root(cx, |w, cx| gpui_kit::base::Root::new(view, w, cx));
            });
        })
        .detach();
    }

    pub(super) fn open_project(
        &mut self,
        project: Result<workspace::Project>,
        place: Place,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_with(project, vec![], place, w, cx);
    }

    pub(super) fn open_with(
        &mut self,
        project: Result<workspace::Project>,
        files: Vec<PathBuf>,
        place: Place,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editors = files.into_iter().map(Into::into).collect();
        self.open_for(project, editors, None, place, w, cx);
    }

    /// Open a project with some editors. Somebody can wait for those.
    pub(super) fn open_for(
        &mut self,
        project: Result<workspace::Project>,
        editors: Vec<StartupEditor>,
        reply: Option<Reply>,
        place: Place,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let project = match project {
            Ok(project) => project,
            Err(error) => return self.message("error", format!("{error:#}"), cx),
        };
        let folders = project.folders.iter().map(|folder| &*folder.path);
        let files = editors.iter().map(StartupEditor::path);
        let own = project.file.iter().map(PathBuf::as_path);
        let mut paths = own.chain(folders).chain(files);
        if let Some((path, host)) =
            paths.find_map(|path| Some((path.to_owned(), crate::unc::refused(path)?)))
        {
            return self.ask_about_host(&path, host, w, cx, move |app, w, cx| {
                app.open_for(Ok(project), editors, reply, place, w, cx);
            });
        }
        if let Some(open) = cx.try_global::<Windows>().and_then(|windows| {
            windows.open.iter().find(|open| {
                open.view
                    .upgrade()
                    .is_some_and(|view| view.entity_id() != cx.entity_id())
                    && open.saved.shows(&project)
            })
        }) {
            let (handle, view) = (open.handle, open.view.clone());
            cx.defer(move |cx| give(handle, &view, editors, reply, cx));
            return;
        }
        let new = match place {
            Place::New => true,
            Place::Same => false,
            Place::Usual => preferences(cx)["window.openFoldersInNewWindow"] == "on",
        };
        // A terminal waits for this window to close.
        if new || self.cli_wait.is_some() || !cx.has_global::<Windows>() {
            let launch = Launch {
                project,
                files: editors,
                extensions: vec![],
                disable_extensions: self.disable_extensions,
            };
            cx.defer(move |cx| open(launch, Default::default(), reply, None, cx));
        } else {
            // The shells of this window go, and with them whoever waits.
            let project = Box::new(project);
            self.keep_guide(&project, cx);
            let files = editors;
            self.leave(Next::Open { project, files }, w, cx);
        }
    }

    /// Open these editors here. Somebody can wait for them.
    pub(super) fn open_editors(
        &mut self,
        editors: Vec<StartupEditor>,
        reply: Option<Reply>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (known, strange) = self.known_startup(editors, reply.is_some());
        if reply.is_some() {
            self.wait_for(&known, reply);
        }
        for editor in known {
            self.open_startup(editor, w, cx);
            self.keep_preview(self.active, cx);
        }
        if !strange.is_empty() {
            self.let_in_startup(strange, w, cx);
        }
    }

    /// Another window without a folder, with only these files.
    pub(super) fn open_in_empty_window(&mut self, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        let launch = Launch {
            project: (files.first())
                .and_then(|file| crate::remote::authority(file))
                .and_then(|authority| workspace::Project::empty_at(window_id(), authority))
                .unwrap_or_else(|| workspace::Project::empty(window_id())),
            files: files.into_iter().map(Into::into).collect(),
            extensions: vec![],
            disable_extensions: self.disable_extensions,
        };
        cx.defer(move |cx| open(launch, Default::default(), None, None, cx));
    }

    pub(super) fn window_request(
        &mut self,
        request: host::WindowRequest,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let place = match request.place.as_deref() {
            Some("new") => Place::New,
            Some("same") => Place::Same,
            _ => Place::Usual,
        };
        if let Some(authority) = request.authority.filter(|_| request.op == "new") {
            let project = workspace::Project::empty_at(window_id(), &authority);
            let project =
                project.with_context(|| format!("Invalid name of a computer: {authority}"));
            return self.open_with(project, vec![], place, w, cx);
        }
        match (request.op.as_str(), request.paths) {
            ("new", _) if place == Place::Same => {
                self.leave(Next::open(workspace::Project::empty(window_id())), w, cx)
            }
            ("new", _) => self.windows_command(NEW, w, cx),
            ("pick", _) => self.pick_folders(place, w, cx),
            ("open", paths) => {
                let project = workspace::Project::open(folders(paths));
                self.open_with(project, request.files, place, w, cx)
            }
            ("remove", paths) => match paths.first() {
                Some(path) => {
                    let path = &self.workspace.schemes.own(path);
                    let mut folders = self.workspace.project.folders.iter();
                    let folder = folders.find(|folder| recent::same_path(&folder.path, path));
                    if let Some(path) = folder.map(|folder| folder.path.clone()) {
                        self.change_folders(Some(&path), vec![], w, cx);
                    }
                }
                None => self.project_command(projects::commands::REMOVE_ROOT, w, cx),
            },
            ("forget", paths) => self.forget_recent(&folders(paths), cx),
            ("add", paths) if self.workspace.project.window.is_some() => {
                match workspace::Project::open(folders(paths)) {
                    Ok(project) => self.move_to(project, w, cx),
                    Err(error) => self.message("error", format!("{error:#}"), cx),
                }
            }
            _ => self.log("The extension asked for an unknown window action.".into()),
        }
    }

    /// The same window without its folder. It stays on the same computer.
    fn without_folder(&self) -> workspace::Project {
        let place = self.authority();
        let there = place.and_then(|place| workspace::Project::empty_at(window_id(), place));
        there.unwrap_or_else(|| workspace::Project::empty(window_id()))
    }

    /// Open a file of another computer, in a window that is connected to it.
    pub(super) fn open_there(
        &mut self,
        path: &Path,
        place: Place,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let there = crate::remote::authority(path).unwrap_or_default();
        let is_here = (self.authority()).is_some_and(|here| here.eq_ignore_ascii_case(there));
        let is_provided = crate::remote::provided::key(path).is_some();
        let is_here = is_here || (is_provided && self.has_way_to(path));
        if is_here && place != Place::New {
            self.open_file(path, None, w, cx);
            return;
        }
        let project = workspace::Project::empty_at(window_id(), there);
        let project = project.with_context(|| format!("Invalid name of a computer: {there}"));
        let place = match place {
            Place::Usual => Place::New,
            place => place,
        };
        self.open_with(project, vec![path.to_owned()], place, w, cx);
    }

    pub(super) fn pick_folders(&mut self, place: Place, w: &mut Window, cx: &mut Context<Self>) {
        let ask = Ask {
            many: true,
            ..Ask::new(Kind::Folder, self.folder_folder())
                .title("Open Folder")
                .there()
        };
        let pick = self.ask_paths(ask, w, cx);
        cx.spawn_in(w, async move |this, cx| {
            let Some(paths) = pick.await else {
                return;
            };
            let _ = this.update_here(cx, |app, w, cx| {
                app.open_project(workspace::Project::open(paths), place, w, cx);
            });
        })
        .detach();
    }

    fn choose_window(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let own = w.window_handle();
        let mut items: Vec<_> = cx
            .try_global::<Windows>()
            .into_iter()
            .flat_map(|windows| windows.open.iter().rev())
            .map(|open| WindowItem {
                handle: open.handle,
                view: open.view.clone(),
                current: open.handle == own,
            })
            .collect();
        // The window before this one is the likely choice.
        if items.len() > 1 && items[0].current {
            items.rotate_left(1);
        }
        self.pick(Picker::Windows(items), w, cx);
    }

    pub(super) fn window_choice(&self, item: &WindowItem, cx: &App) -> String {
        if item.current {
            return self.window_name();
        }
        item.view
            .upgrade()
            .map(|view| view.read(cx).window_name())
            .unwrap_or_default()
    }

    pub(super) fn window_name(&self) -> String {
        let name = self.workspace.project.name();
        let tab = self
            .tabs
            .get(self.active)
            .map(|_| self.tab_name(self.active));
        match (tab, name.is_empty()) {
            (Some(tab), false) => format!("{tab} - {name}"),
            (Some(tab), true) => tab,
            (None, false) => name,
            (None, true) => "Empty Window".into(),
        }
    }
}

pub(super) struct WindowItem {
    pub handle: AnyWindowHandle,
    view: WeakEntity<Workbench>,
    pub current: bool,
}

fn ask_to_close(exit: bool, w: &mut Window, cx: &mut App) -> impl Future<Output = bool> + use<> {
    let (question, button) = if exit {
        ("Are you sure you want to exit?", "Exit")
    } else {
        ("Are you sure you want to close the window?", "Close Window")
    };
    let answer = w.ask(PromptLevel::Info, question, None, &[button, "Cancel"], cx);
    async move { answer.await == Ok(0) }
}

/// Shown for one frame between two workbenches.
struct Blank;
impl Render for Blank {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(rgb(theme::palette(cx).editor))
    }
}

impl Launch {
    pub(crate) fn empty(disable_extensions: bool) -> Self {
        Self {
            project: workspace::Project::empty(window_id()),
            files: vec![],
            extensions: vec![],
            disable_extensions,
        }
    }
}
