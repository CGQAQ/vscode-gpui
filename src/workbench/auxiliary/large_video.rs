//! The button for the whole screen in the player of a video. The main window
//! has a box above its editors for that, and any other window is filled.
use super::*;

impl Workbench {
    pub(in crate::workbench) fn video_button(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let window = self.window_of_tab(ix);
        let id = self.tabs[ix].tab_id();
        let Some(peer) = self.auxiliary.peer_mut(window) else {
            return self.toggle_video(ix, w, cx);
        };
        let grows = peer.video.as_ref() != Some(&id);
        peer.video = grows.then(|| id.clone());
        self.tell_video(&id, grows, cx);
        if self.active != ix {
            self.activate(ix, w, cx);
        }
        cx.notify();
    }

    #[cfg(all(drawn_pages, feature = "smoke"))]
    pub(in crate::workbench) fn has_large_video(&self) -> bool {
        self.auxiliary
            .windows
            .iter()
            .any(|peer| peer.video.is_some())
    }

    /// The video that fills a window, as long as it is the active editor of
    /// it. The window is the one that is looked at.
    pub(in crate::workbench) fn large_video(
        &mut self,
        window: u64,
        cx: &mut Context<Self>,
    ) -> Option<usize> {
        let peer = self.auxiliary.peer_mut(window)?;
        let id = peer.video.take()?;
        let active = self.tabs.get(self.active).map(Tab::tab_id);
        if active.as_ref() != Some(&id) {
            self.tell_video(&id, false, cx);
            return None;
        }
        peer.video = Some(id);
        Some(self.active)
    }
}
