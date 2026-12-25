//! Keys that go back and forth between the parts of a view, such as a filter
//! and its list.
use super::*;
use gpui::{App, Keystroke};
use page_keys::Entry;
use repl::Part;

pub(super) const PREVIOUS: &str = "widgetNavigation.focusPrevious";
pub(super) const NEXT: &str = "widgetNavigation.focusNext";

pub(super) const KEYS: &[Entry] = &[
    Entry::new(
        PREVIOUS,
        "cmd-up",
        "navigableContainerFocused && (!listFocus || listScrollAtTop)",
    ),
    Entry::new(
        NEXT,
        "cmd-down",
        "navigableContainerFocused && (!listFocus || listScrollAtBottom)",
    ),
];

pub(super) fn handles(id: &str) -> bool {
    matches!(id, PREVIOUS | NEXT)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum View {
    Problems,
    Comments,
    Tests,
    Extensions,
    Shortcuts,
    Settings,
}

enum Focused {
    /// A view with a field above a list, and whether the field has the keyboard.
    Two(View, bool),
    Console(Part),
}

impl Workbench {
    fn part_in_view(&self, w: &Window, cx: &App) -> Option<Focused> {
        let field = |input: &Entity<InputState>| input.focus_handle(cx).is_focused(w);
        if self.tab_open(Bottom::Debug)
            && let Some(part) = self.repl.part(w, cx)
        {
            return Some(Focused::Console(part));
        }
        let problems = self.problems_visible().then_some((
            View::Problems,
            field(&self.problem_view.query),
            self.problem_view.focus.is_focused(w),
        ));
        let comments = self.tab_open(Bottom::Comments).then_some((
            View::Comments,
            field(&self.comments.query),
            self.comments.focus.is_focused(w),
        ));
        let tests = self.side_visible(Sidebar::Testing).then_some((
            View::Tests,
            field(&self.test_filter.query),
            self.test_tree.focus.is_focused(w),
        ));
        let extensions = self.side_visible(Sidebar::Extensions).then(|| {
            let list = self.focused_shelf(w).is_some();
            (View::Extensions, field(&self.gallery.query), list)
        });
        let page = match self.tabs.get(self.active) {
            Some(Tab::Shortcuts(page)) => {
                let list = page.focus.contains_focused(w, cx);
                Some((View::Shortcuts, field(&page.query), list))
            }
            Some(Tab::Settings(page)) => {
                let mut places = [&page.focus, &page.contents_focus].into_iter();
                let list = places.any(|place| place.contains_focused(w, cx));
                Some((View::Settings, field(&page.filter), list))
            }
            _ => None,
        };
        let views = [problems, comments, tests, extensions, page];
        let found = views
            .into_iter()
            .flatten()
            .find(|(_, field, list)| *field || *list);
        found.map(|(view, field, _)| Focused::Two(view, field))
    }

    pub(super) fn parts_context(
        &self,
        w: &Window,
        cx: &App,
    ) -> impl Iterator<Item = (&'static str, bool)> + use<> {
        let list = self.page_list(w);
        let (top, bottom) = (list.as_ref()).map_or((false, false), list_commands::ends);
        [
            (
                "navigableContainerFocused",
                self.part_in_view(w, cx).is_some(),
            ),
            ("listFocus", list.is_some()),
            ("listScrollAtTop", top),
            ("listScrollAtBottom", bottom),
        ]
        .into_iter()
    }

    /// The list of a page with the keyboard. Views have their own.
    pub(super) fn page_list(&self, w: &Window) -> Option<UniformListScrollHandle> {
        let list = match self.tabs.get(self.active)? {
            Tab::Shortcuts(page) => page.list(w),
            Tab::Settings(page) => page.list(w),
            _ => None,
        };
        list.map(|(scroll, _, _)| scroll)
    }

    pub(super) fn parts_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        let on = id == NEXT;
        let (view, in_field) = match self.part_in_view(w, cx) {
            None => return,
            Some(Focused::Two(view, field)) => (view, field),
            Some(Focused::Console(part)) => {
                match part {
                    Part::Filter | Part::Find if on => w.focus(&self.repl.lines_focus, cx),
                    Part::Lines if on => w.focus(&self.repl.input.focus_handle(cx), cx),
                    Part::Lines => w.focus(&self.repl.filter_field.focus_handle(cx), cx),
                    Part::Input if !on => w.focus(&self.repl.lines_focus, cx),
                    _ => {}
                }
                return cx.notify();
            }
        };
        if in_field != on {
            return;
        }
        match (view, on) {
            (View::Problems, true) => self.focus_problems(w, cx),
            (View::Problems, false) => w.focus(&self.problem_view.query.focus_handle(cx), cx),
            (View::Comments, true) => self.focus_comment_list(w, cx),
            (View::Comments, false) => w.focus(&self.comments.query.focus_handle(cx), cx),
            (View::Tests, true) => w.focus(&self.test_tree.focus, cx),
            (View::Tests, false) => self.focus_test_filter(w, cx),
            (View::Extensions, true) => {
                self.focus_rows(w, cx);
            }
            (View::Extensions, false) => w.focus(&self.gallery.query.focus_handle(cx), cx),
            (View::Shortcuts, true) => self.shortcuts_command(menus::shortcuts::FOCUS, w, cx),
            (View::Shortcuts, false) => self.shortcuts_command(menus::shortcuts::SEARCH, w, cx),
            (View::Settings, true) => {
                self.settings_page_command(settings::keys::CATEGORIES, w, cx);
            }
            (View::Settings, false) => {
                self.settings_page_command(settings::keys::SEARCH, w, cx);
            }
        }
        cx.notify();
    }

    pub(super) fn parts_key(
        &mut self,
        key: &Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !matches!(key.key.as_str(), "up" | "down")
            || !key.modifiers.modified()
            || w.has_pending_keystrokes()
            || self.part_in_view(w, cx).is_none()
        {
            return false;
        }
        if let Some(id) = self.pressed_entry(KEYS, key, w, cx) {
            self.parts_command(id, w, cx);
            return true;
        }
        let is_scroll = key.modifiers == gpui::Modifiers::secondary_key(cx);
        let y = if key.key == "up" { 10. } else { -10. };
        let scrolls = is_scroll
            && (self.page_list(w)).is_some_and(|list| list_commands::scroll_by(&list, 0., y));
        if scrolls {
            cx.notify();
        }
        scrolls
    }
}
