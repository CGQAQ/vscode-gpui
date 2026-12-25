//! Language-provider occurrences have their own decoration layer, independent
//! of search matches, diagnostics and extension-created decorations.
use super::*;
use gpui::{App, HighlightStyle};
use gpui_kit::component::input::{TextDecoration, TextDecorationCollection};
use host::Highlight;

#[derive(Default)]
pub(super) struct Highlights {
    pub enabled: bool,
    sequence: u64,
    timer: Option<Task<()>>,
    pending: Option<Request>,
    visible: Option<Visible>,
    // Keep watching visibility after a request that produced no matches.
    // Opening a second split may now make a multi-file provider applicable.
    peers: Option<Vec<Peer>>,
}

#[derive(PartialEq)]
struct Peer {
    path: PathBuf,
    version: u64,
    editor: gpui::EntityId,
    language: String,
}

struct Request {
    session: u64,
    selection: (Pos, Pos),
    navigate: Option<bool>,
    show_after: Option<std::time::Instant>,
}

struct Visible {
    version: u64,
    items: Vec<Highlight>,
    layers: Vec<TextDecorationCollection>,
}

fn target(items: &[Highlight], caret: Pos, previous: bool) -> Option<Pos> {
    if items.is_empty() {
        return None;
    }
    let index = items
        .iter()
        .position(|h| h.start <= caret && caret <= h.end);
    let next = match index {
        Some(i) if previous => i.checked_sub(1).unwrap_or(items.len() - 1),
        Some(i) => (i + 1) % items.len(),
        None if previous => items
            .iter()
            .rposition(|h| h.start < caret)
            .unwrap_or(items.len() - 1),
        None => items.iter().position(|h| h.start > caret).unwrap_or(0),
    };
    Some(items[next].start)
}

impl Highlights {
    pub(super) fn is_shown(&self) -> bool {
        self.visible.is_some()
    }
}

impl Workbench {
    fn highlight_peers(&self) -> Vec<Peer> {
        let peer = |view: &linked::View| {
            Some(Peer {
                path: view.key.clone()?,
                version: view.version,
                editor: view.editor.entity_id(),
                language: view.language.clone(),
            })
        };
        let shown = (0..self.groups.len())
            .filter(|&group| !self.groups.hides(group))
            .filter_map(|group| self.groups.showing(group));
        let halves = shown.filter_map(|ix| self.mirrored(ix)).filter_map(peer);
        (0..self.groups.len())
            .filter_map(|group| {
                if self.groups.hides(group) {
                    return None;
                }
                let ix = self.groups.showing(group)?;
                if ix == self.active {
                    return None;
                }
                match self.tabs.get(ix)? {
                    tab @ (Tab::Doc(_) | Tab::Virtual(_) | Tab::Search(_)) => {
                        tab.text().and_then(|doc| {
                            Some(Peer {
                                path: doc.key()?.to_owned(),
                                version: doc.version,
                                editor: doc.editor.entity_id(),
                                language: doc.language().to_owned(),
                            })
                        })
                    }
                    Tab::Linked(view) => peer(view),
                    _ => None,
                }
            })
            .chain(halves)
            .take(64)
            .collect()
    }

    // A background edit, maximize, tab replacement or split resize can
    // change the peer set without moving the caret in the source editor.
    pub(super) fn sync_highlight_peers(&mut self, cx: &mut Context<Self>) {
        if let Some(peers) = &self.highlights.peers
            && *peers != self.highlight_peers()
        {
            self.refresh_highlights(true, cx);
        }
    }

    fn highlight_mode(&self) -> Option<&str> {
        let doc = self.tabs.get(self.active)?.open_text()?;
        self.settings
            .at(
                doc.path.as_deref(),
                "editor.occurrencesHighlight",
                doc.language(),
            )
            .as_str()
    }

    fn highlight_snapshot(&self, cx: &App) -> Option<(u64, (Pos, Pos))> {
        let doc = self.tabs.get(self.active)?.open_text()?;
        let state = doc.editor.read(cx);
        if doc.large || doc.key().is_none() || state.is_composing() || state.selections().len() != 1
        {
            return None;
        }
        let selection = doc.current_selection(cx);
        (selection.0.line == selection.1.line).then_some((doc.version, selection))
    }

    fn clear_highlights(&mut self, cx: &mut Context<Self>) {
        self.highlights.timer = None;
        self.highlights.peers = None;
        if let Some(q) = self.highlights.pending.take() {
            self.send(json!({"type":"dismissDocumentHighlights","session":q.session}));
        }
        if let Some(visible) = self.highlights.visible.take() {
            for layer in visible.layers {
                layer.clear(cx);
            }
        }
    }

    pub(super) fn refresh_highlights(&mut self, force: bool, cx: &mut Context<Self>) {
        if !self.highlights.enabled {
            self.clear_highlights(cx);
            return;
        }
        let snapshot = self.highlight_snapshot(cx);
        // Moving within or between known occurrences keeps the marks in place.
        if !force
            && let Some((version, (a, b))) = snapshot
            && let Some(visible) = &self.highlights.visible
            && version == visible.version
            && visible
                .items
                .iter()
                .any(|h| h.start <= a.min(b) && h.end >= a.max(b))
        {
            return;
        }
        self.clear_highlights(cx);
        if snapshot.is_none() || self.highlight_mode() == Some("off") {
            return;
        }
        // Debounce cursor movement, then overlap provider work with the
        // configured minimum display delay. Manual requests stay immediate.
        let delay = self
            .tabs
            .get(self.active)
            .and_then(Tab::text)
            .and_then(|doc| {
                self.settings
                    .at(
                        doc.path.as_deref(),
                        "editor.occurrencesHighlightDelay",
                        doc.language(),
                    )
                    .as_u64()
            })
            .unwrap_or(0)
            .min(2000);
        self.highlights.timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let _ = this.update(cx, |wb, cx| {
                wb.request_highlights(None, cx);
                if let Some(pending) = wb.highlights.pending.as_mut()
                    && delay > 0
                {
                    pending.show_after =
                        Some(std::time::Instant::now() + Duration::from_millis(delay));
                }
            });
        }));
    }

    pub(super) fn request_highlights(&mut self, navigate: Option<bool>, cx: &mut Context<Self>) {
        self.clear_highlights(cx);
        if !self.highlights.enabled {
            return;
        }
        let Some((version, selection)) = self.highlight_snapshot(cx) else {
            return;
        };
        self.highlights.sequence += 1;
        let session = self.highlights.sequence;
        self.highlights.pending = Some(Request {
            session,
            selection,
            navigate,
            show_after: None,
        });
        let mut event = json!({"type":"documentHighlights", "session":session, "path":self.active_key(),
            "version":version, "position":selection.1});
        if let Some(mode) = self.highlight_mode() {
            event["occurrencesHighlight"] = json!(mode);
            if mode == "multiFile" {
                let peers = self.highlight_peers();
                let mut seen = std::collections::BTreeSet::new();
                // Several editors can display a single model. Send one URI
                // per distinct peer, but apply its highlights to each split.
                let others: Vec<_> = peers
                    .iter()
                    .filter(|p| self.active_key() != Some(&p.path) && seen.insert(&p.path))
                    .map(|p| json!({"path":p.path,"version":p.version}))
                    .collect();
                event["others"] = others.into();
                self.highlights.peers = Some(peers);
            }
        }
        self.send(event);
    }

    pub(super) fn receive_highlights(
        &mut self,
        session: u64,
        path: &Path,
        version: u64,
        items: Vec<Highlight>,
        others: Vec<host::PeerHighlights>,
        cx: &mut Context<Self>,
    ) {
        if let Some(request) = self.highlights.pending.as_mut()
            && request.session == session
            && request.navigate.is_none()
            && let Some(deadline) = request.show_after.take()
            && let Some(remaining) = deadline.checked_duration_since(std::time::Instant::now())
        {
            let path = path.to_owned();
            self.highlights.timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(remaining).await;
                let _ = this.update(cx, |app, cx| {
                    app.receive_highlights(session, &path, version, items, others, cx)
                });
            }));
            return;
        }
        let Some(request) = self.highlights.pending.take_if(|q| q.session == session) else {
            return;
        };
        if self.active_key() != Some(path)
            || self.highlight_snapshot(cx) != Some((version, request.selection))
            || (items.is_empty() && others.iter().all(|other| other.items.is_empty()))
        {
            return;
        }
        if self
            .highlights
            .peers
            .as_ref()
            .is_some_and(|peers| *peers != self.highlight_peers())
        {
            self.refresh_highlights(true, cx);
            return;
        }
        let active = cx.global::<theme::Active>();
        let color =
            |name| decorations::color(name, &active.colors).unwrap_or_else(gpui::transparent_black);
        let text = color("editor.wordHighlightTextBackground");
        let read = color("editor.wordHighlightBackground");
        let write = color("editor.wordHighlightStrongBackground");
        let peers = self.highlights.peers.as_deref().unwrap_or_default();
        let mut layers = Vec::new();
        let halves = self
            .halves
            .iter_mut()
            .filter_map(|half| match &mut half.other {
                halves::Other::View(view) => Some((None, &view.editor, &mut view.occurrences)),
                halves::Other::Defaults(_) => None,
            });
        let tabs = (self.tabs.iter_mut().enumerate()).filter_map(|(ix, tab)| {
            let (editor, occurrences) = match tab {
                Tab::Doc(doc) => (&doc.editor, &mut doc.occurrences),
                Tab::Search(page) => (&page.doc.editor, &mut page.doc.occurrences),
                Tab::Virtual(tab) => {
                    let doc: &mut Document = tab;
                    (&doc.editor, &mut doc.occurrences)
                }
                Tab::Linked(view) => (&view.editor, &mut view.occurrences),
                _ => return None,
            };
            Some((Some(ix), editor, occurrences))
        });
        for (ix, editor, occurrences) in tabs.chain(halves) {
            let items = if ix == Some(self.active) {
                &items
            } else if let Some(peer) = peers.iter().find(|p| p.editor == editor.entity_id()) {
                if peer.path == path && peer.version == version {
                    &items
                } else if let Some(other) = others
                    .iter()
                    .find(|o| o.path == peer.path && o.version == peer.version)
                {
                    &other.items
                } else {
                    continue;
                }
            } else {
                continue;
            };
            if items.is_empty() {
                continue;
            }
            let rope = editor.read(cx).text();
            let decorations = items
                .iter()
                .map(|item| {
                    let background = match item.kind {
                        2 => read,
                        3 => write,
                        _ => text,
                    };
                    TextDecoration::new(
                        item.start.byte(rope)..item.end.byte(rope),
                        HighlightStyle {
                            background_color: Some(background),
                            ..Default::default()
                        },
                    )
                })
                .collect();
            // GPUI text collections are reusable but cannot be disposed individually.
            let layer = occurrences.get_or_insert_with(|| {
                editor.update(cx, |state, cx| {
                    state.create_decorations_collection(vec![], cx)
                })
            });
            layer.set(decorations, cx);
            layers.push(layer.clone());
        }
        // A multi-file provider may have returned hits only in peers.
        // Never re-query recursively if F7 has no local target.
        let destination = request
            .navigate
            .and_then(|previous| target(&items, request.selection.1, previous));
        self.highlights.visible = Some(Visible {
            version,
            items,
            layers,
        });
        if let Some(pos) = destination {
            self.set_selection(self.active, pos, pos, cx);
        }
    }

    pub(super) fn navigate_highlight(&mut self, previous: bool, cx: &mut Context<Self>) {
        let Some((version, selection)) = self.highlight_snapshot(cx) else {
            return;
        };
        if let Some(visible) = &self.highlights.visible
            && visible.version == version
            && let Some(pos) = target(&visible.items, selection.1, previous)
        {
            self.set_selection(self.active, pos, pos, cx);
        } else if let Some(request) = &mut self.highlights.pending
            && request.selection == selection
        {
            request.navigate = Some(previous);
        } else {
            self.request_highlights(Some(previous), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pos(character: usize) -> Pos {
        Pos { line: 0, character }
    }
    #[test]
    fn navigation_skips_the_current_occurrence_and_wraps() {
        let items = [2, 8, 15].map(|i| Highlight {
            start: pos(i),
            end: pos(i + 3),
            kind: 2,
        });
        assert_eq!(target(&items, pos(4), false), Some(pos(8)));
        assert_eq!(target(&items, pos(2), true), Some(pos(15)));
        assert_eq!(target(&items, pos(18), false), Some(pos(2)));
        assert_eq!(target(&items, pos(7), true), Some(pos(2)));
        assert_eq!(target(&[], pos(0), false), None);
    }
}
