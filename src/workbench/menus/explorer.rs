//! The context menu of Explorer.
use super::{items::Items, *};

/// Opens the settings of the folder that was clicked.
const SETTINGS: &str = "_workbench.action.openFolderSettings";

#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) enum ExplorerAction {
    Timeline(PathBuf),
    Create(PathBuf, bool),
    Rename(PathBuf, bool),
    RemoveFolder(PathBuf),
    MoveFolder(PathBuf, bool),
    Settings(PathBuf),
}

impl Workbench {
    pub(in crate::workbench) fn explorer_menu(
        &mut self,
        path: PathBuf,
        folder: bool,
        position: Pointer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.explorer.selection.contains(&path) {
            self.explorer.selection.single(Some(path.clone()));
        } else {
            self.explorer.selection.cursor = Some(path.clone());
        }
        window.focus(&self.explorer.focus, cx);
        cx.notify();
        self.contributions.tab = None;
        self.contributions.sequence += 1;
        let id = self.contributions.sequence;
        let contributed = self
            .contributions
            .state
            .as_ref()
            .is_some_and(|s| s.explorer);
        // If the Node process is busy, still offer local actions promptly.
        let fallback = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(400))
                .await;
            let _ = this.update_here(cx, |wb, window, cx| wb.explorer_reply(id, &[], window, cx));
        });
        if contributed {
            let language = (!folder).then(|| document::language(&path));
            self.send(
                json!({"type":"explorerMenu","id":id,"path":path,"folder":folder,
                "languageId":language,"root":self.workspace.project.is_root(&path)}),
            );
        }
        self.contributions.explorer = Some(ExplorerRequest {
            id,
            path,
            folder,
            position,
            _fallback: fallback,
        });
        if !contributed {
            self.explorer_reply(id, &[], window, cx);
        }
    }

    pub(in crate::workbench) fn explorer_reply(
        &mut self,
        id: u64,
        entries: &[MenuEntry],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(request) = self
            .contributions
            .explorer
            .take_if(|request| request.id == id)
        else {
            return;
        };
        let mut items = self.explorer_items(&request.path, request.folder, window, cx);
        let mask = self.menu_mask(3, cx);
        let make = (self.contributions).maker(mask, Some(&request.path), true);
        items.contribute(entries, mask, &make);
        let menu = items.build();
        #[cfg(feature = "smoke")]
        if smoke::keeps_menu(&request.path.to_string_lossy(), request.position) {
            return smoke::keep_items(&menu);
        }
        menu.show(request.position, window, cx);
    }

    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn explorer_titles(
        &self,
        path: &Path,
        folder: bool,
        w: &Window,
        cx: &App,
    ) -> Vec<String> {
        self.explorer_items(path, folder, w, cx).titles()
    }

    fn explorer_items(&self, path: &Path, folder: bool, w: &Window, cx: &App) -> Items {
        let facts = self.facts(3, w, cx).with(self.row_facts(path, folder, cx));
        let own = || path.to_owned();
        let mut items = Items::of("ExplorerContext", &facts, &|id| {
            Some(match id {
                "explorer.file" => Box::new(ExplorerAction::Create(own(), false)),
                "explorer.folder" => Box::new(ExplorerAction::Create(own(), true)),
                "explorer.rename" => Box::new(ExplorerAction::Rename(own(), folder)),
                "files.openTimeline" => Box::new(ExplorerAction::Timeline(own())),
                projects::commands::REMOVE_ROOT => Box::new(ExplorerAction::RemoveFolder(own())),
                SETTINGS => Box::new(ExplorerAction::Settings(own())),
                _ => Box::new(Cmd(id)),
            })
        });
        if self.outside().is_windows_terminal() {
            items.rename("Open in External Terminal", "Open in Windows Terminal");
        }
        // Rows of folders can't be dragged to another place as in VS Code.
        let folders = &self.workspace.project.folders;
        if folders.len() > 1
            && let Some(index) = folders.iter().position(|folder| folder.path == path)
        {
            let shift = |up| Box::new(ExplorerAction::MoveFolder(path.to_owned(), up));
            let group = "2_workspace";
            let title = translated("Move Folder Up");
            items.push((group, 21.), title, shift(true), index > 0);
            let title = translated("Move Folder Down");
            let last = index + 1 == folders.len();
            items.push((group, 22.), title, shift(false), !last);
        }
        items
    }

    pub(in crate::workbench) fn explorer_action(
        &mut self,
        action: &ExplorerAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            ExplorerAction::Create(parent, folder) => {
                self.edit_entry(parent.clone(), *folder, false, window, cx)
            }
            ExplorerAction::Rename(path, folder) => {
                self.edit_entry(path.clone(), *folder, true, window, cx)
            }
            ExplorerAction::Timeline(path) => {
                self.timeline_command("files.openTimeline", Some(path.clone()), window, cx)
            }
            ExplorerAction::RemoveFolder(path) => {
                self.change_folders(Some(path), vec![], window, cx)
            }
            ExplorerAction::MoveFolder(path, up) => self.move_folder(path, *up, window, cx),
            ExplorerAction::Settings(path) => self.show_folder_settings(path, false, window, cx),
        }
    }
}
