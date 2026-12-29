//! The search fields of all trees but Explorer and Outline, and the letters
//! that go to a row in them. Each tree only tells the names of its rows.
use super::*;
use std::collections::HashMap;
use type_ahead::TypeAhead;

#[derive(Default)]
struct Search {
    /// Made when the field opens for the first time.
    input: Option<(Entity<InputState>, gpui::Subscription)>,
    open: bool,
    text: String,
    /// The settings count until a button changes these.
    fuzzy: Option<bool>,
    filter: Option<bool>,
}

#[derive(Default)]
pub(in crate::workbench) struct Searches {
    all: HashMap<String, Search>,
    typed: TypeAhead,
    /// The list that the letters go to.
    typing: Option<List>,
}

/// Whether the tree has a field that comes from here. In VS Code, the other
/// ones have none, or no names to look for.
fn has_field(list: List) -> bool {
    supports(list)
        && !matches!(
            list,
            List::Files | List::Outline | List::Search | List::Calls | List::Problems
        )
}

/// What `listSupportsFind` says. Some trees say so and have no field.
pub(in crate::workbench) fn supports(list: List) -> bool {
    !matches!(
        list,
        List::Editors | List::Comments | List::Extensions(_) | List::Tests
    )
}

impl Workbench {
    /// The name of a list that stays while others come and go.
    fn search_id(&self, list: List) -> Option<String> {
        Some(match list {
            List::Tree(ix) => format!("tree {}", self.trees.get(ix)?.0.id),
            list => format!("{list:?}"),
        })
    }

    fn list_of(&self, id: &str) -> Option<List> {
        let trees = (0..self.trees.len()).map(List::Tree);
        let pages = self.tabs.iter().filter_map(|tab| match tab {
            Tab::Changes(page) => Some(List::Listed(page.id)),
            _ => None,
        });
        let own = [
            List::Changes,
            List::Graph,
            List::Timeline,
            List::Refactor,
            List::Crumbs,
            List::Values(Pane::Variables),
            List::Values(Pane::Watch),
            List::Values(Pane::Hover),
            List::Stack,
            List::Points,
            List::Scripts,
            List::Coverage,
            List::References,
        ];
        let mut all = own.into_iter().chain(trees).chain(pages);
        all.find(|list| self.search_id(*list).as_deref() == Some(id))
    }

    /// The search of a tree while its field is open.
    fn search_of(&self, list: List) -> Option<&Search> {
        if self.lists.searches.all.is_empty() {
            return None;
        }
        let search = self.lists.searches.all.get(&self.search_id(list)?)?;
        search.open.then_some(search)
    }

    pub(in crate::workbench) fn is_searching(&self, list: List) -> bool {
        match list {
            List::Files => self.explorer.find.open,
            List::Outline => self.outline.find.open,
            list => self.search_of(list).is_some(),
        }
    }

    /// The field above a tree, if somebody has opened it.
    pub(in crate::workbench) fn field_of(&self, list: List) -> Option<&Entity<InputState>> {
        match list {
            List::Files => Some(&self.explorer.find.input),
            List::Outline => Some(&self.outline.find.input),
            list => {
                let search = self.lists.searches.all.get(&self.search_id(list)?)?;
                search.input.as_ref().map(|(input, _)| input)
            }
        }
    }

    pub(in crate::workbench) fn search_focused(&self, list: List, w: &Window, cx: &App) -> bool {
        let field = self.field_of(list);
        field.is_some_and(|field| field.focus_handle(cx).is_focused(w))
    }

    /// The tree whose field has the keyboard.
    pub(in crate::workbench) fn focused_tree_field(&self, w: &Window, cx: &App) -> Option<List> {
        let ids = self.lists.searches.all.iter();
        let open = ids.filter(|(_, search)| search.open);
        let others = open.filter_map(|(id, _)| self.list_of(id));
        let mut lists = [List::Files, List::Outline].into_iter().chain(others);
        lists.find(|list| self.search_focused(*list, w, cx))
    }

    /// What someone looks for in a tree.
    pub(in crate::workbench) fn query(&self, list: List) -> Option<Query> {
        let search = self.search_of(list)?;
        let fuzzy = self.finds_fuzzy(search.fuzzy);
        Query::new(&search.text, fuzzy, self.hides_rest(search.filter))
    }

    /// The buttons that are on: only matches, and letters that are spread out.
    pub(in crate::workbench) fn search_modes(&self, list: List) -> (bool, bool) {
        match list {
            List::Files => (self.filters_files(), self.files_fuzzy()),
            List::Outline => (
                self.outline.memory.filter_on_type,
                self.finds_fuzzy(self.outline.find.fuzzy),
            ),
            list => {
                let search = self.search_of(list);
                let chosen = search.map_or((None, None), |search| (search.filter, search.fuzzy));
                (self.hides_rest(chosen.0), self.finds_fuzzy(chosen.1))
            }
        }
    }

    /// The texts of all rows, for a search and for letters.
    pub(in crate::workbench) fn row_names(&self, list: List) -> Vec<Names> {
        match list {
            List::Changes => {
                let rows = self.changes.rows.iter();
                rows.map(|row| self.change_names(row)).collect()
            }
            List::Graph => {
                let rows = self.graph.rows.iter();
                rows.map(|row| self.graph.names(row)).collect()
            }
            List::Timeline => {
                let rows = self.timeline.rows.iter();
                rows.map(|row| vec![row.title().to_owned()]).collect()
            }
            List::Refactor => self.refactor.live.as_ref().map_or(vec![], |live| {
                live.rows.iter().map(|row| live.names(*row)).collect()
            }),
            List::Crumbs => self.crumb_names(),
            List::Tree(ix) => self.trees.get(ix).map_or(vec![], |(tree, _)| {
                let rows = tree.rows.iter();
                rows.map(|row| vec![row.label.clone()]).collect()
            }),
            List::Listed(page) => self.multi_diff(page).map_or(vec![], |page| {
                let rows = self.contents_rows(page);
                let names = rows.iter().map(|row| self.contents_names(page, row));
                names.collect()
            }),
            List::Coverage => {
                let rows = self.coverage.tree.rows.iter();
                rows.map(coverage::Row::names).collect()
            }
            List::References => self.peek.as_ref().map_or(vec![], |peek| peek.all_names()),
            list => self.debug.names_of(list),
        }
    }

    /// The rows that match, where the keyboard stops.
    pub(in crate::workbench) fn stops(&self, list: List) -> Vec<usize> {
        let Some(query) = self.query(list) else {
            return vec![];
        };
        let names = self.row_names(list);
        (0..names.len())
            .filter(|row| query.finds(&names[*row]))
            .collect()
    }

    /// Whether to say that nothing was found. A closed row may have something
    /// inside, and in the list of a breadcrumb this stays unsaid.
    pub(in crate::workbench) fn finds_nothing(&self, list: List) -> bool {
        list != List::Crumbs
            && self.query(list).is_some()
            && self.stops(list).is_empty()
            && (self.lines(list).0.iter()).all(|line| !line.is_closed())
    }

    /// Give a tree its search, so that it hides the other rows or shows all.
    pub(in crate::workbench) fn sift_tree(&mut self, list: List) {
        let wanted = self.query(list).filter(|query| query.filter);
        match list {
            List::Changes => {
                self.changes.wanted = wanted;
                self.build_changes();
            }
            List::Graph => {
                self.graph.wanted = wanted;
                self.graph.fill();
            }
            List::Timeline => self.timeline.look_for(wanted),
            List::Refactor => {
                if let Some(live) = &mut self.refactor.live {
                    live.look_for(wanted);
                }
            }
            List::Crumbs => self.sift_crumbs(wanted),
            List::Tree(ix) => {
                if let Some((tree, _)) = self.trees.get_mut(ix) {
                    tree.look_for(wanted.as_ref());
                }
            }
            List::Listed(page) => self.sift_contents(page, wanted),
            List::Coverage => self.coverage.look_for(wanted),
            List::References => {
                if let Some(peek) = &mut self.peek {
                    peek.wanted = wanted;
                }
            }
            list => {
                if let Some(slot) = self.debug.wanted(list) {
                    *slot = wanted;
                }
            }
        }
    }

    /// The settings may have changed.
    pub(in crate::workbench) fn sift_trees(&mut self) {
        let all = self.lists.searches.all.iter();
        let open: Vec<_> = all
            .filter(|(_, search)| search.open)
            .filter_map(|(id, _)| self.list_of(id))
            .collect();
        for list in open {
            self.sift_tree(list);
        }
    }

    /// The tree has new contents, and nobody looks for something in them.
    pub(in crate::workbench) fn forget_search(&mut self, list: List) {
        if let Some(id) = self.search_id(list) {
            self.lists.searches.all.remove(&id);
        }
    }

    /// Show what a search finds, and go to the first match from the selected
    /// row on.
    fn look_in_tree(&mut self, list: List, cx: &mut Context<Self>) {
        self.sift_tree(list);
        let at = self.lines(list).1;
        let stops = self.stops(list);
        let next = stops.iter().find(|row| Some(**row) >= at);
        if let Some(row) = next.or(stops.first()).copied().or(at) {
            if at == Some(row) {
                self.show_line(list, row);
            } else {
                self.go_to_line(list, row);
            }
        }
        cx.notify();
    }

    pub(super) fn find_in_tree(
        &mut self,
        list: List,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.search_id(list).filter(|_| has_field(list)) else {
            return;
        };
        let (filter, fuzzy) = self.search_modes(list);
        match id {
            FIND => {
                self.open_field(key, w, cx);
                if let Some(field) = self.field_of(list).cloned() {
                    field.update(cx, |field, cx| field.select_all(w, cx));
                    w.focus(&field.focus_handle(cx), cx);
                }
            }
            CLOSE => {
                self.leave_field(list, w, cx);
                if let Some(search) = self.lists.searches.all.get_mut(&key) {
                    search.open = false;
                }
            }
            MODE => self.lists.searches.all.entry(key).or_default().filter = Some(!filter),
            MATCH => self.lists.searches.all.entry(key).or_default().fuzzy = Some(!fuzzy),
            _ => return,
        }
        self.look_in_tree(list, cx);
    }

    /// The field has what it had when it was closed.
    fn open_field(&mut self, key: String, w: &mut Window, cx: &mut Context<Self>) {
        let mut all = std::mem::take(&mut self.lists.searches.all);
        // Some views and tabs are gone.
        all.retain(|id, _| self.list_of(id).is_some());
        self.lists.searches.all = all;
        let search = self.lists.searches.all.entry(key.clone()).or_default();
        search.open = true;
        if search.input.is_some() {
            return;
        }
        let input = cx.new(|cx| InputState::new(w, cx));
        let changed = cx.subscribe_here(&input, w, move |app, input, event, w, cx| {
            if let InputEvent::PressEnter { .. } = event
                && let Some(list) = app.list_of(&key)
            {
                app.leave_field(list, w, cx);
            }
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let text = input.read(cx).value().to_string();
            let search = app.lists.searches.all.get_mut(&key);
            let Some(search) = search.filter(|search| search.text != text) else {
                return;
            };
            search.text = text;
            if let Some(list) = app.list_of(&key) {
                app.look_in_tree(list, cx);
            }
        });
        search.input = Some((input, changed));
    }

    /// Go on in the tree with the keyboard.
    fn leave_field(&mut self, list: List, w: &mut Window, cx: &mut Context<Self>) {
        let focus = self
            .focus_of(list)
            .filter(|_| self.search_focused(list, w, cx));
        if let Some(focus) = focus {
            w.focus(&focus, cx);
            cx.notify();
        }
    }

    /// Escape closes the field, and Down or Enter go on in the tree.
    pub(in crate::workbench) fn field_key(
        &mut self,
        event: &KeyDownEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = &event.keystroke;
        if self.picker.is_some() || key.modifiers.modified() {
            return false;
        }
        let field = self
            .focused_tree_field(w, cx)
            .filter(|list| has_field(*list));
        let Some(list) = field else {
            // In the tree, only Escape is about the field.
            let list = self.focused_list(w).filter(|list| has_field(*list));
            let Some(list) = list.filter(|list| self.is_searching(*list)) else {
                return false;
            };
            if key.key != "escape" || self.takes_key(CLOSE, key, w, cx) {
                return false;
            }
            self.find_in(list, CLOSE, w, cx);
            return true;
        };
        match key.key.as_str() {
            // This closes the whole list.
            "escape" if list == List::Crumbs => {
                self.crumb_command("breadcrumbs.selectEditor", w, cx);
            }
            "escape" if !self.takes_key(CLOSE, key, w, cx) => self.find_in(list, CLOSE, w, cx),
            "down" | "enter" => self.leave_field(list, w, cx),
            _ => return false,
        }
        true
    }

    pub(super) fn arm_typing(&mut self, list: List) {
        self.lists.searches.typing = Some(list);
        self.lists.searches.typed.arm();
    }

    /// Whether a space belongs to the letters before it.
    pub(in crate::workbench) fn seeks_in(&self, list: List) -> bool {
        let searches = &self.lists.searches;
        searches.typing == Some(list) && searches.typed.started()
    }

    pub(in crate::workbench) fn stop_typing(&mut self) {
        self.lists.searches.typed = TypeAhead::default();
    }

    /// The row that a letter leads to, or `None` for another key.
    pub(in crate::workbench) fn type_in(
        &mut self,
        list: List,
        event: &KeyDownEvent,
    ) -> Option<Option<usize>> {
        event.keystroke.key_char.as_ref()?;
        let freely = self.types_freely();
        let names: Vec<_> = (self.row_names(list).into_iter())
            .map(|names| names.join(","))
            .collect();
        let at = self.lines(list).1;
        let searches = &mut self.lists.searches;
        if searches.typing != Some(list) {
            searches.typing = Some(list);
            searches.typed = TypeAhead::default();
        }
        searches.typed.go(event, &names, at, freely)
    }

    /// Go to the row that a letter leads to. Answers whether it was one.
    pub(in crate::workbench) fn type_to(
        &mut self,
        list: List,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(row) = self.type_in(list, event) else {
            return false;
        };
        if let Some(row) = row {
            self.go_to_line(list, row);
        }
        cx.notify();
        true
    }
}
