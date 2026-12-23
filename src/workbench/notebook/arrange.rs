//! Changes to the list of cells, which can be undone. Cells that leave the
//! notebook wait outside it with their text and what was typed before, and
//! the host keeps their outputs.
use super::*;

/// The editor of a cell with all that belongs to it.
pub(super) struct Face {
    pub editor: Entity<EditorState>,
    pub sent: SharedString,
    pub subscriptions: [Subscription; 4],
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

struct Step {
    before: Shape,
    after: Shape,
    texts: Vec<Rewrite>,
}

#[derive(Default)]
pub(super) struct History {
    done: Vec<Step>,
    undone: Vec<Step>,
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
    fn swap(&mut self, face: &mut Face) {
        std::mem::swap(&mut self.editor, &mut face.editor);
        std::mem::swap(&mut self._subscriptions, &mut face.subscriptions);
        let old = std::mem::replace(&mut self.sent, face.sent.clone());
        self.set_text(std::mem::replace(&mut face.sent, old));
    }

    /// What the host has to know to bring a cell into the notebook.
    fn entry(&self) -> Value {
        json!({"handle": self.handle, "markup": self.markup, "language": self.language,
               "text": self.sent.as_ref()})
    }
}

impl Notebook {
    fn order(&self) -> Vec<u64> {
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
        self.history.done.push(Step {
            before: Shape {
                order: before,
                selection,
            },
            after: self.shape(),
            texts: vec![],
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

    fn rewrite(&mut self, texts: &mut [Rewrite]) -> Vec<Value> {
        let mut events = Vec::new();
        for Rewrite { handle, other, .. } in texts {
            let Some(cell) = self.cells.iter_mut().find(|cell| cell.handle == *handle) else {
                continue;
            };
            cell.swap(other);
            events.push(
                json!({"type":"notebook", "op":"text", "id":self.id, "handle":handle,
                "text":cell.sent.as_ref()}),
            );
        }
        events
    }

    /// Whether the last step gave a cell the text that it still has. Undo in
    /// its editor means the whole step then.
    pub(super) fn is_rewritten(&self, editor: &Entity<EditorState>, undo: bool) -> bool {
        let steps = if undo {
            &self.history.done
        } else {
            &self.history.undone
        };
        let (Some(step), Some(cell)) = (
            steps.last(),
            self.cells.iter().find(|cell| cell.editor == *editor),
        ) else {
            return false;
        };
        step.texts.iter().any(|text| {
            let now = if undo { &text.after } else { &text.before };
            text.handle == cell.handle && cell.sent == *now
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
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let before = book.shape();
        let mut order = Vec::new();
        let mut added = Vec::new();
        for entry in entries {
            let draft = match entry {
                Entry::Old(handle) => {
                    order.push(handle);
                    continue;
                }
                Entry::New(draft) => draft,
            };
            let size = self
                .settings
                .tab_size(book.path.as_deref(), &draft.language);
            let handle = book.next_handle;
            book.next_handle += 1;
            order.push(handle);
            let old = match draft.origin {
                Origin::Heir(old) => book.cells.iter().find(|cell| cell.handle == old),
                _ => None,
            };
            let data = CellData {
                handle,
                markup: draft.markup,
                language: draft.language,
                text: draft.text,
                output: String::new(),
                previews: vec![],
                order: None,
                attachments: old
                    .map(|cell| cell.pictures.attachments())
                    .unwrap_or_default(),
            };
            let cell = Self::make_cell(data, size, &book.id, &book.budget, window, cx);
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
            book.retired.insert(handle, cell);
        }
        let mut rewrites = Vec::new();
        for (handle, text) in texts {
            let Some(cell) = book.cells.iter().find(|cell| cell.handle == handle) else {
                continue;
            };
            let size = (self.settings).tab_size(book.path.as_deref(), &cell.language);
            let data = (handle, cell.markup, cell.language.as_str());
            let other = Self::make_face(data, text, size, &book.id, window, cx);
            rewrites.push(Rewrite {
                handle,
                before: cell.sent.clone(),
                after: other.sent.clone(),
                other,
            });
        }
        book.set_order(&order);
        let texts = book.rewrite(&mut rewrites);
        book.selection = select(book.cells.len());
        let after = book.shape();
        book.history.undone.clear();
        book.history.done.push(Step {
            before: before.clone(),
            after,
            texts: rewrites,
        });
        self.send_arranged(before.order, order, added, texts, cx);
    }

    /// Take back the last change to the list of cells, or do it again.
    pub(super) fn replay_cells(&mut self, undo: bool, cx: &mut Context<Self>) -> bool {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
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
        book.set_order(&order);
        let texts = book.rewrite(&mut step.texts);
        book.selection = selection;
        if undo {
            book.history.undone.push(step);
        } else {
            book.history.done.push(step);
        }
        self.send_arranged(old, order, added, texts, cx);
        true
    }

    fn send_arranged(
        &mut self,
        before: Vec<u64>,
        order: Vec<u64>,
        added: Vec<Value>,
        texts: Vec<Value>,
        cx: &mut Context<Self>,
    ) {
        let Some(Tab::Notebook(book)) = self.tabs.get_mut(self.active) else {
            return;
        };
        let mut events = Vec::new();
        if before != order {
            book.changed();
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
        cx.notify();
    }
}
