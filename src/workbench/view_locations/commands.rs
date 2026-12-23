use super::*;
use moving::Subject;

/// What the menus of views and containers do.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) enum PaneAction {
    /// Show or hide a view.
    Toggle(String),
    /// Ask for the new place of a view.
    Move(String),
    /// Return a view to the container that its extension chose.
    Reset(String),
    /// Move a container to another part.
    Place(String, Side),
    /// Return a container to the part where it belongs.
    ResetPlace(String),
    /// Take a container out of its bar, or put it back.
    Hide(String),
    Keep(String),
    /// The same in the list of a bar. What comes back opens.
    List(String),
    /// Show or hide the number of a container.
    Count(String),
}

impl Workbench {
    pub(in crate::workbench) fn pane_action(
        &mut self,
        action: &PaneAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            PaneAction::Toggle(view) if self.view_locations.hidden(view) => {
                self.present_view(view, false, w, cx);
            }
            PaneAction::Toggle(view) if self.can_hide(view) => {
                let focused = self.view_locations.panes.focused.as_ref() == Some(view);
                self.hide_view(view, true, cx);
                if focused && let Some(kind) = self.view_locations.within(view) {
                    let side = self.view_locations.builtin_side(kind);
                    self.focus_view(kind.sidebar(), side, w, cx);
                }
            }
            PaneAction::Toggle(_) => {}
            PaneAction::Move(view) => self.ask_place(Subject::View(view.clone()), w, cx),
            PaneAction::Reset(view) => self.reset_view(view, w, cx),
            PaneAction::Place(id, side) => self.move_container(id, *side, w, cx),
            PaneAction::ResetPlace(id) => self.reset_container(id, w, cx),
            PaneAction::Hide(id) => self.hide_container(id, w, cx),
            PaneAction::Keep(id) => self.keep_container(id, w, cx),
            PaneAction::List(id) if self.view_locations.pinned(id) => {
                self.hide_container(id, w, cx);
            }
            PaneAction::List(id) => {
                self.keep_container(id, w, cx);
                self.show_stack(id, w, cx);
            }
            PaneAction::Count(id) => {
                self.change_places(|places| places.toggle_count(id), w, cx);
            }
        }
    }

    /// Every view of an extension has these commands.
    pub(in crate::workbench) fn view_command(
        &mut self,
        view: &str,
        op: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hidden = self.view_locations.hidden(view);
        let name = view.to_owned();
        match op {
            "toggleVisibility" => self.pane_action(&PaneAction::Toggle(name), w, cx),
            "removeView" if !hidden => self.pane_action(&PaneAction::Toggle(name), w, cx),
            "resetViewLocation" => self.pane_action(&PaneAction::Reset(name), w, cx),
            _ => {}
        }
    }
}
