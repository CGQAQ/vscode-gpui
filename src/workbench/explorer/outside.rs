//! Files that come from other programs or windows, by paste or by drop. They
//! are always copied. The original stays where it is.
use super::*;
use gpui::ClipboardEntry;
use transfer::{Action, Naming, Selection};
use transfers::Ask;
use transfers_there::Wish;

impl Workbench {
    /// Files on the system clipboard, unless something in this Explorer was
    /// cut or copied after them.
    pub(in crate::workbench) fn outside_files(&self, cx: &gpui::App) -> Option<Vec<PathBuf>> {
        let paths = self.clipboard_files(cx);
        let older = self.explorer.clipboard.is_some() && paths == self.explorer.passed;
        (!paths.is_empty() && !older).then_some(paths)
    }

    pub(super) fn clipboard_files(&self, cx: &gpui::App) -> Vec<PathBuf> {
        let Some(item) = clipboard::get(cx) else {
            return vec![];
        };
        let copied = clipboard::files::files_of(&item);
        if !copied.is_empty() {
            return copied;
        }
        item.entries()
            .iter()
            .filter_map(|entry| match entry {
                ClipboardEntry::ExternalPaths(paths) => Some(paths.paths()),
                _ => None,
            })
            .flatten()
            .cloned()
            .collect()
    }

    pub(super) fn paste_outside(
        &mut self,
        paths: Vec<PathBuf>,
        folder: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let own = !clipboard::files::files(cx).is_empty();
        if paths.iter().any(|path| crate::remote::is(path)) {
            return self.paste_elsewhere(paths, folder, w, cx);
        }
        let paste = move |app: &mut Self, w: &mut Window, cx: &mut Context<Self>| {
            if crate::remote::is(&folder) {
                return app.send_outside(&paths, &folder, app.naming(), true, w, cx);
            }
            let project = &app.workspace.project;
            let plan = Selection::outside(project, &paths)
                .and_then(|selection| selection.plan(project, &folder, app.naming()));
            app.transfer(plan, Ask::Conflicts, true, w, cx);
        };
        // Nobody asks about files of another window.
        if own || self.settings.get("explorer.confirmPasteNative", "") == false {
            return paste(self, w, cx);
        }
        let files = self.clipboard_files(cx);
        let title = match &files[..] {
            [file] => format!("Paste a copy of “{}”?", name(file)),
            files => format!("Paste copies of {} items?", files.len()),
        };
        let detail = files.iter().take(10).map(|file| file.display().to_string());
        let prompt = w.ask(
            PromptLevel::Info,
            &title,
            Some(&detail.collect::<Vec<_>>().join("\n")),
            &["Paste", "Paste and Don’t Ask Again", "Cancel"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let Ok(answer @ (0 | 1)) = prompt.await else {
                return;
            };
            let _ = this.update_here(cx, |app, w, cx| {
                if answer == 1 {
                    app.remember_answer("explorer.confirmPasteNative", cx);
                }
                paste(app, w, cx);
            });
        })
        .detach();
    }

    /// Files that another window has copied, and that aren't on this computer.
    fn paste_elsewhere(
        &mut self,
        paths: Vec<PathBuf>,
        folder: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let away = |path: &&PathBuf| crate::remote::is(path) && !self.has_way_to(path);
        if let Some(path) = paths.iter().find(away) {
            let text = match crate::remote::authority(path) {
                Some(_) => {
                    "These files are on another computer. Paste them in a window with a folder of that computer."
                }
                None => {
                    "These files are in a virtual folder. Paste them in a window with that folder."
                }
            };
            return self.message("info", text, cx);
        }
        let items = cx.background_spawn(async move {
            let item = |path: PathBuf| {
                let is_folder = !crate::disk::metadata(&path)?.file;
                Ok::<_, std::io::Error>((path, is_folder))
            };
            paths.into_iter().map(item).collect::<Result<Vec<_>, _>>()
        });
        cx.spawn_in(w, async move |this, cx| {
            let items = items.await;
            let _ = this.update_here(cx, |app, w, cx| match items {
                Ok(items) => {
                    let wish = Wish {
                        action: Action::Copy,
                        items,
                        folder,
                        naming: app.naming(),
                        ask: Ask::Conflicts,
                        open: true,
                    };
                    app.transfer_there(wish, w, cx);
                }
                Err(error) => app.message("warn", format!("{error:#}"), cx),
            });
        })
        .detach();
    }

    /// Dropping folders on a workspace folder can also add them next to it.
    pub(in crate::workbench) fn drop_outside(
        &mut self,
        paths: &[PathBuf],
        folder: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let paths = paths.to_vec();
        let folder = folder.to_owned();
        let folders = paths.iter().filter(|path| path.is_dir()).count();
        if folders == 0 || !self.workspace.project.is_root(&folder) {
            return self.copy_outside(&paths, &folder, w, cx);
        }
        if crate::remote::is(&folder) {
            return self.ask_to_send(paths, folder, w, cx);
        }
        let (title, buttons) = if folders == 1 {
            (
                "Copy the folder here, or add it to the workspace?",
                ["Copy Folder", "Add Folder to Workspace", "Cancel"],
            )
        } else {
            (
                "Copy the folders here, or add them to the workspace?",
                ["Copy Folders", "Add Folders to Workspace", "Cancel"],
            )
        };
        let prompt = w.ask(PromptLevel::Info, title, None, &buttons, cx);
        cx.spawn_in(w, async move |this, cx| {
            let Ok(answer) = prompt.await else { return };
            let _ = this.update_here(cx, |app, w, cx| match answer {
                0 => app.copy_outside(&paths, &folder, w, cx),
                1 => {
                    let folders = paths.into_iter().filter(|path| path.is_dir()).collect();
                    app.change_folders(None, folders, w, cx)
                }
                _ => {}
            });
        })
        .detach();
    }

    /// Copy files of this computer into a folder that isn't on it.
    fn send_outside(
        &mut self,
        paths: &[PathBuf],
        folder: &Path,
        naming: Naming,
        open: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let wish = Wish {
            action: Action::Copy,
            items: (paths.iter())
                .map(|path| (path.clone(), path.is_dir()))
                .collect(),
            folder: folder.to_owned(),
            naming,
            ask: Ask::Conflicts,
            open,
        };
        self.transfer_there(wish, w, cx);
    }

    /// These folders can't be part of the workspace, so there is no choice.
    fn ask_to_send(
        &mut self,
        paths: Vec<PathBuf>,
        folder: PathBuf,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (title, button) = match paths.iter().filter(|path| path.is_dir()).count() {
            1 => {
                let dropped = paths.iter().find(|path| path.is_dir());
                let own = dropped.map(|path| name(path)).unwrap_or_default();
                (format!("Copy “{own}” here?"), "Copy Folder")
            }
            count => (format!("Copy these {count} folders here?"), "Copy Folders"),
        };
        let prompt = w.ask(PromptLevel::Info, &title, None, &[button, "Cancel"], cx);
        cx.spawn_in(w, async move |this, cx| {
            if matches!(prompt.await, Ok(0)) {
                let _ = this.update_here(cx, |app, w, cx| {
                    app.copy_outside(&paths, &folder, w, cx);
                });
            }
        })
        .detach();
    }

    fn copy_outside(
        &mut self,
        paths: &[PathBuf],
        folder: &Path,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.settings.get("explorer.autoOpenDroppedFile", "") != false;
        if crate::remote::is(folder) {
            return self.send_outside(paths, folder, Naming::Replace, open, w, cx);
        }
        let project = &self.workspace.project;
        let plan = Selection::outside(project, paths)
            .and_then(|selection| selection.plan(project, folder, Naming::Replace));
        self.transfer(plan, Ask::Conflicts, open, w, cx);
    }
}
