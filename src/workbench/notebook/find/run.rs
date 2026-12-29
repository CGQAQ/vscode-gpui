//! What the commands and fields of the find box do.
use super::*;
use crate::workbench::locale::Hint;
use crate::workbench::tracked;
use document::Tracked;
use finder::template::Template;
use gpui_kit::component::input::RopeExt;

pub(super) const SHOW: &str = "notebook.find";
const HIDE: &str = "notebook.hideFind";
const NEXT: &str = "notebook.findNext.fromWidget";
const PREVIOUS: &str = "notebook.findPrevious.fromWidget";

/// How long a text stays before the history has it.
const SETTLED: Duration = Duration::from_millis(500);

/// Commands for keys. The command list leaves them out.
pub(in crate::workbench) fn is_local(id: &str) -> bool {
    matches!(id, SHOW | HIDE | NEXT | PREVIOUS)
}

pub(in crate::workbench::notebook) fn handles(id: &str) -> bool {
    is_local(id)
        || matches!(id, finder::FIND | finder::REPLACE | finder::CLOSE)
        || matches!(id, finder::NEXT | finder::PREVIOUS | finder::SCOPE)
        || matches!(id, finder::CASE | finder::WORD | finder::REGEX)
        || matches!(id, finder::KEEP_CASE)
        || matches!(id, finder::REPLACE_ONE | finder::REPLACE_ALL)
}

/// How the box opens.
#[derive(Clone, Copy)]
struct Start {
    /// Look for what the editor of the cell suggests.
    seeded: bool,
    replaces: bool,
    focus: Option<Field>,
}

/// Whether a selection has more than a part of one line.
fn is_large(editor: &EditorState) -> bool {
    let selections = editor.selections();
    let row = |at| editor.text().offset_to_point(at).row;
    selections.len() > 1 || (selections.iter()).any(|(range, _)| row(range.start) != row(range.end))
}

impl Find {
    fn new(filters: Filters, w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let field = |name: &'static str, w: &mut Window, cx: &mut Context<Workbench>| {
            cx.new(|cx| InputState::new(w, cx).hint(name, w, cx))
        };
        let (query, replacement) = (field("Find", w, cx), field("Replace", w, cx));
        let events = [&query, &replacement].map(|field| {
            cx.subscribe(field, |app, field, event: &InputEvent, cx| {
                app.find_field_event(&field, event, cx);
            })
        });
        Self {
            query,
            replacement,
            area: cx.focus_handle(),
            visible: false,
            replacing: false,
            options: Default::default(),
            filters,
            usual: filters,
            scope: None,
            text: String::new(),
            separators: String::new(),
            matcher: None,
            invalid: false,
            seen: BTreeMap::new(),
            hits: Vec::new(),
            current: None,
            seek: Seek::default(),
            settle: None,
            _events: events,
        }
    }

    pub(super) fn field(&self, field: Field) -> &Entity<InputState> {
        match field {
            Field::Replacement => &self.replacement,
            _ => &self.query,
        }
    }

    pub(super) fn focused(&self, w: &Window, cx: &App) -> Option<Field> {
        let fields = [Field::Query, Field::Replacement].into_iter();
        { fields }.find(|field| self.field(*field).focus_handle(cx).is_focused(w))
    }

    fn focus(&self, field: Field, w: &mut Window, cx: &mut App) {
        self.field(field).update(cx, |state, cx| {
            state.focus(w, cx);
            state.select_all(w, cx);
        });
    }

    /// Look for something else from now on.
    fn prepare(&mut self) {
        let is_empty = self.text.is_empty();
        let matcher = Matcher::new(&self.text, self.options, &self.separators);
        self.matcher = matcher.filter(|_| !is_empty);
        self.invalid = self.matcher.is_none() && !is_empty;
    }

    fn template(&self, cx: &App) -> Template {
        let text = self.replacement.read(cx).value();
        match self.options.regex {
            true => Template::parse(&text),
            false => Template::plain(&text),
        }
    }

    /// Whether the current match can be replaced. Outputs and formatted text
    /// cannot.
    pub(super) fn can_replace(&self) -> bool {
        self.current().is_some_and(|hit| hit.area == Area::Text)
    }

    pub(super) fn can_replace_all(&self) -> bool {
        !self.hits.is_empty() && self.hits.iter().all(|hit| hit.area == Area::Text)
    }

    /// The parts of the text of a cell that are searched.
    pub(super) fn areas(&self, text: &str) -> Vec<Range<usize>> {
        match &self.scope {
            Some(Scope::Text(_, ranges)) => within(text, ranges),
            _ => std::iter::once(0..text.len()).collect(),
        }
    }
}

/// Ranges that still fit into a text after it has changed.
pub(super) fn within(text: &str, ranges: &[Range<usize>]) -> Vec<Range<usize>> {
    let at = |at: usize| text.floor_char_boundary(at.min(text.len()));
    let ranges = ranges.iter().map(|range| at(range.start)..at(range.end));
    ranges.filter(|range| !range.is_empty()).collect()
}

impl Notebook {
    pub(in crate::workbench) fn finds(&self) -> bool {
        self.find.as_ref().is_some_and(|find| find.visible)
    }

    /// Whether a field or a button of the box has the keyboard.
    pub(in crate::workbench) fn in_find_box(&self, w: &Window, cx: &App) -> bool {
        let find = self.find.as_deref().filter(|find| find.visible);
        find.is_some_and(|find| find.focused(w, cx).is_some() || find.area.contains_focused(w, cx))
    }

    /// Show the source of the Markdown cells whose text can be replaced, and
    /// the others formatted again. Cells that the user edits stay as they are,
    /// and those with a match that was shown until the box closes.
    fn edit_found(&mut self, replaced: bool) {
        let Some(find) = self.find.as_deref() else {
            return;
        };
        let both = find.filters.source && find.filters.formatted;
        if find.visible && !(both && (replaced || find.replacing)) {
            return;
        }
        let edits = find.visible && find.replacing;
        for cell in &mut self.cells {
            if !cell.markup || cell.look.editing && !cell.look.by_find {
                continue;
            }
            let matcher = find.matcher.as_ref().filter(|_| edits);
            let whole = 0..cell.sent.len();
            let found =
                matcher.is_some_and(|matcher| !matcher.find(&cell.sent, &[whole], 1).is_empty());
            if cell.look.by_find || found {
                cell.look.editing = found;
                cell.look.by_find = found;
            }
        }
    }
}

impl Notebook {
    /// Select the cell and the text of a match. Returns what the host has to
    /// know about that.
    pub(super) fn go_to_hit(
        &mut self,
        index: usize,
        hit: Hit,
        cx: &mut Context<Workbench>,
    ) -> Vec<Value> {
        let ranges = self.selection.ranges.clone();
        self.selection = Selection::single(index, self.cells.len());
        self.unfold_to(index);
        let cell = &mut self.cells[index];
        match hit.area {
            Area::Text => {
                cell.look.input = false;
                if cell.markup && !cell.look.editing {
                    cell.look.editing = true;
                    cell.look.by_find = true;
                }
                let place = hit.range.clone();
                cell.editor.update(cx, |state, cx| {
                    state.set_selections(vec![(place, false)], cx);
                });
                self.show_text(hit.cell, Some(hit.range.start));
            }
            Area::Formatted => {
                let state = cell.formatted_text(cx);
                state.update(cx, |state, cx| _ = state.reveal_range(hit.range, cx));
            }
            Area::Output(_) => cell.look.output = false,
        }
        let is_new = self.selection.ranges != ranges;
        is_new.then(|| self.selection_event()).into_iter().collect()
    }
}

impl Workbench {
    /// Run a command of the find box in the notebook in front.
    pub(in crate::workbench) fn find_in_notebook(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return false;
        };
        let (visible, in_box) = (book.finds(), book.in_find_box(w, cx));
        let start = Start {
            seeded: !in_box,
            replaces: false,
            focus: Some(Field::Query),
        };
        match id {
            finder::FIND => self.open_find(start, w, cx),
            SHOW => {
                self.open_find(
                    Start {
                        seeded: false,
                        ..start
                    },
                    w,
                    cx,
                );
            }
            finder::REPLACE => {
                self.open_find(
                    Start {
                        replaces: true,
                        focus: Some(Field::Replacement),
                        ..start
                    },
                    w,
                    cx,
                );
            }
            finder::NEXT | finder::PREVIOUS if !visible => {
                self.open_find(
                    Start {
                        focus: None,
                        ..start
                    },
                    w,
                    cx,
                );
            }
            _ if !visible => return false,
            NEXT | finder::NEXT => self.step_find(false, w, cx),
            PREVIOUS | finder::PREVIOUS => self.step_find(true, w, cx),
            HIDE | finder::CLOSE => self.close_find(w, cx),
            finder::SCOPE => self.scope_find(cx),
            finder::REPLACE_ONE => self.replace_found(w, cx),
            finder::REPLACE_ALL => self.replace_all_found(w, cx),
            finder::CASE | finder::WORD | finder::REGEX | finder::KEEP_CASE => {
                self.change_find(cx, |find| {
                    let option = match id {
                        finder::CASE => &mut find.options.case,
                        finder::WORD => &mut find.options.word,
                        finder::REGEX => &mut find.options.regex,
                        _ => &mut find.options.keep_case,
                    };
                    *option = !*option;
                });
            }
            _ => return false,
        }
        true
    }

    /// Change what is searched, and search again.
    pub(super) fn change_find(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Find)) {
        let ix = self.active;
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return;
        };
        if let Some(find) = book.find.as_deref_mut() {
            let replaced = find.replacing;
            change(find);
            find.prepare();
            book.edit_found(replaced);
            self.refresh_find(ix, true, cx);
        }
    }

    fn refresh_find(&mut self, ix: usize, anew: bool, cx: &mut Context<Self>) {
        let Some(book) = self.tabs.get_mut(ix).and_then(Tab::book_mut) else {
            return;
        };
        let options = self
            .settings
            .notebook(book.path.as_deref(), &book.view_type);
        let changed = book.research(&options, anew, cx);
        let events = book.look_events();
        for event in events {
            self.send(event);
        }
        if changed {
            cx.notify();
        }
    }

    /// After a frame: search what is new, mark it and scroll to the match.
    pub(in crate::workbench::notebook) fn sync_find(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.refresh_find(ix, false, cx);
        let Some(book) = self.tabs[ix].book_mut() else {
            return;
        };
        let marked = book.mark_formatted(cx);
        if book.seek(cx) || marked {
            cx.notify();
        }
    }

    fn open_find(&mut self, start: Start, w: &mut Window, cx: &mut Context<Self>) {
        let ix = self.active;
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return;
        };
        let path = book.path.as_deref();
        let cell = book.chosen();
        let language = cell.map_or("", |cell| cell.language.as_str());
        let rules = finder::Rules::read(&self.settings, path, language, 0.);
        let editor = cell.filter(|_| book.in_text).map(|cell| {
            let selected = cell.editor.read(cx).selected_range();
            (cell.handle, cell.editor.clone(), selected)
        });
        let seed = editor.as_ref().filter(|_| start.seeded);
        let seed = seed.and_then(|(_, editor, _)| rules.suggestion(editor, cx));
        let find = match &mut book.find {
            Some(find) => find,
            find => {
                let filters = self.settings.merged(path, "notebook.find.filters");
                find.insert(Box::new(Find::new(Filters::read(&filters), w, cx)))
            }
        };
        rules.separators().clone_into(&mut find.separators);
        if let Some(text) = seed {
            let value = text.clone();
            find.query
                .update(cx, |state, cx| state.set_value(value, w, cx));
            find.text = text;
        }
        if !std::mem::replace(&mut find.visible, true) {
            find.replacing = false;
            find.current = None;
        }
        find.replacing |= start.replaces;
        if let Some(field) = start.focus {
            find.focus(field, w, cx);
        }
        self.change_find(cx, |_| {});
        self.keep_find_text(cx);
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return;
        };
        if let (Some(find), Some((cell, _, selected))) = (&mut book.find, editor)
            && let Some(hit) = hits::under(&find.hits, cell, &selected)
        {
            find.current = Some(hit);
        }
        cx.notify();
    }

    fn close_find(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.change_find(cx, |find| {
            find.visible = false;
            find.scope = None;
            find.seen.clear();
            find.hits.clear();
            find.current = None;
        });
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        book.in_text &= book.chosen().is_some_and(Cell::shows_text);
        book.focus(&self.focus, w, cx);
        cx.notify();
    }

    /// Stay in the cells or in the text that is selected, or in all again.
    fn scope_find(&mut self, cx: &mut Context<Self>) {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return;
        };
        let cells = book.selection.indices();
        let cell = book.cells.get(book.selection.focus);
        let text = cell.filter(|cell| cells.len() < 2 && is_large(cell.editor.read(cx)));
        let scope = match text {
            Some(cell) => {
                let mut ranges: Vec<_> = (cell.editor.read(cx).selections().into_iter())
                    .map(|(range, _)| range)
                    .collect();
                ranges.sort_by_key(|range| range.start);
                Scope::Text(cell.handle, ranges)
            }
            None => Scope::Cells(cells.iter().map(|&ix| book.cells[ix].handle).collect()),
        };
        self.change_find(cx, |find| {
            find.scope = match find.scope.take() {
                Some(_) => None,
                None => Some(scope),
            };
        });
    }

    fn find_field_event(
        &mut self,
        field: &Entity<InputState>,
        event: &InputEvent,
        cx: &mut Context<Self>,
    ) {
        if !matches!(event, InputEvent::Change) {
            return;
        }
        let find = self.tabs.iter().enumerate().find_map(|(ix, tab)| {
            let Tab::Notebook(book) = tab else {
                return None;
            };
            let find = book.find.as_deref()?;
            let is_query = find.query == *field;
            (is_query || find.replacement == *field).then_some((ix, is_query))
        });
        let Some((_, is_query)) = find.filter(|(ix, _)| *ix == self.active) else {
            return;
        };
        if is_query {
            let text = field.read(cx).value();
            let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
                return;
            };
            if book.find.as_ref().is_some_and(|find| text == find.text) {
                return;
            }
            self.change_find(cx, |find| find.text = text.to_string());
        }
        self.keep_find_text(cx);
    }

    /// Enter goes to the next match, or replaces the current one.
    pub(super) fn enter_find(
        &mut self,
        field: Field,
        shift: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        match (field, shift) {
            (Field::Replacement, false) => self.replace_found(w, cx),
            (Field::Replacement, true) => {}
            _ => self.step_find(shift, w, cx),
        }
    }

    /// Keep what the fields hold in the history once nobody types.
    fn keep_find_text(&mut self, cx: &mut Context<Self>) {
        let ix = self.active;
        let task = cx.spawn(async move |app, cx| {
            cx.background_executor().timer(SETTLED).await;
            let _ = app.update(cx, |app, cx| {
                let Some(Tab::Notebook(book)) = app.tabs.get(ix) else {
                    return;
                };
                let Some(find) = &book.find else { return };
                let replacement = find.replacement.read(cx).value();
                finder::with_history(cx, |history| {
                    history.add(Field::Query, &find.text);
                    history.add(Field::Replacement, &replacement);
                });
            });
        });
        if let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix)
            && let Some(find) = &mut book.find
        {
            find.settle = Some(task);
        }
    }

    /// The field of the search in a notebook that has the keyboard.
    pub(in crate::workbench) fn book_field(
        &self,
        w: &Window,
        cx: &App,
    ) -> Option<(Field, Entity<InputState>)> {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return None;
        };
        let find = book.find.as_ref()?;
        let field = find.focused(w, cx)?;
        Some((field, find.field(field).clone()))
    }

    /// Show the text before or after the one in a field.
    pub(in crate::workbench) fn step_find_history(
        &mut self,
        field: Field,
        back: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return;
        };
        let Some(find) = &book.find else { return };
        let state = find.field(field).clone();
        let shown = state.read(cx).value();
        let next = finder::with_history(cx, |history| history.step(field, &shown, back));
        if let Some(next) = next {
            state.update(cx, |state, cx| {
                state.set_value(next.clone(), w, cx);
                state.select_all(w, cx);
            });
            if field == Field::Query {
                self.change_find(cx, |find| find.text = next);
            }
        }
    }

    /// Go to the next match or the one before it.
    pub(super) fn step_find(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.refresh_find(self.active, false, cx);
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(find) = book.find.as_deref_mut() else {
            return;
        };
        let count = find.hits.len();
        if count == 0 {
            return;
        }
        find.current = Some(match (find.current, back) {
            (Some(at), false) => (at + 1) % count,
            (Some(at), true) => (at + count - 1) % count,
            (None, false) => 0,
            (None, true) => count - 1,
        });
        self.show_hit(w, cx);
    }

    /// Select the cell and the text of the current match. The keyboard stays
    /// in the box if it is there.
    fn show_hit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let in_box = book.in_find_box(w, cx);
        let Some(find) = book.find.as_deref() else {
            return;
        };
        find.seek.start();
        let Some(hit) = find.current().cloned() else {
            return;
        };
        let Some(index) = book.cells.iter().position(|cell| cell.handle == hit.cell) else {
            return;
        };
        let area = hit.area;
        let mut events = book.go_to_hit(index, hit, cx);
        if area != Area::Text && !in_box {
            book.in_text = false;
        }
        events.extend(book.look_events());
        if !in_box {
            book.focus(&self.focus, w, cx);
        }
        for event in events {
            self.send(event);
        }
        cx.notify();
    }

    /// Whether the text of cells can change now.
    fn can_replace(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return false;
        };
        if book.disconnected {
            self.message("error", "The notebook extension host has stopped.", cx);
            return false;
        }
        let mut cells = book.cells.iter();
        !cells.any(|cell| cell.editor.read(cx).is_composing())
    }

    fn replace_found(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.refresh_find(self.active, false, cx);
        if !self.can_replace(cx) {
            return;
        }
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(find) = book.find.as_deref_mut() else {
            return;
        };
        let template = find.template(cx);
        let (Some(hit), Some(matcher)) = (find.current().cloned(), &find.matcher) else {
            return;
        };
        let cell = book.cells.iter().find(|cell| cell.handle == hit.cell);
        let Some(cell) = cell.filter(|_| find.can_replace()) else {
            return;
        };
        let (text, editor) = (cell.sent.clone(), cell.editor.clone());
        let Some(groups) = matcher.groups_of(&text, &find.areas(&text), &hit.range) else {
            return;
        };
        let new = finder::fill(&text, &template, &groups, find.options.keep_case);
        let Range { start, end } = hit.range;
        let next = [&text[..start], &new, &text[end..]].concat();
        let edits = Tracked::new([(start..end, new.len())]);
        // The search goes on behind the new text.
        let after = start + new.len();
        if let Some(hit) = find.current.and_then(|at| find.hits.get_mut(at)) {
            hit.range = after..after;
        }
        find.seek.start();
        let (caret, keep) = (vec![(after..after, false)], tracked::Keep::Offset);
        self.edit_text(&editor, &edits, &next, caret, keep, w, cx);
        cx.notify();
    }

    /// Replace every match. One undo takes all of it back.
    fn replace_all_found(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.refresh_find(self.active, false, cx);
        if !self.can_replace(cx) {
            return;
        }
        let Some(Tab::Notebook(book)) = self.tabs.get(self.active) else {
            return;
        };
        let Some(find) = book.find.as_deref().filter(|find| find.can_replace_all()) else {
            return;
        };
        let Some(matcher) = &find.matcher else { return };
        let template = find.template(cx);
        let mut changes = Vec::new();
        for cell in &book.cells {
            let has_hits = find
                .seen
                .get(&cell.handle)
                .is_some_and(|seen| !seen.hits.is_empty());
            if !has_hits {
                continue;
            }
            let Some(all) = matcher.groups(&cell.sent, &find.areas(&cell.sent)) else {
                self.message("warn", finder::SLOW, cx);
                return;
            };
            let new = finder::replaced(&cell.sent, &all, &template, find.options.keep_case);
            if let Some((edits, text)) = new {
                changes.push((cell.handle, text, edits));
            }
        }
        self.rewrite_cells(self.active, changes, false, w, cx);
        self.refresh_find(self.active, false, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_in_a_selection_survives_changes_of_the_text() {
        for (text, left) in [("abcdef", "bc|ef"), ("abc", "bc"), ("aäbcd", "ä|cd")] {
            let ranges = within(text, &[1..3, 4..6]).into_iter();
            let parts: Vec<_> = ranges.map(|range| &text[range]).collect();
            assert_eq!(parts.join("|"), left);
        }
    }

    #[test]
    fn the_box_has_its_own_commands_and_those_of_editors() {
        for id in [
            SHOW,
            HIDE,
            NEXT,
            PREVIOUS,
            finder::FIND,
            finder::REPLACE_ALL,
        ] {
            assert!(handles(id), "{id}");
        }
        assert!(!handles(finder::GO_TO) && !handles("notebook.format"));
        for id in [SHOW, HIDE, NEXT, PREVIOUS] {
            assert!(COMMANDS.iter().any(|row| row.0 == id), "{id}");
        }
    }
}
