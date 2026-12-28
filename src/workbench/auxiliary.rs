//! Other windows with editor groups of this workbench. The main window keeps
//! the side bars, the panel and what asks questions. A tab that moves takes
//! all of its state along, since it is still the same tab.
use super::*;
use crate::terminal::Wish;
use gpui::{AnyWindowHandle, App, EntityId, Subscription, WeakEntity, WindowId, px, size};
use groups::MAIN;
use placement::Placement;

mod bars;
mod commands;
mod dragging;
mod drops;
mod events;
mod large_video;
mod pages;
mod routes;
pub(super) mod webs;
mod window;
pub(super) use commands::*;
pub(super) use window::{Seen, owner};

#[derive(Default)]
pub(super) struct State {
    /// The number of the newest window. The main one has the number 0.
    last: u64,
    /// The window that was used last is at the end.
    windows: Vec<Peer>,
    /// The window with the open list or question.
    pub asked: u64,
    /// The terminals that are not in the main window, and what tells when they
    /// get the keyboard there.
    entered: BTreeMap<terminals::Id, (u64, Subscription)>,
    fields: pages::Fields,
    /// Another window was there, so that some pages can be bound to it.
    used: bool,
}

pub(super) struct Peer {
    id: u64,
    /// The system opens it a moment after its groups are there.
    handle: Option<AnyWindowHandle>,
    pub placement: Placement,
    active: bool,
    /// The height of its title bar, and the size of the editors below.
    pub top: f32,
    pub size: [f32; 2],
    title: String,
    /// The items of its status bar.
    pub bar: parts::Bar,
    /// The tab of a video that fills it.
    video: Option<String>,
}

/// What was active before another window was looked at.
#[must_use]
struct Sight {
    groups: groups::Sight,
    active: usize,
}

/// What a new window looks like.
pub(super) struct Look {
    pub placement: Placement,
    pub compact: bool,
}

impl State {
    pub(super) fn peer(&self, id: u64) -> Option<&Peer> {
        self.windows.iter().find(|peer| peer.id == id)
    }

    pub(super) fn peer_mut(&mut self, id: u64) -> Option<&mut Peer> {
        self.windows.iter_mut().find(|peer| peer.id == id)
    }

    /// The number of a window. None for the main one.
    fn number(&self, window: WindowId) -> Option<u64> {
        let handle = |peer: &&Peer| peer.handle.is_some_and(|w| w.window_id() == window);
        self.windows.iter().find(handle).map(|peer| peer.id)
    }

    pub(super) fn has(&self, w: &Window) -> bool {
        self.number(w.window_handle().window_id()).is_some()
    }

    pub(super) fn busy(&self) -> bool {
        !self.windows.is_empty()
    }

    /// Whether one of them has the keyboard.
    pub(super) fn active(&self) -> bool {
        self.windows.iter().any(|peer| peer.active)
    }

    /// The window that has the keyboard, unless it is the main one.
    pub(super) fn focused(&self) -> Option<u64> {
        let focused = self.windows.iter().find(|peer| peer.active);
        focused.map(|peer| peer.id)
    }

    /// Take a window out of the list and close it.
    fn drop_window(&mut self, id: u64, close: bool, cx: &mut App) {
        let Some(at) = self.windows.iter().position(|peer| peer.id == id) else {
            return;
        };
        let gone = self.windows.remove(at);
        if let Some(handle) = gone.handle.filter(|_| close) {
            // It may be the one that is busy with a command right now. Pages of
            // the web leave it as soon as the workbench tells of its change.
            cx.defer(move |cx| {
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, w, _| w.remove_window());
                });
            });
        }
    }

    pub(super) fn release(&mut self, cx: &mut App) {
        for id in self.windows.iter().map(|peer| peer.id).collect::<Vec<_>>() {
            self.drop_window(id, true, cx);
        }
    }
}

impl Workbench {
    /// Run something as if `window` had the focus, with the editor that is
    /// active there. Nothing can move or open meanwhile, and what it starts
    /// for later sees the real focus again.
    pub(super) fn seen_from<R>(&mut self, window: u64, run: impl FnOnce(&mut Self) -> R) -> R {
        let look = self.look_at(window);
        let outcome = run(self);
        self.look_back(look);
        outcome
    }

    fn look_at(&mut self, window: u64) -> Sight {
        let groups = self.groups.look_at(window);
        let shown = self.groups.selected(self.groups.focused());
        // The window in front keeps what it has, even before a group has it.
        let active = match groups.changed() {
            true => std::mem::replace(&mut self.active, shown.unwrap_or(NO_EDITOR)),
            false => self.active,
        };
        Sight { groups, active }
    }

    fn look_back(&mut self, sight: Sight) {
        self.groups.look_back(sight.groups);
        self.active = sight.active;
    }

    pub(super) fn is_in_use(&self, w: &Window) -> bool {
        w.is_window_active() || self.auxiliary.active()
    }

    pub(super) fn report_focus(&self, w: &Window) {
        let focused = self.is_in_use(w);
        self.send(json!({"type":"windowState","focused":focused}));
    }

    /// Whether a window shows an editor, and with it what belongs to the text.
    pub(super) fn draws(&self, editor: &Entity<EditorState>, w: &Window) -> bool {
        match bound::home(editor.entity_id()) {
            Some(home) => home == w.window_handle(),
            None => !self.auxiliary.has(w),
        }
    }

    /// Whether a window has the keyboard, or else the active editor.
    pub(super) fn leads(&self, w: &Window, cx: &Context<Self>) -> bool {
        let own = cx.active_window().filter(|active| {
            let id = active.window_id();
            self.auxiliary.number(id).is_some()
                || bound::main_window(cx.entity_id()).is_some_and(|main| main.window_id() == id)
        });
        match own {
            Some(active) => active == w.window_handle(),
            None => self.number_of(w).unwrap_or(MAIN) == self.groups.front_window(),
        }
    }

    /// Make a tab the shown one of its group. A new one gets its place in the
    /// window in front.
    pub(super) fn show_tab(&mut self, ix: usize) {
        self.groups.position_new(ix, self.tabs.len());
        self.groups.sync(self.tabs.len(), ix);
        self.groups.end_choices();
    }

    /// The number of another window than the main one.
    pub(super) fn number_of(&self, w: &Window) -> Option<u64> {
        self.auxiliary.number(w.window_handle().window_id())
    }

    /// None while the system still opens it.
    pub(super) fn handle_of(&self, window: u64, own: EntityId) -> Option<AnyWindowHandle> {
        match window {
            MAIN => bound::main_window(own),
            _ => self.auxiliary.peer(window)?.handle,
        }
    }

    /// Run something in a window as soon as nothing else runs. `raise` brings
    /// it to the front.
    fn run_in(
        &self,
        window: u64,
        raise: bool,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let owner = cx.weak_entity();
        let Some(handle) = self.handle_of(window, cx.entity_id()) else {
            return;
        };
        cx.defer(move |cx| {
            let _ = owner.update(cx, |app, cx| app.settle_windows(cx));
            let _ = handle.update(cx, |_, w, cx| {
                // A test must not take the keyboard.
                if raise && !services::smoke_test() {
                    crate::workbench::front::bring(w, cx);
                }
                let _ = owner.update(cx, |app, cx| run(app, w, cx));
            });
        });
    }

    /// Run something in the main window, which `raise` brings to the front.
    /// True if `w` is another one.
    pub(super) fn in_main(
        &self,
        raise: bool,
        w: &Window,
        cx: &mut Context<Self>,
        run: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> bool {
        let other = self.is_elsewhere(MAIN, w, cx);
        if other {
            self.run_in(MAIN, raise, cx, run);
        }
        other
    }

    /// Whether `w` is not the window with this number.
    fn is_elsewhere(&self, window: u64, w: &Window, cx: &Context<Self>) -> bool {
        match self.handle_of(window, cx.entity_id()) {
            Some(handle) => handle != w.window_handle(),
            // The system still opens it.
            None => window != MAIN,
        }
    }

    /// The keyboard belongs to the active editor, which can be in another
    /// window than `w`. True if it is.
    pub(super) fn focus_elsewhere(&self, w: &Window, cx: &mut Context<Self>) -> bool {
        let front = self.groups.front_window();
        if !self.is_elsewhere(front, w, cx) {
            return false;
        }
        // Another program keeps the keyboard, and a new window takes it once
        // it is there.
        let raise = cx.active_window().is_some();
        self.run_in(front, raise, cx, move |app, w, cx| {
            if app.groups.front_window() == front {
                app.focus_editor(w, cx);
            }
        });
        true
    }

    /// Activate an editor in the window that shows it. False if that is `w`.
    pub(super) fn activate_elsewhere(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.groups.front_window() != MAIN {
            // The box over the editors is in the main window.
            self.choose_part(ix, &mut None, w, cx);
        }
        let group = self.groups.group_of(ix).unwrap_or(self.groups.focused());
        let window = self.groups.window_of(group);
        if !self.is_elsewhere(window, w, cx) {
            return false;
        }
        // The rest can wait, but nobody may see an editor that is gone.
        self.active = ix;
        self.show_tab(ix);
        self.title(w);
        // Whoever opened it may ask the extensions about it right away.
        self.tell_active();
        cx.notify();
        let tab = self.tabs.get(ix).map(Tab::tab_id);
        let raise = cx.active_window().is_some();
        self.run_in(window, raise, cx, move |app, w, cx| {
            let now = app.tabs.get(app.active).map(Tab::tab_id);
            if now == tab && app.groups.front_window() == window {
                app.activate(app.active, w, cx);
            }
        });
        true
    }

    /// The editors of a window other than the main one, if that has the focus
    /// or is being drawn.
    pub(super) fn other_layout(&self) -> Option<panel_position::Layout> {
        let peer = self.auxiliary.peer(self.groups.front_window())?;
        Some(panel_position::Layout::whole(peer.top, peer.size))
    }

    /// A window with an empty group. The system opens it later.
    pub(super) fn add_window(&mut self, look: Look, w: &Window, cx: &mut Context<Self>) -> usize {
        self.auxiliary.last += 1;
        let id = self.auxiliary.last;
        let group = self.groups.add_window(id);
        self.groups.set_compact(id, look.compact);
        let mut options = look.placement.options(Some(w), cx);
        options.window_min_size = Some(size(px(380.), px(240.)));
        options.titlebar = Some(frame::bar::titlebar(cx));
        let raise = options.focus;
        options.focus &= !services::smoke_test();
        let [_, _, width, height] = look.placement.frame;
        self.auxiliary.windows.push(Peer {
            id,
            handle: None,
            placement: look.placement.clone(),
            active: false,
            top: 0.,
            size: [width, height],
            title: String::new(),
            bar: parts::Bar::new(cx),
            video: None,
        });
        let owner = cx.weak_entity();
        let open = gpui_kit::open_window(options, cx, move |w, cx| {
            system_drag::watch(w, cx);
            cx.new(|cx| window::Frame::new(owner, id, w, cx))
        });
        cx.spawn(async move |owner, cx| {
            let handle = open.await.map(|(handle, _)| handle);
            let taken = owner.update_here(cx, |app, w, cx| match &handle {
                Ok(handle) => app.window_opened(id, *handle, &look.placement, raise, cx),
                Err(error) => {
                    let text = format!("Could not open the window. {error:#}");
                    app.message("error", text, cx);
                    app.leave_window(id, true, w, cx);
                    true
                }
            });
            if !matches!(taken, Ok(true))
                && let Ok(handle) = handle
            {
                let _ = handle.update(cx, |_, w, _| w.remove_window());
            }
        })
        .detach();
        group
    }

    /// False if nothing waits for the window any more.
    fn window_opened(
        &mut self,
        id: u64,
        handle: AnyWindowHandle,
        wanted: &Placement,
        raise: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let on_top = wanted.on_top;
        let owner = cx.weak_entity();
        let now = handle.update(cx, |_, w, cx| {
            if on_top {
                frame::on_top::set(true, w, cx, window::follow(owner, id));
            }
            (Placement::capture(w, cx), w.is_window_active())
        });
        let (Some(peer), Ok((placement, active))) = (self.auxiliary.peer_mut(id), now) else {
            return false;
        };
        (peer.handle, peer.placement, peer.active) = (Some(handle), placement, active);
        self.settle_windows(cx);
        if raise && self.groups.front_window() == id {
            self.run_in(id, true, cx, |app, w, cx| app.activate(app.active, w, cx));
        }
        cx.notify();
        true
    }

    /// Windows without groups go, and what is in the tabs follows them.
    pub(super) fn settle_windows(&mut self, cx: &mut Context<Self>) {
        self.auxiliary.used |= self.auxiliary.busy();
        if !self.auxiliary.used {
            return;
        }
        self.groups.widen_compact();
        let empty = |peer: &&Peer| self.groups.groups_in(peer.id).is_empty();
        let empty = self.auxiliary.windows.iter().filter(empty);
        for id in empty.map(|peer| peer.id).collect::<Vec<_>>() {
            self.auxiliary.drop_window(id, true, cx);
        }
        self.settle_terminals(cx);
        self.settle_pages(cx);
    }

    /// Hear what a terminal wishes in the window that shows it by then.
    pub(super) fn hear_terminal(
        &self,
        id: terminals::Id,
        term: &Entity<Terminal>,
        cx: &mut Context<Self>,
        heard: impl Fn(&mut Self, &Wish, &mut Window, &mut Context<Self>) + 'static,
    ) -> Subscription {
        let app = cx.weak_entity();
        App::subscribe(cx, term, move |_, wish: &Wish, cx| {
            let Some(app) = app.upgrade() else {
                return;
            };
            let window = app.read(cx).window_of_terminal(id);
            let window = app.read(cx).handle_of(window, app.entity_id());
            let _ = bound::enter(&app, window, cx, |app, w, cx| heard(app, wish, w, cx));
        })
    }

    /// The window that shows a terminal.
    fn window_of_terminal(&self, id: terminals::Id) -> u64 {
        let ix = self.editor_index_for_terminal(id);
        let group = ix.and_then(|ix| self.groups.group_of(ix));
        group.map_or(MAIN, |group| self.groups.window_of(group))
    }

    fn settle_terminals(&mut self, cx: &mut Context<Self>) {
        let known = self.all_terminals();
        self.auxiliary.entered.retain(|id, _| known.contains(id));
        for id in known {
            let place = self.window_of_terminal(id);
            let before = self.auxiliary.entered.get(&id).map_or(MAIN, |(at, _)| *at);
            if place == before {
                continue;
            }
            let Some(handle) = self.handle_of(place, cx.entity_id()) else {
                continue;
            };
            // A window that is busy right now gets it the next time.
            let Some(focus) = self.enter_terminal(id, handle, cx) else {
                continue;
            };
            match place {
                MAIN => self.auxiliary.entered.remove(&id),
                _ => self.auxiliary.entered.insert(id, (place, focus)),
            };
        }
    }

    /// Close a window. The tabs that would lose something go to the main
    /// window, or `all` of them.
    pub(super) fn leave_window(
        &mut self,
        id: u64,
        all: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let front = self.groups.front_window() == id;
        self.close_list(|asked| asked == id, w, cx);
        let groups = self.groups.groups_in(id);
        let tabs = groups.flat_map(|group| self.groups.indices(group).iter());
        let tabs: Vec<_> = tabs.map(|&ix| self.tabs[ix].tab_id()).collect();
        for tab in tabs {
            let Some(ix) = self.tabs.iter().position(|other| other.tab_id() == tab) else {
                continue;
            };
            if all || self.is_busy_tab(ix, cx) {
                let home = self.groups.home();
                let slot = self.groups.indices(home).len();
                self.groups.insert_at(ix, home, slot);
            } else {
                self.discard_tab(ix, w, cx);
            }
        }
        // Empty groups can stay behind.
        for group in self.groups.groups_in(id).rev() {
            self.groups.close_empty(group);
        }
        self.auxiliary.drop_window(id, true, cx);
        let shown = self.groups.selected(self.groups.focused());
        if front {
            self.activate(shown.unwrap_or(NO_EDITOR), w, cx);
        } else {
            self.active = shown.unwrap_or(NO_EDITOR);
        }
        cx.notify();
    }

    /// Whether closing a tab loses changes or something that runs.
    fn is_busy_tab(&self, ix: usize, cx: &App) -> bool {
        match &self.tabs[ix] {
            Tab::Terminal(page) => self.editor_is_busy(page, cx),
            _ => !self.losing(&[ix]).is_empty(),
        }
    }
}

/// What workflows look at.
#[cfg(feature = "smoke")]
pub(super) struct Snapshot {
    pub window: Option<AnyWindowHandle>,
    pub compact: bool,
    pub title: String,
    /// The names of the tabs of each group.
    pub groups: Vec<Vec<String>>,
}

#[cfg(feature = "smoke")]
impl Workbench {
    /// What is open where, for the message about a step that didn't come.
    pub(super) fn open_where(&self) -> String {
        let names = |group| {
            let tabs = self.groups.indices(group).iter();
            tabs.map(|&ix| self.tab_name(ix)).collect::<Vec<_>>()
        };
        let main: Vec<_> = self.groups.groups_in(MAIN).map(names).collect();
        let others = self.auxiliary_windows().into_iter();
        let others: Vec<_> = others.map(|found| found.groups).collect();
        let active = self
            .tabs
            .get(self.active)
            .map(|_| self.tab_name(self.active));
        format!("Main window: {main:?}, others: {others:?}, active: {active:?}")
    }

    /// The windows, the oldest one first.
    pub(super) fn auxiliary_windows(&self) -> Vec<Snapshot> {
        let mut peers: Vec<_> = self.auxiliary.windows.iter().collect();
        peers.sort_by_key(|peer| peer.id);
        let names = |group| {
            let tabs = self.groups.indices(group).iter();
            tabs.map(|&ix| self.tab_name(ix)).collect()
        };
        let peers = peers.into_iter().map(|peer| Snapshot {
            window: peer.handle,
            compact: self.groups.is_compact(peer.id),
            title: peer.title.clone(),
            groups: self.groups.groups_in(peer.id).map(names).collect(),
        });
        peers.collect()
    }

    /// The newest window with a text in front, and the editor of that text.
    pub(super) fn text_window(&self) -> Option<(AnyWindowHandle, Entity<EditorState>)> {
        let mut peers: Vec<_> = self.auxiliary.windows.iter().collect();
        peers.sort_by_key(|peer| std::cmp::Reverse(peer.id));
        peers.into_iter().find_map(|peer| {
            let shown = self.groups.showing(self.groups.chosen_in(peer.id))?;
            Some((peer.handle?, self.tabs.get(shown)?.editor()?.clone()))
        })
    }

    /// What opens next opens in the main window.
    pub(super) fn turn_home(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.focus_group_at(self.groups.home(), w, cx);
    }
}
