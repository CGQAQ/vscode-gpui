//! The extension host owns provider items and sessions. The workbench only
//! needs one page of validated source locations and its keyboard selection.
use super::*;

pub(super) struct View {
    pub page: host::Hierarchy,
    pub focus: FocusHandle,
    pub scroll: UniformListScrollHandle,
    pub selected: usize,
    previous: Sidebar,
    was_visible: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Action {
    Direction(bool),
    Drill,
    Back,
    Close,
}

pub(super) fn command(id: &str) -> Option<(Option<bool>, Action)> {
    use Action::*;
    Some(match id {
        "editor.showIncomingCalls" => (Some(true), Direction(false)),
        "editor.showOutgoingCalls" => (Some(true), Direction(true)),
        "editor.showSupertypes" => (Some(false), Direction(false)),
        "editor.showSubtypes" => (Some(false), Direction(true)),
        "editor.refocusCallHierarchy" => (Some(true), Drill),
        "editor.refocusTypeHierarchy" => (Some(false), Drill),
        "editor.closeCallHierarchy" => (Some(true), Close),
        "editor.closeTypeHierarchy" => (Some(false), Close),
        "hierarchy.back" => (None, Back),
        _ => return None,
    })
}

impl host::Hierarchy {
    pub(super) fn allows(&self, (calls, action): (Option<bool>, Action)) -> bool {
        calls.is_none_or(|value| value == self.calls)
            && match action {
                Action::Direction(reverse) => self.root.is_some() && self.reverse != reverse,
                Action::Drill => !self.items.is_empty(),
                Action::Back => self.back,
                Action::Close => true,
            }
    }

    pub(super) fn title(&self) -> &'static str {
        if self.calls {
            "CALL HIERARCHY"
        } else {
            "TYPE HIERARCHY"
        }
    }

    fn request(&self, action: Action, selected: usize) -> Value {
        let op = match action {
            Action::Direction(_) => "direction",
            Action::Drill => "drill",
            Action::Back => "back",
            Action::Close => "close",
        };
        let mut event =
            json!({"type":"hierarchy","session":self.session,"revision":self.revision,"op":op});
        match action {
            Action::Direction(reverse) => event["reverse"] = json!(reverse),
            Action::Drill => event["index"] = json!(selected),
            _ => {}
        }
        event
    }
}

impl Workbench {
    pub(super) fn reset_hierarchy(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.hierarchy.take() else {
            return;
        };
        if self.sidebar == Sidebar::Hierarchy {
            self.sidebar = self.view_locations.primary_or_fallback(view.previous);
            self.sidebar_visible &= view.was_visible;
            self.focus_editor(w, cx);
        }
        cx.notify();
    }

    pub(super) fn update_hierarchy(
        &mut self,
        page: host::Hierarchy,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = &mut self.hierarchy
            && view.page.session == page.session
        {
            if page.revision <= view.page.revision {
                return;
            }
            view.selected = 0;
            view.scroll = Default::default();
            view.page = page;
            cx.notify();
            return;
        }
        // Contributed views can be unregistered or renumbered while browsing.
        let previous = match self.sidebar {
            Sidebar::Tree(_) | Sidebar::Contributed(_) | Sidebar::Hierarchy => Sidebar::Explorer,
            side => side,
        };
        self.hierarchy = Some(View {
            previous,
            was_visible: self.sidebar_visible,
            page,
            selected: 0,
            focus: cx.focus_handle().tab_stop(true),
            scroll: Default::default(),
        });
        self.show_side(Sidebar::Hierarchy, w, cx);
    }

    pub(super) fn hierarchy_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(cmd) = command(id)
            && let Some(view) = &self.hierarchy
            && view.page.allows(cmd)
        {
            self.send(view.page.request(cmd.1, view.selected));
            if cmd.1 != Action::Close {
                self.show_side(Sidebar::Hierarchy, w, cx);
            }
        }
    }

    pub(super) fn hierarchy_row_action(
        &mut self,
        index: Option<usize>,
        drill: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = &mut self.hierarchy else {
            return;
        };
        let item = match index {
            None => view.page.root.as_ref(),
            Some(index) => {
                if index >= view.page.items.len() {
                    return;
                }
                view.selected = index;
                view.page.items.get(index)
            }
        };
        let Some(item) = item else { return };
        if drill || view.page.root.is_none() {
            let id = if view.page.calls {
                "editor.refocusCallHierarchy"
            } else {
                "editor.refocusTypeHierarchy"
            };
            self.hierarchy_command(id, w, cx);
            return;
        }
        let target = language::Target {
            path: item.path.clone(),
            start: item.symbol.start,
            end: item.symbol.end,
        };
        self.go_to_target(&target, w, cx);
    }

    pub(super) fn hierarchy_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(view) = &mut self.hierarchy else {
            return false;
        };
        if self.sidebar != Sidebar::Hierarchy
            || !self.sidebar_visible
            || self.picker.is_some()
            || !view.focus.is_focused(w)
            || event.keystroke.modifiers != Default::default()
        {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let selected = view.selected;
        match key {
            "up" | "down" if !view.page.items.is_empty() => {
                view.selected = if key == "up" {
                    selected.saturating_sub(1)
                } else {
                    (selected + 1).min(view.page.items.len() - 1)
                };
                view.scroll
                    .scroll_to_item(view.selected, ScrollStrategy::Nearest);
            }
            "right" | "enter" => self.hierarchy_row_action(Some(selected), key == "right", w, cx),
            "left" | "backspace" => self.hierarchy_command("hierarchy.back", w, cx),
            "escape" => {
                let request = view.page.request(Action::Close, selected);
                self.send(request);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_keep_utf16_selections_and_send_only_session_scoped_actions() {
        let message = json!({
            "type":"hierarchy", "session":42, "revision":5, "calls":true,
            "reverse":false, "loading":false, "back":false,
            "root":{"name":"root", "kind":11, "path":"main.js",
                "start":{"line":0,"character":3}, "end":{"line":0,"character":7}},
            "items":[{"name":"child", "kind":11, "path":"other.js",
                "start":{"line":1,"character":3}, "end":{"line":1,"character":7}}]
        });
        let host::Event::Hierarchy(mut page) = serde_json::from_value(message).unwrap() else {
            panic!("expected a hierarchy page")
        };
        assert_eq!(
            page.items[0].symbol.end,
            Pos {
                line: 1,
                character: 7
            }
        );
        assert!(page.allows(command("editor.showOutgoingCalls").unwrap()));
        assert!(!page.allows(command("editor.showIncomingCalls").unwrap()));
        assert!(!page.allows(command("editor.refocusTypeHierarchy").unwrap()));
        assert!(!page.allows(command("hierarchy.back").unwrap()));
        assert_eq!(
            page.request(Action::Drill, 0),
            json!({
                "type":"hierarchy","session":42,"revision":5,"op":"drill","index":0
            })
        );
        page.calls = false;
        page.reverse = true;
        page.items.clear();
        assert!(!page.allows(command("editor.refocusTypeHierarchy").unwrap()));
        assert!(page.allows(command("editor.showSupertypes").unwrap()));
        assert!(!page.allows(command("editor.showSubtypes").unwrap()));
        assert!(page.allows(command("editor.closeTypeHierarchy").unwrap()));
    }
}
