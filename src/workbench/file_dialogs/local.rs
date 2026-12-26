//! Commands for files of this computer in a window with a folder of another one.
//! Their keys only work while a dialog asks for a path.
use super::*;

pub(in crate::workbench) const FILE: &str = "workbench.action.files.openLocalFile";
pub(in crate::workbench) const FOLDER: &str = "workbench.action.files.openLocalFolder";
pub(in crate::workbench) const EITHER: &str = "workbench.action.files.openLocalFileFolder";
pub(in crate::workbench) const SAVE: &str = "workbench.action.files.saveLocalFile";
/// Where their keys work.
pub(in crate::workbench) const DIALOG: &str = "PathDialog";

pub(in crate::workbench) fn handles(id: &str) -> bool {
    matches!(id, FILE | FOLDER | EITHER | SAVE)
}

/// The dialog of macOS has files and folders at once.
pub(crate) fn keys(mac: bool) -> impl Iterator<Item = (&'static str, &'static str)> {
    let open: &[_] = match mac {
        true => &[(EITHER, "cmd-o")],
        false => &[(FILE, "ctrl-o"), (FOLDER, "ctrl-k ctrl-o")],
    };
    open.iter().copied().chain([(SAVE, "secondary-shift-s")])
}

impl Workbench {
    pub(in crate::workbench) fn asks_for_path(&self) -> bool {
        matches!(self.picker, Some(Picker::Path(_)))
    }

    pub(in crate::workbench) fn local_command(
        &mut self,
        id: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dialog = self
            .path_dialog()
            .filter(|dialog| dialog.on.there.is_some());
        if let Some(kind) = dialog.map(|dialog| dialog.ask.kind) {
            let is_same = match id {
                FILE => kind == Kind::File,
                FOLDER => kind == Kind::Folder,
                EITHER => kind != Kind::Save,
                _ => kind == Kind::Save,
            };
            if is_same {
                // Whoever has asked gets the answer.
                return self.show_local(w, cx);
            }
        }
        if self.asks_for_path() {
            self.dismiss(w, cx);
        }
        self.distant.only_here = true;
        match id {
            FILE => self.prompt("open", w, cx),
            FOLDER => self.prompt("folder", w, cx),
            EITHER => self.project_command(projects::commands::EITHER, w, cx),
            _ => self.save_active(true, w, cx),
        }
        self.distant.only_here = false;
    }
}
