//! Pages that go to another window: text, pictures, media, settings,
//! shortcuts, profiles, extensions and tools. What they tell is heard in the
//! window that shows them, their text fields get a cursor there, and media is
//! read again.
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

    /// Text is saved when its editor loses the keyboard, also in a window in
    /// which the editor was not made.
    fn editor(mut self, editor: &Entity<EditorState>, cx: &App) -> Self {
        let (weak, focus) = (editor.downgrade(), editor.focus_handle(cx));
        let id = editor.entity_id();
        let bind = move |w: &mut Window, cx: &mut App| {
            if bound::is_born_in(id, w) {
                return Subscription::new(|| {});
            }
            let editor = weak.clone();
            let begin = move |w: &mut Window, cx: &mut App| {
                let _ = editor.update(cx, |state, cx| {
                    state.focus(w, cx);
                    cx.emit(InputEvent::Focus);
                });
            };
            if focus.is_focused(w) {
                begin(w, cx);
            }
            let inside = w.on_focus_in(&focus, cx, begin);
            let outside = w.on_focus_out(&focus, cx, move |_, _, cx| {
                let _ = weak.update(cx, |_, cx| cx.emit(InputEvent::Blur));
            });
            Subscription::join(inside, outside)
        };
        self.bound.push((id, Box::new(bind)));
        self.with(editor)
    }

    fn editors<'a>(
        self,
        editors: impl IntoIterator<Item = &'a Entity<EditorState>>,
        cx: &App,
    ) -> Self {
        let editors = editors.into_iter();
        editors.fold(self, |parts, editor| parts.editor(editor, cx))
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

impl Workbench {
    fn parts(&self, ix: usize, app: WeakEntity<Self>, cx: &App) -> Parts {
        let parts = Parts::default();
        match &self.tabs[ix] {
            Tab::Doc(doc) => match self.merge_for(doc) {
                Some(merge) => parts.editors(merge.editors(), cx),
                None => {
                    let other = self.half(ix).map(|half| half.other.editor());
                    parts.editor(&doc.editor, cx).editors(other, cx)
                }
            },
            Tab::Linked(view) => {
                let other = self.half(ix).map(|half| half.other.editor());
                parts.editor(&view.editor, cx).editors(other, cx)
            }
            Tab::Virtual(doc) => parts.editor(&doc.editor, cx),
            Tab::Unopened(_) => parts,
            Tab::Notebook(book) | Tab::Twin(book) => {
                let parts = parts.editors(book.texts().map(|doc| &doc.editor), cx);
                book.find_fields().fold(parts, |parts, field| {
                    parts.field(field, InputState::focus, cx)
                })
            }
            Tab::Image(page) => match &page.shown {
                Shown::Picture(viewer, _) => parts.with(viewer),
                Shown::Player(player) => parts.player(player),
            },
            Tab::Images(pair) => {
                let sides = pair.sides.read(cx);
                let viewers = sides.viewers().into_iter().flatten();
                let parts = viewers.fold(parts.with(&pair.sides), Parts::with);
                sides
                    .players()
                    .into_iter()
                    .flatten()
                    .fold(parts, Parts::player)
            }
            Tab::Carousel(page) => {
                let carousel = page.carousel.read(cx);
                let parts = parts.with(&page.carousel).with(carousel.stage());
                carousel.player().into_iter().fold(parts, Parts::player)
            }
            Tab::Settings(page) => {
                let parts = parts.field(&page.filter, InputState::focus, cx);
                let parts = parts.field(&page.input, InputState::focus, cx);
                parts.field(&page.lines, TextareaState::focus, cx)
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
            Tab::Browser(page) => {
                let fields = page.device_fields().into_iter().flatten();
                let fields = fields.chain(page.finder_field().cloned());
                fields
                    .chain([page.address.clone()])
                    .fold(parts, |parts, field| {
                        parts.field(&field, InputState::focus, cx)
                    })
            }
            Tab::Web(_) | Tab::Custom(_) => {
                let find = self.tabs[ix].pane().and_then(|pane| pane.find.as_ref());
                match find {
                    Some(find) => parts.field(&find.query, InputState::focus, cx),
                    None => parts,
                }
            }
            Tab::Search(page) => {
                let search = &page.search;
                let parts = parts.editor(&page.doc.editor, cx);
                [
                    &search.query,
                    &search.replacement,
                    &search.include,
                    &search.exclude,
                ]
                .into_iter()
                .fold(parts, |parts, field| {
                    parts.field(field, InputState::focus, cx)
                })
            }
            // The editor of a comparison is a tab of its own.
            Tab::Terminal(_) | Tab::Diff(..) | Tab::Changes(_) => parts,
            Tab::Tool(_) => parts,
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

    /// What is drawn over or between the lines of a text goes with it.
    fn widgets(&self, cx: &App) -> Vec<(u64, Parts)> {
        let field = |parts: Parts, field| parts.field(field, TextareaState::focus, cx);
        let of_tab = |id: Option<&String>| {
            let ix = self.tabs.iter().position(|tab| Some(&tab.tab_id()) == id);
            ix.map_or(MAIN, |ix| self.window_of_tab(ix))
        };
        // Comments are written in the active editor.
        let comments = self.comments.forms.values();
        let comments = comments.fold(Parts::default(), field);
        let mut all = vec![(self.groups.front_window(), comments)];
        for (group, finder) in self.find_widgets() {
            let finder = finder.read(cx);
            let fields = [&finder.query, &finder.replacement].into_iter();
            let parts = fields.fold(Parts::default(), field);
            all.push((self.groups.window_of(group), parts));
        }
        if let Some(widget) = &self.debug.widget {
            let mut tabs = self.tabs.iter();
            let tab = tabs.find(|tab| tab.editor() == Some(&widget.editor));
            let window = of_tab(tab.map(Tab::tab_id).as_ref());
            all.push((window, field(Parts::default(), &widget.input)));
        }
        if let Some(open) = &self.action_list.open {
            let mut tabs = self.tabs.iter();
            let tab = tabs.find(|tab| tab.editor() == Some(&open.editor));
            let window = of_tab(tab.map(Tab::tab_id).as_ref());
            let query = Parts::default().field(&open.query, InputState::focus, cx);
            all.push((window, query));
        }
        if let Some(peek) = &self.peek {
            let preview = peek.preview.as_ref().map(|preview| &preview.editor);
            let parts = Parts::default().editors(preview, cx);
            all.push((of_tab(Some(&peek.tab)), parts));
        }
        if let Some(quick) = &self.quick_diff {
            let parts = Parts::default().editor(&quick.body.editor, cx);
            all.push((of_tab(Some(&quick.tab)), parts));
        }
        all
    }

    /// Bring what belongs to the pages into the windows that show them now.
    pub(super) fn settle_pages(&mut self, cx: &mut Context<Self>) {
        self.settle_webs(cx);
        // The field of a list or question is in the window that shows it.
        let query = Parts::default().field(&self.query, InputState::focus, cx);
        let mut places = vec![(self.auxiliary.asked, query)];
        places.extend(self.widgets(cx));
        places.extend((0..self.tabs.len()).map(|ix| {
            let parts = self.parts(ix, cx.weak_entity(), cx);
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
                let _ = window.update(cx, |_, w, cx| {
                    player.update(cx, |player, cx| player.enter(w, cx));
                });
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
