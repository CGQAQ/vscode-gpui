//! Folders and workspace files from another program that fall on an editor,
//! or on an Explorer without a folder. They open as from the menu.
use super::*;
use crate::workbench::windows::Place;

#[derive(Debug, PartialEq)]
enum Opens {
    /// The first one in this window, unless a setting asks for a new one.
    Each(Vec<PathBuf>),
    /// Several folders make one workspace.
    Together(Vec<PathBuf>),
}

/// None if there are only files. Those next to a folder count for nothing.
fn plan(paths: &[PathBuf], is_folder: impl Fn(&Path) -> bool) -> Option<Opens> {
    let is_workspace = |path: &Path| path.extension().is_some_and(|it| it == "code-workspace");
    let found = paths
        .iter()
        .filter(|path| is_workspace(path) || is_folder(path));
    let found: Vec<_> = found.cloned().collect();
    let folders = found.iter().filter(|path| !is_workspace(path)).count();
    match folders {
        _ if found.is_empty() => None,
        count if count > 1 && count == found.len() => Some(Opens::Together(found)),
        _ => Some(Opens::Each(found)),
    }
}

impl Workbench {
    /// False if there is no folder among them.
    pub(in crate::workbench) fn open_dropped(
        &mut self,
        paths: &[PathBuf],
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match plan(paths, Path::is_dir) {
            None => return false,
            Some(Opens::Together(folders)) => {
                self.open_project(Project::open(folders), Place::Same, w, cx);
            }
            Some(Opens::Each(all)) => {
                // This window goes last, since it closes what it shows.
                for (ix, path) in all.into_iter().enumerate().rev() {
                    let place = if ix == 0 { Place::Usual } else { Place::New };
                    self.open_project(Project::open(vec![path]), place, w, cx);
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_folders_make_a_workspace_and_a_workspace_file_opens_alone() {
        let plan = |names: &[&str]| {
            let paths: Vec<_> = names.iter().map(PathBuf::from).collect();
            plan(&paths, |path| path.extension().is_none())
        };
        let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect();
        assert_eq!(plan(&["a.txt", "b.rs"]), None);
        assert_eq!(plan(&["a.txt", "b"]), Some(Opens::Each(paths(&["b"]))));
        assert_eq!(
            plan(&["b", "a.txt", "c"]),
            Some(Opens::Together(paths(&["b", "c"])))
        );
        let mixed = ["b", "c", "d.code-workspace"];
        assert_eq!(plan(&mixed), Some(Opens::Each(paths(&mixed))));
    }
}
