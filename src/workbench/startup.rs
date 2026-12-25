//! What an empty window shows, and which editor it starts with.
use super::*;
use std::fs;

const EDITOR: &str = "workbench.startupEditor";
const TIPS: &str = "workbench.tips.enabled";

/// What the editor area has while no editor is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Start {
    pub page: bool,
    pub tips: bool,
}

impl Start {
    pub const FULL: Self = Self {
        page: true,
        tips: true,
    };

    fn new(editor: Option<&str>, tips: bool, folder: bool) -> Self {
        let page = match editor {
            Some("none" | "newUntitledFile" | "terminal") => false,
            Some("welcomePageInEmptyWorkbench") => !folder,
            // Without a README there is the start page.
            _ => true,
        };
        Self { page, tips }
    }
}

fn readme(folder: &Path) -> Option<PathBuf> {
    let files = fs::read_dir(folder).ok()?.flatten();
    let files = files.filter(|entry| entry.path().is_file());
    let mut names: Vec<_> = files
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.to_lowercase().starts_with("readme"))
        .collect();
    names.sort();
    let best = names
        .iter()
        .find(|name| name.eq_ignore_ascii_case("readme.md"));
    best.or(names.first()).map(|name| folder.join(name))
}

impl Workbench {
    /// Whether new windows start with the start page.
    pub(super) fn starts_with_page(&self) -> bool {
        let editor = self.settings.get(EDITOR, "");
        !matches!(
            editor.as_str(),
            Some("none" | "readme" | "newUntitledFile" | "terminal")
        )
    }

    pub(super) fn toggle_start_page(&mut self, cx: &mut Context<Self>) {
        let editor = match self.starts_with_page() {
            true => "none",
            false => "welcomePage",
        };
        self.set_preference(false, EDITOR, json!(editor), cx);
    }

    pub(super) fn start_page(&self) -> Start {
        let start = Start::new(
            self.settings.get(EDITOR, "").as_str(),
            self.settings.get(TIPS, "") != false,
            !self.workspace.project.is_empty(),
        );
        Start {
            page: start.page
                && !crate::cli::session().skips_welcome
                && self.distant.earlier.is_none(),
            ..start
        }
    }

    /// Call this once for a new window, after its last session is back.
    pub(super) fn open_startup_editor(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.resume_guide(w, cx);
        if !self.tabs.is_empty() || self.distant.earlier.is_some() {
            return;
        }
        let folders = &self.workspace.project.folders;
        match self.settings.get(EDITOR, "").as_str() {
            Some("newUntitledFile") if self.workspace.project.is_empty() => self.new_file(w, cx),
            // `--skip-welcome` is about pages.
            Some("readme") if !crate::cli::session().skips_welcome => {
                let files: Vec<_> = (folders.iter())
                    .filter_map(|folder| readme(&folder.path))
                    .collect();
                for file in files {
                    self.open_file(&file, None, w, cx);
                }
            }
            Some("terminal") => self.new_terminal_editor(None, w, cx),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_page_follows_the_setting_and_the_folder() {
        let page = |editor, folder| Start::new(editor, true, folder).page;
        for editor in [None, Some("welcomePage"), Some("readme")] {
            assert!(page(editor, true) && page(editor, false), "{editor:?}");
        }
        for editor in ["none", "newUntitledFile", "terminal"] {
            assert!(!page(Some(editor), true) && !page(Some(editor), false));
        }
        let empty = Some("welcomePageInEmptyWorkbench");
        assert!(!page(empty, true) && page(empty, false));
        assert!(!Start::new(None, false, false).tips);
    }

    #[test]
    fn finds_the_readme_of_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(readme(dir.path()), None);
        fs::create_dir(dir.path().join("readme-files")).unwrap();
        assert_eq!(readme(dir.path()), None);
        let name = |dir: &Path| readme(dir).unwrap().file_name().unwrap().to_owned();
        fs::write(dir.path().join("README.txt"), "").unwrap();
        assert_eq!(name(dir.path()), "README.txt");
        fs::write(dir.path().join("Readme.md"), "").unwrap();
        assert_eq!(name(dir.path()), "Readme.md");
    }
}
