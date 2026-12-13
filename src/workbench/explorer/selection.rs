//! The keyboard cursor can move without disturbing the selection. Paths keep
//! both the anchor and the selected files stable when rows are re-indexed.
use super::*;
use std::collections::HashSet;

#[derive(Default)]
pub(in crate::workbench) struct Selection {
    pub cursor: Option<PathBuf>,
    anchor: Option<PathBuf>,
    entries: HashSet<PathBuf>,
}

impl Selection {
    pub fn single(&mut self, path: Option<PathBuf>) {
        self.entries.clear();
        self.entries.extend(path.iter().cloned());
        self.cursor = path.clone();
        self.anchor = path;
    }

    pub fn contains(&self, path: &Path) -> bool {
        self.entries.contains(path)
    }

    pub fn multiple(&self) -> bool {
        self.entries.len() > 1
    }

    pub fn select(&mut self, ws: &Workspace, index: usize, toggle: bool, range: bool) {
        let rows = ws.rows();
        let Some(row) = rows.get(index) else { return };
        let path = &row.path;
        if range {
            let start = rows
                .iter()
                .position(|r| Some(&r.path) == self.anchor.as_ref())
                .unwrap_or_else(|| {
                    self.anchor = Some(path.clone());
                    index
                });
            if !toggle {
                self.entries.clear();
            }
            self.entries.extend(
                rows[start.min(index)..=start.max(index)]
                    .iter()
                    .filter(|r| !ws.project.is_root(&r.path))
                    .map(|r| r.path.clone()),
            );
        } else if toggle && !ws.project.is_root(path) {
            self.entries.retain(|p| !ws.project.is_root(p));
            if !self.entries.remove(path) {
                self.entries.insert(path.clone());
            }
            self.anchor = Some(path.clone());
        } else {
            self.single(Some(path.clone()));
        }
        self.cursor = Some(path.clone());
    }

    pub(super) fn all(&mut self, ws: &Workspace) {
        self.entries = ws
            .rows()
            .iter()
            .filter(|r| !ws.project.is_root(&r.path))
            .map(|r| r.path.clone())
            .collect();
        self.anchor = ws
            .rows()
            .iter()
            .find(|r| self.contains(&r.path))
            .map(|r| r.path.clone());
        if !self.cursor.as_ref().is_some_and(|p| self.contains(p)) {
            self.cursor = self.anchor.clone();
        }
    }

    pub fn visible(&self, ws: &Workspace) -> Vec<PathBuf> {
        ws.rows()
            .iter()
            .filter(|r| self.contains(&r.path))
            .map(|r| r.path.clone())
            .collect()
    }

    pub(super) fn transferred(&mut self, plan: &workspace::transfer::Plan) {
        self.single(plan.entries.first().map(|item| item.to.clone()));
        self.entries
            .extend(plan.entries.iter().map(|item| item.to.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn toggles_and_reversible_ranges_cross_roots_without_selecting_them() -> Result<()> {
        let scratch = tempfile::tempdir()?;
        let roots = ["A", "B"].map(|dir| scratch.path().join(dir));
        for root in &roots {
            fs::create_dir(root)?;
            for name in ["1", "2", "3"] {
                fs::write(root.join(name), name)?;
            }
        }
        let mut ws = Workspace::from_project(workspace::Project::open(roots.to_vec())?);
        let mut selection = Selection::default();
        let path = |i: usize| ws.rows()[i].path.clone();
        selection.select(&ws, 2, false, false);
        selection.select(&ws, 6, false, true);
        assert_eq!(selection.visible(&ws), [path(2), path(3), path(5), path(6)]);
        selection.select(&ws, 1, false, true);
        assert_eq!(selection.visible(&ws), [path(1), path(2)]);
        selection.select(&ws, 5, true, false);
        selection.select(&ws, 2, true, false);
        assert_eq!(selection.visible(&ws), [path(1), path(5)]);
        selection.all(&ws);
        assert_eq!(selection.visible(&ws).len(), 6);
        let root = path(0);
        ws.toggle(&root);
        assert_eq!(selection.visible(&ws).len(), 3);
        Ok(())
    }
}
