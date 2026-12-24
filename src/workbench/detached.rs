//! A detached editor is another input surface, never a second Workbench.
//! The original Document, editor history, extension host and recovery store
//! stay in the first window. GPUI focus and IME handlers are window-local.
//!
//! A window shows one or more editors. An editor that was moved keeps its tab
//! in the main window, which says where it is. A copy has no tab.
use super::*;
use gpui::{AnyWindowHandle, App, Subscription, WeakEntity, px, size};
use linked::Position;

mod commands;
mod dragging;
mod lookups;
mod opening;
mod placement;
#[cfg(feature = "smoke")]
pub(super) mod probe;
pub(super) mod shell;
mod window;
use super::placement::Placement;
pub(super) use commands::*;
pub(super) use dragging::{DRAG_OPENS, opens_window};
pub(super) use placement::{Part, Saved};
use shell::Shell;

#[derive(Default)]
pub(super) struct State {
    next: u64,
    opening: Vec<opening::Order>,
    /// The window that was used last is at the end.
    windows: Vec<Peer>,
    links: Vec<Link>,
    pub(super) restoring: Vec<Saved>,
}

/// A window with editors.
struct Peer {
    id: u64,
    window: AnyWindowHandle,
    active: bool,
    placement: Placement,
    compact: bool,
    /// Whether it stays without editors.
    empty: bool,
    shown: Option<u64>,
}

struct Link {
    id: u64,
    peer: u64,
    revision: u64,
    // promote_linked swaps editor entities between panes. The writable
    // model remains the same, but only the moved view owns the placeholder.
    // A copy has none.
    view_id: Option<u64>,
    source: Entity<EditorState>,
    input: Entity<EditorState>,
    view: Entity<window::EditorWindow>,
    // Last text known to be identical on both sides. Only one side may
    // advance independently. Never overwrite a pending IME or editor edit.
    shared: SharedString,
    _changes: [Subscription; 2],
    _composition: Subscription,
    _source_composition: Subscription,
}

pub(super) fn view_id(tab: &Tab) -> Option<u64> {
    match tab {
        Tab::Doc(doc) => Some(doc.view_id),
        Tab::Linked(view) => Some(view.view_id),
        _ => None,
    }
}

impl Link {
    fn matches(&self, tab: &Tab) -> bool {
        self.view_id.is_some()
            && self.view_id == view_id(tab)
            && match tab {
                Tab::Doc(doc) => doc.editor == self.source,
                Tab::Linked(view) => view.owner == self.source,
                _ => false,
            }
    }

    fn slot(&self, app: &Workbench) -> Option<usize> {
        app.tabs.iter().position(|tab| self.matches(tab))
    }

    fn unsynced(&self, app: &Workbench, doc: &Document, cx: &App) -> bool {
        let source = self.source.read(cx);
        let input = self.input.read(cx);
        self.revision != app.folder_changes.revision
            || source.is_composing()
            || input.is_composing()
            || doc.text != self.shared
            || source.text() != self.shared.as_ref()
            || input.text() != self.shared.as_ref()
    }
}

impl State {
    pub(super) fn busy(&self) -> bool {
        !self.opening.is_empty() || !self.windows.is_empty() || !self.restoring.is_empty()
    }

    pub(super) fn active(&self) -> bool {
        self.focused().is_some()
    }

    pub(super) fn placements(&self) -> impl Iterator<Item = &Placement> {
        self.windows.iter().map(|peer| &peer.placement)
    }

    /// The window that has the keyboard.
    pub(super) fn focused(&self) -> Option<u64> {
        let peer = self.windows.iter().find(|peer| peer.active)?;
        Some(peer.id)
    }

    fn get(&self, id: u64) -> Option<&Link> {
        self.links.iter().find(|link| link.id == id)
    }

    fn get_mut(&mut self, id: u64) -> Option<&mut Link> {
        self.links.iter_mut().find(|link| link.id == id)
    }

    fn peer(&self, id: u64) -> Option<&Peer> {
        self.windows.iter().find(|peer| peer.id == id)
    }

    fn peer_mut(&mut self, id: u64) -> Option<&mut Peer> {
        self.windows.iter_mut().find(|peer| peer.id == id)
    }

    /// The editors in a window, in the order of its tabs.
    fn editors(&self, peer: u64) -> impl Iterator<Item = &Link> {
        self.links.iter().filter(move |link| link.peer == peer)
    }

    /// The editors in other windows that show the text of this one.
    pub(super) fn inputs_of<'a>(
        &'a self,
        source: &'a Entity<EditorState>,
    ) -> impl Iterator<Item = &'a Entity<EditorState>> {
        let links = self.links.iter().filter(move |link| link.source == *source);
        links.map(|link| &link.input)
    }

    pub(super) fn source_of(&self, input: &Entity<EditorState>) -> Option<&Entity<EditorState>> {
        let link = self.links.iter().find(|link| link.input == *input)?;
        Some(&link.source)
    }

    /// Take an editor out of its window. The last one takes the window along,
    /// unless the system is closing that already.
    fn drop_link(&mut self, id: u64, close: bool, cx: &mut App) {
        let Some(index) = self.links.iter().position(|link| link.id == id) else {
            return;
        };
        let peer = self.links[index].peer;
        let place = self.editors(peer).position(|link| link.id == id);
        self.links.remove(index);
        let left: Vec<_> = self.editors(peer).map(|link| link.id).collect();
        let Some(window) = self.peer_mut(peer) else {
            return;
        };
        if window.shown == Some(id) {
            let next = place.unwrap_or(0).min(left.len().saturating_sub(1));
            window.shown = left.get(next).copied();
        }
        if left.is_empty() && !window.empty {
            self.drop_window(peer, close, cx);
        }
    }

    fn drop_window(&mut self, id: u64, close: bool, cx: &mut App) {
        let Some(index) = self.windows.iter().position(|peer| peer.id == id) else {
            return;
        };
        let peer = self.windows.remove(index);
        self.links.retain(|link| link.peer != id);
        if close {
            // The peer may currently be handling the Close/Return action.
            cx.defer(move |cx| {
                let _ = peer.window.update(cx, |_, w, _| w.remove_window());
            });
        }
    }

    pub(super) fn release(&mut self, cx: &mut App) {
        self.opening.clear();
        self.restoring.clear();
        for id in self.windows.iter().map(|peer| peer.id).collect::<Vec<_>>() {
            self.drop_window(id, true, cx);
        }
    }
}

/// What workflows look at.
#[cfg(feature = "smoke")]
pub(super) struct Snapshot {
    pub window: AnyWindowHandle,
    pub names: Vec<String>,
    pub shown: Option<String>,
    pub compact: bool,
}

#[cfg(feature = "smoke")]
impl State {
    /// The windows, the oldest one first.
    pub(super) fn list(&self, app: &Workbench) -> Vec<Snapshot> {
        let name = |link: &Link| {
            let ix = app.editor_index(&link.source).unwrap();
            app.tabs[ix].doc().unwrap().title.clone()
        };
        let mut windows: Vec<_> = self.windows.iter().collect();
        windows.sort_by_key(|peer| peer.id);
        windows
            .into_iter()
            .map(|peer| Snapshot {
                window: peer.window,
                names: self.editors(peer.id).map(name).collect(),
                shown: peer.shown.and_then(|id| self.get(id)).map(name),
                compact: peer.compact,
            })
            .collect()
    }

    /// The editor in the separate window.
    pub(super) fn window(&self) -> Option<(AnyWindowHandle, Entity<EditorState>)> {
        let link = self.links.last()?;
        Some((self.peer(link.peer)?.window, link.input.clone()))
    }

    pub(super) fn live_window(&self) -> Option<AnyWindowHandle> {
        self.windows.last().map(|peer| peer.window)
    }

    pub(super) fn live_input(&self) -> Option<&Entity<EditorState>> {
        self.links.last().map(|link| &link.input)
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
            matches!(&self.tabs[model], Tab::Doc(d) if !d.preloaded && self.merge_for(d).is_none())
        })
    }

    /// Whether a tab is in another window, or on its way there.
    pub(super) fn detaching_tab(&self, ix: usize) -> bool {
        let Some(tab) = self.tabs.get(ix) else {
            return false;
        };
        let state = &self.detached;
        self.detached_tab(ix)
            || state.opening.iter().any(|order| order.takes(tab))
            || (state.restoring.iter()).any(|saved| saved.tab == tab.tab_id())
    }

    pub(super) fn detached_tab(&self, ix: usize) -> bool {
        self.link_of(ix).is_some()
    }

    /// The editor that a tab went to.
    fn link_of(&self, ix: usize) -> Option<&Link> {
        let tab = self.tabs.get(ix)?;
        self.detached.links.iter().find(|link| link.matches(tab))
    }

    // Gate even low-level and already-prepared saves. GPUI may have mutated
    // a text rope before its Change subscriber gets the chance to run.
    pub(super) fn detached_unsynced(&self, ix: usize, cx: &App) -> bool {
        // Any sibling can initiate a save, even after focus moved the
        // writable entity out of the detached pane.
        let Some(doc) = self.model_index(ix).and_then(|i| self.tabs[i].doc()) else {
            return false;
        };
        let mut links = self.detached.links.iter();
        links.any(|link| link.source == doc.editor && link.unsynced(self, doc, cx))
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
        let Some((link, slot)) =
            (self.detached.get(id)).and_then(|link| Some((link, link.slot(self)?)))
        else {
            return;
        };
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
        let slot = link.slot(self);
        let Some(ix) = self.editor_index(&source).filter(|&ix| {
            (slot.is_some() || link.view_id.is_none())
                && link.revision == self.folder_changes.revision
                && matches!(self.tabs[ix], Tab::Doc(_))
        }) else {
            self.recover_input(id, text, shared, w, cx);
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
                self.recover_input(id, text, shared, w, cx);
                return None;
            }
            Sync::ToOwner => {
                let edits = document::Tracked::between(&current, &text);
                // Always edit the sole writable model and undo history. When
                // another pane owns it, move that pane's cursors through the
                // splice instead of replacing them with the child's cursors.
                let position = if Some(ix) == slot {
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
                    self.recover_input(id, text, shared, w, cx);
                    return None;
                }
            }
            Sync::Equal => {}
        }
        if current != text {
            self.changed(ix, w, cx);
        }
        let text = self.tabs[ix].doc()?.text.clone();
        self.detached.get_mut(id)?.shared = text;
        if Some(ix) != slot {
            self.sync_detached_selection(id, cx);
        }
        self.note_activity(cx);
        Some(ix)
    }

    fn recover_input(
        &mut self,
        id: u64,
        text: SharedString,
        shared: SharedString,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.detached.drop_link(id, true, cx);
        if text != shared {
            self.new_file(w, cx);
            let editor = self.tabs[self.active].editor().unwrap().clone();
            editor.update(cx, |state, cx| state.replace_all(text, w, cx));
            self.changed(self.active, w, cx);
            self.message("warn", "The file changed in both windows. The detached edits are in a new untitled editor.", cx);
        }
        cx.notify();
    }

    /// Take the text of an editor in another window into its document. False
    /// means that an input method is still busy there.
    fn take_text(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.pull_input(id, w, cx).is_some() {
            self.sync_detached_selection(id, cx);
            return true;
        }
        // Without a link, the text went into a new document.
        if self.detached.get(id).is_some() {
            self.message(
                "info",
                "Finish composing text before closing the editor window.",
                cx,
            );
        }
        false
    }

    /// The editors in other windows that would disappear with these tabs.
    pub(super) fn return_tabs(
        &mut self,
        tabs: &[usize],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let ids: Vec<_> = tabs
            .iter()
            .filter_map(|&ix| Some(self.link_of(ix)?.id))
            .collect();
        let models: Vec<_> = tabs.iter().filter_map(|&ix| self.model_index(ix)).collect();
        let copies = self.detached.links.iter().filter(|link| {
            let model = self.editor_index(&link.source);
            link.view_id.is_none() && model.is_some_and(|model| models.contains(&model))
        });
        let copies: Vec<_> = copies.map(|link| link.id).collect();
        // Copies go away by themselves when no tab has their document.
        copies.into_iter().all(|id| self.take_text(id, w, cx))
            && ids.into_iter().all(|id| self.reattach(id, false, w, cx))
    }

    // Both native close buttons, Cmd+W, Return, and owner shutdown converge
    // here before the regular dirty prompt or recovery snapshot is taken.
    fn reattach(&mut self, id: u64, focus: bool, w: &mut Window, cx: &mut Context<Self>) -> bool {
        self.take_back(id, focus, true, w, cx)
    }

    /// Without `close`, the window of the editor goes away by itself.
    fn take_back(
        &mut self,
        id: u64,
        focus: bool,
        close: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.detached.get(id).is_none() {
            return true;
        }
        if !self.take_text(id, w, cx) {
            return self.detached.get(id).is_none();
        }
        let link = self.detached.get(id).unwrap();
        let slot = link.slot(self);
        if let Some(slot) = slot
            && let Some(ix) = self.model_index(slot)
        {
            let doc = self.tabs[ix].doc().unwrap();
            let mut pos = Position::capture(link.input.read(cx));
            if doc.text != link.shared {
                pos.follow(&doc.latest_edits(&link.shared));
            }
            self.tabs[slot]
                .editor()
                .unwrap()
                .update(cx, |editor, cx| pos.restore(editor, cx));
        }
        self.detached.drop_link(id, close, cx);
        if focus && let Some(ix) = slot {
            crate::workbench::front::bring(w, cx);
            self.activate(ix, w, cx);
        } else if slot == Some(self.active) {
            self.focus_editor(w, cx);
        }
        self.report_focus(w);
        cx.notify();
        true
    }

    /// Bring every editor of a window back, and close the window.
    fn close_editor_window(
        &mut self,
        peer: u64,
        focus: bool,
        close: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let shown = self.detached.peer(peer).and_then(|peer| peer.shown);
        let mut ids: Vec<_> = self.detached.editors(peer).map(|link| link.id).collect();
        // The one that was shown gets the keyboard.
        ids.sort_by_key(|id| Some(*id) == shown);
        // Nothing moves when one of them cannot.
        if !ids.iter().all(|&id| self.take_text(id, w, cx)) {
            return false;
        }
        for id in ids {
            self.take_back(id, focus && Some(id) == shown, close, w, cx);
        }
        self.detached.drop_window(peer, close, cx);
        self.report_focus(w);
        cx.notify();
        true
    }

    /// Bring back the editor that was moved last.
    #[cfg(feature = "smoke")]
    pub(super) fn finish_detached(
        &mut self,
        focus: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let last = self.detached.links.last().map(|link| link.id);
        last.is_none_or(|id| self.reattach(id, focus, w, cx))
    }

    /// Whether any window of this workbench has the keyboard.
    pub(super) fn is_in_use(&self, w: &Window) -> bool {
        w.is_window_active() || self.detached.active() || self.auxiliary.active()
    }

    pub(super) fn report_focus(&self, w: &Window) {
        let focused = self.is_in_use(w);
        self.send(json!({"type":"windowState","focused":focused}));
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
