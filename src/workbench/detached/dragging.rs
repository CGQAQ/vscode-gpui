//! A tab that is dragged out of the window opens in one of its own there, or
//! goes into the editor window below the pointer.
use super::opening::Look;
use super::*;
use gpui::{Modifiers, Pixels, Point};

pub(in crate::workbench) const DRAG_OPENS: &str = "workbench.editor.dragToOpenWindow";

/// The top left corner of a new window, so that the pointer is on its title.
const GRIP: [f32; 2] = [120., 17.];

/// Alt, or Option, turns the setting around while it is held.
pub(in crate::workbench) fn opens_window(setting: &Value, modifiers: Modifiers) -> bool {
    (setting != false) != modifiers.alt
}

impl Workbench {
    /// `at` is where the pointer is in this window, outside its edges.
    pub(in crate::workbench) fn drop_tab_outside(
        &mut self,
        ix: usize,
        copy: bool,
        at: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !opens_window(self.settings.get(DRAG_OPENS, ""), w.modifiers()) {
            return;
        }
        // A tab that stands for an editor in another window stays.
        if self.detaching_tab(ix) && !copy {
            return;
        }
        let wanted = match self.wanted(ix, copy, cx) {
            Ok(wanted) => wanted,
            Err(why) => return self.message("info", why, cx),
        };
        #[cfg(windows)]
        let at = at * crate::webview::zoom(w) as f32;
        let at = w.bounds().origin + at;
        let point = [f32::from(at.x), f32::from(at.y)];
        let below = (self.detached.windows.iter().rev()).find(|peer| peer.placement.holds(point));
        if let Some(peer) = below.map(|peer| peer.id) {
            self.attach_editor(peer, wanted, w, cx);
            return;
        }
        let look = Look {
            placement: Placement::under(at, GRIP, size(px(880.), px(620.)), cx),
            compact: false,
            saved: None,
        };
        self.open_editor_window(vec![wanted], look, w, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_does_the_opposite_of_the_setting() {
        let alt = Modifiers {
            alt: true,
            ..Default::default()
        };
        for (setting, held, opens) in [
            (Value::Null, false, true),
            (json!(true), true, false),
            (json!(false), false, false),
            (json!(false), true, true),
        ] {
            let keys = if held { alt } else { Modifiers::default() };
            assert_eq!(opens_window(&setting, keys), opens);
        }
    }
}
