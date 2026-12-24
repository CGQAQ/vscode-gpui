//! What languages know about the text in another window: hovers, links and the
//! places of a name. The questions are those of the main window. Places in the
//! same file stay in the window, and all others open in the main one.
use super::*;
use crate::document::Pos;
use gpui::{EntityId, MouseButton, MouseDownEvent, MouseMoveEvent, canvas};
use gpui_kit::component::input::{HoverProvider, Rope};
use std::{cell::Cell, rc::Rc};
use window::EditorWindow;

pub(super) const LINK: &str = "editor.action.openLink";

/// How long the component waits before it asks for a hover.
const WAITED: Duration = Duration::from_millis(150);

pub(super) fn handles(id: &str) -> bool {
    id == LINK || id == hovers::keys::SHOW || goto::way(id).is_some()
}

struct Hovers {
    owner: WeakEntity<Workbench>,
    input: EntityId,
    /// The next question comes from a command and not from the mouse.
    by_key: Rc<Cell<bool>>,
}

impl HoverProvider for Hovers {
    fn hover(
        &self,
        text: &Rope,
        offset: usize,
        w: &mut Window,
        cx: &mut App,
    ) -> Task<anyhow::Result<Option<lsp_types::Hover>>> {
        let (owner, input) = (self.owner.clone(), self.input);
        let (by_key, held) = (self.by_key.take(), w.modifiers());
        let text = text.clone();
        // The editor is busy while it asks.
        cx.spawn(async move |cx| {
            if !by_key {
                let delay = owner.read_with(cx, |app, _| app.window_hover_delay(input, &held))?;
                let Some(delay) = delay else {
                    return Ok(None);
                };
                let rest = delay.saturating_sub(WAITED);
                cx.background_executor().timer(rest).await;
            }
            let at = Pos::at(&text, offset);
            let asked = owner.update(cx, |app, cx| {
                let doc = app.window_text(input, cx)?;
                let problems = app.hover_problems(doc, &text, offset);
                Some((problems, app.ask_language("hover", input, at, cx)))
            })?;
            let Some((problems, answer)) = asked else {
                return Ok(None);
            };
            let found = match answer {
                Some(answer) => answer.recv().await.ok(),
                None => None,
            };
            let hovers = found.map(|found| found.hovers).unwrap_or_default();
            Ok(hovers::plain::hover(&problems, &hovers, &text))
        })
    }
}

/// Keeps the problems out of the component's own popover. They are part of the
/// hover. Place this before the editor, whose listeners run first then.
pub(super) fn no_popover(input: &Entity<EditorState>) -> impl IntoElement + use<> {
    let input = input.clone();
    canvas(
        |_, _, _| (),
        move |_, _, w, _| {
            w.on_mouse_event(move |_: &MouseMoveEvent, phase, _, cx| {
                if phase.bubble() && input.read(cx).diagnostic_popover().is_some() {
                    input.update(cx, |state, cx| state.clear_diagnostic_popover(cx));
                }
            });
        },
    )
    .absolute()
}

impl EditorWindow {
    /// Ctrl or Cmd and a click follow a link or a name.
    pub(super) fn follow_click(
        &mut self,
        event: &MouseDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(input) = self.input.clone() else {
            return;
        };
        let held = event.modifiers;
        if event.button != MouseButton::Left || !held.secondary(cx) || held.shift {
            return;
        }
        let Some(at) = document_links::letter(input.read(cx), event.position) else {
            return;
        };
        let (id, replays) = (self.id, self.pointer.is_replaying());
        let owner = self.owner.clone();
        let opened = owner.update_here(cx, |app, main, cx| {
            let link = app.detached.get(id)?;
            let (doc, source) = (app.window_text(input.entity_id(), cx)?, &link.source);
            let (path, language) = (doc.path.as_deref(), doc.language());
            if !held.alt && !replays && app.settings.adds_with_secondary(path, language) {
                return None;
            }
            let opened = app.open_link_at(&source.clone(), at, held.alt, main, cx);
            if opened {
                crate::workbench::front::bring(main, cx);
            }
            Some(opened)
        });
        match opened.ok().flatten() {
            Some(true) => {
                w.prevent_default();
                cx.stop_propagation();
            }
            Some(false) if !held.alt => {
                // The click also moves the cursor.
                cx.defer_here(w, move |_, _, cx| {
                    input.update(cx, |state, cx| state.set_selected_range(at..at, cx));
                    let _ = owner.update(cx, |app, cx| app.go_from_window(id, at, cx));
                });
            }
            _ => {}
        }
    }

    /// Run one of the commands that ask about the cursor.
    pub(super) fn look_up(&mut self, command: &'static str, w: &mut Window, cx: &mut App) {
        let Some(input) = &self.input else {
            return;
        };
        if command == hovers::keys::SHOW {
            self.by_key.set(true);
            input.update(cx, |state, cx| state.show_hover(w, cx));
            // Nobody asks if a hover is open already.
            self.by_key.set(false);
            return;
        }
        let (id, at) = (self.id, input.read(cx).selected_range().start);
        let _ = self.owner.update_here(cx, |app, main, cx| {
            if command != LINK {
                return app.window_places(id, command, cx);
            }
            let source = app.detached.get(id).map(|link| link.source.clone());
            if source.is_some_and(|source| app.open_link_at(&source, at, false, main, cx)) {
                crate::workbench::front::bring(main, cx);
            } else {
                app.message("info", "No link at the cursor.", cx);
            }
        });
    }
}

impl State {
    /// The editors in other windows.
    pub(in crate::workbench) fn inputs(&self) -> impl Iterator<Item = &Entity<EditorState>> {
        self.links.iter().map(|link| &link.input)
    }

    /// The editor in the main window whose text this one shows.
    pub(in crate::workbench) fn source_behind(&self, input: EntityId) -> Option<EntityId> {
        let mut links = self.links.iter();
        let link = links.find(|link| link.input.entity_id() == input)?;
        Some(link.source.entity_id())
    }
}

impl Workbench {
    /// Let languages color the text of a window and answer about it.
    pub(super) fn serve_window(
        &mut self,
        view: &Entity<EditorWindow>,
        input: &Entity<EditorState>,
        cx: &mut Context<Self>,
    ) {
        self.attach_layers(input, cx);
        self.attach_definitions(input, |_, _| (), cx);
        let hovers = Hovers {
            owner: cx.weak_entity(),
            input: input.entity_id(),
            by_key: view.read(cx).by_key.clone(),
        };
        input.update(cx, |state, cx| {
            state.lsp_mut().hover_provider = Some(Rc::new(hovers));
            state.refresh(cx);
        });
    }

    /// The texts in other windows, each with its editor there.
    pub(in crate::workbench) fn window_texts(
        &self,
    ) -> impl Iterator<Item = (&Document, &Entity<EditorState>)> {
        let links = self.detached.links.iter();
        links.filter_map(|link| {
            let ix = self.editor_index(&link.source)?;
            Some((self.tabs[ix].doc()?, &link.input))
        })
    }

    /// The text of an editor in another window, unless one of both has changes
    /// that the other does not have yet.
    pub(in crate::workbench) fn window_text(&self, input: EntityId, cx: &App) -> Option<&Document> {
        let mut texts = self.window_texts();
        let (doc, input) = texts.find(|(_, editor)| editor.entity_id() == input)?;
        (input.read(cx).text() == doc.text.as_ref()).then_some(doc)
    }

    fn window_hover_delay(&self, input: EntityId, held: &gpui::Modifiers) -> Option<Duration> {
        let doc = self.text_behind(input)?;
        let options = self.settings.hovering(doc.path.as_deref(), doc.language());
        options.shows(held).then_some(options.delay)
    }

    /// The text of a window and where its cursor is.
    pub(in crate::workbench) fn window_cursor(
        &self,
        id: u64,
        cx: &App,
    ) -> Option<(&Document, Pos)> {
        let input = &self.detached.get(id)?.input;
        let doc = self.window_text(input.entity_id(), cx)?;
        let state = input.read(cx);
        Some((doc, Pos::at(state.text(), state.cursor())))
    }

    /// Go to a place of the text that a window shows.
    pub(in crate::workbench) fn reveal_in_window(
        &mut self,
        id: u64,
        at: Pos,
        cx: &mut Context<Self>,
    ) {
        let Some(link) = self.detached.get(id) else {
            return;
        };
        let (peer, input) = (link.peer, link.input.clone());
        self.show_editor(peer, id, cx);
        let Some(window) = self.detached.peer(peer).map(|peer| peer.window) else {
            return;
        };
        // The window can be the one that asks.
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, w, cx| {
                crate::workbench::front::bring(w, cx);
                input.update(cx, |state, cx| {
                    let place = lsp_types::Position::new(at.line as u32, at.character as u32);
                    state.unfold_at(place, cx);
                    let at = at.byte(state.text());
                    state.set_selected_range(at..at, cx);
                    scrolling::center(state, cx);
                });
                w.focus(&input.focus_handle(cx), cx);
            });
        });
    }

    /// Go to a place of a tab whose text is in another window.
    pub(in crate::workbench) fn reveal_moved(
        &mut self,
        ix: usize,
        at: Pos,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.link_of(ix).map(|link| link.id) {
            self.reveal_in_window(id, at, cx);
        }
    }
}
