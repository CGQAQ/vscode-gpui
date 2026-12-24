//! Pages that go to another window: pictures, media, settings, shortcuts,
//! profiles, extensions and tools. What they tell is heard in the window that
//! shows them, their text fields get a cursor there, and media is read again.
use super::*;
use gpui::Focusable;
use gpui_kit::component::input::{InputState, TextareaState};
use media::{Shown, player::Player};
use std::collections::HashMap;

/// Tells something of a page what the keyboard does in a window.
type Bind = Box<dyn FnOnce(&mut Window, &mut App) -> Subscription>;

/// The parts of a tab that belong to a window.
#[derive(Default)]
struct Parts {
    /// Everything that sends events.
    all: Vec<EntityId>,
    /// What wants to know about the keyboard.
    bound: Vec<(EntityId, Bind)>,
    players: Vec<Entity<Player>>,
}

impl Parts {
    fn with<T: 'static>(mut self, part: &Entity<T>) -> Self {
        self.all.push(part.entity_id());
        self
    }

    /// A text field only shows its cursor when it learns that it has the
    /// keyboard, and it only asks the window in which it was made.
    fn field<T: Focusable>(
        mut self,
        field: &Entity<T>,
        begin: fn(&T, &mut Window, &mut Context<T>),
        cx: &App,
    ) -> Self {
        let (weak, focus) = (field.downgrade(), field.focus_handle(cx));
        let bind = move |w: &mut Window, cx: &mut App| {
            let begin = move |w: &mut Window, cx: &mut App| {
                let _ = weak.update(cx, |field, cx| begin(field, w, cx));
            };
            if focus.is_focused(w) {
                begin(w, cx);
            }
            w.on_focus_in(&focus, cx, begin)
        };
        self.bound.push((field.entity_id(), Box::new(bind)));
        self.with(field)
    }

    /// Keys that are recorded for a shortcut are over when the focus goes.
    fn recorder(
        mut self,
        page: &menus::shortcuts::Page,
        app: WeakEntity<Workbench>,
        cx: &App,
    ) -> Self {
        let (list, field) = (page.focus.clone(), page.query.focus_handle(cx));
        let id = app.entity_id();
        let bind = move |w: &mut Window, cx: &mut App| {
            let owner = app.clone();
            let list = w.on_focus_out(&list, cx, move |_, _, cx| {
                let _ = owner.update(cx, |app, cx| app.leave_shortcut_list(cx));
            });
            let field = w.on_focus_out(&field, cx, move |_, w, cx| {
                let _ = app.update(cx, |app, cx| app.stop_listening(w, cx));
            });
            Subscription::join(list, field)
        };
        self.bound.push((id, Box::new(bind)));
        self
    }

    fn player(mut self, player: &Entity<Player>) -> Self {
        self.players.push(player.clone());
        self.with(player)
    }
}

/// Where the fields are, and what tells when they get the keyboard there.
pub(super) type Fields = HashMap<EntityId, (u64, Subscription)>;

/// Whether a page can be in any window.
pub(super) fn roams(tab: &Tab) -> bool {
    matches!(
        tab,
        Tab::Image(_)
            | Tab::Images(_)
            | Tab::Carousel(_)
            | Tab::Settings(_)
            | Tab::Shortcuts(_)
            | Tab::Profiles(_)
            | Tab::Extension(_)
            | Tab::Tool(_)
    )
}

impl Workbench {
    fn parts(&self, tab: &Tab, app: WeakEntity<Self>, cx: &App) -> Parts {
        let parts = Parts::default();
        match tab {
            Tab::Image(page) => match &page.shown {
                Shown::Picture(viewer, _) => parts.with(viewer),
                Shown::Player(player) => parts.player(player),
            },
            Tab::Images(pair) => {
                let sides = pair.sides.read(cx).shown();
                sides.fold(parts.with(&pair.sides), Parts::with)
            }
            Tab::Carousel(page) => {
                let carousel = page.carousel.read(cx);
                let parts = parts.with(&page.carousel).with(carousel.stage());
                carousel.player().into_iter().fold(parts, Parts::player)
            }
            Tab::Settings(page) => {
                let parts = parts.field(&page.filter, InputState::focus, cx);
                parts.field(&page.input, InputState::focus, cx)
            }
            Tab::Shortcuts(page) => {
                let parts = parts.field(&page.query, InputState::focus, cx);
                parts.recorder(page, app, cx)
            }
            Tab::Profiles(page) => parts.field(&page.name, InputState::focus, cx),
            Tab::Extension(page) => match &page.find {
                Some(find) => parts.field(&find.query, InputState::focus, cx),
                None => parts,
            },
            Tab::Tool(page) if page.kind == developer::tool::Kind::Report => {
                match &self.developer.report {
                    Some(form) => {
                        let parts = parts.field(&form.title, InputState::focus, cx);
                        parts.field(&form.words, TextareaState::focus, cx)
                    }
                    None => parts,
                }
            }
            _ => parts,
        }
    }

    /// The window that shows a tab.
    pub(in crate::workbench) fn window_of_tab(&self, ix: usize) -> u64 {
        let group = self.groups.group_of(ix);
        group.map_or(MAIN, |group| self.groups.window_of(group))
    }

    /// The tabs in the same window. An overlay hides nothing in another one.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(in crate::workbench) fn tabs_near(
        &self,
        w: &Window,
    ) -> impl Iterator<Item = (usize, &Tab)> {
        let here = self.number_of(w).unwrap_or(MAIN);
        let tabs = self.tabs.iter().enumerate();
        tabs.filter(move |&(ix, _)| self.window_of_tab(ix) == here)
    }

    /// Bring what belongs to the pages into the windows that show them now.
    pub(super) fn settle_pages(&mut self, cx: &mut Context<Self>) {
        // The field of a list or question is in the window that shows it.
        let query = Parts::default().field(&self.query, InputState::focus, cx);
        let mut places = vec![(self.auxiliary.asked, query)];
        let tabs = self.tabs.iter().enumerate();
        places.extend(tabs.filter(|(_, tab)| roams(tab)).map(|(ix, tab)| {
            let parts = self.parts(tab, cx.weak_entity(), cx);
            (self.window_of_tab(ix), parts)
        }));

        let mut homes = bound::Homes::new();
        let mut fields = Fields::new();
        for (place, parts) in places {
            let Some(window) = self.handle_of(place, cx.entity_id()) else {
                continue;
            };
            homes.extend(parts.all.into_iter().map(|part| (part, window)));
            for player in parts.players {
                player.update(cx, |player, cx| player.enter(window.window_id(), cx));
            }
            for (id, bind) in parts.bound {
                let known = self.auxiliary.fields.remove(&id);
                let known = known.filter(|(at, _)| *at == place).or_else(|| {
                    // A window that is busy right now gets it the next time.
                    let bound = window.update(cx, |_, w, cx| bind(w, cx));
                    Some((place, bound.ok()?))
                });
                fields.extend(known.map(|known| (id, known)));
            }
        }
        self.auxiliary.fields = fields;
        bound::house(cx.entity_id(), homes);
    }
}
