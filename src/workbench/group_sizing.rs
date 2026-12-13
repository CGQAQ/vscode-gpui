use super::*;
use gpui::App;

pub(super) const MAXIMIZE: &str = "workbench.action.toggleMaximizeEditorGroup";
pub(super) const MAXIMIZE_HIDE: &str = "workbench.action.maximizeEditorHideSidebar";
pub(super) const EXPAND: &str = "workbench.action.minimizeOtherEditors";
pub(super) const EXPAND_HIDE: &str = "workbench.action.minimizeOtherEditorsHideSidebar";
pub(super) const TOGGLE: &str = "workbench.action.toggleEditorWidths";
pub(super) const EVEN: &str = "workbench.action.evenEditorWidths";
pub(super) const BIGGER: &str = "workbench.action.increaseViewSize";
pub(super) const SMALLER: &str = "workbench.action.decreaseViewSize";
pub(super) const WIDER: &str = "workbench.action.increaseViewWidth";
pub(super) const NARROWER: &str = "workbench.action.decreaseViewWidth";
pub(super) const TALLER: &str = "workbench.action.increaseViewHeight";
pub(super) const SHORTER: &str = "workbench.action.decreaseViewHeight";

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        MAXIMIZE
            | MAXIMIZE_HIDE
            | EXPAND
            | EXPAND_HIDE
            | TOGGLE
            | EVEN
            | BIGGER
            | SMALLER
            | WIDER
            | NARROWER
            | TALLER
            | SHORTER
    )
}

// These handles track descendants, including extension views. Remember the
// previous focus when invoking Increase/Decrease View Size via the palette.
pub(super) struct Parts {
    pub primary: FocusHandle,
    pub secondary: FocusHandle,
    pub panel: FocusHandle,
    pub previous: Option<gpui::WeakFocusHandle>,
}
impl Parts {
    pub fn new(cx: &App) -> Self {
        Self {
            primary: cx.focus_handle(),
            secondary: cx.focus_handle(),
            panel: cx.focus_handle(),
            previous: None,
        }
    }
}

impl Workbench {
    pub(super) fn sizing_available(&self, id: &str) -> bool {
        match id {
            MAXIMIZE | EXPAND => self.groups.split(),
            EXPAND_HIDE => self.groups.split() || self.sidebar_visible || self.secondary.visible,
            MAXIMIZE_HIDE => {
                (self.groups.split() && !self.groups.maximized())
                    || self.sidebar_visible
                    || self.secondary.visible
            }
            _ => true,
        }
    }

    pub(super) fn size_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.resizing = None;
        if matches!(id, MAXIMIZE_HIDE | EXPAND_HIDE) {
            if id == MAXIMIZE_HIDE && self.tabs.is_empty() {
                return;
            }
            self.sidebar_visible = false;
            self.secondary.visible = false;
            self.sync_panels();
            self.focus_editor(w, cx);
        }
        match id {
            MAXIMIZE => self.groups.set_maximized(!self.groups.maximized()),
            MAXIMIZE_HIDE => self.groups.set_maximized(true),
            EXPAND | EXPAND_HIDE => self.groups.expand(),
            TOGGLE if !self.groups.expanded() => self.groups.expand(),
            EVEN | TOGGLE => self.groups.even(),
            _ => self.resize_part(id, w, cx),
        }
        self.clamp_parts(w);
        cx.notify();
    }

    fn resize_part(&mut self, id: &str, w: &Window, cx: &App) {
        let step = if matches!(id, SMALLER | NARROWER | SHORTER) {
            -60.
        } else {
            60.
        };
        if matches!(id, BIGGER | SMALLER) {
            if self.sidebar_visible && self.parts.primary.contains_focused(w, cx) {
                self.sidebar_width = (self.sidebar_width + step).max(155.);
                return;
            }
            if self.secondary.visible && self.parts.secondary.contains_focused(w, cx) {
                self.secondary.width = (self.secondary.width + step).max(260.);
                return;
            }
            if self.bottom_visible && self.parts.panel.contains_focused(w, cx) {
                self.resize_panel_by(step, w);
                return;
            }
        }
        let delta = match id {
            WIDER | NARROWER => [step, 0.],
            TALLER | SHORTER => [0., step],
            _ => [step, step],
        };
        self.groups.set_maximized(false);
        self.groups.cancel_expansion();
        let (_, mut extent) = self.editor_area(w);
        if let Some(widths) = self.centered_widths(extent[0]) {
            extent[0] = widths.editor;
        }
        let group = self.groups.focused();
        let [x, y] = self.groups.layout.resize_group(group, extent, delta);
        // Try the surrounding workbench only on axes the group couldn't resize.
        if !x && delta[0] != 0. {
            let mut remaining = delta[0];
            if self.bottom_visible && self.panel_position().vertical() {
                remaining += self.resize_panel_by(-remaining, w);
            }
            if self.secondary.visible {
                let width = (self.secondary.width - remaining).max(260.);
                remaining -= self.secondary.width - width;
                self.secondary.width = width;
            }
            if self.sidebar_visible {
                self.sidebar_width = (self.sidebar_width - remaining).max(155.);
            }
        }
        if !y && delta[1] != 0. && self.bottom_visible && !self.panel_position().vertical() {
            self.resize_panel_by(-delta[1], w);
        }
    }
}
