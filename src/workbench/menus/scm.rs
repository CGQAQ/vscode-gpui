use super::*;

/// The menu table is shared by rows with the same contextValue. The target
/// always identifies one specific object in the extension host.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(in crate::workbench) struct ScmTarget {
    pub handle: usize,
    pub group: Option<usize>,
    pub resource: Option<usize>,
    pub menu: usize,
}

#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct ScmCommand {
    pub target: ScmTarget,
    /// The command is for the files in this folder of the group.
    pub folder: Option<PathBuf>,
    pub id: String,
}

impl ScmTarget {
    /// The menus of a repository itself have the first places in the table.
    pub const TITLE: usize = 0;
    pub const CONTEXT: usize = 1;
    pub const INLINE: usize = 2;
    /// In the field for a message.
    pub const FIELD: usize = 3;
}

#[derive(Debug, Clone, Copy, PartialEq, gpui::Action)]
#[action(no_json)]
pub(in crate::workbench) struct ScmCompare {
    pub target: ScmTarget,
    pub secondary: bool,
    pub version: u64,
}

impl Workbench {
    pub(in crate::workbench) fn scm_comparisons(
        &self,
        target: ScmTarget,
    ) -> impl Iterator<Item = (String, ScmCompare)> + '_ {
        let provider = self
            .scm
            .entries
            .get(&target.handle)
            .filter(|_| target.resource.is_some() && target.group.is_some());
        [false, true].into_iter().filter_map(move |secondary| {
            let model = &provider?.model;
            let label = if secondary {
                model.secondary.as_ref()?
            } else {
                model.primary.as_ref()?
            };
            Some((
                format!("Open Changes ({label})"),
                ScmCompare {
                    target,
                    secondary,
                    version: model.diff_version,
                },
            ))
        })
    }

    pub(in crate::workbench) fn run_scm_compare(
        &mut self,
        action: &ScmCompare,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ScmTarget {
            handle,
            group,
            resource,
            ..
        } = action.target;
        if self.scm.active == Some(handle) && self.require_trust_in_folder(cx) {
            self.send(
                json!({"type":"scm", "op":"diff", "handle":handle, "group":group,
                "resource":resource, "secondary":action.secondary, "diffVersion":action.version}),
            );
        }
    }

    pub(in crate::workbench) fn scm_actions(&self, target: ScmTarget) -> &[MenuEntry] {
        self.scm
            .entries
            .get(&target.handle)
            .and_then(|entry| entry.model.actions.get(target.menu))
            .map_or(&[], Vec::as_slice)
    }

    pub(in crate::workbench) fn scm_menu(&self, target: ScmTarget) -> NativeMenu {
        self.add_scm_menu(NativeMenu::new(), target, None)
    }

    pub(in crate::workbench) fn add_scm_menu(
        &self,
        menu: NativeMenu,
        target: ScmTarget,
        folder: Option<&Path>,
    ) -> NativeMenu {
        let entries = self.scm_actions(target);
        let menu = match menu.is_empty() || !entries.iter().any(|item| title::visible(item, 1)) {
            true => menu,
            false => menu.separator(),
        };
        let mut menu = Contributions::add_to_menu(menu, entries, 1, &|item, id| {
            (
                item.title.clone(),
                Box::new(ScmCommand {
                    target,
                    folder: folder.map(Path::to_owned),
                    id: id.into(),
                }),
            )
        });
        for (i, (label, action)) in self.scm_comparisons(target).enumerate() {
            if i == 0 && !menu.is_empty() {
                menu = menu.separator();
            }
            menu = menu.menu(label, Box::new(action));
        }
        menu
    }

    pub(in crate::workbench) fn run_scm_menu(
        &mut self,
        action: &ScmCommand,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ScmTarget {
            handle,
            group,
            resource,
            ..
        } = action.target;
        let Some(entry) = self.scm.entries.get(&handle) else {
            return;
        };
        let files = action.folder.as_ref().map(|folder| {
            let groups = entry.model.groups.iter();
            let groups = groups.filter(|other| Some(other.handle) == group);
            let all = groups.flat_map(|group| &group.resources);
            let inside = all.filter(|resource| resource.path.starts_with(folder));
            inside.map(|resource| resource.handle).collect::<Vec<_>>()
        });
        if self.require_trust_in_folder(cx) {
            self.send(
                json!({"type":"scm", "op":"menu", "handle":handle, "group":group,
                "resource":resource, "resources":files, "command":action.id}),
            );
        }
    }
}
