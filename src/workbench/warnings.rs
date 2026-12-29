//! What a new window warns about: an app that may do everything, and work in a
//! folder that an update of the app replaces.
use super::*;

/// The folder that an update replaces, if the app with this program was
/// installed.
fn installation(program: &Path) -> Option<&Path> {
    let inside = program.parent()?.parent()?;
    // On macOS the whole app is one level higher.
    let whole = match cfg!(target_os = "macos") {
        true => inside.parent()?,
        false => inside,
    };
    let host = inside.join("Resources/host/dist/host.mjs");
    host.is_file().then_some(whole)
}

fn warnings(folders: &[&Path], installed: Option<&Path>) -> Option<String> {
    let place = installed?;
    let is_inside = |folder: &&Path| {
        let mut above = folder.ancestors();
        above.any(|above| recent::same_path(above, place))
    };
    folders.iter().any(is_inside).then(|| {
        format!(
            "Files you store within the installation folder ('{}') may be OVERWRITTEN or DELETED \
             IRREVERSIBLY without warning at update time.",
            place.display()
        )
    })
}

impl Workbench {
    /// An app that has more rights than it needs can break the whole system.
    pub(super) fn warn_about_rights(&mut self, cx: &mut Context<Self>) {
        if cfg!(unix) && crate::elevated::is_administrator() {
            let text = "It is not recommended to run Code GPUI as root user.";
            self.message("warn", text, cx);
        }
    }

    pub(super) fn warn_about_folders(&mut self, cx: &mut Context<Self>) {
        let program = std::env::current_exe().unwrap_or_default();
        let folders = self.workspace.project.folders.iter();
        let folders: Vec<_> = folders.map(|folder| folder.path.as_path()).collect();
        if let Some(text) = warnings(&folders, installation(&program)) {
            self.message("warn", text, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_folders_inside_of_the_installed_app_have_a_warning() {
        let home = tempfile::tempdir().unwrap();
        let app = home.path().join("Code GPUI");
        let inside = match cfg!(target_os = "macos") {
            true => app.join("Contents"),
            false => app.clone(),
        };
        let program = inside.join("bin/code-gpui");
        // A build of the sources has no such folder.
        assert_eq!(installation(&program), None);
        let host = inside.join("Resources/host/dist");
        fs::create_dir_all(&host).unwrap();
        fs::write(host.join("host.mjs"), "").unwrap();
        assert_eq!(installation(&program), Some(app.as_path()));

        let (own, other) = (app.join("notes"), home.path().join("Code GPUI notes"));
        let warns = |folder: &Path| warnings(&[&other, folder], Some(&app));
        assert!(warns(&own).unwrap().contains("Code GPUI') may be"));
        assert!(warns(&app).is_some());
        assert_eq!(warns(home.path()), None);
        assert_eq!(warnings(&[&own], None), None);
    }
}
