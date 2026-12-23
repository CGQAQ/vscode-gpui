//! A detached editor is another input surface, never a second Workbench.
//! The original Document, editor history, extension host and recovery store
//! stay in the first window. GPUI focus and IME handlers are window-local.
use super::*;
use gpui::{AnyWindowHandle, App, Bounds, Subscription, WindowBounds, WindowOptions, px, size};
use linked::Position;
use std::rc::Rc;

mod placement;
#[cfg(feature = "smoke")]
pub(super) mod probe;
mod window;
use super::placement::Placement;

pub(super) const MOVE: &str = "workbench.action.moveEditorToNewWindow";
pub(super) const FOCUS: &str = "codeGPUI.action.focusDetachedEditor";
pub(super) const RETURN: &str = "codeGPUI.action.returnEditorToMainWindow";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, MOVE | FOCUS | RETURN)
}

#[derive(Default)]
pub(super) struct State {
    next: u64,
    opening: Option<u64>,
    live: Option<Link>,
    pub(super) restoring: Option<(String, Placement)>,
}

impl State {
    /// The editor in the main window that shows the same text.
    #[cfg(feature = "smoke")]
    pub(super) fn window(&self) -> Option<(AnyWindowHandle, Entity<EditorState>)> {
        let link = self.live.as_ref()?;
        Some((link.window, link.input.clone()))
    }

    /// The editor in the separate window.
    #[cfg(feature = "smoke")]
    pub(super) fn live_window(&self) -> Option<AnyWindowHandle> {
        self.live.as_ref().map(|link| link.window)
    }

    pub(super) fn live_input(&self) -> Option<&Entity<EditorState>> {
        self.live.as_ref().map(|link| &link.input)
    }

    pub(super) fn source_of(&self, input: &Entity<EditorState>) -> Option<&Entity<EditorState>> {
        let link = self.live.as_ref()?;
        (link.input == *input).then_some(&link.source)
    }
}

struct Link {
    id: u64,
    revision: u64,
    // promote_linked swaps editor entities between panes. The writable
    // model remains the same, but only the moved view owns the placeholder.
    view_id: u64,
    source: Entity<EditorState>,
    input: Entity<EditorState>,
    window: AnyWindowHandle,
    active: bool,
    placement: Placement,
    // Last text known to be identical on both sides. Only one side may
    // advance independently. Never overwrite a pending IME or editor edit.
    shared: SharedString,
    _changes: Subscription,
    _composition: Subscription,
    _source_composition: Subscription,
}

impl Link {
    fn matches(&self, tab: &Tab) -> bool {
        match tab {
            Tab::Doc(doc) => doc.view_id == self.view_id && doc.editor == self.source,
            Tab::Linked(view) => view.view_id == self.view_id && view.owner == self.source,
            _ => false,
        }
    }

    fn slot(&self, app: &Workbench) -> Option<usize> {
        app.tabs.iter().position(|tab| self.matches(tab))
    }
}

impl State {
    pub(super) fn busy(&self) -> bool {
        self.opening.is_some() || self.live.is_some() || self.restoring.is_some()
    }

    pub(super) fn active(&self) -> bool {
        self.live.as_ref().is_some_and(|link| link.active)
    }

    fn get(&self, id: u64) -> Option<&Link> {
        self.live.as_ref().filter(|link| link.id == id)
    }

    pub(super) fn release(&mut self, cx: &mut App) {
        self.opening = None;
        self.restoring = None;
        if let Some(link) = self.live.take() {
            // The peer may currently be handling the Close/Return action.
            cx.defer(move |cx| {
                let _ = link.window.update(cx, |_, w, _| w.remove_window());
            });
        }
    }
}

#[derive(Debug, PartialEq)]
enum Sync {
    Wait,
    Equal,
    ToOwner,
    ToWindow,
    Conflict,
}

fn reconcile(shared: &str, owner: &str, input: &str, composing: bool) -> Sync {
    if composing {
        Sync::Wait
    } else if owner == input {
        Sync::Equal
    } else if owner == shared {
        Sync::ToOwner
    } else if input == shared {
        Sync::ToWindow
    } else {
        Sync::Conflict
    }
}

impl Workbench {
    pub(super) fn detachable_file(&self, ix: usize) -> bool {
        self.model_index(ix).is_some_and(|model| {
            matches!(&self.tabs[model], Tab::Doc(d) if d.path.is_some() && !d.preloaded
                && self.merge_for(d).is_none())
        })
    }

    pub(super) fn detaching_tab(&self, ix: usize) -> bool {
        self.detached.restoring.as_ref().map_or_else(
            || (self.detached.opening.is_some() && ix == self.active) || self.detached_tab(ix),
            |(id, _)| self.tabs.get(ix).is_some_and(|t| t.tab_id() == *id),
        )
    }

    pub(super) fn detached_tab(&self, ix: usize) -> bool {
        self.detached
            .live
            .as_ref()
            .is_some_and(|link| self.tabs.get(ix).is_some_and(|tab| link.matches(tab)))
    }

    // Gate even low-level and already-prepared saves. GPUI may have mutated
    // a text rope before its Change subscriber gets the chance to run.
    pub(super) fn detached_unsynced(&self, ix: usize, cx: &App) -> bool {
        let Some(link) = self.detached.live.as_ref() else {
            return false;
        };
        // Any sibling can initiate a save, even after focus moved the
        // writable entity out of the detached pane.
        let Some(doc) = self
            .model_index(ix)
            .and_then(|i| self.tabs[i].doc())
            .filter(|doc| doc.editor == link.source)
        else {
            return false;
        };
        let source = link.source.read(cx);
        let input = link.input.read(cx);
        link.revision != self.folder_changes.revision
            || source.is_composing()
            || input.is_composing()
            || doc.text != link.shared
            || source.text() != link.shared.as_ref()
            || input.text() != link.shared.as_ref()
    }

    pub(super) fn window_editor(
        &mut self,
        id: &str,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id == RETURN {
            self.finish_detached(true, w, cx);
            return;
        }
        if id == MOVE && self.detached.live.is_some() && !self.detached_tab(ix) {
            self.message(
                "info",
                "Return the current detached editor before moving another view.",
                cx,
            );
            return;
        }
        if let Some(link) = &self.detached.live {
            let input = link.input.clone();
            let _ = link.window.update(cx, |_, w, cx| {
                w.activate_window();
                w.focus(&input.focus_handle(cx), cx);
            });
            return;
        }
        if id != MOVE || self.detached.busy() {
            return;
        }
        self.open_detached_window(ix, None, w, cx);
    }

    fn open_detached_window(
        &mut self,
        ix: usize,
        restore: Option<Placement>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.detachable_file(ix) {
            self.message(
                "info",
                "Select a local text file to move into a new window.",
                cx,
            );
            return;
        }
        let ix = if self.active != ix && restore.is_none() {
            self.activate(ix, w, cx);
            self.active
        } else {
            ix
        };
        let revision = self.folder_changes.revision;
        let Some(model) = self.model_index(ix) else {
            return;
        };
        if !self.can_detach(model, cx) {
            self.message(
                "info",
                "Finish editing or saving before moving this file.",
                cx,
            );
            return;
        }

        let source = self.tabs[model].doc().unwrap().editor.clone();
        let view_id = match &self.tabs[ix] {
            Tab::Doc(doc) => doc.view_id,
            Tab::Linked(view) => view.view_id,
            _ => return,
        };
        let restored = restore.is_some();
        self.detached.next += 1;
        let id = self.detached.next;
        self.detached.opening = Some(id);
        let mut options = restore
            .as_ref()
            .map(|saved| saved.options(Some(w), cx))
            .unwrap_or_else(|| WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(880.), px(620.)),
                    cx,
                ))),
                ..Default::default()
            });
        options.window_min_size = Some(size(px(380.), px(240.)));
        let take_focus = options.focus;
        let owner = cx.weak_entity();
        let open = gpui_kit::open_window(options, cx, move |w, cx| {
            cx.new(|cx| window::EditorWindow::new(owner, id, w, cx))
        });
        cx.spawn(async move |owner, cx| {
            let outcome = open.await;
            let attached = owner.update_in(cx, |app, w, cx| {
                if app.detached.opening != Some(id) {
                    return false;
                }
                app.detached.opening = None;
                app.detached.restoring = None;
                let Ok((handle, view)) = &outcome else {
                    app.message("error", "Could not open the editor window.", cx);
                    return false;
                };
                // Resolve the original editor by lifetime, never by path or
                // tab slot, and capture the latest text after window creation.
                let Some(model) = app.editor_index(&source).filter(|&model| {
                    revision == app.folder_changes.revision && app.can_detach(model, cx)
                }) else {
                    return false;
                };
                let Some(ix) = app.tabs.iter().position(|tab| match tab {
                    Tab::Doc(doc) => doc.view_id == view_id && doc.editor == source,
                    Tab::Linked(view) => view.view_id == view_id && view.owner == source,
                    _ => false,
                }) else {
                    return false;
                };
                if !restored && app.active != ix {
                    return false;
                }
                let doc = app.tabs[model].doc().unwrap();
                let shared = doc.text.clone();
                let pos = Position::capture(app.tabs[ix].editor().unwrap().read(cx));
                let Ok((input, placement, active)) = handle.update(cx, |_, child, cx| {
                    let input = view.update(cx, |view, cx| view.attach(doc, app, pos, child, cx));
                    if take_focus {
                        child.activate_window();
                    }
                    (
                        input,
                        Placement::capture(child, cx),
                        child.is_window_active(),
                    )
                }) else {
                    return false;
                };
                let typing = completions::Typing::attach(&input, cx);
                let before = document::Before::editor;
                let last = Rc::new(std::cell::RefCell::new(before(input.read(cx))));
                let old = last.clone();
                let typed = typing.clone();
                let changes =
                    cx.subscribe_in(&input, w, move |app, input, event: &InputEvent, w, cx| {
                        match event {
                            InputEvent::Change => {
                                app.replayed(input, cx);
                                app.take_line_break(input);
                                let new = before(input.read(cx));
                                let text = new.text.clone();
                                let old = old.replace(new);
                                if let Some((_, ch)) = typing.take() {
                                    app.after_typing(input, &old, &text, ch, w, cx);
                                }
                                app.pull_input(id, w, cx);
                            }
                            InputEvent::Blur => {
                                app.window_auto_save(id, saving::Reason::Blur, w, cx)
                            }
                            _ => {}
                        }
                    });
                // Unmarking or cancelling an IME can finish without an
                // additional text change. No string allocation on cursor blink.
                let mut composing = false;
                let mut selections = input.read(cx).selections();
                let composition = cx.observe_in(&input, w, move |app, input, w, cx| {
                    let current = input.read(cx).is_composing();
                    if std::mem::replace(&mut composing, current) && !current {
                        app.pull_input(id, w, cx);
                    }
                    if !current && selections != input.read(cx).selections() {
                        selections = input.read(cx).selections();
                        // A typed character still needs the state before it.
                        if !typed.pending() {
                            last.replace(before(input.read(cx)));
                        }
                        app.sync_detached_selection(id, cx);
                    }
                });
                // The owner can now be composing in a regular split while
                // the detached input changes. Resume on either IME ending.
                let mut source_composing = false;
                let source_composition = cx.observe_in(&source, w, move |app, editor, w, cx| {
                    let current = editor.read(cx).is_composing();
                    if std::mem::replace(&mut source_composing, current) && !current {
                        app.pull_input(id, w, cx);
                    }
                });
                app.detached.live = Some(Link {
                    id,
                    revision,
                    view_id,
                    window: *handle,
                    placement,
                    source,
                    input,
                    shared,
                    active,
                    _changes: changes,
                    _composition: composition,
                    _source_composition: source_composition,
                });
                app.sync_diagnostics(cx);
                app.send(json!({"type":"windowState","focused":w.is_window_active() || active}));
                app.keep_preview(ix, cx);
                if app.active == ix {
                    app.cancel_inline(false, cx);
                    app.cancel_completion(cx);
                    app.dismiss_signature(cx);
                    app.focus_editor(w, cx);
                }
                app.sync_tabs();
                cx.notify();
                true
            });
            if !matches!(attached, Ok(true))
                && let Ok((handle, _)) = outcome
            {
                let _ = handle.update(cx, |_, w, _| w.remove_window());
            }
        })
        .detach();
    }

    fn can_detach(&self, ix: usize, cx: &App) -> bool {
        self.detachable_file(ix)
            && !self.changing_files()
            && !self.folder_changes.pending
            && self.tabs[ix].doc().is_some_and(|doc| {
                let state = doc.editor.read(cx);
                doc.snippet.is_none() && !state.is_composing() && state.text() == doc.text.as_ref()
            })
    }

    fn window_auto_save(
        &mut self,
        id: u64,
        reason: saving::Reason,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(link) = self.detached.get(id)
            && let Some(ix) = self.editor_index(&link.source)
            && !self.detached_unsynced(ix, cx)
        {
            self.auto_save(ix, reason, w, cx);
        }
    }

    fn sync_detached_selection(&self, id: u64, cx: &mut Context<Self>) {
        let Some(link) = self.detached.get(id) else {
            return;
        };
        let Some(slot) = link.slot(self) else { return };
        let editor = self.tabs[slot].editor().unwrap();
        let selections = link.input.read(cx).selections();
        if editor.read(cx).selections() != selections && !self.detached_unsynced(slot, cx) {
            editor.update(cx, |s, cx| s.set_selections(selections, cx));
        }
    }

    fn pull_input(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) -> Option<usize> {
        let link = self.detached.get(id)?;
        if link.input.read(cx).is_composing() || link.source.read(cx).is_composing() {
            return None;
        }
        let source = link.source.clone();
        let input = link.input.clone();
        let shared = link.shared.clone();
        let text = input.read(cx).value();
        let Some((ix, slot)) =
            self.editor_index(&source)
                .zip(link.slot(self))
                .filter(|&(ix, _)| {
                    link.revision == self.folder_changes.revision
                        && matches!(self.tabs[ix], Tab::Doc(_))
                })
        else {
            self.recover_input(text, shared, w, cx);
            return None;
        };

        // An extension edit may already be in the owner editor while its
        // notification is still queued. Flush that edit before comparing.
        if source.read(cx).text() != self.tabs[ix].doc().unwrap().text.as_ref() {
            self.changed(ix, w, cx);
        }
        let current = self.tabs[ix].doc().unwrap().text.clone();
        match reconcile(&shared, &current, &text, false) {
            Sync::Wait => return None,
            Sync::ToWindow => {
                cx.notify();
                return Some(ix);
            }
            Sync::Conflict => {
                self.recover_input(text, shared, w, cx);
                return None;
            }
            Sync::ToOwner => {
                let edits = document::Tracked::between(&current, &text);
                // Always edit the sole writable model and undo history. When
                // another pane owns it, move that pane's cursors through the
                // splice instead of replacing them with the child's cursors.
                let position = if ix == slot {
                    Position::capture(input.read(cx))
                } else {
                    let mut pos = Position::capture(source.read(cx));
                    pos.follow(&edits);
                    pos
                };
                let ranges = source.read(cx).selections();
                let keep = tracked::Keep::Offset;
                self.edit_text(&source, &edits, &text, ranges, keep, w, cx);
                source.update(cx, |editor, cx| position.restore(editor, cx));
                if source.read(cx).text() != text.as_ref() {
                    self.changed(ix, w, cx);
                    self.recover_input(text, shared, w, cx);
                    return None;
                }
            }
            Sync::Equal => {}
        }
        if current != text {
            self.changed(ix, w, cx);
        }
        self.detached.live.as_mut()?.shared = self.tabs[ix].doc()?.text.clone();
        if ix != slot {
            self.sync_detached_selection(id, cx);
        }
        self.note_activity(cx);
        Some(ix)
    }

    fn recover_input(
        &mut self,
        text: SharedString,
        shared: SharedString,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.detached.release(cx);
        if text != shared {
            self.new_file(w, cx);
            let editor = self.tabs[self.active].editor().unwrap().clone();
            editor.update(cx, |state, cx| state.replace_all(text, w, cx));
            self.changed(self.active, w, cx);
            self.message("warn", "The file changed in both windows. The detached edits are in a new untitled editor.", cx);
        }
        cx.notify();
    }

    // Both native close buttons, Cmd+W, Return, and owner shutdown converge
    // here before the regular dirty prompt or recovery snapshot is taken.
    pub(super) fn finish_detached(
        &mut self,
        focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.reattach(focus, true, w, cx)
    }

    fn reattach(
        &mut self,
        focus: bool,
        close_peer: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.detached.opening = None;
        self.detached.restoring = None;
        let Some(link) = &self.detached.live else {
            return true;
        };
        let id = link.id;
        let Some(ix) = self.pull_input(id, w, cx) else {
            if self.detached.live.is_some() {
                self.message(
                    "info",
                    "Finish composing text before closing the editor window.",
                    cx,
                );
            }
            return false;
        };
        let link = self.detached.get(id).unwrap();
        let slot = link.slot(self).unwrap();
        let current = &self.tabs[ix].doc().unwrap().text;
        let mut pos = Position::capture(link.input.read(cx));
        if *current != link.shared {
            pos.follow(&self.tabs[ix].doc().unwrap().latest_edits(&link.shared));
        }
        self.tabs[slot]
            .editor()
            .unwrap()
            .update(cx, |editor, cx| pos.restore(editor, cx));
        if close_peer {
            self.detached.release(cx);
        } else {
            // A child-initiated close already has a native window removal
            // in flight. Never reenter its window from that callback.
            self.detached.live = None;
        }
        if focus {
            w.activate_window();
            self.activate(slot, w, cx);
        } else if self.active == slot {
            self.focus_editor(w, cx);
        }
        self.send(json!({"type":"windowState","focused":w.is_window_active()}));
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_one_side_may_advance_independently() {
        assert_eq!(reconcile("one", "one", "one", false), Sync::Equal);
        assert_eq!(reconcile("one", "two", "two", false), Sync::Equal);
        assert_eq!(reconcile("one", "one", "two", false), Sync::ToOwner);
        assert_eq!(reconcile("one", "two", "one", false), Sync::ToWindow);
        assert_eq!(reconcile("one", "two", "六", false), Sync::Conflict);
        assert_eq!(reconcile("one", "two", "", false), Sync::Conflict);
    }

    #[test]
    fn composition_always_precedes_text_reconciliation() {
        for text in ["draft", "draft 你", ""] {
            for owner in ["draft", "external"] {
                assert_eq!(reconcile("draft", owner, text, true), Sync::Wait);
            }
        }
    }

    #[test]
    fn owner_edits_use_minimal_valid_unicode_splices() {
        for (old, new) in [
            ("😀x", "😁x"),
            ("before 🙂 after", "before 🌸 after"),
            ("", "draft"),
            ("abc", ""),
            ("abc", "aa\nbc"),
        ] {
            assert!(document::Tracked::between(old, new).fits(old, new));
        }
    }
}
