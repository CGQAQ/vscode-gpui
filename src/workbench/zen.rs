//! Per-window Zen Mode. Only visibility is temporary. Keep the underlying
//! editor options, webviews, terminals, layout sizes and document state intact.
mod fullscreen;

use super::*;
use gpui::{FocusHandle, KeyDownEvent};
use std::time::Instant;

pub(super) const TOGGLE: &str = "workbench.action.toggleZenMode";
pub(super) const EXIT: &str = "workbench.action.exitZenMode";
pub(super) const HIDE: &str = "workbench.action.zenHideEditorTabs";
pub(super) const SINGLE: &str = "workbench.action.zenShowEditorTab";
pub(super) const MULTIPLE: &str = "workbench.action.zenShowMultipleEditorTabs";

pub(super) fn command(id: &str) -> bool {
    matches!(id, TOGGLE | EXIT | HIDE | SINGLE | MULTIPLE)
}

#[derive(Clone, Copy)]
pub(super) struct Before {
    pub sidebar: bool,
    pub centered: bool,
    pub secondary: bool,
    pub bottom: bool,
}

#[derive(Default)]
pub(super) struct State {
    pub before: Option<Before>,
    pub escape: Option<(Instant, Option<FocusHandle>)>,
    fullscreen: fullscreen::Controller,
    requested: bool,
    center: bool,
}

impl Workbench {
    pub(super) fn observe_zen(window: &mut Window, cx: &mut Context<Self>) {
        cx.observe_window_bounds(window, |this, window, cx| {
            if this.zen.fullscreen.observe(window) && this.zen_active() {
                this.set_zen(false, window, cx);
            }
        })
        .detach();
        cx.observe_window_activation(window, |this, _, _| this.zen.escape = None)
            .detach();
    }

    pub(super) fn zen_active(&self) -> bool {
        self.zen.before.is_some()
    }

    pub(super) fn zen_option(&self, key: &str) -> bool {
        self.zen_active() && self.settings.get(&format!("zenMode.{key}"), "") != false
    }

    pub(super) fn tab_mode(&self) -> &'static str {
        if self.groups.is_compact(self.groups.front_window()) {
            return "none";
        }
        let mode = self.settings.get(
            if self.zen_active() {
                "zenMode.showTabs"
            } else {
                "workbench.editor.showTabs"
            },
            "",
        );
        match mode.as_str() {
            Some("none") => "none",
            Some("single") => "single",
            // An older version of this setting was on or off.
            _ if mode == false => "single",
            _ => "multiple",
        }
    }

    pub(super) fn activity_width(&self) -> f32 {
        if self.zen_option("hideActivityBar")
            || self.activity_bar() != arrangement::ActivityBar::Side
        {
            0.
        } else if self.compact_icons() {
            36. + self.rail_room()
        } else {
            48. + self.rail_room()
        }
    }

    pub(super) fn status_height(&self) -> f32 {
        if self.zen_option("hideStatusBar") || !self.status_shown() {
            0.
        } else {
            22.
        }
    }

    pub(super) fn zen_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> anyhow::Result<()> {
        let tabs = match id {
            TOGGLE | EXIT => {
                self.set_zen(id == TOGGLE && !self.zen_active(), w, cx);
                return Ok(());
            }
            HIDE => "none",
            SINGLE => "single",
            MULTIPLE => "multiple",
            _ => anyhow::bail!("Unknown Zen Mode command."),
        };
        let key = "zenMode.showTabs";
        self.write_preference(
            self.settings.workspace.get(key).is_some(),
            key,
            json!(tabs),
            cx,
        )
    }

    pub(super) fn set_zen(&mut self, enabled: bool, w: &mut Window, cx: &mut Context<Self>) {
        if enabled == self.zen_active() {
            return;
        }
        self.zen.escape = None;
        self.resizing = None;
        if let Some(saved) = self.zen.before.take() {
            self.sidebar_visible = saved.sidebar;
            self.secondary.visible = saved.secondary;
            self.bottom_visible = saved.bottom;
            self.centered.enabled = saved.centered;
            self.load_views();
        } else {
            self.zen.before = Some(Before {
                sidebar: self.sidebar_visible,
                secondary: self.secondary.visible,
                bottom: self.bottom_visible,
                centered: self.centered.enabled,
            });
            self.sidebar_visible = false;
            self.secondary.visible = false;
            self.bottom_visible = false;
            self.comments.in_zen = false;
            self.zen.center = self.zen_option("centerLayout");
            self.centered.enabled |= self.zen.center;
            self.clear_zen_overlays();
        }
        self.zen.requested = self.zen_option("fullScreen");
        (self.zen.fullscreen).set(self.zen.requested, self.frame.ways.own_space, w);
        self.sync_panels();
        self.sync_terminal_selection();
        self.focus_editor(w, cx);
        cx.notify();
    }

    fn clear_zen_overlays(&mut self) {
        if self.zen_option("hideStatusBar") {
            self.language_status.dismiss();
        }
        if self.zen_option("silentNotifications") {
            self.hide_minor_toasts();
        }
    }

    pub(super) fn refresh_zen(&mut self, cx: &mut Context<Self>) {
        let Some(saved) = self.zen.before else {
            return;
        };
        self.clear_zen_overlays();
        let center = self.zen_option("centerLayout");
        if center != self.zen.center {
            self.zen.center = center;
            self.centered.enabled = center || saved.centered;
        }
        if self.zen.requested != self.zen_option("fullScreen") {
            cx.spawn(async move |this, cx| {
                let _ = this.update_here(cx, |wb, w, _| {
                    wb.zen.requested = wb.zen_option("fullScreen");
                    (wb.zen.fullscreen).set(wb.zen.requested, wb.frame.ways.own_space, w);
                });
            })
            .detach();
        }
    }

    // Last in the Escape chain. A picker, suggestion, snippet, terminal or
    // other transient control must be able to consume Escape before Zen does.
    pub(super) fn zen_escape(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.zen_active()
            || event.keystroke.key != "escape"
            || event.keystroke.modifiers != Default::default()
            || event.is_held
            || w.default_prevented()
            || self
                .focused_terminal(w, cx)
                .is_some_and(|t| t.focus_handle(cx).is_focused(w))
        {
            return false;
        }
        let focus = w.focused(cx);
        if self
            .zen
            .escape
            .take()
            .is_some_and(|(at, prev)| prev == focus && at.elapsed() <= Duration::from_secs(5))
        {
            self.set_zen(false, w, cx);
        } else {
            self.zen.escape = Some((Instant::now(), focus));
        }
        true
    }
}
