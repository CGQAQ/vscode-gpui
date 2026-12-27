//! A notebook can have several editors. One of them, the leader, owns the
//! texts that take typing and everything that the notebook knows. The others
//! are its twins. They show the same cells, but have a selection, places,
//! folded sections and web pages of their own. The editor that the user goes
//! to becomes the leader, like the views of a text in `linked.rs`.
use super::*;
use crate::workbench::linked::Position;
use gpui::{EntityId, Pixels, Point};
use std::sync::atomic::{AtomicU64, Ordering};

/// What a cell of a twin follows.
pub(super) struct Source {
    editor: Entity<EditorState>,
    /// Where its text starts. The editor only knows this once it is drawn.
    start: Position,
}

/// A text that changed, and where the selections are afterwards.
struct Change {
    editor: Entity<EditorState>,
    text: SharedString,
    version: u64,
    edits: document::Tracked,
    ranges: document::Ranges,
}

fn new_name(id: &str) -> String {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    format!("{id}:{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

fn take<T: Clone + PartialEq>(mine: &mut T, theirs: &T) {
    if mine != theirs {
        mine.clone_from(theirs);
    }
}

impl Tab {
    /// The notebook in this editor, whether or not others show it too.
    pub(in crate::workbench) fn book(&self) -> Option<&Notebook> {
        match self {
            Self::Notebook(book) | Self::Twin(book) => Some(book),
            _ => None,
        }
    }

    pub(in crate::workbench) fn book_mut(&mut self) -> Option<&mut Notebook> {
        match self {
            Self::Notebook(book) | Self::Twin(book) => Some(book),
            _ => None,
        }
    }
}

impl Cell {
    fn position(&self, cx: &App) -> Position {
        let editor = self.editor.read(cx);
        let now = Position::capture(editor);
        match (&self.source, editor.visible_row_range()) {
            (Some(source), None) => source.start.clone().with(editor.selections()),
            _ => now,
        }
    }

    /// Take over what the cell of the leader has.
    fn follow(&mut self, own: &Cell, cx: &mut App) -> Option<Change> {
        if let Some(source) = &mut self.source
            && source.editor != own.editor
        {
            source.editor = own.editor.clone();
        }
        (self.running, self.success) = (own.running, own.success);
        self.paused = own.paused;
        take(&mut self.last, &own.last);
        take(&mut self.output, &own.output);
        if !status::same(&self.status, &own.status) {
            self.status = own.status.clone();
        }
        preview::follow_all(&mut self.rendered, &own.rendered);
        self.numbers = own.numbers;
        self.doc.default_line_numbers = own.doc.default_line_numbers;
        self.doc.line_numbers = own.doc.line_numbers;
        self.doc.cursor_style = own.doc.cursor_style;
        let speaks = self.language != own.language || self.doc.large != own.doc.large;
        if speaks || self.doc.indent != own.doc.indent {
            self.editor.update(cx, |state, cx| {
                if speaks {
                    state.set_highlighter(own.doc.highlighter().to_owned(), cx);
                }
                state.set_tab_size(own.doc.indent.editor(), cx);
            });
            take(&mut self.language, &own.language);
        }
        let old = self.doc.follow(&own.doc)?;
        self.set_text(own.doc.text.clone());
        let edits = own.doc.latest_edits(&old);
        Some(Change {
            editor: self.editor.clone(),
            text: own.doc.text.clone(),
            version: own.doc.version,
            ranges: edits.follow(&self.editor.read(cx).selections()),
            edits,
        })
    }
}

impl Notebook {
    pub(in crate::workbench) fn has_editor(&self, editor: &Entity<EditorState>) -> bool {
        self.faces().any(|cell| cell.editor == *editor)
    }

    fn has_cells_of(&self, other: &Self) -> bool {
        let handles = |book: &Self| {
            book.cells
                .iter()
                .map(|cell| cell.handle)
                .collect::<Vec<_>>()
        };
        self.cells.len() == other.cells.len() && handles(self) == handles(other)
    }

    /// Take over what the leader knows. The texts of the editors change
    /// afterwards.
    fn follow_leader(&mut self, own: &Self, fresh: Vec<Cell>, cx: &mut App) -> Vec<Change> {
        take(&mut self.title, &own.title);
        take(&mut self.path, &own.path);
        take(&mut self.untitled_uri, &own.untitled_uri);
        self.provided = own.provided;
        take(&mut self.view_type, &own.view_type);
        take(&mut self.kernel, &own.kernel);
        take(&mut self.language, &own.language);
        take(&mut self.address, &own.address);
        (self.dirty, self.revision) = (own.dirty, own.revision);
        (self.saving, self.disconnected) = (own.saving, own.disconnected);
        self.last_failed = own.last_failed;
        let aims = own.aims && !self.has_cells_of(own);
        if !self.has_cells_of(own) {
            let before: Vec<_> = self.cells.iter().map(|cell| cell.handle).collect();
            let old = self.cell_handle(self.selection.focus);
            let cells = std::mem::take(&mut self.cells).into_iter().chain(fresh);
            let mut cells: BTreeMap<_, _> = cells.map(|cell| (cell.handle, cell)).collect();
            let order = own.cells.iter().map(|cell| cell.handle);
            self.cells = { order.clone() }
                .filter_map(|handle| cells.remove(&handle))
                .collect();
            // A step of the user selects the same cells everywhere.
            self.selection = match own.aims {
                true => own.selection.clone(),
                false => self.selection.remap(&before, order),
            };
            self.in_text &= self.asks() || old == self.cell_handle(self.selection.focus);
        }
        self.outline.follow(&own.outline);
        let cells = self.faces_mut().zip(own.faces());
        let changes = cells
            .filter_map(|(cell, own)| cell.follow(own, cx))
            .collect();
        if aims {
            self.unfold_to(self.selection.focus);
        }
        changes
    }

    /// What the host learns about a new editor, which starts like another one.
    fn arrival_events(&mut self, like: &str) -> Vec<Value> {
        let editor = json!({"type":"notebook", "op":"editor", "id":self.id, "view":self.view,
            "selections":self.selection.ranges, "like":like});
        std::iter::once(editor).chain(self.look_events()).collect()
    }

    /// The leader and a twin swap what belongs to the editor and not to the
    /// notebook.
    fn exchange(&mut self, twin: &mut Self) {
        use std::mem::swap;
        swap(&mut self.view, &mut twin.view);
        swap(&mut self.selection, &mut twin.selection);
        swap(&mut self.list, &mut twin.list);
        swap(&mut self.in_text, &mut twin.in_text);
        swap(&mut self.outputs, &mut twin.outputs);
        swap(&mut self.folded, &mut twin.folded);
        swap(&mut self.find, &mut twin.find);
        swap(&mut self.marked, &mut twin.marked);
        swap(&mut self.searched, &mut twin.searched);
        swap(&mut self.picked, &mut twin.picked);
        swap(&mut self.all_outputs, &mut twin.all_outputs);
        swap(&mut self.scroll, &mut twin.scroll);
        swap(&mut self.going, &mut twin.going);
        swap(&mut self.last_place, &mut twin.last_place);
        swap(&mut self.sticky, &mut twin.sticky);
        swap(&mut self.viewport, &mut twin.viewport);
        swap(&mut self.clock, &mut twin.clock);
        swap(&mut self.outline.pointed, &mut twin.outline.pointed);
        if let (Some(prompt), Some(other)) = (&mut self.prompt, &mut twin.prompt) {
            prompt.exchange(other);
        }
        for (cell, other) in self.faces_mut().zip(twin.faces_mut()) {
            swap(&mut cell.look, &mut other.look);
            swap(&mut cell.told, &mut other.told);
            swap(&mut cell.formatted, &mut other.formatted);
            swap(&mut cell.formulas, &mut other.formulas);
            swap(&mut cell.pictures, &mut other.pictures);
            swap(&mut cell.rendered, &mut other.rendered);
        }
    }

    /// Whether a press here is on the text of a cell.
    fn has_text_at(&self, at: Point<Pixels>, cx: &App) -> bool {
        let is_at =
            |cell: &Cell| cell.shows_text() && cell.editor.read(cx).input_bounds().contains(&at);
        let mut cells = self.cells.iter().enumerate();
        let in_list = self.scroll.bounds().contains(&at)
            && cells.any(|(ix, cell)| self.scroll.is_laid(ix) && is_at(cell));
        in_list || self.prompt.iter().any(|prompt| is_at(&prompt.cell))
    }
}

impl Workbench {
    /// The editor with this name, whether it is the leader or a twin.
    pub(super) fn notebook_view(&self, view: &str) -> Option<usize> {
        let is = |tab: &Tab| tab.book().is_some_and(|book| book.view == view);
        self.tabs.iter().position(is)
    }

    pub(super) fn view_mut(&mut self, view: &str) -> Option<&mut Notebook> {
        let ix = self.notebook_view(view)?;
        self.tabs[ix].book_mut()
    }

    /// Another editor of the same notebook, the leader if there is a choice.
    pub(in crate::workbench) fn other_book(&self, ix: usize) -> Option<usize> {
        let id = &self.tabs.get(ix)?.book()?.id;
        let twin = |tab: &Tab| matches!(tab, Tab::Twin(book) if book.id == *id);
        let leader = self.notebook_by_id(id).filter(|other| *other != ix);
        leader.or_else(|| self.tabs.iter().position(twin).filter(|other| *other != ix))
    }

    /// The cells that only show the text of another editor, with that text.
    pub(in crate::workbench) fn twin_texts(
        &self,
    ) -> impl Iterator<Item = (&Entity<EditorState>, &Document)> {
        let twins = self.tabs.iter().filter_map(|tab| match tab {
            Tab::Twin(book) => Some(book),
            _ => None,
        });
        let cells = twins.flat_map(|book| book.faces());
        cells.filter_map(|cell| Some((&cell.source.as_ref()?.editor, &cell.doc)))
    }

    /// The texts that twins on the screen show, as the leader has them.
    pub(in crate::workbench) fn shown_twin_texts(&self) -> impl Iterator<Item = &Document> {
        let shown = (0..self.groups.len()).filter_map(|group| self.groups.showing(group));
        let twins = shown.filter_map(|ix| match self.tabs.get(ix)? {
            Tab::Twin(book) => Some(book),
            _ => None,
        });
        let texts = twins.flat_map(|book| book.shown_texts());
        texts.filter_map(|doc| self.text_behind(doc.editor.entity_id()))
    }

    /// The text of a cell in the tab with this id, unless that is the leader.
    pub(in crate::workbench) fn twin_text_at(
        &self,
        key: &Path,
        tab_id: Option<&str>,
    ) -> Option<Entity<EditorState>> {
        let is_it = |tab: &&Tab| matches!(tab, Tab::Twin(_)) && Some(&*tab.tab_id()) == tab_id;
        let mut texts = self.tabs.iter().find(is_it)?.book()?.texts();
        Some(texts.find(|doc| doc.key() == Some(key))?.editor.clone())
    }

    /// The editor whose text this one of a twin shows.
    pub(in crate::workbench) fn source_of_twin(&self, editor: EntityId) -> Option<EntityId> {
        let mut texts = self.twin_texts();
        let (source, _) = texts.find(|(_, doc)| doc.editor.entity_id() == editor)?;
        Some(source.entity_id())
    }

    fn twin_cell(&self, own: &Cell, shown: &Cell, w: &mut Window, cx: &mut Context<Self>) -> Cell {
        let doc = &own.doc;
        let start = shown.position(cx);
        let folds = tracked::Folds::capture(shown.editor.read(cx));
        let points = (self.debug).markers(doc.source(), self.has_lane(doc), cx);
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(w, cx)
                .language(doc.highlighter().to_owned())
                .auto_close(false)
                .searchable(false)
                .indent_guides(false)
                .line_number(false)
                .scroll_beyond_last_line(Some(0))
                .tab_size(doc.indent.editor())
                .default_value(doc.text.clone());
            state.set_readonly(true, cx);
            folds.restore(&mut state, &document::Tracked::default(), None, cx);
            start.clone().restore(&mut state, cx);
            state
        });
        bound::born(&editor, w, cx);
        ruler::silence(&editor, cx);
        self.attach_layers(&editor, cx);
        let lines = editor.update(cx, |state, cx| {
            state.create_line_decorations_collection(points, cx)
        });
        let target = editor.entity_id();
        // The tab can be in another window later.
        let focus = cx.subscribe(&editor, move |app, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Focus) {
                app.enter_twin(target, cx);
            }
        });
        let mut cell = Cell {
            handle: own.handle,
            markup: own.markup,
            language: own.language.clone(),
            doc: doc.shadow(editor.clone(), lines),
            editor,
            sent: SharedString::default(),
            output: own.output.clone(),
            rendered: vec![],
            rendering: None,
            running: own.running,
            success: own.success,
            last: own.last.clone(),
            paused: own.paused,
            status: own.status.clone(),
            look: look::Look::default(),
            extent: Default::default(),
            told: look::Told::default(),
            told_choices: cell_text::USUAL,
            numbers: own.numbers,
            level: None,
            formatted: Default::default(),
            pictures: pictures::Pictures::new(own.pictures.attachments()),
            formulas: Default::default(),
            source: Some(Source {
                editor: own.editor.clone(),
                start,
            }),
            _focus: focus,
        };
        cell.set_text(doc.text.clone());
        cell
    }

    /// Open one more editor of the notebook in a tab, at the same place.
    pub(in crate::workbench) fn add_twin(
        &mut self,
        source: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> usize {
        self.sync_twins(w, cx);
        let own = self.own_index(source).unwrap_or(source);
        let (Some(own), Some(shown)) = (self.tabs[own].book(), self.tabs[source].book()) else {
            unreachable!("only notebooks have twins")
        };
        let mut twin = self.make_twin(own, shown, w, cx);
        twin.arrival_events(&shown.view)
            .into_iter()
            .for_each(|event| self.send(event));
        self.tabs.push(Tab::Twin(Box::new(twin)));
        self.sync_diagnostics(cx);
        self.tabs.len() - 1
    }

    /// An editor of the first notebook, at the place of the second one.
    fn make_twin(
        &self,
        own: &Notebook,
        shown: &Notebook,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Notebook {
        let cells = own.cells.iter().zip(&shown.cells);
        let same = own.id == shown.id;
        let cells = cells.map(|(cell, shown)| {
            let mut twin = self.twin_cell(cell, shown, w, cx);
            // The user may have chosen how the outputs look there.
            let outputs = if same { shown } else { cell };
            preview::follow_all(&mut twin.rendered, &outputs.rendered);
            // Only the leader of a search shows the source for it.
            twin.look = look::Look {
                editing: shown.look.editing && !shown.look.by_find,
                by_find: false,
                ..shown.look
            };
            twin
        });
        let cells: Vec<_> = cells.collect();
        let prompt = own.prompt.as_ref().map(|prompt| {
            let shown = shown.prompt.as_ref().unwrap_or(prompt);
            Box::new(prompt.twin(shown, self.twin_cell(&prompt.cell, &shown.cell, w, cx)))
        });
        let focus = shown.selection.focus;
        let mut outline = outline::Outline::default();
        outline.follow(&own.outline);
        Notebook {
            id: own.id.clone(),
            view: new_name(&own.id),
            aims: false,
            title: own.title.clone(),
            dirty: own.dirty,
            kept: None,
            path: own.path.clone(),
            untitled_uri: own.untitled_uri.clone(),
            provided: own.provided,
            view_type: own.view_type.clone(),
            kernel: own.kernel.clone(),
            language: own.language.clone(),
            address: own.address.clone(),
            selection: Selection::single(focus, cells.len()),
            cells,
            prompt,
            turn: None,
            budget: Default::default(),
            next_handle: own.next_handle,
            list: Some(cx.focus_handle().tab_stop(true)),
            in_text: shown.in_text,
            outputs: Some(cx.focus_handle()),
            folded: shown.folded.clone(),
            history: Default::default(),
            find: None,
            marked: Default::default(),
            searched: Default::default(),
            session: None,
            replaying: 0,
            undoing: false,
            retired: BTreeMap::new(),
            last_failed: own.last_failed,
            picked: None,
            all_outputs: None,
            preview: None,
            scroll: shown.scroll.copy(),
            going: None,
            last_place: None,
            outline,
            sticky: shown.sticky.copy(),
            follow: Default::default(),
            behind: Default::default(),
            viewport: None,
            clock: None,
            revision: own.revision,
            saving_as: None,
            saving: own.saving,
            disconnected: own.disconnected,
            draft: Default::default(),
        }
    }

    /// Show a notebook in the editor that the host asks for. Tells the name
    /// of that editor.
    pub(in crate::workbench) fn show_notebook(
        &mut self,
        event: NotebookEvent,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let NotebookEvent { id, action } = event;
        let Action::Reveal {
            mut placement,
            cell,
            selections,
        } = action
        else {
            let name = id.clone();
            self.notebook_event(NotebookEvent { id, action }, w, cx);
            return self.notebook_by_id(&name).map(|_| name);
        };
        let mut ix = self.notebook_by_id(&id)?;
        let mut is_new = false;
        if !placement.background {
            (ix, is_new) = match self.tabs[ix].has_box() {
                true => (self.box_to_show(ix, &placement), false),
                false => self.view_to_open(ix, &mut placement, w, cx),
            };
        }
        // The group may know where the notebook was in it.
        let group = placement.column.filter(|_| is_new);
        let group = group.and_then(|group| usize::try_from(group).ok());
        if let Some(group) = group.filter(|group| *group < self.groups.len())
            && let Some(place) = self.known_place(ix, group)
        {
            self.recall_place(ix, place, false, w, cx);
        }
        let book = self.tabs[ix].book_mut()?;
        let name = book.view.clone();
        if cell.is_some() || !selections.is_empty() {
            let old = book.selection.focus;
            book.going = None;
            book.selection = Selection::new(selections, cell, book.cells.len());
            book.in_text &= book.selection.focus == old;
            book.unfold_to(book.selection.focus);
            if !book.cells.is_empty() {
                book.scroll.scroll_to_item(book.selection.focus);
            }
            let event = book.selection_event();
            self.send(event);
        }
        self.place_tab(ix, placement, w, cx);
        Some(name)
    }

    /// A notebook was saved under another name, and one of its editors shows
    /// the new file. The others of a new notebook go along. The others of a
    /// file stay with that, without its changes. Tells which ones go along.
    pub(super) fn leave_source(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<usize> {
        let Some(ix) = self.notebook_by_id(id) else {
            return vec![];
        };
        let is_new = self.tabs[ix].book().is_some_and(Notebook::is_draft);
        if let Some(other) = self.other_book(ix).filter(|_| !is_new) {
            self.promote_twin(other, w, cx);
            self.tell_gone(&self.tabs[ix]);
            self.send(json!({"type":"notebook", "op":"reload", "id":id}));
            return vec![];
        }
        self.send(json!({"type":"notebook", "op":"close", "id":id}));
        let twin = |ix: &usize| matches!(&self.tabs[*ix], Tab::Twin(book) if book.id == id);
        (0..self.tabs.len()).filter(twin).collect()
    }

    /// Let the twins in these tabs show the notebook of another tab.
    pub(super) fn renew_twins(
        &mut self,
        own: usize,
        twins: Vec<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for ix in twins {
            let (Some(book), Some(shown)) = (self.tabs[own].book(), self.tabs[ix].book()) else {
                continue;
            };
            let mut twin = self.make_twin(book, shown, w, cx);
            twin.arrival_events(&shown.view)
                .into_iter()
                .for_each(|event| self.send(event));
            self.tabs[ix] = Tab::Twin(Box::new(twin));
        }
    }

    /// Let every twin show what its notebook has now.
    pub(in crate::workbench) fn sync_twins(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for ix in 0..self.tabs.len() {
            if matches!(self.tabs[ix], Tab::Twin(_)) {
                self.sync_twin(ix, w, cx);
            }
        }
    }

    fn sync_twin(&mut self, ix: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(own_ix) = self.own_index(ix) else {
            return;
        };
        let (Some(own), Some(twin)) = (self.tabs[own_ix].book(), self.tabs[ix].book()) else {
            return;
        };
        let mut fresh = vec![];
        let dirty = own.dirty;
        if !twin.has_cells_of(own) {
            let known: BTreeSet<_> = twin.cells.iter().map(|cell| cell.handle).collect();
            let new = own
                .cells
                .iter()
                .filter(|cell| !known.contains(&cell.handle));
            fresh.extend(new.map(|cell| {
                let mut twin = self.twin_cell(cell, cell, w, cx);
                // The code of what an extension ran is hidden everywhere.
                twin.look.input = own.is_interactive() && cell.look.input;
                twin
            }));
        }
        let adds = !fresh.is_empty();
        let selected = twin.selection.ranges.clone();
        let Ok([Tab::Notebook(own), Tab::Twin(twin)]) = self.tabs.get_disjoint_mut([own_ix, ix])
        else {
            return;
        };
        let changes = twin.follow_leader(own, fresh, cx);
        let mut events = twin.look_events();
        if twin.selection.ranges != selected {
            events.push(twin.selection_event());
        }
        events.into_iter().for_each(|event| self.send(event));
        if dirty {
            self.groups.keep(ix);
        }
        for change in changes {
            let (id, edits) = (change.editor.entity_id(), &change.edits);
            self.colors_edited(id, edits);
            self.folds_edited(id, edits);
            self.edit_text(
                &change.editor,
                edits,
                &change.text,
                change.ranges,
                tracked::Keep::Top,
                w,
                cx,
            );
            self.decorations
                .follow(&change.editor, edits, change.version, cx);
        }
        if adds {
            self.sync_diagnostics(cx);
        }
    }

    /// The user goes to this twin, so that it becomes the leader. The texts
    /// that take typing come here, and the place of each editor stays.
    pub(in crate::workbench) fn promote_twin(
        &mut self,
        ix: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.sync_twin(ix, w, cx);
        let Some(own_ix) = self.own_index(ix) else {
            return;
        };
        self.end_cursors(own_ix, false, cx);
        let Ok([Tab::Notebook(own), Tab::Twin(twin)]) = self.tabs.get_disjoint_mut([own_ix, ix])
        else {
            return;
        };
        own.exchange(twin);
        for (cell, other) in own.faces_mut().zip(twin.faces_mut()) {
            let (old, next) = (cell.position(cx), other.position(cx));
            if let Some(source) = &mut other.source {
                source.start = old.clone();
            }
            self.folding.exchange(&cell.editor, &other.editor);
            linked::exchange_folds(&cell.editor, &other.editor, cx);
            if old != next {
                cell.editor.update(cx, |state, cx| next.restore(state, cx));
                other.editor.update(cx, |state, cx| old.restore(state, cx));
                cell.doc.capture_selections(cx);
            }
            cell.doc.snippet = None;
            self.decorations
                .exchange_views(&cell.editor, &other.editor, cx);
            self.hovers.exchange([&cell.editor, &other.editor], cx);
        }
        self.tabs.swap(own_ix, ix);
    }

    /// The text of a cell in a twin gets the keyboard by a press of the mouse.
    /// The twin becomes the leader when the press ends.
    pub(super) fn enter_twin(&mut self, editor: EntityId, cx: &mut Context<Self>) {
        let is = |cell: &Cell| cell.editor.entity_id() == editor;
        let mut twins = self.tabs.iter_mut().filter_map(|tab| match tab {
            Tab::Twin(book) => Some(book),
            _ => None,
        });
        let found = twins.find_map(|book| {
            let index = book.faces().position(is)?;
            Some((index, book))
        });
        let Some((index, book)) = found else { return };
        if index == book.cells.len() {
            book.ask(true);
            return cx.notify();
        }
        let old = book.selection.ranges.clone();
        if !book.in_text || book.selection.focus != index {
            book.selection = Selection::single(index, book.cells.len());
        }
        book.ask(false);
        let look = &mut book.cells[index].look;
        look.by_find = false;
        let mut events = book.look_events();
        if book.selection.ranges != old {
            events.push(book.selection_event());
        }
        for event in events {
            self.send(event);
        }
        cx.notify();
    }

    /// Whether the editor in this tab has to see the end of a press before it
    /// can take over the text.
    pub(in crate::workbench) fn finishes_press(
        &self,
        ix: usize,
        at: Point<Pixels>,
        cx: &App,
    ) -> bool {
        match &self.tabs[ix] {
            Tab::Linked(_) => true,
            Tab::Twin(book) => book.has_text_at(at, cx),
            _ => false,
        }
    }

    /// Tell the host that an editor of a notebook is gone while others stay.
    pub(in crate::workbench) fn tell_gone(&self, tab: &Tab) {
        if let Tab::Twin(book) = tab {
            self.send(json!({"type":"notebook", "op":"editorGone", "id":book.id,
                "view":book.view}));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::empty;
    use super::*;

    #[test]
    fn the_next_leader_keeps_its_place_and_gets_the_notebook() {
        let (mut own, mut twin) = (empty(), empty());
        twin.view = new_name(&own.id);
        assert_ne!(own.view, twin.view);
        (own.revision, own.next_handle) = (7, 3);
        own.folded.insert(1);
        twin.in_text = true;
        let name = twin.view.clone();
        own.exchange(&mut twin);
        assert_eq!((&own.view, &*twin.view), (&name, "book"));
        assert!(own.in_text && own.folded.is_empty());
        assert!(!twin.in_text && twin.folded.contains(&1));
        assert_eq!((own.revision, own.next_handle), (7, 3));
    }
}
