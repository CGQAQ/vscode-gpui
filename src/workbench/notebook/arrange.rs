//! Changes to the list of cells, which can be undone. Cells that leave the
//! notebook wait outside it with their text and what was typed before, and
//! the host keeps their outputs.
use super::*;

/// The editor of a cell with all that belongs to it.
pub(super) struct Face {
    pub editor: Entity<EditorState>,
    pub doc: Document,
    pub sent: SharedString,
    pub focus: Subscription,
    pub numbers: document::LineNumbers,
}

#[derive(Clone, Debug, PartialEq)]
struct Shape {
    order: Vec<u64>,
    selection: Selection,
}

/// A cell that a step gave another text.
struct Rewrite {
    handle: u64,
    /// The editor that isn't in the notebook now. It trades places with the
    /// one that is when the step is taken back.
    other: Face,
    before: SharedString,
    after: SharedString,
}

/// A cell that got another text in its own editor, which knows the way back.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Typed {
    pub handle: u64,
    pub before: SharedString,
    pub after: SharedString,
}

pub(super) struct Step {
    before: Shape,
    after: Shape,
    texts: Vec<Rewrite>,
    typed: Vec<Typed>,
    /// The change in several files that this is a part of, or 0.
    link: u64,
    /// The number that the host gave to other metadata of the notebook and
    /// its cells.
    metadata: Option<usize>,
    /// What this step is about if it isn't about the list of cells.
    pub run: Option<runs::Run>,
}

impl Step {
    fn new(before: Shape, after: Shape) -> Self {
        Self {
            before,
            after,
            texts: vec![],
            typed: vec![],
            link: 0,
            metadata: None,
            run: None,
        }
    }

    pub(super) fn typed(run: runs::Run) -> Self {
        let shape = Shape {
            order: vec![],
            selection: Selection::single(0, 0),
        };
        Self {
            run: Some(run),
            ..Self::new(shape.clone(), shape)
        }
    }
}

#[derive(Default)]
pub(super) struct History {
    pub done: Vec<Step>,
    pub undone: Vec<Step>,
    /// The changes of the metadata that are not undone.
    pub metadata: Vec<usize>,
}

impl History {
    fn steps(&self, undo: bool) -> &[Step] {
        if undo { &self.done } else { &self.undone }
    }

    /// Every editor that is in none of the cells.
    pub fn faces_mut(&mut self) -> impl Iterator<Item = (u64, &mut Face)> {
        let steps = self.done.iter_mut().chain(&mut self.undone);
        steps.flat_map(|step| {
            step.texts
                .iter_mut()
                .map(|text| (text.handle, &mut text.other))
        })
    }
}

/// What a new cell takes over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Origin {
    Nothing,
    /// Outputs of a cell that was copied, by its place among them.
    Copied(usize),
    /// Outputs of a cell in the notebook.
    Twin(u64),
    /// All of a cell that goes away.
    Heir(u64),
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Draft {
    pub markup: bool,
    pub language: String,
    pub text: String,
    pub origin: Origin,
}

pub(super) enum Entry {
    Old(u64),
    New(Draft),
}

impl Cell {
    fn swap(&mut self, face: &mut Face, cx: &mut App) {
        std::mem::swap(&mut self.editor, &mut face.editor);
        // It stays the same text for the host, in its next version.
        face.doc.version = self.doc.version + 1;
        // Another text does not change how the cell is indented.
        face.doc.indent_defaults = self.doc.indent_defaults;
        face.doc.indent = self.doc.indent;
        face.doc.wraps = self.doc.wraps;
        self.extent.forget();
        let size = self.doc.indent.editor();
        self.editor
            .update(cx, |state, cx| state.set_tab_size(size, cx));
        std::mem::swap(&mut self.doc, &mut face.doc);
        std::mem::swap(&mut self._focus, &mut face.focus);
        let old = std::mem::replace(&mut self.sent, face.sent.clone());
        self.set_text(std::mem::replace(&mut face.sent, old));
    }

    /// What the host has to know to bring a cell into the notebook.
    fn entry(&self) -> Value {
        json!({"handle": self.handle, "markup": self.markup, "language": self.language,
               "text": self.sent.as_ref(), "version": self.doc.version})
    }
}

impl Notebook {
    pub(super) fn order(&self) -> Vec<u64> {
        self.cells.iter().map(|cell| cell.handle).collect()
    }

    fn shape(&self) -> Shape {
        Shape {
            order: self.order(),
            selection: self.selection.clone(),
        }
    }

    /// Remember a change that an extension made.
    pub(super) fn record(&mut self, before: Vec<u64>, selection: Selection) {
        self.history.undone.clear();
        let before = Shape {
            order: before,
            selection,
        };
        let step = Step::new(before, self.shape());
        self.history.done.push(step);
    }

    /// Make one step of what the user typed in several cells.
    pub(super) fn record_typed(&mut self, typed: Vec<Typed>) {
        self.history.undone.clear();
        self.history.done.push(Step {
            typed,
            ..Step::new(self.shape(), self.shape())
        });
    }

    /// The notebook or its cells got other metadata, which has a number at
    /// the host. It can be a part of the last step.
    pub(super) fn record_metadata(&mut self, step: usize, joins: bool) {
        self.soil(true);
        self.history.metadata.push(step);
        if joins && let Some(last) = self.history.done.last_mut() {
            last.metadata = Some(step);
            return;
        }
        self.history.undone.clear();
        self.history.done.push(Step {
            metadata: Some(step),
            ..Step::new(self.shape(), self.shape())
        });
    }

    /// Keep a cell that leaves the notebook.
    pub(super) fn retire(&mut self, mut cell: Cell) {
        cell.close_pages();
        cell.rendering = None;
        cell.status = None;
        cell.running = false;
        cell.look.editing = false;
        self.retired.insert(cell.handle, cell);
    }

    /// Put cells in an order. They come from the notebook or from outside.
    fn set_order(&mut self, order: &[u64]) {
        let cells = std::mem::take(&mut self.cells);
        let mut cells: BTreeMap<_, _> = cells.into_iter().map(|c| (c.handle, c)).collect();
        for handle in order {
            let cell = (cells.remove(handle)).or_else(|| self.retired.remove(handle));
            self.cells.extend(cell);
        }
        for cell in cells.into_values() {
            self.retire(cell);
        }
        self.clear_moved_status();
    }

    fn rewrite(&mut self, texts: &mut [Rewrite], cx: &mut App) -> Vec<Value> {
        let mut events = Vec::new();
        for Rewrite { handle, other, .. } in texts {
            let Some(cell) = self.cells.iter_mut().find(|cell| cell.handle == *handle) else {
                continue;
            };
            cell.swap(other, cx);
            events.push(cell.text_event(&self.id));
        }
        events
    }

    /// The file of the notebook has another name, or is a new one.
    pub(in crate::workbench) fn mark_file(&mut self, link: u64) {
        if !self.has_link(link) {
            let shape = self.shape();
            self.record(shape.order, shape.selection);
            self.link_step(link);
        }
    }

    /// The last step is part of a change in several files.
    pub(in crate::workbench) fn link_step(&mut self, link: u64) {
        if let Some(step) = self.history.done.last_mut() {
            step.link = link;
        }
    }

    /// What an edit of several files calls it.
    pub(in crate::workbench) fn place(&self) -> PathBuf {
        self.path.clone().unwrap_or_else(|| (&self.id).into())
    }

    pub(in crate::workbench) fn has_link(&self, link: u64) -> bool {
        self.linked_steps(link).next().is_some()
    }

    fn linked_steps(&self, link: u64) -> impl Iterator<Item = &Step> {
        let steps = self.history.done.iter().chain(&self.history.undone);
        steps.filter(move |step| step.link == link)
    }

    /// Whether the change gave a cell another text.
    pub(in crate::workbench) fn has_linked_text(&self, link: u64) -> bool {
        self.linked_steps(link).any(|step| !step.texts.is_empty())
    }

    /// The change in several files that the next step belongs to, and whether
    /// all its cells still have their texts from then.
    pub(in crate::workbench) fn link(&self, undo: bool, cx: &App) -> Option<(u64, bool)> {
        let steps = self.history.steps(undo);
        let link = steps.last()?.link;
        let mut seen = BTreeSet::new();
        // The last of them tells what a cell should have now.
        let of_link = steps.iter().rev().take_while(|step| step.link == link);
        let mut texts = of_link.flat_map(|step| &step.texts);
        let same = texts.all(|text| {
            if !seen.insert(text.handle) {
                return true;
            }
            let now = if undo { &text.after } else { &text.before };
            let cells = self.cells.iter().chain(self.retired.values());
            let cell = { cells }.find(|cell| cell.handle == text.handle);
            cell.is_some_and(|cell| {
                let state = cell.editor.read(cx);
                cell.sent == *now && !state.is_composing() && state.value() == *now
            })
        });
        (link != 0).then_some((link, same))
    }

    /// Whether the last step gave a cell the text that it still has. Undo in
    /// its editor means the whole step then.
    pub(super) fn is_rewritten(&self, editor: &Entity<EditorState>, undo: bool) -> bool {
        let (Some(step), Some(cell)) = (
            self.history.steps(undo).last(),
            self.cells.iter().find(|cell| cell.editor == *editor),
        ) else {
            return false;
        };
        let texts = step.texts.iter();
        let texts = texts.map(|text| (text.handle, &text.before, &text.after));
        let typed = step.typed.iter();
        let typed = typed.map(|text| (text.handle, &text.before, &text.after));
        texts.chain(typed).any(|(handle, before, after)| {
            let now = if undo { after } else { before };
            handle == cell.handle && cell.sent == *now
        })
    }
}

impl Workbench {
    /// Put the cells of the notebook in front in another order, with new ones
    /// among them, and give some of them another text.
    pub(super) fn arrange(
        &mut self,
        entries: Vec<Entry>,
        texts: Vec<(u64, String)>,
        select: impl FnOnce(usize) -> Selection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.arrange_in(self.active, entries, texts, select, window, cx);
    }

    /// The same in any notebook.
    pub(super) fn arrange_in(
        &mut self,
        ix: usize,
        entries: Vec<Entry>,
        texts: Vec<(u64, String)>,
        select: impl FnOnce(usize) -> Selection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get(ix) else {
            return;
        };
        let (home, before) = (book.home(), book.shape());
        let mut next_handle = book.next_handle;
        let mut order = Vec::new();
        let mut added = Vec::new();
        let mut cells = Vec::new();
        for entry in entries {
            let draft = match entry {
                Entry::Old(handle) => {
                    order.push(handle);
                    continue;
                }
                Entry::New(draft) => draft,
            };
            let handle = next_handle;
            next_handle += 1;
            order.push(handle);
            let attachments = match (&draft.origin, self.tabs.get(ix)) {
                (Origin::Heir(old), Some(Tab::Notebook(book))) => {
                    let old = book.cells.iter().find(|cell| cell.handle == *old);
                    old.map(|cell| cell.pictures.attachments())
                }
                _ => None,
            };
            let data = CellData {
                handle,
                markup: draft.markup,
                language: draft.language,
                text: draft.text,
                version: 1,
                output: String::new(),
                previews: vec![],
                last: LastRun::default(),
                attachments: attachments.unwrap_or_default(),
            };
            let cell = self.make_cell(data, &home, window, cx);
            let mut event = cell.entry();
            match draft.origin {
                Origin::Nothing => {}
                Origin::Copied(index) => event["copy"] = json!(index),
                Origin::Twin(handle) => event["from"] = json!(handle),
                Origin::Heir(handle) => {
                    event["from"] = json!(handle);
                    event["replaces"] = json!(true);
                }
            }
            added.push(event);
            cells.push((handle, cell));
        }
        let mut rewrites = Vec::new();
        for (handle, text) in texts {
            let Some(Tab::Notebook(book)) = self.tabs.get(ix) else {
                return;
            };
            let Some(cell) = book.cells.iter().find(|cell| cell.handle == handle) else {
                continue;
            };
            let (before, language) = (cell.sent.clone(), cell.language.clone());
            let data = (handle, language.as_str());
            let other = self.make_face(data, text, &home, window, cx);
            rewrites.push(Rewrite {
                handle,
                before,
                after: other.sent.clone(),
                other,
            });
        }
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return;
        };
        let hidden = book.hidden_cells();
        book.next_handle = next_handle;
        book.retired.extend(cells);
        book.set_order(&order);
        let texts = book.rewrite(&mut rewrites, cx);
        book.selection = select(book.cells.len());
        book.show_selected(&hidden);
        let after = book.shape();
        book.history.undone.clear();
        book.history.done.push(Step {
            texts: rewrites,
            ..Step::new(before.clone(), after)
        });
        self.send_arranged(ix, before.order, order, added, texts, cx);
    }

    /// Take back the last change to the list of cells, or do it again. The
    /// parts of one edit go together.
    pub(in crate::workbench) fn replay_cells(
        &mut self,
        ix: usize,
        undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let link = |app: &Self| match app.tabs.get(ix) {
            Some(Tab::Notebook(book)) => book.history.steps(undo).last().map(|step| step.link),
            _ => None,
        };
        let first = link(self);
        let mut done = self.replay_step(ix, undo, w, cx);
        while done && first != Some(0) && link(self) == first {
            done = self.replay_step(ix, undo, w, cx);
        }
        done
    }

    fn replay_step(
        &mut self,
        ix: usize,
        undo: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return false;
        };
        let steps = if undo {
            &mut book.history.done
        } else {
            &mut book.history.undone
        };
        let Some(mut step) = steps.pop() else {
            return false;
        };
        let (from, to) = if undo {
            (&step.after, &step.before)
        } else {
            (&step.before, &step.after)
        };
        let known = |handle: &u64| from.order.contains(handle) || book.retired.contains_key(handle);
        if book.order() != from.order || !to.order.iter().all(known) {
            book.history = History::default();
            return false;
        }
        let (old, order) = (from.order.clone(), to.order.clone());
        let selection = to.selection.clone();
        let back = order.iter().filter(|handle| !old.contains(handle));
        let added = back
            .map(|handle| {
                let mut event = book.retired[handle].entry();
                event["from"] = json!(handle);
                event
            })
            .collect();
        let hidden = book.hidden_cells();
        let typing = book.chosen().map(|cell| cell.handle);
        book.set_order(&order);
        let texts = book.rewrite(&mut step.texts, cx);
        book.selection = selection;
        book.show_selected(&hidden);
        // The cursor does not go into the text of another cell.
        book.in_text &= book.chosen().map(|cell| cell.handle) == typing;
        let goals = step.typed.iter().filter_map(|text| {
            let (from, to) = match undo {
                true => (&text.after, &text.before),
                false => (&text.before, &text.after),
            };
            let cell = book.cells.iter().find(|cell| cell.handle == text.handle)?;
            // The user can have changed the text again.
            (cell.sent == *from).then(|| replays::Goal {
                editor: cell.editor.clone(),
                text: to.clone(),
                cursors: None,
                look: None,
            })
        });
        let (goals, id) = (goals.collect(), book.id.clone());
        if let Some(number) = step.metadata {
            book.soil(true);
            match undo {
                true => drop(book.history.metadata.pop()),
                false => book.history.metadata.push(number),
            }
        }
        let metadata = step.metadata;
        if undo {
            book.history.undone.push(step);
        } else {
            book.history.done.push(step);
        }
        if let Some(step) = metadata {
            let event = json!({"type":"notebook", "op":"metadata", "id":id, "step":step,
                "undo":undo});
            self.send(event);
        }
        self.send_arranged(ix, old, order, added, texts, cx);
        self.replay_texts(&id, goals, undo, w, cx);
        true
    }

    fn send_arranged(
        &mut self,
        ix: usize,
        before: Vec<u64>,
        order: Vec<u64>,
        added: Vec<Value>,
        texts: Vec<Value>,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(ix) else {
            return;
        };
        let mut events = Vec::new();
        if before != order {
            book.changed();
            book.aims = true;
            events.push(
                json!({"type":"notebook", "op":"arrange", "id":book.id, "order":order,
                "cells":added}),
            );
        }
        for text in texts {
            book.changed();
            events.push(text);
        }
        for event in events {
            self.send(event);
        }
        self.settle_notebook(ix);
        cx.notify();
    }
}
