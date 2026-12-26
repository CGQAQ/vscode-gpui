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
        if let Some(row) = ws.rows().get(index) {
            self.pick(ws, &row.path, toggle, range);
        }
    }

    /// Select one folder of a joined row, or the only item of any other row.
    pub fn pick(&mut self, ws: &Workspace, path: &Path, toggle: bool, range: bool) {
        let rows = ws.rows();
        let Some(index) = ws.position(path) else {
            return;
        };
        if range {
            let anchor = self
                .anchor
                .take()
                .and_then(|anchor| Some((ws.position(&anchor)?, anchor)));
            let (start, anchor) = anchor.unwrap_or_else(|| (index, path.to_owned()));
            if !toggle {
                self.entries.clear();
            }
            self.entries.extend(
                rows[start.min(index)..=start.max(index)]
                    .iter()
                    .map(|row| match row {
                        row if row.holds(path) => path,
                        row if row.holds(&anchor) => &anchor,
                        row => &row.path,
                    })
                    .filter(|path| !ws.project.is_root(path))
                    .map(Path::to_owned),
            );
            self.anchor = Some(anchor);
        } else if toggle && !ws.project.is_root(path) {
            self.entries.retain(|p| !ws.project.is_root(p));
            if !self.entries.remove(path) {
                self.entries.insert(path.to_owned());
            }
            self.anchor = Some(path.to_owned());
        } else {
            self.single(Some(path.to_owned()));
        }
        self.cursor = Some(path.to_owned());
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

    #[cfg(any(test, feature = "smoke"))]
    pub fn visible(&self, ws: &Workspace) -> Vec<PathBuf> {
        ws.rows()
            .iter()
            .flat_map(|row| row.parts())
            .filter(|path| self.contains(path))
            .cloned()
            .collect()
    }

    /// What a command works on. A cursor outside the selection stands alone.
    /// `nests` adds the files that a closed nest hides.
    pub fn targets(&self, ws: &Workspace, nests: bool) -> Vec<PathBuf> {
        let Some((cursor, _)) = self
            .cursor
            .as_ref()
            .and_then(|path| Some((path, ws.position(path)?)))
        else {
            return vec![];
        };
        match self.contains(cursor) {
            true => self.chosen(ws, nests),
            false => found(ws, nests, |path| path == cursor),
        }
    }

    /// All that is selected, wherever the cursor is.
    pub fn chosen(&self, ws: &Workspace, nests: bool) -> Vec<PathBuf> {
        found(ws, nests, |path| self.contains(path))
    }

    /// The folder next to the cursor in a joined row that this key goes to.
    pub(in crate::workbench) fn beside(&self, ws: &Workspace, key: &str) -> Option<PathBuf> {
        let cursor = self.cursor.as_ref()?;
        let parts: Vec<_> = ws.rows()[ws.position(cursor)?].parts().collect();
        let at = parts.iter().position(|part| *part == cursor)?;
        let last = parts.len() - 1;
        let to = match key {
            "left" => at.checked_sub(1)?,
            "right" if at < last => at + 1,
            "home" if at > 0 => 0,
            "end" if at < last => last,
            _ => return None,
        };
        Some(parts[to].clone())
    }

    pub(super) fn these(&mut self, paths: &[PathBuf]) {
        self.single(paths.first().cloned());
        self.entries.extend(paths.iter().cloned());
    }
}

fn found(ws: &Workspace, nests: bool, wanted: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut paths = vec![];
    for row in ws.rows() {
        let before = paths.len();
        paths.extend(row.parts().filter(|path| wanted(path)).cloned());
        if nests && paths.len() > before && !row.expanded {
            paths.extend(row.nested.iter().cloned());
        }
    }
    paths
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

    #[test]
    fn folders_of_a_joined_row_and_files_of_a_closed_nest_can_be_picked() -> Result<()> {
        use workspace::tree::{Nesting, Options};
        let scratch = tempfile::tempdir()?;
        let root = workspace::canonicalize(scratch.path())?;
        fs::create_dir_all(root.join("src/main/java"))?;
        for name in ["src/main/java/App.java", "a.ts", "a.js", "z.txt"] {
            fs::write(root.join(name), name)?;
        }
        let mut ws = Workspace::new(root.clone());
        let nesting = Nesting::new(&Nesting::defaults());
        ws.configure(Options {
            open_nests: false,
            nesting: [(root.clone(), nesting)].into(),
            ..Default::default()
        });
        ws.refresh();
        ws.expand(&root.join("src"));
        let path = |name: &str| root.join(name);
        let mut selection = Selection::default();
        let java = path("src/main/java");
        selection.select(&ws, 0, false, false);
        assert_eq!(selection.cursor.as_ref(), Some(&java));
        let mut walk = vec![];
        for key in [
            "right", "left", "left", "left", "end", "end", "home", "right",
        ] {
            let next = selection.beside(&ws, key);
            walk.push(next.is_some());
            if let Some(next) = next {
                selection.single(Some(next));
            }
        }
        assert_eq!(walk, [false, true, true, false, true, false, true, true]);
        let middle = path("src/main");
        assert_eq!(selection.visible(&ws), std::slice::from_ref(&middle));
        // A range keeps the folder it started from.
        selection.pick(&ws, &path("a.ts"), false, true);
        let chosen = [middle, path("src/main/java/App.java"), path("a.ts")];
        assert_eq!(selection.visible(&ws), chosen);
        let mut all = chosen.to_vec();
        all.push(path("a.js"));
        assert_eq!(selection.targets(&ws, true), all);
        assert_eq!(selection.targets(&ws, false), chosen);
        // The cursor can move on without the selection.
        selection.cursor = Some(path("z.txt"));
        assert_eq!(selection.targets(&ws, true), [path("z.txt")]);
        assert_eq!(selection.chosen(&ws, true), all);
        selection.cursor = None;
        assert!(selection.targets(&ws, true).is_empty());
        Ok(())
    }
}
