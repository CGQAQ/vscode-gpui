//! Commands of the Help menu that open a page.
use super::*;
use anyhow::{Context as _, Result};

pub(super) const GUIDE: &str = "workbench.action.openDocumentationUrl";
pub(super) const KEYS: &str = "workbench.action.keybindingsReference";
pub(super) const VIDEOS: &str = "workbench.action.openVideoTutorialsUrl";
pub(super) const TIPS: &str = "workbench.action.openTipsAndTricksUrl";
pub(super) const REQUESTS: &str = "workbench.action.openRequestFeatureUrl";
pub(super) const LICENSE: &str = "workbench.action.openLicenseUrl";

pub(super) fn handles(id: &str) -> bool {
    matches!(id, KEYS | LICENSE) || page(id).is_some()
}

/// What the browser shows. This project has its own guide and its own list of
/// wishes. The videos and tips of VS Code are about the same window.
fn page(id: &str) -> Option<&'static str> {
    Some(match id {
        GUIDE => "https://github.com/CGQAQ/vscode-gpui#readme",
        REQUESTS => {
            "https://github.com/CGQAQ/vscode-gpui/issues?q=is%3Aissue+is%3Aopen+sort%3Areactions-%2B1-desc"
        }
        VIDEOS => "https://go.microsoft.com/fwlink/?linkid=832146",
        TIPS => "https://go.microsoft.com/fwlink/?linkid=852118",
        _ => return None,
    })
}

/// The license of the app and those of everything inside. A build from the
/// sources only has the first one, which the readme beside it completes.
fn license(program: &Path) -> Option<PathBuf> {
    let packed = program.with_file_name("../Resources/Notices/THIRD-PARTY-NOTICES.txt");
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("LICENSE");
    let found = [packed, own].into_iter().find(|path| path.is_file())?;
    workspace::canonicalize(&found).ok()
}

impl Workbench {
    pub(super) fn help_command(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        match id {
            // The keys are the ones of this app and this system.
            KEYS => {
                self.show_shortcuts(w, cx);
                if let Some(Tab::Shortcuts(page)) = self.tabs.get(self.active) {
                    let query = page.query.clone();
                    query.update(cx, |query, cx| query.set_value("@source:default", w, cx));
                }
                self.refresh_shortcuts(cx);
            }
            LICENSE => {
                if let Err(error) = self.show_license(w, cx) {
                    self.message("error", format!("{error:#}"), cx);
                }
            }
            _ => page(id)
                .into_iter()
                .for_each(|url| crate::external::open(url, cx)),
        }
    }

    fn show_license(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let path = license(&std::env::current_exe()?).context("The licenses are missing.")?;
        if self.open_file(&path, None, w, cx) {
            self.readonly_command(readonly::SET, cx);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_has_a_safe_address() {
        for id in [GUIDE, VIDEOS, TIPS, REQUESTS] {
            let address = url::Url::parse(page(id).unwrap()).unwrap();
            assert_eq!(address.scheme(), "https");
        }
        for id in [GUIDE, KEYS, VIDEOS, TIPS, REQUESTS, LICENSE] {
            assert!(handles(id));
            assert!(COMMANDS.iter().any(|entry| entry.0 == id), "{id}");
        }
        assert!(!handles("workbench.action.openYouTubeUrl"));
    }

    #[test]
    fn a_packed_app_shows_the_licenses_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("bin/code-gpui");
        std::fs::create_dir_all(dir.path().join("bin")).unwrap();
        let own = license(&program).unwrap();
        let text = std::fs::read_to_string(own).unwrap();
        assert!(text.starts_with("BSD 3-Clause License"));
        let notices = dir.path().join("Resources/Notices");
        std::fs::create_dir_all(&notices).unwrap();
        std::fs::write(notices.join("THIRD-PARTY-NOTICES.txt"), "all").unwrap();
        let packed = license(&program).unwrap();
        assert_eq!(std::fs::read_to_string(packed).unwrap(), "all");
    }
}
