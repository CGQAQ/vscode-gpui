//! Callbacks that run in the window they were started in.
//!
//! GPUI has four calls that find the window when they run: it is the one that
//! drew the entity last. Several windows can draw the workbench, so that could
//! be any of them. The calls here have the same names with `here` and keep the
//! window they were given. The main window takes over if it is closed by then,
//! since a file that was being saved from it has to be finished all the same.
//! What a part of a tab tells is heard in the window that has the tab now.
use super::Workbench;
use anyhow::{Context as _, Result};
use gpui::{
    AnyWindowHandle, App, AppContext, AsyncApp, AsyncWindowContext, Context, Entity, EntityId,
    EventEmitter, Subscription, WeakEntity, Window, WindowId,
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};

thread_local! {
    /// The main window of each workbench. The workbench itself can't be asked
    /// while it is busy.
    static MAINS: RefCell<HashMap<EntityId, AnyWindowHandle>> = RefCell::default();
    /// Where the parts of tabs are, for each workbench. A tab can be in
    /// another window by now than the one in which it was made.
    static HOMES: RefCell<HashMap<EntityId, Homes>> = RefCell::default();
    /// The windows in which text editors were made. They only hear there
    /// themselves that they have the keyboard.
    static BORN: RefCell<HashMap<EntityId, AnyWindowHandle>> = RefCell::default();
    /// The windows that have drawn a frame. GPUI never gives an id again.
    static DRAWN: RefCell<HashSet<WindowId>> = RefCell::default();
}

pub(super) type Homes = HashMap<EntityId, AnyWindowHandle>;

/// Remember the window that a new workbench belongs to.
pub(super) fn settle(window: &Window, cx: &mut Context<Workbench>) {
    let id = cx.entity_id();
    MAINS.with_borrow_mut(|mains| mains.insert(id, window.window_handle()));
    cx.on_release(move |_, _| {
        MAINS.with_borrow_mut(|mains| mains.remove(&id));
        HOMES.with_borrow_mut(|homes| homes.remove(&id));
    })
    .detach();
}

/// Remember where the parts of the tabs of a workbench are now.
pub(super) fn house(workbench: EntityId, homes: Homes) {
    HOMES.with_borrow_mut(|all| all.insert(workbench, homes));
}

/// Remember the window in which an editor was made.
pub(super) fn born<T: 'static>(editor: &Entity<T>, window: &Window, cx: &mut App) {
    let id = editor.entity_id();
    BORN.with_borrow_mut(|born| born.insert(id, window.window_handle()));
    cx.observe_release(editor, move |_, _| {
        BORN.with_borrow_mut(|born| born.remove(&id));
    })
    .detach();
}

pub(super) fn is_born_in(editor: EntityId, window: &Window) -> bool {
    BORN.with_borrow(|born| born.get(&editor) == Some(&window.window_handle()))
}

/// Every window calls this while it draws. The frame is done a little later.
pub(super) fn draws(window: &Window, cx: &mut App) {
    if !has_drawn(window) {
        let id = window.window_handle().window_id();
        cx.defer(move |_| {
            DRAWN.with_borrow_mut(|drawn| drawn.insert(id));
        });
    }
}

/// Whether the window has a frame to look at. Before that, GPUI can't tell
/// what has the keyboard, and ends the app if it is asked.
pub(super) fn has_drawn(window: &Window) -> bool {
    DRAWN.with_borrow(|drawn| drawn.contains(&window.window_handle().window_id()))
}

/// The window of something that belongs to a tab.
pub(super) fn home(part: EntityId) -> Option<AnyWindowHandle> {
    HOMES.with_borrow(|all| all.values().find_map(|homes| homes.get(&part)).copied())
}

/// The main window of a workbench.
pub(super) fn main_window(workbench: EntityId) -> Option<AnyWindowHandle> {
    MAINS.with_borrow(|mains| mains.get(&workbench).copied())
}

/// The windows to try, the best one first.
fn places<W: Copy + PartialEq>(started: Option<W>, main: Option<W>) -> impl Iterator<Item = W> {
    let main = main.filter(|main| started != Some(*main));
    started.into_iter().chain(main)
}

pub(super) fn enter<T: 'static, C: AppContext, R>(
    entity: &Entity<T>,
    started: Option<AnyWindowHandle>,
    cx: &mut C,
    run: impl FnOnce(&mut T, &mut Window, &mut Context<T>) -> R,
) -> Result<R> {
    let id = entity.entity_id();
    let started = home(id).or(started);
    let mut run = Some(run);
    for window in places(started, main_window(id)) {
        let outcome = cx.update_window(window, |_, w, cx| {
            let run = run.take().expect("a callback runs once");
            entity.update(cx, |this, cx| run(this, w, cx))
        });
        if outcome.is_ok() || run.is_none() {
            return outcome;
        }
    }
    // Other entities are only drawn by one window.
    let run = run.take().filter(|_| main_window(id).is_none());
    let run = run.context("the window is closed")?;
    cx.with_window(id, |w, cx| entity.update(cx, |this, cx| run(this, w, cx)))
        .context("the entity has no window")
}

/// What a callback runs in. Only some tasks have a window of their own.
pub(crate) trait Place: AppContext {
    fn started(&self) -> Option<AnyWindowHandle> {
        None
    }
}

impl Place for App {}
impl Place for AsyncApp {}
impl<T: 'static> Place for Context<'_, T> {}

impl Place for AsyncWindowContext {
    fn started(&self) -> Option<AnyWindowHandle> {
        Some(self.window_handle())
    }
}

/// `WeakEntity::update_in` with the window of the task, or the main window.
pub(crate) trait UpdateHere<T> {
    fn update_here<C: Place, R>(
        &self,
        cx: &mut C,
        update: impl FnOnce(&mut T, &mut Window, &mut Context<T>) -> R,
    ) -> Result<R>;
}

impl<T: 'static> UpdateHere<T> for WeakEntity<T> {
    #[track_caller]
    fn update_here<C: Place, R>(
        &self,
        cx: &mut C,
        update: impl FnOnce(&mut T, &mut Window, &mut Context<T>) -> R,
    ) -> Result<R> {
        let entity = self.upgrade().context("entity released")?;
        enter(&entity, cx.started(), cx, update)
    }
}

/// `Context::defer_in`, `observe_in` and `subscribe_in` with a fixed window.
pub(crate) trait Here<T> {
    fn defer_here(
        &mut self,
        window: &Window,
        run: impl FnOnce(&mut T, &mut Window, &mut Context<T>) + 'static,
    );

    fn observe_here<V: 'static>(
        &mut self,
        observed: &Entity<V>,
        window: &Window,
        notified: impl FnMut(&mut T, Entity<V>, &mut Window, &mut Context<T>) + 'static,
    ) -> Subscription;

    fn subscribe_here<V: EventEmitter<E>, E: 'static>(
        &mut self,
        emitter: &Entity<V>,
        window: &Window,
        heard: impl FnMut(&mut T, &Entity<V>, &E, &mut Window, &mut Context<T>) + 'static,
    ) -> Subscription;
}

impl<T: 'static> Here<T> for Context<'_, T> {
    fn defer_here(
        &mut self,
        window: &Window,
        run: impl FnOnce(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) {
        let (this, window) = (self.weak_entity(), window.window_handle());
        self.defer(move |cx| {
            if let Some(this) = this.upgrade() {
                let _ = enter(&this, Some(window), cx, run);
            }
        });
    }

    fn observe_here<V: 'static>(
        &mut self,
        observed: &Entity<V>,
        window: &Window,
        mut notified: impl FnMut(&mut T, Entity<V>, &mut Window, &mut Context<T>) + 'static,
    ) -> Subscription {
        let (this, window) = (self.weak_entity(), window.window_handle());
        App::observe(self, observed, move |observed, cx| {
            if let Some(this) = this.upgrade() {
                let window = home(observed.entity_id()).unwrap_or(window);
                let _ = enter(&this, Some(window), cx, |this, w, cx| {
                    notified(this, observed, w, cx);
                });
            }
        })
    }

    fn subscribe_here<V: EventEmitter<E>, E: 'static>(
        &mut self,
        emitter: &Entity<V>,
        window: &Window,
        mut heard: impl FnMut(&mut T, &Entity<V>, &E, &mut Window, &mut Context<T>) + 'static,
    ) -> Subscription {
        let (this, window) = (self.weak_entity(), window.window_handle());
        App::subscribe(self, emitter, move |emitter, event, cx| {
            if let Some(this) = this.upgrade() {
                let window = home(emitter.entity_id()).unwrap_or(window);
                let _ = enter(&this, Some(window), cx, |this, w, cx| {
                    heard(this, &emitter, event, w, cx);
                });
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::places;

    #[test]
    fn the_main_window_takes_over_from_the_one_that_started_the_work() {
        let order = |started, main| places::<u8>(started, main).collect::<Vec<_>>();
        assert_eq!(order(Some(2), Some(1)), [2, 1]);
        assert_eq!(order(None, Some(1)), [1]);
        // Nothing is tried twice, and other entities have no main window.
        assert_eq!(order(Some(1), Some(1)), [1]);
        assert_eq!(order(Some(2), None), [2]);
    }
}
