//! The context menu of Explorer. Items of extensions stand between the
//! native ones, in the groups and the order that VS Code gives them.
use super::*;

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

enum Kind {
    Action(Box<dyn gpui::Action>, bool),
    Submenu(NativeMenu),
}

struct Item {
    group: String,
    order: f64,
    title: String,
    kind: Kind,
}

#[derive(Default)]
struct Items(Vec<Item>);

impl Items {
    fn add(&mut self, group: &str, order: u8, title: &str, action: impl gpui::Action) {
        self.add_if(true, group, order, title, action);
    }

    fn add_if(
        &mut self,
        enabled: bool,
        group: &str,
        order: u8,
        title: &str,
        action: impl gpui::Action,
    ) {
        self.0.push(Item {
            group: group.into(),
            order: order.into(),
            title: title.into(),
            kind: Kind::Action(Box::new(action), enabled),
        });
    }

    /// The navigation group comes first, then the others by name. Items
    /// without a group come last.
    fn sort(&mut self) {
        self.0.sort_by(|a, b| {
            let rank = |item: &Item| match item.group.as_str() {
                "navigation" => 0,
                "" => 2,
                _ => 1,
            };
            (rank(a).cmp(&rank(b)))
                .then_with(|| a.group.cmp(&b.group))
                .then_with(|| a.order.total_cmp(&b.order))
        });
    }

    fn build(mut self) -> NativeMenu {
        self.sort();
        let mut menu = NativeMenu::new();
        let mut group = None;
        for item in self.0 {
            if group
                .replace(item.group.clone())
                .is_some_and(|last| last != item.group)
            {
                menu = menu.separator();
            }
            menu = match item.kind {
                Kind::Submenu(children) => menu.submenu(item.title, children),
                Kind::Action(action, enabled) => {
                    menu.menu_with_disabled(item.title, !enabled, action)
                }
            };
        }
        menu
    }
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
        let mut items = self.explorer_items(&request.path, request.folder, cx);
        let mask = self.menu_mask(3, cx);
        for entry in entries.iter().filter(|entry| entry.visible & mask != 0) {
            // A menu of one item also takes care of submenus and shortcuts.
            let one = std::slice::from_ref(entry);
            let kind = if entry.children.is_empty() {
                let Some(id) = &entry.id else { continue };
                let action = MenuCommand {
                    id: id.clone(),
                    resource: Some(request.path.clone()),
                    menu_uri: self
                        .contributions
                        .state
                        .as_ref()
                        .and_then(|state| state.menu_uri.clone()),
                    explorer: true,
                };
                Kind::Action(Box::new(action), entry.enabled & mask != 0)
            } else {
                let children = &one[0].children;
                let menu = self
                    .contributions
                    .append(children, mask, Some(&request.path), true);
                if menu.is_empty() {
                    continue;
                }
                Kind::Submenu(menu)
            };
            let key = (entry.id.as_deref()).and_then(|id| self.contributions.shortcut(id, mask));
            items.0.push(Item {
                group: entry.group.clone(),
                order: entry.order,
                title: match key {
                    Some(key) => format!("{}    {key}", entry.title),
                    None => entry.title.clone(),
                },
                kind,
            });
        }
        #[cfg(feature = "smoke")]
        if smoke::keeps_menu(&request.path.to_string_lossy(), request.position) {
            return;
        }
        items.build().show(request.position, window, cx);
    }

    #[cfg(feature = "smoke")]
    pub(in crate::workbench) fn explorer_titles(
        &self,
        path: &Path,
        folder: bool,
        cx: &App,
    ) -> Vec<String> {
        let mut items = self.explorer_items(path, folder, cx);
        items.sort();
        items.0.into_iter().map(|item| item.title).collect()
    }

    fn explorer_items(&self, path: &Path, folder: bool, cx: &App) -> Items {
        use file_commands as file;
        use media::carousel;
        let mut items = Items::default();
        let project = &self.workspace.project;
        let root = project.is_root(path);
        let chosen = self.explorer.selection.targets(&self.workspace, false);
        if folder {
            let create = |folder| ExplorerAction::Create(path.to_owned(), folder);
            items.add("navigation", 4, "New File…", create(false));
            items.add("navigation", 6, "New Folder…", create(true));
            items.add("4_search", 10, "Find in Folder…", Cmd(file::FIND));
        } else {
            items.add("navigation", 10, "Open to the Side", Cmd(file::TO_SIDE));
            if self.host.is_some() {
                items.add("navigation", 19, "Open With…", Cmd(file::OPEN_WITH));
            }
            if gallery::manage::is_vsix(path) {
                let title = "Install Extension VSIX";
                items.add("extensions", 0, title, Cmd(gallery::manage::FILES));
            }
            let timeline = ExplorerAction::Timeline(path.to_owned());
            items.add("4_timeline", 1, "Open Timeline", timeline);
            if chosen.len() == 2 {
                items.add("3_compare", 30, "Compare Selected", Cmd(file::COMPARE_BOTH));
            } else {
                if self.comparing.first.is_some() {
                    items.add("3_compare", 20, "Compare with Selected", Cmd(file::COMPARE));
                }
                items.add("3_compare", 30, "Select for Compare", Cmd(file::SELECT));
            }
        }
        items.add("navigation", 20, file::REVEAL_TITLE, Cmd(file::REVEAL));
        let setting = "imageCarousel.explorerContextMenu.enabled";
        if self.settings.get(setting, "") != false && (folder || carousel::takes(path)) {
            let title = "Open in Images Preview";
            items.add("navigation", 25, title, Cmd(carousel::OPEN));
        }
        if !folder && browsers::opens_file(path) {
            let title = "Open in Integrated Browser";
            items.add("navigation", 29, title, Cmd(browsers::OPEN_FILE));
        }
        let kind = self.settings.get("terminal.explorerKind", "");
        if kind != "external" {
            let title = "Open in Integrated Terminal";
            items.add("navigation", 30, title, Cmd(file::SHELL));
        }
        if kind == "external" || kind == "both" {
            let title = match self.outside().is_windows_terminal() {
                true => "Open in Windows Terminal",
                false => "Open in External Terminal",
            };
            items.add("navigation", 31, title, Cmd(file::TERMINAL));
        }
        if root {
            items.add(
                "2_workspace",
                10,
                "Add Folder to Workspace…",
                Cmd("addFolder"),
            );
            let settings = ExplorerAction::Settings(path.to_owned());
            items.add("2_workspace", 20, "Open Folder Settings", settings);
        }
        let folders = &project.folders;
        if folders.len() > 1
            && let Some(index) = folders.iter().position(|folder| folder.path == path)
        {
            let shift = |up| ExplorerAction::MoveFolder(path.to_owned(), up);
            items.add_if(index > 0, "2_workspace", 20, "Move Folder Up…", shift(true));
            let last = index + 1 == folders.len();
            items.add_if(!last, "2_workspace", 21, "Move Folder Down…", shift(false));
            let remove = ExplorerAction::RemoveFolder(path.to_owned());
            items.add("2_workspace", 30, "Remove Folder from Workspace…", remove);
        }
        let group = "5_cutcopypaste";
        if !root {
            items.add(group, 8, "Cut", Cmd("explorer.cut"));
            items.add(group, 10, "Copy", Cmd("explorer.copy"));
        }
        if folder {
            let any = self.explorer.clipboard.is_some() || self.outside_files(cx).is_some();
            items.add_if(any, group, 20, "Paste", Cmd("explorer.paste"));
        }
        let group = "6_copypath";
        items.add(group, 10, "Copy Path", Cmd(file::COPY_PATH));
        items.add(group, 20, "Copy Relative Path", Cmd(file::COPY_RELATIVE));
        if !root {
            let rename = ExplorerAction::Rename(path.to_owned(), folder);
            items.add("7_modification", 10, "Rename…", rename);
            let (title, command) = if self.settings.get("files.enableTrash", "") == false {
                ("Delete Permanently", "explorer.delete")
            } else {
                ("Delete", "explorer.trash")
            };
            items.add("7_modification", 20, title, Cmd(command));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_mix_native_and_contributed_items() {
        let mut items = Items::default();
        for (group, order, title) in [
            ("7_modification", 20, "Delete"),
            ("5_cutcopypaste", 10, "Copy"),
            ("navigation", 30, "Terminal"),
            ("5_cutcopypaste", 8, "Cut"),
            ("navigation", 4, "New"),
            ("5_cutcopypaste", 9, "Between"),
            ("", 0, "Alone"),
            ("1_first", 0, "First"),
        ] {
            items.add(group, order, title, Cmd("refresh"));
        }
        items.sort();
        let titles: Vec<_> = items.0.iter().map(|item| item.title.as_str()).collect();
        let expected = [
            "New", "Terminal", "First", "Cut", "Between", "Copy", "Delete", "Alone",
        ];
        assert_eq!(titles, expected);
    }
}
