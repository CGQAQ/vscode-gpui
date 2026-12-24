//! Only restore an input surface for a view that session recovery opened.
//! The placement has no path and cannot authorize opening another file.
use super::opening::{Look, Wanted};
use super::*;
use serde::{Deserialize, Serialize};

/// What a session knows about an editor in another window, apart from the
/// place of that window.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Part {
    /// Editors with one number were in one window.
    pub window: u64,
    pub shown: bool,
    pub compact: bool,
}

impl Part {
    pub fn read<'de, D: serde::Deserializer<'de>>(source: D) -> Result<Option<Self>, D::Error> {
        let value = Value::deserialize(source)?;
        Ok(serde_json::from_value(value).ok())
    }
}

/// A tab that goes back into another window at the start.
#[derive(Clone)]
pub(crate) struct Saved {
    pub tab: String,
    pub placement: Placement,
    pub part: Part,
}

impl Workbench {
    pub(in crate::workbench) fn detached_placement(&self, ix: usize) -> Option<(Placement, Part)> {
        if let Some(link) = self.link_of(ix)
            && let Some(peer) = self.detached.peer(link.peer)
        {
            let mut placement = peer.placement.clone();
            placement.focused = peer.active;
            let part = Part {
                window: peer.id,
                shown: peer.shown == Some(link.id),
                compact: peer.compact,
            };
            return Some((placement, part));
        }
        let tab = self.tabs.get(ix)?.tab_id();
        let saved = (self.detached.restoring.iter()).find(|saved| saved.tab == tab)?;
        Some((saved.placement.clone(), saved.part.clone()))
    }

    pub(in crate::workbench) fn restore_detached(&self, w: &mut Window, cx: &mut Context<Self>) {
        // Explicit launch arguments are processed after session recovery.
        // A different startup editor must keep the keyboard.
        let initial = self.tabs.get(self.active).map(Tab::tab_id);
        let revision = self.folder_changes.revision;
        cx.defer_here(w, move |app, w, cx| {
            if app.detached.restoring.is_empty() {
                return;
            }
            if revision != app.folder_changes.revision {
                app.detached.restoring.clear();
                return;
            }
            let active = app.tabs.get(app.active).map(Tab::tab_id);
            let mut windows = Vec::<Vec<Saved>>::new();
            for saved in app.detached.restoring.clone() {
                let same = |window: &&mut Vec<Saved>| window[0].part.window == saved.part.window;
                match windows.iter_mut().find(same) {
                    Some(window) => window.push(saved),
                    None => windows.push(vec![saved]),
                }
            }
            for window in windows {
                let mut placement = window[0].placement.clone();
                if initial != active {
                    placement.focused = window
                        .iter()
                        .any(|saved| Some(&saved.tab) == active.as_ref());
                }
                let wanted = window.iter().filter_map(|saved| {
                    let ix = app.tabs.iter().position(|tab| tab.tab_id() == saved.tab)?;
                    let wanted = app.wanted(ix, false, cx).ok()?;
                    Some(Wanted {
                        shown: saved.part.shown,
                        ..wanted
                    })
                });
                let wanted: Vec<_> = wanted.collect();
                let id = window[0].part.window;
                if wanted.is_empty() {
                    let restoring = &mut app.detached.restoring;
                    restoring.retain(|saved| saved.part.window != id);
                    continue;
                }
                let look = Look {
                    placement,
                    compact: window[0].part.compact,
                    saved: Some(id),
                };
                app.open_editor_window(wanted, look, w, cx);
            }
        });
    }

    // Keep the other windows alive across the owner's dirty prompt. A
    // cancelled quit must leave both the input surface and the layout intact.
    pub(in crate::workbench) fn prepare_detached_quit(
        &mut self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let state = &self.detached;
        if !state.opening.is_empty() && state.restoring.is_empty() {
            return false;
        }
        let links: Vec<_> = state.links.iter().map(|link| link.id).collect();
        links.into_iter().all(|id| self.take_text(id, w, cx))
    }

    pub(in crate::workbench) fn detached_quit_token(&self) -> Option<(Vec<u64>, u64)> {
        let links: Vec<_> = self.detached.links.iter().map(|link| link.id).collect();
        (!links.is_empty()).then_some((links, self.version))
    }
}
