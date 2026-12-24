//! Put editors into another window, a new one or one that is open.
use super::*;
use window::EditorWindow;

pub(super) const BUSY: &str = "Finish editing or saving before moving this file.";

/// An editor that goes into a window.
pub(super) struct Wanted {
    pub source: Entity<EditorState>,
    /// The tab that moves. A copy has none.
    pub view_id: Option<u64>,
    /// The cursors and the scroll position, if the tab does not know them.
    pub position: Option<Position>,
    pub shown: bool,
}

/// What a new window looks like.
pub(super) struct Look {
    pub placement: Placement,
    pub compact: bool,
    /// The number that a session has for this window.
    pub saved: Option<u64>,
}

/// A window that the system is about to open.
pub(super) struct Order {
    id: u64,
    views: Vec<u64>,
    saved: Option<u64>,
}

impl Order {
    pub(super) fn takes(&self, tab: &Tab) -> bool {
        view_id(tab).is_some_and(|id| self.views.contains(&id))
    }
}

impl Workbench {
    /// The editor of a tab, or why it has to stay.
    pub(super) fn wanted(&self, ix: usize, copy: bool, cx: &App) -> Result<Wanted, &'static str> {
        let model = (self.model_index(ix)).filter(|_| self.detachable_file(ix));
        let Some(model) = model else {
            return Err("Only text files and terminals can open in another window.");
        };
        if !self.can_detach(model, cx) {
            return Err(BUSY);
        }
        let there = self.link_of(ix).map(|link| link.input.read(cx));
        Ok(Wanted {
            source: self.tabs[model].doc().unwrap().editor.clone(),
            view_id: view_id(&self.tabs[ix]).filter(|_| !copy),
            position: there.map(Position::capture),
            shown: true,
        })
    }

    /// The place for one more window.
    pub(super) fn new_window_look(&self, w: &Window, cx: &App) -> Look {
        let windows = &self.detached.windows;
        let near = (windows.iter().find(|peer| peer.active))
            .map_or_else(|| Placement::capture(w, cx), |peer| peer.placement.clone());
        let others: Vec<_> = windows.iter().map(|peer| peer.placement.clone()).collect();
        Look {
            placement: Placement::centered(Some(&near), size(px(880.), px(620.)), cx)
                .beside(&others),
            compact: false,
            saved: None,
        }
    }

    /// Open a window with these editors. It stays empty without any.
    pub(super) fn open_editor_window(
        &mut self,
        wanted: Vec<Wanted>,
        look: Look,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let revision = self.folder_changes.revision;
        self.detached.next += 1;
        let id = self.detached.next;
        self.detached.opening.push(Order {
            id,
            views: wanted.iter().filter_map(|one| one.view_id).collect(),
            saved: look.saved,
        });
        let mut options = look.placement.options(Some(w), cx);
        options.window_min_size = Some(size(px(380.), px(240.)));
        let take_focus = options.focus;
        let owner = cx.weak_entity();
        let open = gpui_kit::open_window(options, cx, move |w, cx| {
            cx.new(|cx| Shell::new(owner, id, w, cx))
        });
        cx.spawn(async move |owner, cx| {
            let outcome = open.await;
            let attached = owner.update_here(cx, |app, w, cx| {
                let orders = &mut app.detached.opening;
                let Some(index) = orders.iter().position(|order| order.id == id) else {
                    return false;
                };
                let order = orders.remove(index);
                if order.saved.is_some() {
                    let restoring = &mut app.detached.restoring;
                    restoring.retain(|saved| Some(saved.part.window) != order.saved);
                }
                let Ok((handle, _)) = &outcome else {
                    app.message("error", "Could not open the editor window.", cx);
                    return false;
                };
                let on_top = look.placement.on_top;
                let owner = cx.weak_entity();
                let Ok((placement, active)) = handle.update(cx, |_, child, cx| {
                    if on_top {
                        let done = shell::follow(owner, id);
                        frame::on_top::set(true, child, cx, done);
                    }
                    (Placement::capture(child, cx), child.is_window_active())
                }) else {
                    return false;
                };
                if revision != app.folder_changes.revision {
                    return false;
                }
                let empty = wanted.is_empty();
                app.detached.windows.push(Peer {
                    id,
                    window: *handle,
                    active,
                    placement,
                    compact: false,
                    empty,
                    shown: None,
                });
                for wanted in wanted {
                    app.attach_editor(id, wanted, w, cx);
                }
                if !empty && app.detached.editors(id).next().is_none() {
                    app.detached.drop_window(id, false, cx);
                    app.message("info", BUSY, cx);
                    return false;
                }
                if look.compact {
                    app.detached.peer_mut(id).unwrap().compact = true;
                }
                app.report_focus(w);
                cx.notify();
                if take_focus {
                    // Its first picture has the editors already.
                    let handle = *handle;
                    cx.defer(move |cx| {
                        let _ = handle
                            .update(cx, |_, child, cx| crate::workbench::front::bring(child, cx));
                    });
                }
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

    /// Show an editor in a window that is open.
    pub(super) fn attach_editor(
        &mut self,
        peer: u64,
        wanted: Wanted,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Resolve the original editor by lifetime, never by path or tab slot,
        // and capture the latest text after window creation.
        let source = wanted.source;
        let Some(model) = (self.editor_index(&source)).filter(|&ix| self.can_detach(ix, cx)) else {
            return false;
        };
        let slot = wanted.view_id.map(|id| {
            let mut tabs = 0..self.tabs.len();
            tabs.find(|&ix| {
                view_id(&self.tabs[ix]) == Some(id) && self.model_index(ix) == Some(model)
            })
        });
        // The tab was closed, or is in another window already.
        if matches!(slot, Some(None)) || slot.flatten().is_some_and(|ix| self.detached_tab(ix)) {
            return false;
        }
        let slot = slot.flatten();
        let Some(handle) = self.detached.peer(peer).map(|peer| peer.window) else {
            return false;
        };
        let pos = wanted.position.unwrap_or_else(|| {
            let shown = self.tabs[slot.unwrap_or(model)].editor();
            Position::capture(shown.unwrap().read(cx))
        });
        self.detached.next += 1;
        let id = self.detached.next;
        let owner = cx.weak_entity();
        let doc = self.tabs[model].doc().unwrap();
        let shared = doc.text.clone();
        let app = &*self;
        let Ok((view, input)) = handle.update(cx, |_, child, cx| {
            let view = cx.new(|cx| EditorWindow::new(owner, id, child, cx));
            let input = view.update(cx, |view, cx| view.attach(doc, app, pos, child, cx));
            (view, input)
        }) else {
            return false;
        };
        self.serve_window(&view, &input, cx);
        let (typing, edits) = auto_indent::Follower::attach(&input, cx);
        let typed = typing.clone();
        let changes =
            cx.subscribe_here(
                &input,
                w,
                move |app, input, event: &InputEvent, w, cx| match event {
                    InputEvent::Change => {
                        typing.changed(app, input, w, cx);
                        app.pull_input(id, w, cx);
                    }
                    InputEvent::Blur if view::popup_menu::is_open(w, cx) => {}
                    InputEvent::Blur => app.window_auto_save(id, saving::Reason::Blur, w, cx),
                    _ => {}
                },
            );
        // Unmarking or cancelling an IME can finish without an
        // additional text change. No string allocation on cursor blink.
        let mut composing = false;
        let composition = cx.observe_here(&input, w, move |app, input, w, cx| {
            let current = input.read(cx).is_composing();
            if std::mem::replace(&mut composing, current) && !current {
                app.pull_input(id, w, cx);
            }
            if typed.observed(&input, cx) {
                app.sync_detached_selection(id, cx);
            }
        });
        // The owner can now be composing in a regular split while
        // the detached input changes. Resume on either IME ending.
        let mut source_composing = false;
        let source_composition = cx.observe_here(&source, w, move |app, editor, w, cx| {
            let current = editor.read(cx).is_composing();
            if std::mem::replace(&mut source_composing, current) && !current {
                app.pull_input(id, w, cx);
            }
        });
        self.detached.links.push(Link {
            id,
            peer,
            revision: self.folder_changes.revision,
            view_id: wanted.view_id,
            source,
            input,
            view,
            shared,
            _changes: [edits, changes],
            _composition: composition,
            _source_composition: source_composition,
        });
        let count = self.detached.editors(peer).count();
        let window = self.detached.peer_mut(peer).unwrap();
        window.empty = false;
        window.compact &= count < 2;
        if wanted.shown || window.shown.is_none() {
            window.shown = Some(id);
        }
        self.sync_diagnostics(cx);
        if let Some(slot) = slot {
            self.keep_preview(slot, cx);
        }
        if slot == Some(self.active) {
            self.cancel_inline(false, cx);
            self.cancel_completion(cx);
            self.dismiss_signature(cx);
            self.focus_editor(w, cx);
        }
        self.sync_tabs();
        cx.notify();
        true
    }
}
