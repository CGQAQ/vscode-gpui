//! The page that shows what trust means for this window, and everything that
//! is trusted.
use super::*;
use crate::workbench::{
    developer::tool::Kind,
    file_dialogs::{Ask, Kind as Wanted},
};

/// Everything that a page in Restricted Mode and one of a trusted window say.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::workbench) enum Line {
    Text(&'static str),
    /// What extensions do, with a link to the list of them.
    Extensions(usize),
}

pub(in crate::workbench) struct Side {
    pub title: String,
    pub about: String,
    pub lines: Vec<Line>,
}

/// What the page says about a window that is trusted or not.
pub(in crate::workbench) fn side(scope: Scope, trusted: bool, extensions: usize) -> Side {
    let place = scope.name();
    let folders = scope != Scope::Window;
    if trusted {
        let mut lines = vec![
            Line::Text("Tasks are allowed to run"),
            Line::Text("Debugging is enabled"),
        ];
        if folders {
            lines.push(Line::Text("Git works with the repositories in it"));
            lines.push(Line::Text("All workspace settings are applied"));
        }
        lines.push(Line::Text("All enabled extensions are activated"));
        let mut title = place.to_owned();
        title[..1].make_ascii_uppercase();
        return Side {
            title: format!("In a Trusted {title}"),
            about: format!(
                "You trust the authors of the files in the current {place}. All features are enabled:"
            ),
            lines,
        };
    }
    let mut lines = vec![
        Line::Text("Tasks are not allowed to run"),
        Line::Text("Debugging is disabled"),
    ];
    if folders {
        lines.push(Line::Text("Git is disabled"));
        lines.push(Line::Text("Workspace settings are not applied"));
    }
    lines.push(Line::Extensions(extensions));
    Side {
        title: "In Restricted Mode".into(),
        about: format!(
            "You do not trust the authors of the files in the current {place}. The following features are disabled:"
        ),
        lines,
    }
}

impl Workbench {
    pub(in crate::workbench) fn manage_trust(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.trust.off {
            let text = "Workspace Trust is turned off here, so everything is trusted. Set security.workspace.trust.enabled to true and reload the window to change that.";
            return self.message("info", text, cx);
        }
        self.list_trusted();
        self.show_tool(Kind::Trust, w, cx);
    }

    pub(super) fn list_trusted(&mut self) {
        if let Some(marker) = &self.trust.marker
            && self.tool_page(Kind::Trust).is_some()
        {
            self.trust.list = folders::list(marker);
        }
    }

    pub(in crate::workbench) fn trust_scope(&self) -> Scope {
        Scope::of(&self.workspace.project)
    }

    /// Why this window is trusted, if nobody has said it about this very one.
    pub(in crate::workbench) fn trusted_by_others(&self) -> bool {
        let decided = |marker: &PathBuf| decision(marker).is_ok_and(|said| said.is_some());
        self.is_trusted()
            && !self.trust.marker.as_ref().is_some_and(decided)
            && self.folders_vouch()
    }

    /// Whether an entry of the list is the reason that this window is trusted.
    pub(in crate::workbench) fn vouches(&self, entry: &folders::Entry) -> bool {
        let project = &self.workspace.project;
        entry.there
            && match entry.folder {
                true => project
                    .folders
                    .iter()
                    .any(|f| f.path.starts_with(&entry.path)),
                false => project.file.as_ref() == Some(&entry.path),
            }
    }

    pub(in crate::workbench) fn switch_trust(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.set_trust(!self.is_trusted(), w, cx);
    }

    /// Ask for folders to trust.
    pub(in crate::workbench) fn add_trusted(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ask = Ask {
            many: true,
            label: Some("Trust".into()),
            ..Ask::new(Wanted::Folder, self.folder_folder()).title("Select Folders to Trust")
        };
        let pick = self.ask_paths(ask, w, cx);
        cx.spawn_in(w, async move |this, cx| {
            let Some(paths) = pick.await else { return };
            let _ = this.update_here(cx, |app, w, cx| app.trust_folders(&paths, None, w, cx));
        })
        .detach();
    }

    /// Ask for another folder in place of one in the list.
    pub(in crate::workbench) fn change_trusted(
        &mut self,
        marker: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut entries = self.trust.list.iter();
        let own = |entry: &&folders::Entry| !crate::remote::is(&entry.path) && entry.folder;
        let entry = entries.find(|entry| entry.marker == marker).filter(own);
        let Some(entry) = entry else {
            return;
        };
        let entry = entry.clone();
        let near = (entry.path.ancestors())
            .find(|folder| folder.is_dir())
            .map_or_else(|| self.folder_folder(), Path::to_owned);
        let ask = Ask {
            label: Some("Trust".into()),
            ..Ask::new(Wanted::Folder, near).title("Select Folder to Trust")
        };
        let pick = self.ask_path(ask, w, cx);
        cx.spawn_in(w, async move |this, cx| {
            let Some(path) = pick.await else { return };
            let _ = this.update_here(cx, |app, w, cx| {
                app.trust_folders(&[path], Some(&entry.marker), w, cx);
            });
        })
        .detach();
    }

    /// Whether all folders of this window are in another one.
    fn is_inside(&self, folder: &Path) -> bool {
        let project = &self.workspace.project;
        let Ok(folder) = workspace::canonicalize(folder) else {
            return false;
        };
        !project.folders.is_empty() && project.folders.iter().all(|f| f.path.starts_with(&folder))
    }

    pub(in crate::workbench) fn trust_folders(
        &mut self,
        paths: &[PathBuf],
        instead_of: Option<&Path>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(known) = self.trust.marker.clone() else {
            return;
        };
        let result = instead_of.map_or(Ok(()), folders::forget).and_then(|()| {
            (paths.iter()).try_for_each(|path| folders::trust(&known, path))?;
            // An earlier no to this folder gives way to a yes to one around it.
            let around = paths.iter().any(|path| self.is_inside(path));
            match around && decision(&known)? == Some(false) {
                true => folders::forget(&known),
                false => Ok(()),
            }
        });
        if let Err(error) = result {
            let text = format!("Could not change what you trust. {error:#}");
            self.message("error", text, cx);
        }
        self.reread_memory();
        self.review_all_trust(w, cx);
    }

    pub(in crate::workbench) fn remove_trusted(
        &mut self,
        marker: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Err(error) = folders::forget(marker) {
            let text = format!("Could not change what you trust. {error:#}");
            self.message("error", text, cx);
        }
        self.reread_memory();
        self.review_all_trust(w, cx);
    }

    /// The entry of this window can be the one that changed.
    fn reread_memory(&mut self) {
        if let Some(marker) = &self.trust.marker {
            self.trust.memory = folders::memory(marker);
        }
    }

    /// The rows of the page for the keyboard.
    pub(in crate::workbench) fn trusted_rows(&self) -> Vec<String> {
        self.trust.list.iter().map(key_of).collect()
    }

    pub(in crate::workbench) fn trusted_row_key(
        &mut self,
        row: &str,
        key: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let mut entries = self.trust.list.iter();
        let Some(marker) = entries
            .find(|entry| key_of(entry) == row)
            .map(|entry| entry.marker.clone())
        else {
            return false;
        };
        match &*key.key {
            "enter" if !key.modifiers.modified() => self.change_trusted(&marker, w, cx),
            "delete" if !key.modifiers.modified() => self.remove_trusted(&marker, w, cx),
            // The key that removes a file on macOS.
            "backspace" if cfg!(target_os = "macos") && key.modifiers.platform => {
                self.remove_trusted(&marker, w, cx)
            }
            _ => return false,
        }
        true
    }
}

pub(in crate::workbench) fn key_of(entry: &folders::Entry) -> String {
    crate::remote::full_label(&entry.path)
}

#[test]
fn the_page_names_what_is_open_and_leaves_out_what_a_window_lacks() {
    let trusted = side(Scope::Folder, true, 0);
    assert_eq!(trusted.title, "In a Trusted Folder");
    assert_eq!(trusted.lines.len(), 5);
    let empty = side(Scope::Window, false, 3);
    assert_eq!(empty.title, "In Restricted Mode");
    assert!(empty.about.contains("the current window."));
    assert_eq!(empty.lines.last(), Some(&Line::Extensions(3)));
    assert!(!empty.lines.contains(&Line::Text("Git is disabled")));
    assert_eq!(side(Scope::Workspace, false, 0).lines.len(), 5);
}
