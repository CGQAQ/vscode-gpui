//! Tabs without a mouse. The active tab of each group is a stop for Tab, and
//! the arrow keys show the tab beside it.
use super::*;
use gpui::Keystroke;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Step {
    Before,
    After,
    First,
    Last,
}

fn step(key: &Keystroke) -> Option<Step> {
    if key.modifiers.modified() {
        return None;
    }
    Some(match key.key.as_str() {
        "left" | "up" => Step::Before,
        "right" | "down" => Step::After,
        "home" => Step::First,
        "end" => Step::Last,
        _ => return None,
    })
}

/// It stops at both ends.
fn target(tabs: &[usize], at: usize, step: Step) -> Option<usize> {
    let at = tabs.iter().position(|ix| *ix == at)?;
    let next = match step {
        Step::Before => at.checked_sub(1)?,
        Step::After => at + 1,
        Step::First => 0,
        Step::Last => tabs.len().checked_sub(1)?,
    };
    tabs.get(next).copied()
}

/// The tab of a group keeps this name when another one becomes the active one.
fn stop(group: u64) -> SharedString {
    format!("tab-{group}").into()
}

/// The button in the active tab.
fn button(group: u64) -> SharedString {
    format!("tab-button-{group}").into()
}

impl Workbench {
    /// Whether the active tab of a group shows that it has the keyboard.
    pub(super) fn tab_ring(&self, group: usize) -> bool {
        self.reached(&stop(self.groups.id(group)))
    }

    /// Let the keyboard reach the active tab. A click leaves it where it is.
    pub(super) fn keyed_tab(
        &self,
        item: Stateful<Div>,
        group: usize,
        ix: usize,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = self.groups.id(group);
        let focus = self.parts.links.focus(stop(id), cx);
        item.track_focus(&focus)
            .on_any_mouse_down(|_, w, _| w.prevent_default())
            .on_key_down(cx.listener(move |app, event: &KeyDownEvent, w, cx| {
                if app.key_on_tab(ix, &event.keystroke, w, cx) {
                    cx.stop_propagation();
                }
            }))
            .when(self.tab_ring(group), |s| s.child(self.parts.links.mark()))
    }

    /// The frame of a tab with the keyboard. It is above everything in it.
    pub(super) fn tab_frame(&self, group: usize, cx: &gpui::App) -> Option<Div> {
        let color = theme::tint(cx, "focusBorder", 0x0078d4, 0x005fb8);
        let frame = div().absolute().inset(px(1.)).border_1();
        self.tab_ring(group).then(|| frame.border_color(rgb(color)))
    }

    /// Tab goes on from the active tab to the button in it.
    pub(super) fn keyed_tab_button(
        &self,
        item: Stateful<Div>,
        ix: usize,
        cx: &gpui::App,
    ) -> Stateful<Div> {
        match self.groups.group_of(ix) {
            Some(group) => self.in_header_as(button(self.groups.id(group)), item, cx),
            None => item,
        }
    }

    fn key_on_tab(
        &mut self,
        ix: usize,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(group) = self.groups.group_of(ix) else {
            return false;
        };
        let focus = self.parts.links.focus(stop(self.groups.id(group)), cx);
        let opens = matches!(key.key.as_str(), "enter" | "space");
        if opens && !key.modifiers.modified() && focus.is_focused(w) {
            self.groups.choose_alone(ix);
            self.activate(ix, w, cx);
            return true;
        }
        let Some(step) = step(key) else {
            return false;
        };
        let tabs = self.groups.indices(group).iter().copied();
        let tabs: Vec<_> = tabs.filter(|ix| !self.passing(*ix)).collect();
        if let Some(next) = target(&tabs, ix, step) {
            self.activate(next, w, cx);
            if let Some(ix) = self.groups.selected(group) {
                self.groups.choose_alone(ix);
            }
            // The editor is there, but the keyboard stays with the tabs.
            w.focus(&focus, cx);
        }
        true
    }

    /// The tab with the keyboard, also if its button has it.
    pub(in crate::workbench) fn tab_with_keys(&self, w: &Window) -> Option<usize> {
        let id = self.parts.links.focused(w)?;
        let mut groups = 0..self.groups.len();
        let group = groups.find(|group| {
            let own = self.groups.id(*group);
            id == stop(own) || id == button(own)
        })?;
        self.groups.selected(group)
    }

    /// Tab may come to a tab that was scrolled away.
    pub(super) fn reveal_reached_tab(&self, group: usize) {
        if self.parts.links.enters(&stop(self.groups.id(group)))
            && let Some(ix) = self.groups.selected(group)
            && let Some(slot) = (self.groups.indices(group).iter()).position(|own| *own == ix)
        {
            self.groups.reveal(group, slot);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_go_from_tab_to_tab_and_stop_at_the_ends() {
        let go = |at: usize, key: &'static str| {
            let step = step(&Keystroke::parse(key).unwrap())?;
            target(&[4, 7, 5], at, step)
        };
        assert_eq!((go(7, "left"), go(7, "right")), (Some(4), Some(5)));
        assert_eq!((go(7, "up"), go(7, "down")), (Some(4), Some(5)));
        assert_eq!((go(7, "home"), go(7, "end")), (Some(4), Some(5)));
        assert_eq!((go(4, "left"), go(5, "right")), (None, None));
        // They do something else, or nothing.
        for key in ["ctrl-right", "shift-right", "alt-left", "pagedown", "a"] {
            assert_eq!(go(7, key), None, "{key}");
        }
        assert_eq!(target(&[], 1, Step::Last), None);
    }

    #[test]
    fn a_button_is_no_tab() {
        let id = stop(12);
        assert_ne!(id, button(12));
        assert!(!button(12).starts_with(&format!("{id}-")));
    }
}
