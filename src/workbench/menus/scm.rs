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
    pub id: String,
}

impl Workbench {
    pub(in crate::workbench) fn scm_actions(&self, target: ScmTarget) -> &[MenuEntry] {
        self.scm
            .entries
            .get(&target.handle)
            .and_then(|entry| entry.model.actions.get(target.menu))
            .map_or(&[], Vec::as_slice)
    }

    pub(in crate::workbench) fn scm_menu(&self, target: ScmTarget) -> NativeMenu {
        Contributions::build_menu(self.scm_actions(target), 1, &|item, id| {
            (
                item.title.clone(),
                Box::new(ScmCommand {
                    target,
                    id: id.into(),
                }),
            )
        })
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
        if self.scm.entries.contains_key(&handle) && self.require_trust(cx) {
            self.send(
                json!({"type":"scm", "op":"menu", "handle":handle, "group":group,
                "resource":resource, "command":action.id}),
            );
        }
    }
}
