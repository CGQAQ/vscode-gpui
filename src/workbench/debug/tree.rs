//! The breakpoints of files as a tree, with a row for each file, or as a flat
//! list.
use super::*;
use list::Row;
use std::cell::RefCell;

pub(in crate::workbench) const PRESENTATION: &str = "debug.breakpointsView.presentation";

/// The texts of files that no editor has.
pub(in crate::workbench) type Texts = RefCell<HashMap<PathBuf, Rc<Vec<String>>>>;

/// A file has the state of its breakpoints. With some of them on it is neither.
pub(in crate::workbench) fn state(points: &[&Breakpoint]) -> Option<bool> {
    let on = points.iter().filter(|point| point.enabled).count();
    match on {
        0 => Some(false),
        _ if on == points.len() => Some(true),
        _ => None,
    }
}

impl Debugger {
    pub(in crate::workbench) fn points_in(&self, path: &Path) -> Vec<&Breakpoint> {
        let points = self.points.iter();
        points.filter(|point| point.path == path).collect()
    }

    /// The rows for the breakpoints of files.
    pub(in crate::workbench) fn file_rows(&self) -> Vec<Row> {
        self.file_rows_with(false)
    }

    /// The same as if all files were open.
    pub(super) fn all_file_rows(&self) -> Vec<Row> {
        self.file_rows_with(true)
    }

    fn file_rows_with(&self, all: bool) -> Vec<Row> {
        let mut rows = vec![];
        let mut last = None;
        for point in &self.points {
            if self.is_tree && last != Some(&point.path) {
                last = Some(&point.path);
                rows.push(Row::File(point.path.clone()));
            }
            if !self.is_tree || all || self.is_open(&point.path) {
                rows.push(Row::Source(point.id.clone()));
            }
        }
        rows
    }

    pub(in crate::workbench) fn is_open(&self, path: &Path) -> bool {
        !self.closed_files.contains(path)
    }

    /// Open or close the breakpoints of a file. None is the other way round.
    pub(super) fn fold_file(&mut self, path: &Path, open: Option<bool>) {
        if open.unwrap_or(!self.is_open(path)) {
            self.closed_files.remove(path);
        } else {
            self.closed_files.insert(path.to_owned());
        }
    }
}

impl Workbench {
    /// Follow the setting, wherever it was changed.
    pub(in crate::workbench) fn sync_points_presentation(&mut self) {
        self.debug.is_tree = self.settings.get(PRESENTATION, "") == "tree";
    }

    pub(super) fn switch_presentation(&mut self, cx: &mut Context<Self>) {
        let next = if self.debug.is_tree { "list" } else { "tree" };
        let own = self.settings.workspace.get(PRESENTATION).is_some();
        if let Err(error) = self.write_preference(own, PRESENTATION, json!(next), cx) {
            let text = format!("Could not change {PRESENTATION}. {error:#}");
            return self.message("error", text, cx);
        }
        self.sync_points_presentation();
        cx.notify();
    }

    /// What a line with a breakpoint says.
    pub(in crate::workbench) fn point_text(&self, point: &Breakpoint, cx: &App) -> String {
        match self.line_text(&point.path, point.line.saturating_sub(1), cx) {
            Err(problem) => problem.into(),
            Ok(text) if text.trim().is_empty() => "(empty line)".into(),
            Ok(text) => text.trim().to_owned(),
        }
    }

    /// A line of a file, or why there is none.
    pub(in crate::workbench) fn line_text(
        &self,
        path: &Path,
        at: usize,
        cx: &App,
    ) -> Result<String, &'static str> {
        let is_cell = texts::is_cell(path);
        let doc = match is_cell {
            true => self.text_at(path),
            false => self.index(path).and_then(|ix| self.tabs[ix].doc()),
        };
        let found = match doc {
            Some(doc) => {
                let text = doc.editor.read(cx).text();
                (at < text.lines_len()).then(|| text.slice_line(at).to_string())
            }
            None if is_cell => return Err("(the notebook is closed)"),
            None => {
                let there = crate::remote::is(path);
                if there {
                    let lines = self.debug.known.borrow_mut().text(path).ok_or("")?;
                    let missing = match lines.is_empty() {
                        true => "(cannot load line)",
                        false => "(line not found)",
                    };
                    return lines.get(at).cloned().ok_or(missing);
                }
                let mut texts = self.debug.texts.borrow_mut();
                let lines = texts.entry(path.to_owned()).or_insert_with(|| {
                    let small = std::fs::metadata(path).is_ok_and(|file| file.len() < 1 << 20);
                    let text = small.then(|| std::fs::read(path).ok()).flatten();
                    let text = String::from_utf8_lossy(text.as_deref().unwrap_or_default());
                    Rc::new(text.lines().map(str::to_owned).collect())
                });
                if lines.is_empty() {
                    return Err("(cannot load line)");
                }
                lines.get(at).cloned()
            }
        };
        found.ok_or("(line not found)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_has_a_row_for_each_file_that_can_be_closed() {
        let mut debug = Debugger::default();
        debug.receive_points(vec![
            Breakpoint::new("b.js".into(), 4),
            Breakpoint::new("a.js".into(), 9),
            Breakpoint::new("b.js".into(), 2),
        ]);
        let ids: Vec<_> = debug
            .points
            .iter()
            .map(|p| Row::Source(p.id.clone()))
            .collect();
        let [a, b, c] = ids.as_slice() else {
            unreachable!()
        };
        assert_eq!(debug.file_rows(), [a.clone(), b.clone(), c.clone()]);
        debug.is_tree = true;
        let file = |name: &str| Row::File(name.into());
        let all = [file("a.js"), a.clone(), file("b.js"), b.clone(), c.clone()];
        assert_eq!(debug.file_rows(), all);
        debug.fold_file(Path::new("b.js"), None);
        assert_eq!(debug.file_rows(), all[..3]);
        debug.fold_file(Path::new("b.js"), Some(true));
        assert_eq!(debug.file_rows(), all);
    }

    #[test]
    fn a_file_is_on_off_or_neither() {
        let mut points = [1, 2].map(|line| Breakpoint::new("a.js".into(), line));
        assert_eq!(state(&points.each_ref()), Some(true));
        points[0].enabled = false;
        assert_eq!(state(&points.each_ref()), None);
        points[1].enabled = false;
        assert_eq!(state(&points.each_ref()), Some(false));
    }
}
