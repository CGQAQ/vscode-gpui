//! What commands do with editors in other windows.
use super::opening::{Look, Wanted};
use super::*;

pub(in crate::workbench) const MOVE: &str = "workbench.action.moveEditorToNewWindow";
pub(in crate::workbench) const COPY: &str = "workbench.action.copyEditorToNewWindow";
pub(in crate::workbench) const MOVE_GROUP: &str = "workbench.action.moveEditorGroupToNewWindow";
pub(in crate::workbench) const COPY_GROUP: &str = "workbench.action.copyEditorGroupToNewWindow";
pub(in crate::workbench) const RESTORE: &str = "workbench.action.restoreEditorsToMainWindow";
pub(in crate::workbench) const EMPTY: &str = "workbench.action.newEmptyEditorWindow";
pub(in crate::workbench) const COMPACT: &str = "workbench.action.toggleCompactAuxiliaryWindow";
pub(in crate::workbench) const COMPACT_ON: &str = "workbench.action.enableCompactAuxiliaryWindow";
pub(in crate::workbench) const COMPACT_OFF: &str = "workbench.action.disableCompactAuxiliaryWindow";
pub(in crate::workbench) const FOCUS: &str = "codeGPUI.action.focusDetachedEditor";
pub(in crate::workbench) const RETURN: &str = "codeGPUI.action.returnEditorToMainWindow";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, MOVE | COPY | MOVE_GROUP | COPY_GROUP | EMPTY) || needs_window(id)
}

/// Commands about a window that is open.
fn needs_window(id: &str) -> bool {
    matches!(
        id,
        RESTORE | COMPACT | COMPACT_ON | COMPACT_OFF | FOCUS | RETURN
    )
}

fn stays(count: usize) -> String {
    let what = if count == 1 {
        "1 editor stays".into()
    } else {
        format!("{count} editors stay")
    };
    format!("{what} here. Only text files and terminals can open in another window.")
}

impl Workbench {
    pub(in crate::workbench) fn window_command_hidden(&self, id: &str) -> bool {
        match id {
            FOCUS | RETURN => self.detached.windows.is_empty(),
            _ => needs_window(id) && self.detached.windows.is_empty() && !self.auxiliary.busy(),
        }
    }

    pub(in crate::workbench) fn window_editor(
        &mut self,
        id: &str,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.roaming_command(id, ix, w, cx) {
            return;
        }
        match id {
            FOCUS => self.focus_editor_window(ix, cx),
            MOVE if self.detached_tab(ix) => self.focus_editor_window(ix, cx),
            MOVE | COPY => self.open_in_window(ix, id == COPY, w, cx),
            MOVE_GROUP | COPY_GROUP => self.open_group_in_window(id == COPY_GROUP, w, cx),
            EMPTY => {
                let look = self.new_window_look(w, cx);
                self.open_editor_window(vec![], look, w, cx);
            }
            RETURN => self.return_editor(ix, w, cx),
            RESTORE => self.bring_editors_back(w, cx),
            COMPACT | COMPACT_ON | COMPACT_OFF => {
                let last = self.detached.windows.last().map(|peer| peer.id);
                if let Some(last) = last {
                    self.compact_window(last, id, cx);
                }
            }
            _ => {}
        }
    }

    /// Show the window with the editor of this tab, or the last one.
    fn focus_editor_window(&mut self, ix: usize, cx: &mut Context<Self>) {
        let link = self.link_of(ix).map(|link| (link.peer, link.id));
        let last = self.detached.windows.last().map(|peer| (peer.id, None));
        let Some((peer, link)) = link.map(|(peer, id)| (peer, Some(id))).or(last) else {
            return;
        };
        if let Some(link) = link {
            self.show_editor(peer, link, cx);
        }
        let Some(peer) = self.detached.peer(peer) else {
            return;
        };
        let shown = peer.shown.and_then(|id| self.detached.get(id));
        let input = shown.map(|link| link.input.clone());
        let _ = peer.window.update(cx, |_, w, cx| {
            crate::workbench::front::bring(w, cx);
            if let Some(input) = input {
                w.focus(&input.focus_handle(cx), cx);
            }
        });
    }

    fn open_in_window(&mut self, ix: usize, copy: bool, w: &mut Window, cx: &mut Context<Self>) {
        let ix = if self.active != ix && !copy && self.detachable_file(ix) {
            self.activate(ix, w, cx);
            self.active
        } else {
            ix
        };
        match self.wanted(ix, copy, cx) {
            Err(reason) => self.message("info", reason, cx),
            Ok(_) if self.detaching_tab(ix) && !copy => {}
            Ok(wanted) => {
                let look = self.new_window_look(w, cx);
                self.open_editor_window(vec![wanted], look, w, cx);
            }
        }
    }

    fn open_group_in_window(&mut self, copy: bool, w: &mut Window, cx: &mut Context<Self>) {
        let group = self.groups.focused();
        let selected = self.groups.selected(group);
        let tabs: Vec<_> = (self.groups.indices(group).iter().copied())
            .filter(|&ix| copy || !self.detaching_tab(ix))
            .collect();
        let mut wanted = Vec::new();
        let mut reason = "Only text files and terminals can open in another window.";
        for &ix in &tabs {
            match self.wanted(ix, copy, cx) {
                Ok(one) => wanted.push(Wanted {
                    shown: selected == Some(ix),
                    ..one
                }),
                Err(why) => reason = why,
            }
        }
        if wanted.is_empty() {
            return self.message("info", reason, cx);
        }
        if wanted.len() < tabs.len() && !copy {
            self.message("info", stays(tabs.len() - wanted.len()), cx);
        }
        let look = self.new_window_look(w, cx);
        self.open_editor_window(wanted, look, w, cx);
    }

    fn return_editor(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let state = &self.detached;
        let here = self.link_of(ix);
        // Before its window is there, a move can still be cancelled.
        if here.is_none() && !(state.opening.is_empty() && state.restoring.is_empty()) {
            self.detached.opening.clear();
            self.detached.restoring.clear();
            return;
        }
        if let Some(id) = here.or(state.links.last()).map(|link| link.id) {
            self.reattach(id, true, w, cx);
        }
    }

    fn bring_editors_back(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let windows: Vec<_> = self.detached.windows.iter().map(|peer| peer.id).collect();
        for id in windows {
            if !self.close_editor_window(id, true, true, w, cx) {
                return;
            }
        }
        crate::workbench::front::bring(w, cx);
    }

    fn compact_window(&mut self, peer: u64, id: &str, cx: &mut Context<Self>) {
        if let Some(peer) = self.detached.peer_mut(peer) {
            peer.compact = match id {
                COMPACT => !peer.compact,
                _ => id == COMPACT_ON,
            };
            cx.notify();
        }
    }

    pub(super) fn show_editor(&mut self, peer: u64, link: u64, cx: &mut Context<Self>) {
        let several = self.detached.editors(peer).nth(1).is_some();
        if let Some(peer) = self.detached.peer_mut(peer)
            && peer.shown != Some(link)
        {
            peer.shown = Some(link);
            peer.compact &= !several;
            cx.notify();
        }
    }

    /// Text files that a window does not show.
    pub(super) fn files_for_window(&self, peer: u64) -> Vec<shell::File> {
        let here: Vec<_> = (self.detached.editors(peer))
            .map(|link| &link.source)
            .collect();
        let docs = (0..self.tabs.len()).filter(|&ix| self.model_index(ix) == Some(ix));
        docs.filter(|&ix| self.detachable_file(ix))
            .filter_map(|ix| Some((ix, self.tabs[ix].doc()?)))
            .filter(|(_, doc)| !here.contains(&&doc.editor))
            .map(|(ix, doc)| {
                let folder = doc.path.as_deref().and_then(Path::parent);
                shell::File {
                    source: doc.editor.downgrade(),
                    name: self.tab_name(ix).into(),
                    folder: folder.map_or_else(SharedString::default, |folder| {
                        let folder = self.workspace.project.relative(folder);
                        folder.to_string_lossy().into_owned().into()
                    }),
                }
            })
            .collect()
    }

    /// Show an editor that is open somewhere else in this window, too.
    pub(super) fn add_to_window(
        &mut self,
        peer: u64,
        source: &Entity<EditorState>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(ix) = self.editor_index(source) {
            self.put_into_window(peer, ix, true, w, cx);
        }
    }

    fn put_into_window(
        &mut self,
        peer: u64,
        ix: usize,
        copy: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.wanted(ix, copy, cx) {
            Ok(wanted) => {
                self.attach_editor(peer, wanted, w, cx);
            }
            Err(reason) => {
                // The main window shows what it is.
                self.activate(ix, w, cx);
                crate::workbench::front::bring(w, cx);
                self.message("info", reason, cx);
            }
        }
    }

    fn open_into_window(&mut self, peer: u64, w: &mut Window, cx: &mut Context<Self>) {
        let ask = file_dialogs::Ask {
            many: true,
            ..file_dialogs::Ask::new(file_dialogs::Kind::File, self.file_folder())
                .title("Open File")
        };
        // The list inside of a window belongs to the main one.
        if self.simple_dialogs() {
            crate::workbench::front::bring(w, cx);
        }
        let paths = self.ask_paths(ask, w, cx);
        cx.spawn_in(w, async move |app, cx| {
            let paths = paths.await.unwrap_or_default();
            let _ = app.update_here(cx, |app, w, cx| {
                for path in paths {
                    app.open_path_in_window(peer, &path, w, cx);
                }
            });
        })
        .detach();
    }

    pub(super) fn open_path_in_window(
        &mut self,
        peer: u64,
        path: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = workspace::canonicalize(path).unwrap_or(path.to_owned());
        let before = self.index(&path).is_some();
        if !before {
            self.open_file(&path, None, w, cx);
        }
        match self.index(&path) {
            Some(ix) => self.put_into_window(peer, ix, before, w, cx),
            None => crate::workbench::front::bring(w, cx),
        }
    }

    /// A command from the keys or the buttons of an editor window.
    pub(super) fn peer_command(
        &mut self,
        peer: u64,
        id: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(shown) = self.detached.peer(peer).map(|peer| peer.shown) else {
            return;
        };
        let links = self.detached.editors(peer);
        let links: Vec<_> = links.map(|link| link.id).collect();
        match id {
            "new" => {
                self.new_file(w, cx);
                self.put_into_window(peer, self.active, false, w, cx);
            }
            "open" => self.open_into_window(peer, w, cx),
            "next" | "previous" if links.len() > 1 => {
                let at = links.iter().position(|link| Some(*link) == shown);
                let step = if id == "next" { 1 } else { links.len() - 1 };
                let next = (at.unwrap_or(0) + step) % links.len();
                self.show_editor(peer, links[next], cx);
            }
            COMPACT | COMPACT_ON | COMPACT_OFF => self.compact_window(peer, id, cx),
            RESTORE | EMPTY => self.window_editor(id, self.active, w, cx),
            // An editor that is alone has its own window already.
            MOVE if links.len() > 1 => self.spread(shown.as_slice(), false, w, cx),
            COPY => self.spread(shown.as_slice(), true, w, cx),
            COPY_GROUP => self.spread(&links, true, w, cx),
            _ => {}
        }
    }

    /// Open a new window with editors of another one.
    fn spread(&mut self, links: &[u64], copy: bool, w: &mut Window, cx: &mut Context<Self>) {
        let look: Look = self.new_window_look(w, cx);
        let shown = self.detached.windows.iter().filter_map(|peer| peer.shown);
        let shown: Vec<_> = shown.collect();
        let mut wanted = Vec::new();
        for id in links {
            if !self.take_text(*id, w, cx) {
                return;
            }
            let link = self.detached.get(*id).unwrap();
            let model = self.editor_index(&link.source);
            if !model.is_some_and(|model| self.can_detach(model, cx)) {
                return self.message("info", opening::BUSY, cx);
            }
            wanted.push(Wanted {
                source: link.source.clone(),
                view_id: link.view_id.filter(|_| !copy),
                position: Some(Position::capture(link.input.read(cx))),
                shown: shown.contains(id),
            });
            if !copy {
                self.detached.drop_link(*id, true, cx);
            }
        }
        self.open_editor_window(wanted, look, w, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_counts_the_editors_that_stay() {
        assert!(stays(1).starts_with("1 editor stays here."));
        assert!(stays(3).starts_with("3 editors stay here."));
    }

    #[test]
    fn commands_about_a_window_need_one() {
        for id in [MOVE, COPY, MOVE_GROUP, COPY_GROUP, EMPTY] {
            assert!(handles(id) && !needs_window(id));
        }
        for id in [RESTORE, COMPACT, COMPACT_ON, COMPACT_OFF, FOCUS, RETURN] {
            assert!(handles(id) && needs_window(id));
        }
        assert!(!handles("close"));
    }
}
