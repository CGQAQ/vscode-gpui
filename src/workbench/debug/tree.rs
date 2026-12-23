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
        let mut rows = vec![];
        let mut last = None;
        for point in &self.points {
            if self.is_tree && last != Some(&point.path) {
                last = Some(&point.path);
                rows.push(Row::File(point.path.clone()));
            }
            if !self.is_tree || self.is_open(&point.path) {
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
        let at = point.line.saturating_sub(1);
        let found = match self.index(&point.path).and_then(|ix| self.tabs[ix].doc()) {
            Some(doc) => {
                let text = doc.editor.read(cx).text();
                (at < text.lines_len()).then(|| text.slice_line(at).to_string())
            }
            None => {
                let mut texts = self.debug.texts.borrow_mut();
                let lines = texts.entry(point.path.clone()).or_insert_with(|| {
                    let small =
                        std::fs::metadata(&point.path).is_ok_and(|file| file.len() < 1 << 20);
                    let text = small.then(|| std::fs::read(&point.path).ok()).flatten();
                    let text = String::from_utf8_lossy(text.as_deref().unwrap_or_default());
                    Rc::new(text.lines().map(str::to_owned).collect())
                });
                if lines.is_empty() {
                    return "(cannot load line)".into();
                }
                lines.get(at).cloned()
            }
        };
        match found.as_deref().map(str::trim) {
            None => "(line not found)".into(),
            Some("") => "(empty line)".into(),
            Some(text) => text.to_owned(),
        }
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
