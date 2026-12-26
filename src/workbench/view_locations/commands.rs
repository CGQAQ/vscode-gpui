use super::*;
use moving::Subject;

const MOVE_VIEWS: &str = "vscode.moveViews";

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
    /// Change what a container shows, with a command.
    Choose(String),
}

impl Workbench {
    pub(in crate::workbench) fn pane_action(
        &mut self,
        action: &PaneAction,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            PaneAction::Toggle(view) if let Some(inner) = self.view_locations.at_home(view) => {
                self.toggle_at_home(inner, w, cx);
            }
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
            PaneAction::Choose(id) => self.execute(id),
            PaneAction::Count(id) => {
                self.change_places(|places| places.toggle_count(id), w, cx);
            }
        }
    }

    /// Every view has these commands.
    pub(in crate::workbench) fn view_command(
        &mut self,
        view: &str,
        op: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hidden = self.view_hidden(view);
        let name = view.to_owned();
        match op {
            "toggleVisibility" => self.pane_action(&PaneAction::Toggle(name), w, cx),
            "removeView" if !hidden => self.pane_action(&PaneAction::Toggle(name), w, cx),
            "resetViewLocation" => self.pane_action(&PaneAction::Reset(name), w, cx),
            _ => {}
        }
    }

    /// Show the view of a command and leave the keyboard where it is.
    pub(in crate::workbench) fn show_view_only(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // The commands that also hide a view don't have its name.
        let id = match id {
            "workbench.actions.view.problems" => "workbench.panel.markers.view.open",
            "workbench.action.output.toggleOutput" => "workbench.panel.output.open",
            "workbench.debug.action.toggleRepl" => "workbench.panel.repl.view.open",
            "workbench.action.terminal.toggleTerminal" => "terminal.open",
            id => id,
        };
        if !id.ends_with(".open") && !id.ends_with(".focus") {
            return false;
        }
        if self.place_command(id, &json!({"preserveFocus": true}), w, cx) {
            return true;
        }
        // The other views have a command of their own, which takes the keyboard.
        let own = menus::user::alias(id).unwrap_or(id);
        let own = COMMANDS.iter().find(|entry| entry.0 == own);
        let Some(&(own, _, _)) = own.filter(|_| !id.starts_with("workbench.action.")) else {
            return false;
        };
        let before = w.focused(cx);
        self.command(&Cmd(own), w, cx);
        if let Some(before) = before {
            w.focus(&before, cx);
        }
        true
    }

    /// The commands that each view and each container of Code has. Those of
    /// extensions reach their views by another way.
    pub(in crate::workbench) fn place_command(
        &mut self,
        id: &str,
        arg: &Value,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if id == MOVE_VIEWS {
            self.move_named(arg, w, cx);
            return true;
        }
        let Some((name, op)) = id.rsplit_once('.') else {
            return false;
        };
        let layout = &self.view_locations;
        if op == "resetViewContainerLocation" && layout.known(name) {
            self.move_container(name, layout.usual_side(name), w, cx);
            self.show_stack(name, w, cx);
            return true;
        }
        if Inner::of_view(name).is_none() && Bottom::of_view(name).is_none() {
            return false;
        }
        match op {
            "open" | "focus" => self.present_view(name, arg["preserveFocus"] == true, w, cx),
            "toggleVisibility" | "removeView" | "resetViewLocation" => {
                self.view_command(name, op, w, cx);
            }
            _ => return false,
        }
        true
    }

    /// An extension moves views to a container. As in VS Code, it hears
    /// nothing about those that are not here.
    fn move_named(&mut self, arg: &Value, w: &mut Window, cx: &mut Context<Self>) {
        let Some(to) = arg["destinationId"].as_str() else {
            return;
        };
        let layout = &self.view_locations;
        if !layout.takes_views(to) {
            return;
        }
        let views = arg["viewIds"].as_array().into_iter().flatten();
        let views = views.filter_map(Value::as_str);
        let views: Vec<_> = (views
            .filter(|view| layout.record(view).is_some() && !layout.fixed(view)))
        .map(str::to_owned)
        .collect();
        match views.is_empty() {
            true => self.show_stack(to, w, cx),
            false => self.move_views(&views, &To::Container(to.to_owned()), &Spot::End, w, cx),
        }
    }
}
