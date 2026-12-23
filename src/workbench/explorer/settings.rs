//! How Explorer sorts, joins and nests files, and which files it shows on its
//! own once an editor opens them.
use super::*;
use workspace::{
    PathGlobs,
    tree::{Letters, Nesting, Options, Order},
};

const NOT_REVEALED: [&str; 2] = ["**/node_modules", "**/bower_components"];

impl super::super::settings::Settings {
    fn tree_options(&self, project: &workspace::Project) -> Options {
        let text = |key| self.get(key, "").as_str().unwrap_or_default();
        let nesting = project
            .folders
            .iter()
            .filter(|folder| {
                self.at(Some(&folder.path), "explorer.fileNesting.enabled", "") == true
            })
            .map(|folder| {
                let mut patterns = Nesting::defaults();
                patterns.extend(self.merged(Some(&folder.path), "explorer.fileNesting.patterns"));
                (folder.path.clone(), Nesting::new(&patterns))
            })
            .collect();
        Options {
            order: Order::parse(text("explorer.sortOrder")),
            letters: Letters::parse(text("explorer.sortOrderLexicographicOptions")),
            reverse: self.get("explorer.sortOrderReverse", "") == true,
            compact: self.get("explorer.compactFolders", "") != false,
            open_nests: self.get("explorer.fileNesting.expand", "") != false,
            nesting,
        }
    }

    /// Returns whether the rows need to be read again.
    pub(in crate::workbench) fn update_tree(&self, workspace: &mut Workspace) -> bool {
        let options = self.tree_options(&workspace.project);
        workspace.configure(options)
    }

    fn reveals(&self, project: &workspace::Project, path: &Path) -> bool {
        let Some(folder) = project.folder(path) else {
            return false;
        };
        let mut patterns: serde_json::Map<_, _> = NOT_REVEALED
            .into_iter()
            .map(|pattern| (pattern.to_owned(), Value::Bool(true)))
            .collect();
        patterns.extend(self.merged(None, "explorer.autoRevealExclude"));
        !PathGlobs::new(&patterns).matches(&folder.path, path)
    }
}

impl Workbench {
    /// Select the file of the active editor, if the settings ask for it.
    pub(in crate::workbench) fn reveal_active(&mut self, path: &Path) {
        let mode = self.settings.get("explorer.autoReveal", "");
        if *mode == false || !self.settings.reveals(&self.workspace.project, path) {
            return;
        }
        let scroll = *mode != "focusNoScroll";
        self.select_in_tree(path, scroll);
    }

    /// The user wants to see it, also when a search hides it.
    pub(in crate::workbench) fn show_in_tree(&mut self, path: &Path, scroll: bool) {
        self.select_in_tree(path, scroll);
        if self.workspace.filtered() && self.workspace.position(path).is_none() {
            self.close_file_search();
        }
    }

    fn select_in_tree(&mut self, path: &Path, scroll: bool) {
        self.explorer.selection.single(Some(path.to_owned()));
        self.workspace.reveal(path);
        if scroll && let Some(row) = self.workspace.position(path) {
            self.tree_scroll
                .scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_have_their_own_nesting_and_reveal_rules_are_shared() -> Result<()> {
        let scratch = tempfile::tempdir()?;
        let base = workspace::canonicalize(scratch.path())?;
        let roots = ["one", "two"].map(|name| base.join(name));
        for root in &roots {
            std::fs::create_dir(root)?;
        }
        let project = workspace::Project::open(roots.to_vec())?;
        let mut settings = super::super::super::settings::Settings::default();
        let options = settings.tree_options(&project);
        assert_eq!(options, Options::default());
        settings.user = json!({
            "explorer.sortOrder": "type",
            "explorer.sortOrderLexicographicOptions": "unicode",
            "explorer.sortOrderReverse": true,
            "explorer.compactFolders": false,
            "explorer.autoRevealExclude": {"**/bower_components": false, "**/out": true},
        });
        settings.folders = vec![(
            roots[1].clone(),
            json!({
                "explorer.fileNesting.enabled": true,
                "explorer.fileNesting.patterns": {"*.md": "${capture}.*.md"},
            }),
        )];
        let options = settings.tree_options(&project);
        assert_eq!(options.order, Order::Type);
        assert_eq!(options.letters, Letters::Unicode);
        assert!(options.reverse && !options.compact && options.open_nests);
        assert_eq!(options.nesting.len(), 1);
        let nesting = &options.nesting[&roots[1]];
        let names = ["a.js", "a.ts", "b.fr.md", "b.md"].map(String::from);
        let nests = nesting.arrange(&names, "two");
        assert_eq!(nests, [None, Some(vec![0]), None, Some(vec![2])]);
        for (path, shown) in [
            ("one/main.rs", true),
            ("one/node_modules/a/index.js", false),
            ("two/bower_components/a.js", true),
            ("two/out/a.js", false),
        ] {
            assert_eq!(settings.reveals(&project, &base.join(path)), shown);
        }
        assert!(!settings.reveals(&project, &base.join("elsewhere")));
        Ok(())
    }
}
