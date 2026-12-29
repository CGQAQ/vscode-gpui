//! A search in the lists of Run and Debug: the texts of the rows, and the rows
//! that are left with it.
use super::*;
use list::Row;
use list_commands::List;
use stack::StackRow;
use tree_find::{Names, Query, fold};
use values::{Pane, ValueRow};

impl Debugger {
    pub(in crate::workbench) fn shown_values(&self, pane: Pane) -> Vec<ValueRow<'_>> {
        let rows = self.value_rows(pane);
        match &self.tree(pane).list.wanted {
            Some(query) => query.sift(rows, |row| row.trail.len(), |row| vec![row.item.label()]),
            None => rows,
        }
    }

    pub(in crate::workbench) fn shown_stack(&self) -> Vec<StackRow> {
        let Some(query) = &self.stack.wanted else {
            return self.stack_rows();
        };
        let rows = query.sift(
            self.all_stack_rows(),
            |row| self.stack_depth(row),
            |row| self.stack_names(row),
        );
        let closed = |row: &StackRow| match row {
            StackRow::Thread(id) => !self.shows_frames(*id),
            _ => false,
        };
        fold(rows, |row| self.stack_depth(row), closed)
    }

    pub(in crate::workbench) fn stack_depth(&self, row: &StackRow) -> usize {
        usize::from(self.threads.len() > 1 && !matches!(row, StackRow::Thread(_)))
    }

    /// The place comes after the name of a frame.
    pub(in crate::workbench) fn stack_names(&self, row: &StackRow) -> Names {
        let frame = |id: &i64| self.frames.iter().position(|frame| frame.id == *id);
        vec![
            match row {
                StackRow::Thread(id) => {
                    let thread = self.threads.iter().find(|thread| thread.id == *id);
                    thread.map(|thread| {
                        let state = thread.reason.as_deref().unwrap_or("Running");
                        format!("{} {state}", thread.name)
                    })
                }
                StackRow::Frame(id) => frame(id).map(|ix| self.frame_text(&self.frames[ix])),
                StackRow::Quiet(_) => Some("Show More Stack Frames".into()),
                StackRow::More => Some("Load More Stack Frames".into()),
            }
            .unwrap_or_default(),
        ]
    }

    pub(in crate::workbench) fn shown_points(&self) -> Vec<Row> {
        let Some(query) = &self.list.wanted else {
            return self.rows();
        };
        let depth = |row: &Row| usize::from(self.is_tree && matches!(row, Row::Source(_)));
        let rows = query.sift(self.all_rows(), depth, |row| self.point_names(row));
        let closed = |row: &Row| matches!(row, Row::File(path) if !self.is_open(path));
        fold(rows, depth, closed)
    }

    pub(in crate::workbench) fn point_names(&self, row: &Row) -> Names {
        let find = match row {
            Row::Exception(id) => {
                let point = self.exceptions.iter().find(|point| point.filter == *id);
                point.map(|point| point.label.clone())
            }
            Row::Function(id) => {
                let point = self.functions.iter().find(|point| point.id == *id);
                point.map(|point| point.function_name.clone())
            }
            Row::Data(id) => {
                let point = self.data.iter().find(|point| point.id == *id);
                point.map(|point| point.label.clone())
            }
            Row::Instruction(id) => {
                let point = self.instructions.iter().find(|point| point.id == *id);
                point.map(|point| point.address.clone())
            }
            Row::Generated(id) => {
                let point = self.generated.iter().find(|point| point.id == *id);
                point.map(|point| format!("{}:{}", point.title, point.binding.line))
            }
            Row::File(path) => Some(self.source_name(path)),
            Row::Source(id) => {
                let point = self.point(id);
                point.map(|point| format!("{}:{}", self.source_name(&point.path), point.line))
            }
        };
        vec![find.unwrap_or_default()]
    }

    /// The query of a list that hides rows.
    pub(in crate::workbench) fn wanted(&mut self, list: List) -> Option<&mut Option<Query>> {
        Some(match list {
            List::Values(pane) => &mut self.tree_mut(pane).list.wanted,
            List::Stack => &mut self.stack.wanted,
            List::Points => &mut self.list.wanted,
            List::Scripts => &mut self.scripts.list.wanted,
            _ => return None,
        })
    }

    pub(in crate::workbench) fn names_of(&self, list: List) -> Vec<Names> {
        match list {
            List::Values(pane) => {
                let rows = self.shown_values(pane).into_iter();
                rows.map(|row| vec![row.item.label()]).collect()
            }
            List::Stack => {
                let rows = self.shown_stack();
                rows.iter().map(|row| self.stack_names(row)).collect()
            }
            List::Points => {
                let rows = self.shown_points();
                rows.iter().map(|row| self.point_names(row)).collect()
            }
            List::Scripts => {
                let rows = self.scripts.shown().into_iter();
                rows.map(|row| vec![row.label]).collect()
            }
            _ => vec![],
        }
    }

    /// The rows with their depth and whether they are open, and the chosen one.
    pub(in crate::workbench) fn lines_of(
        &self,
        list: List,
    ) -> (Vec<(usize, Option<bool>)>, Option<usize>) {
        match list {
            List::Values(pane) => {
                let rows = self.shown_values(pane);
                let chosen = self.tree(pane).list.chosen.as_ref();
                let at = rows.iter().position(|row| Some(&row.trail) == chosen);
                let lines = rows.iter().map(|row| {
                    let open = row.item.expands().then_some(row.is_open);
                    (row.trail.len() - 1, open)
                });
                (lines.collect(), at)
            }
            List::Stack => {
                let rows = self.shown_stack();
                let chosen = self.stack.chosen.as_ref();
                let at = rows.iter().position(|row| Some(row) == chosen);
                let lines = rows.iter().map(|row| match row {
                    StackRow::Thread(id) => (0, Some(self.shows_frames(*id))),
                    row => (self.stack_depth(row), None),
                });
                (lines.collect(), at)
            }
            List::Points => {
                let rows = self.shown_points();
                let chosen = self.list.chosen.as_ref();
                let at = rows.iter().position(|row| Some(row) == chosen);
                let lines = rows.iter().map(|row| match row {
                    Row::File(path) => (0, Some(self.is_open(path))),
                    Row::Source(_) => (usize::from(self.is_tree), None),
                    _ => (0, None),
                });
                (lines.collect(), at)
            }
            List::Scripts => {
                let rows = self.scripts.shown();
                let chosen = self.scripts.list.chosen.as_ref();
                let at = rows.iter().position(|row| Some(&row.key) == chosen);
                let lines = rows.iter().map(|row| {
                    let open = (row.kind != scripts::Kind::File).then_some(row.is_open);
                    (row.depth, open)
                });
                (lines.collect(), at)
            }
            _ => (vec![], None),
        }
    }

    /// Choose a row and bring it into sight.
    pub(in crate::workbench) fn go_in(&mut self, list: List, row: usize) {
        match list {
            List::Values(pane) => {
                let trail = self
                    .shown_values(pane)
                    .get(row)
                    .map(|row| row.trail.clone());
                self.last_pane = pane;
                let list = &mut self.tree_mut(pane).list;
                list.chosen = trail;
                list.reveal.set(true);
            }
            List::Stack => {
                self.stack.chosen = self.shown_stack().get(row).cloned();
                self.stack.reveal.set(true);
            }
            List::Points => {
                self.list.chosen = self.shown_points().get(row).cloned();
                self.list.reveal.set(true);
            }
            List::Scripts => {
                let key = self.scripts.shown().get(row).map(|row| row.key.clone());
                self.scripts.list.chosen = key;
                self.scripts.list.reveal.set(true);
            }
            _ => {}
        }
    }

    /// Close a row that is open.
    pub(in crate::workbench) fn close_in(&mut self, list: List, row: usize) {
        match list {
            List::Values(pane) => {
                let trail = self
                    .shown_values(pane)
                    .get(row)
                    .map(|row| row.trail.clone());
                if let Some(trail) = trail {
                    self.toggle(pane, &trail);
                }
            }
            List::Stack => {
                self.close_thread(true);
            }
            List::Points => {
                if let Some(Row::File(path)) = self.shown_points().get(row) {
                    self.fold_file(path, Some(false));
                }
            }
            List::Scripts => {
                let key = self.scripts.shown().get(row).map(|row| row.key.clone());
                if let Some(key) = key {
                    self.scripts.toggle(&key);
                }
            }
            _ => {}
        }
    }

    pub(in crate::workbench) fn focus_in(&self, list: List) -> Option<FocusHandle> {
        match list {
            List::Values(pane) => self.tree(pane).list.focus.clone(),
            List::Stack => self.stack.focus.clone(),
            List::Points => self.list.focus.clone(),
            List::Scripts => self.scripts.list.focus.clone(),
            _ => None,
        }
    }

    /// The list with the keyboard.
    pub(in crate::workbench) fn focused_list(&self, w: &Window) -> Option<List> {
        let lists = [
            List::Values(Pane::Variables),
            List::Values(Pane::Watch),
            List::Values(Pane::Hover),
            List::Stack,
            List::Points,
            List::Scripts,
        ];
        lists.into_iter().find(|list| {
            let focus = self.focus_in(*list);
            focus.is_some_and(|focus| focus.is_focused(w))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use host::debug::{Thread, Variable};

    fn query(text: &str) -> Option<Query> {
        Query::new(text, false, true)
    }

    fn value(name: &str, value: &str, reference: i64) -> Variable {
        Variable {
            name: name.into(),
            value: value.into(),
            reference,
            ..Default::default()
        }
    }

    #[test]
    fn values_are_found_by_their_name_and_what_they_are() {
        let mut debug = Debugger::default();
        debug.receive_variables(0, vec![value("Locals", "", 1), value("Globals", "", 9)]);
        let inside = [value("count", "12", 0), value("door", "'open'", 0)];
        debug.receive_variables(1, inside.to_vec());
        let shown = |debug: &Debugger| -> Vec<String> {
            let rows = debug.shown_values(Pane::Variables).into_iter();
            rows.map(|row| row.item.name.clone()).collect()
        };
        assert_eq!(shown(&debug), ["Locals", "count", "door", "Globals"]);
        debug.values.list.wanted = query("OPEN");
        assert_eq!(shown(&debug), ["Locals", "door"]);
        debug.values.list.wanted = query("count: 1");
        assert_eq!(shown(&debug), ["Locals", "count"]);
        debug.go_in(List::Values(Pane::Variables), 1);
        let (lines, at) = debug.lines_of(List::Values(Pane::Variables));
        assert_eq!((lines.len(), at), (2, Some(1)));
        // What is hidden is still there.
        assert_eq!(debug.value_rows(Pane::Variables).len(), 4);
    }

    #[test]
    fn frames_are_found_in_a_closed_thread() {
        let thread = |id: i64| Thread {
            id,
            name: format!("Worker {id}"),
            paused: true,
            reason: Some("Paused on step".into()),
            menu: None,
        };
        let frame = |id, name: &str| Frame {
            id,
            name: name.into(),
            path: Some("main.js".into()),
            line: 7,
            ..Default::default()
        };
        let mut debug = Debugger {
            frames: vec![frame(1, "add"), frame(2, "start")],
            threads: vec![thread(7), thread(8)],
            thread_id: Some(8),
            ..Default::default()
        };
        debug.stack.wanted = query("add");
        assert_eq!(
            debug.shown_stack(),
            [StackRow::Thread(8), StackRow::Frame(1)]
        );
        debug.closed_thread = Some(8);
        assert_eq!(debug.shown_stack(), [StackRow::Thread(8)]);
        debug.stack.wanted = query("7 paused");
        assert_eq!(debug.shown_stack(), [StackRow::Thread(7)]);
        debug.stack.wanted = query("main.js:7");
        assert_eq!(debug.shown_stack(), [StackRow::Thread(8)]);
    }

    #[test]
    fn breakpoints_are_found_by_file_and_line() {
        let point = |id: &str, path: &str, line| Breakpoint {
            id: id.into(),
            path: path.into(),
            binding: host::debug::SourceBinding {
                line,
                enabled: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut debug = Debugger {
            points: vec![point("a", "src/main.js", 4), point("b", "src/x.js", 12)],
            is_tree: true,
            ..Default::default()
        };
        let main = Row::File("src/main.js".into());
        debug.list.wanted = query("n.js:4");
        assert_eq!(
            debug.shown_points(),
            [main.clone(), Row::Source("a".into())]
        );
        debug.fold_file(Path::new("src/main.js"), Some(false));
        assert_eq!(debug.shown_points(), [main]);
        debug.list.wanted = None;
        assert_eq!(debug.shown_points().len(), 3);
    }
}
