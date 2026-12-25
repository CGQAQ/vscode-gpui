//! Open editor switchers use the current window's tabs, never the file history.
//! While Control is held, navigation changes only the highlighted choice.
use super::*;

pub(super) const SHOW: &str = "workbench.action.showAllEditors";
pub(super) const SHOW_MRU: &str = "workbench.action.showAllEditorsByMostRecentlyUsed";
pub(super) const SHOW_GROUP: &str = "workbench.action.showEditorsInActiveGroup";
pub(super) const PREVIOUS: &str = "workbench.action.quickOpenPreviousRecentlyUsedEditor";
pub(super) const LAST: &str = "workbench.action.quickOpenLeastRecentlyUsedEditor";
pub(super) const PREVIOUS_GROUP: &str =
    "workbench.action.quickOpenPreviousRecentlyUsedEditorInGroup";
pub(super) const LAST_GROUP: &str = "workbench.action.quickOpenLeastRecentlyUsedEditorInGroup";

pub(super) fn handles(id: &str) -> bool {
    matches!(
        id,
        SHOW | SHOW_MRU | SHOW_GROUP | PREVIOUS | LAST | PREVIOUS_GROUP | LAST_GROUP
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Order {
    Appearance,
    Recent,
    Group,
}

impl Order {
    fn parse(query: &str) -> Option<(Self, &str)> {
        let rest = query.strip_prefix("edt ")?;
        if let Some(term) = rest.strip_prefix("active ") {
            Some((Self::Group, term))
        } else if let Some(term) = rest.strip_prefix("mru ") {
            Some((Self::Recent, term))
        } else {
            Some((Self::Appearance, rest))
        }
    }
}

pub(super) struct Editors {
    order: Order,
    /// The prefix is part of the text.
    pub quick_open: bool,
    held: bool,
    items: Vec<(usize, String)>,
}

impl Editors {
    pub fn prompt(&self) -> &'static str {
        match self.order {
            Order::Appearance => "Search open editors by group",
            Order::Recent => "Search recently used open editors",
            Order::Group => "Search open editors in the active group",
        }
    }

    pub fn term<'a>(&self, query: &'a str) -> &'a str {
        if self.quick_open
            && let Some((_, term)) = Order::parse(query)
        {
            return term;
        }
        query
    }

    // A replacement preview or a close can change the meaning of a numeric
    // index while this picker is visible. Never switch to an unrelated tab.
    pub fn resolve(&self, row: usize, app: &Workbench) -> Option<usize> {
        let (ix, id) = self.items.get(row)?;
        if app.tabs.get(*ix).is_some_and(|tab| tab.tab_id() == *id) {
            Some(*ix)
        } else {
            app.tabs.iter().position(|tab| tab.tab_id() == *id)
        }
    }

    pub fn choices(&self, app: &Workbench, mut add: impl FnMut(usize, &str, &str)) {
        for row in 0..self.items.len() {
            let Some(ix) = self.resolve(row, app) else {
                continue;
            };
            let Some(group) = app.groups.group_of(ix) else {
                continue;
            };
            let tab = &app.tabs[ix];
            let mut detail = format!("Group {}", group + 1);
            if ix == app.front_index() {
                detail.push_str(" · Active");
            }
            if app.groups.is_pinned(ix) {
                detail.push_str(" · Pinned");
            }
            if app.groups.is_preview(ix) {
                detail.push_str(" · Preview");
            }
            if app.has_changes(ix) {
                detail.push_str(" · Modified");
            }
            let resource = match tab {
                Tab::Virtual(doc) => doc.uri.clone(),
                Tab::Diff(diff, _) => diff.modified.clone(),
                Tab::Images(pair) => pair.modified.clone(),
                Tab::Extension(page) => page.listing.id.clone(),
                Tab::Web(view) => view.view_type.clone().unwrap_or_default(),
                Tab::Browser(page) => page.url.clone(),
                _ => {
                    let path = match tab {
                        Tab::Notebook(book) | Tab::Twin(book) => book.path.as_deref(),
                        _ => tab.path(),
                    };
                    path.map(|p| {
                        app.workspace
                            .project
                            .relative(p)
                            .to_string_lossy()
                            .into_owned()
                    })
                    .unwrap_or_default()
                }
            };
            if !resource.is_empty() && resource != tab.title() {
                detail.push_str(" · ");
                detail.push_str(&resource);
            }
            add(row, tab.title(), &detail);
        }
    }
}

impl Workbench {
    fn editors(&self, order: Order, quick_open: bool, held: bool) -> Picker {
        let items = self
            .groups
            .editor_order(order)
            .into_iter()
            .filter(|ix| !self.tabs[*ix].doc().is_some_and(|doc| doc.preloaded))
            .map(|ix| (ix, self.tabs[ix].tab_id()))
            .collect();
        Picker::Editors(Editors {
            order,
            quick_open,
            held,
            items,
        })
    }

    /// The list for `edt ` and the words behind it.
    pub(super) fn quick_editors(&self, query: &str) -> Picker {
        let order = Order::parse(query).map_or(Order::Appearance, |(order, _)| order);
        self.editors(order, true, false)
    }

    pub(super) fn editor_switch_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let order = match id {
            SHOW => Order::Appearance,
            SHOW_MRU | PREVIOUS | LAST => Order::Recent,
            SHOW_GROUP | PREVIOUS_GROUP | LAST_GROUP => Order::Group,
            _ => return false,
        };
        let cycle = matches!(id, PREVIOUS | PREVIOUS_GROUP | LAST | LAST_GROUP);
        let reverse = matches!(id, LAST | LAST_GROUP);
        let held = cycle && w.modifiers().control;
        if cycle && let Some(Picker::Editors(switcher)) = &mut self.picker {
            switcher.held |= held;
            self.move_choice(reverse, cx);
            return true;
        }
        let picker = self.editors(order, false, held);
        self.pick(picker, w, cx);
        if cycle {
            self.move_choice(reverse, cx);
            if held {
                // If Control was released between focusing the query and its
                // first paint, there may not yet have been a focus dispatch path.
                let owner = cx.weak_entity();
                w.on_next_frame(move |w, cx| {
                    if !w.modifiers().control {
                        let _ = owner.update(cx, |app, cx| app.finish_editor_switch(w, cx));
                    }
                });
            }
        }
        true
    }

    pub(super) fn move_choice(&mut self, previous: bool, cx: &mut Context<Self>) {
        if self
            .picker
            .as_ref()
            .and_then(Picker::input)
            .is_some_and(|input| input.options.disabled)
        {
            return;
        }
        if self.step_live(previous, cx) {
            return;
        }
        let count = self.choices.len();
        if count > 0 {
            // A rename prompt also lets the user cycle back to their typed text.
            let slots = count + usize::from(self.rename_session().is_some());
            let step = if previous { slots - 1 } else { 1 };
            let header = |ix: usize| self.choices.get(ix).is_some_and(|row| row.header);
            if !previous {
                // Without a selection, start with the first row.
                self.selected = self.selected.min(slots - 1);
            }
            for _ in 0..slots {
                self.selected = (self.selected + step) % slots;
                if !header(self.selected) {
                    break;
                }
            }
            self.choice_focused(cx);
            self.choice_scroll
                .scroll_to_item(self.selected.min(count - 1), ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    pub(super) fn finish_editor_switch(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if matches!(&self.picker,Some(Picker::Editors(p)) if p.held) {
            self.choose(self.selected, w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_open_prefixes_consume_only_complete_selector_words() {
        assert_eq!(Order::parse("edt"), None);
        assert_eq!(
            Order::parse("edt active file"),
            Some((Order::Group, "file"))
        );
        assert_eq!(
            Order::parse("edt mru src/main"),
            Some((Order::Recent, "src/main"))
        );
        assert_eq!(
            Order::parse("edt active.rs"),
            Some((Order::Appearance, "active.rs"))
        );
        assert_eq!(Order::parse("edt "), Some((Order::Appearance, "")));
    }
}
