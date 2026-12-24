//! Notice files that other programs add, remove or rename.
use super::*;
use crate::workspace::PathGlobs;
use serde_json::Map;

/// The patterns of `files.watcherExclude` for one folder of the workspace.
struct Unwatched {
    root: PathBuf,
    globs: PathGlobs,
}

impl Unwatched {
    fn new(root: &Path, rules: Map<String, Value>) -> Self {
        let inside = |key: String| match Path::new(&key).strip_prefix(root) {
            Ok(rest) => rest.to_string_lossy().replace('\\', "/"),
            Err(_) => key,
        };
        let rules = rules.into_iter().map(|(key, on)| (inside(key), on));
        Self {
            root: root.to_owned(),
            globs: PathGlobs::new(&rules.collect()),
        }
    }

    /// Whether nothing that happens in this folder counts.
    fn covers(&self, folder: &Path) -> bool {
        folder.starts_with(&self.root) && self.globs.matches(&self.root, &folder.join("_"))
    }
}

impl Workbench {
    /// Whether anybody would see a change. An open name field keeps its place.
    fn tree_shown(&self) -> bool {
        self.side_visible(Sidebar::Explorer) && self.expanded && !self.explorer.busy()
    }

    fn unwatched(&self) -> Vec<(PathBuf, Map<String, Value>)> {
        let folders = self.workspace.project.folders.iter();
        folders
            .map(|folder| {
                let rules = self
                    .settings
                    .merged(Some(&folder.path), "files.watcherExclude");
                (folder.path.clone(), rules)
            })
            .filter(|(_, rules)| !rules.is_empty())
            .collect()
    }

    pub(in crate::workbench) fn watch_explorer(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(950))
                    .await;
                let Ok(stamps) = this.read_with(cx, |app, _| {
                    app.tree_shown()
                        .then(|| (app.workspace.stamps(), app.unwatched()))
                }) else {
                    break;
                };
                let Some((mut stamps, rules)) = stamps else {
                    continue;
                };
                let look = async move {
                    let rules: Vec<_> = (rules.into_iter())
                        .map(|(root, rules)| Unwatched::new(&root, rules))
                        .collect();
                    stamps.retain(|path| !rules.iter().any(|rule| rule.covers(path)));
                    stamps.changed()
                };
                let changed = cx.background_spawn(look).await;
                if !changed {
                    continue;
                }
                // Thousands of rows take a while to read.
                let Ok(tree) = this.read_with(cx, |app, _| {
                    app.tree_shown().then(|| app.workspace.unread())
                }) else {
                    break;
                };
                let Some(mut tree) = tree else {
                    continue;
                };
                let mut tree = cx
                    .background_spawn(async move {
                        tree.refresh();
                        tree
                    })
                    .await;
                let refreshed = this.update(cx, |app, cx| {
                    // Otherwise the next look finds the change again.
                    if app.tree_shown() && app.workspace.swap_rows(&mut tree) {
                        app.search_names_again(cx);
                        cx.notify();
                    }
                });
                cx.background_spawn(async move { drop(tree) }).detach();
                if refreshed.is_err() {
                    break;
                }
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excluded_folders_are_not_looked_at() {
        let root = std::env::temp_dir().join("project");
        let inner = root.join("cache").to_string_lossy().into_owned();
        let rules = json!({"**/node_modules/**": true, "out": true, "docs/**": false, inner: true});
        let rules = Unwatched::new(&root, rules.as_object().unwrap().clone());
        for folder in [
            "web/node_modules",
            "web/node_modules/a/b",
            "out",
            "out/a",
            "cache",
        ] {
            assert!(rules.covers(&root.join(folder)), "{folder}");
        }
        for folder in ["", "web", "docs", "layout"] {
            assert!(!rules.covers(&root.join(folder)), "{folder}");
        }
        assert!(!rules.covers(&std::env::temp_dir().join("other").join("out")));
    }
}
